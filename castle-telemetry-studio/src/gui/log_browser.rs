//! Read-only recording picker. Both directory reads and estimates stay off the UI thread.
use super::{egui, list_focus};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, PartialEq, Default)]
enum Kind {
    #[default]
    All,
    Art,
    Original,
    Part,
    Legacy,
}
impl Kind {
    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Art => "Artwork",
            Self::Original => "Original",
            Self::Part => "Split",
            Self::Legacy => "JSONL",
        }
    }
}
struct Entry {
    path: PathBuf,
    kind: Kind,
    date: String,
    modified: Option<SystemTime>,
    size: u64,
    search: String,
    estimate: Option<String>,
    paired: bool,
    original: Option<PathBuf>,
}

// The recorder's timestamp is in UTC. For renamed recordings use the
// modification date, also in UTC, so sorting always uses the same clock.
fn date(name: &str, modified: Option<SystemTime>) -> String {
    if let Some(stamp) = name.strip_prefix("telemetry-").and_then(|v| v.get(..15))
        && stamp.bytes().enumerate().all(|(i, b)| {
            if i == 8 {
                b == b'T'
            } else {
                b.is_ascii_digit()
            }
        })
    {
        return format!(
            "{}-{}-{}  {}:{}:{}",
            &stamp[..4],
            &stamp[4..6],
            &stamp[6..8],
            &stamp[9..11],
            &stamp[11..13],
            &stamp[13..15]
        );
    }
    let Some(seconds) = modified
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
    else {
        return String::new();
    };
    let mut days = seconds / 86400;
    let mut year = 1970 + days / 146097 * 400;
    days %= 146097;
    let leap = |y: u64| y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
    while days >= 365 + u64::from(leap(year)) {
        days -= 365 + u64::from(leap(year));
        year += 1;
    }
    if year > 9999 {
        return String::new();
    }
    let mut month = 1;
    for span in [
        31,
        28 + u64::from(leap(year)),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ] {
        if days < span {
            break;
        }
        days -= span;
        month += 1;
    }
    format!(
        "{year:04}-{month:02}-{:02}  {:02}:{:02}:{:02}",
        days + 1,
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60
    )
}

fn size(n: u64) -> String {
    if n < 1000 {
        return format!("{n} B");
    }
    let mut v = n as f64;
    for unit in ["kB", "MB", "GB", "TB"] {
        v /= 1000.;
        if v < 1000. || unit == "TB" {
            return format!("{v:.1} {unit}");
        }
    }
    unreachable!()
}

fn named(path: &Path, name: &str) -> bool {
    path.file_name()
        .is_some_and(|s| s.eq_ignore_ascii_case(name))
}
fn root(path: PathBuf) -> PathBuf {
    if (named(&path, "with-artwork") || named(&path, "ready"))
        && let Some(p) = path.parent().filter(|p| named(p, "telemetry-logs"))
    {
        return p.to_owned();
    }
    path
}

fn scan(dir: &Path) -> std::io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    let mut locations = vec![dir.to_owned()];
    if named(dir, "telemetry-logs") {
        for name in ["with-artwork", "ready"] {
            let p = dir.join(name);
            if p.symlink_metadata().is_ok_and(|m| m.is_dir()) {
                locations.push(p);
            }
        }
    }
    for location in locations {
        for f in fs::read_dir(&location)?.flatten() {
            let path = f.path();
            let Some(ext) = path.extension() else {
                continue;
            };
            let name = f.file_name().to_string_lossy().into_owned();
            let lower = name.to_lowercase();
            let kind = if ext.eq_ignore_ascii_case("cctpart") {
                Kind::Part
            } else if ext.eq_ignore_ascii_case("jsonl") {
                Kind::Legacy
            } else if !ext.eq_ignore_ascii_case("cctlog") {
                continue;
            } else if named(&location, "with-artwork")
                || named(&location, "ready")
                || lower.ends_with("-art.cctlog")
                || lower.ends_with("-art-updated.cctlog")
            {
                Kind::Art
            } else {
                Kind::Original
            };
            let Ok(meta) = f.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            let modified = meta.modified().ok();
            let date = date(&name, modified);
            entries.push(Entry {
                path,
                kind,
                search: format!("{lower} {date}"),
                date,
                modified,
                size: meta.len(),
                estimate: None,
                paired: false,
                original: None,
            });
        }
    }
    entries.sort_unstable_by(|a, b| {
        b.date
            .cmp(&a.date)
            .then(b.modified.cmp(&a.modified))
            .then(a.path.cmp(&b.path))
    });
    let originals: std::collections::BTreeMap<_, _> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.kind == Kind::Original)
        .map(|(i, e)| (e.path.clone(), i))
        .collect();
    // A similar file name alone is not enough to hide the original.
    for i in 0..entries.len() {
        if entries[i].kind != Kind::Art {
            continue;
        }
        let p = &entries[i].path;
        if let Some(stem) = p
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_suffix("-art"))
            && let Some(&j) = originals.get(&dir.join(format!("{stem}.cctlog")))
            && super::file_guide::looks_related(&entries[j].path, p).unwrap_or(false)
        {
            entries[i].original = Some(entries[j].path.clone());
            entries[j].paired = true;
        }
    }
    Ok(entries)
}

enum Event {
    List(std::io::Result<Vec<Entry>>),
    Estimate(usize, String),
}
#[derive(Default)]
pub(super) struct Browser {
    open: bool,
    folder: Option<PathBuf>,
    work: Option<mpsc::SyncSender<(usize, PathBuf)>>,
    events: Option<mpsc::Receiver<Event>>,
    rows: Vec<Entry>,
    matches: Vec<usize>,
    filter: Kind,
    query: String,
    selected: usize,
    loading: bool,
    issue: Option<String>,
    reset_scroll: bool,
    focus_search: bool,
}
impl Browser {
    pub(super) fn is_open(&self) -> bool {
        self.open
    }
    pub(super) fn launch(&mut self, initial: Option<PathBuf>) {
        *self = Self {
            open: true,
            folder: initial.map(root),
            focus_search: true,
            ..Self::default()
        };
        self.refresh();
    }
    fn refresh(&mut self) {
        self.issue = None;
        self.rows.clear();
        self.filter_rows();
        let Some(path) = self.folder.clone() else {
            return;
        };
        let (send, recv) = mpsc::channel();
        let (ask, jobs) = mpsc::sync_channel::<(usize, PathBuf)>(1);
        let worker = std::thread::Builder::new()
            .name("recording-list".to_owned())
            .spawn(move || {
                if send.send(Event::List(scan(&path))).is_err() {
                    return;
                }
                while let Ok((row, file)) = jobs.recv() {
                    let name =
                        super::mod_estimate::estimate(&file).unwrap_or_else(|| "Unknown".into());
                    if send.send(Event::Estimate(row, name)).is_err() {
                        break;
                    }
                }
            });
        if let Err(e) = worker {
            self.issue = Some(format!("Could not start recording search. {e}"));
            return;
        }
        self.loading = true;
        self.events = Some(recv);
        self.work = Some(ask);
    }
    fn filter_rows(&mut self) {
        self.selected = 0;
        self.reset_scroll = true;
        let q = self.query.trim().to_lowercase();
        let uk = q.split('/').collect::<Vec<_>>();
        let q = if let [day, month, year] = uk.as_slice() {
            format!("{year}-{month}-{day}")
        } else {
            q
        };
        self.matches = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                (if self.filter == Kind::All {
                    e.original.is_none()
                } else {
                    e.kind == self.filter
                }) && e.search.contains(&q)
            })
            .map(|(i, _)| i)
            .collect();
    }
    fn poll(&mut self) {
        while let Some(rx) = &self.events {
            match rx.try_recv() {
                Ok(Event::List(res)) => {
                    self.loading = false;
                    match res {
                        Ok(rows) => self.rows = rows,
                        Err(e) => {
                            self.issue = Some(format!("Cannot read the recording folder. {e}"))
                        }
                    }
                    self.filter_rows();
                }
                Ok(Event::Estimate(i, name)) => self.rows[i].estimate = Some(name),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.events = None;
                    self.work = None;
                    if self.loading {
                        self.issue =
                            Some("Recording search stopped. Choose Refresh to retry.".into());
                    }
                    self.loading = false;
                }
            }
        }
    }
    fn paint_row(
        &mut self,
        ui: &mut egui::Ui,
        pos: usize,
        row_height: f32,
        wide: bool,
        hint: &str,
    ) -> Option<PathBuf> {
        let i = self.matches[pos];
        let e = &mut self.rows[i];
        if e.estimate.is_none()
            && let Some(tx) = &self.work
            && tx.try_send((i, e.path.clone())).is_ok()
        {
            e.estimate = Some("…".to_owned());
        }
        if self.work.is_some() && matches!(e.estimate.as_deref(), None | Some("…")) {
            ui.ctx().request_repaint_after(Duration::from_millis(70))
        }
        let active = self.selected == pos;
        let (r, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), row_height),
            egui::Sense::click(),
        );
        let v = ui.style().interact_selectable(&response, active);
        let fill = if active || response.hovered() {
            v.weak_bg_fill
        } else if pos % 2 == 0 {
            ui.visuals().faint_bg_color
        } else {
            egui::Color32::TRANSPARENT
        };
        ui.painter().rect_filled(r, 4., fill);
        let cell = |a: f32, b: f32, y: f32, text: &str, small: bool| {
            let area = egui::Rect::from_x_y_ranges(
                r.left() + a * r.width() + 6. ..=r.left() + b * r.width() - 3.,
                r.y_range(),
            );
            let font = if small {
                egui::TextStyle::Small
            } else {
                egui::TextStyle::Body
            }
            .resolve(ui.style());
            let colour = if small && !active {
                ui.visuals().weak_text_color()
            } else {
                v.fg_stroke.color
            };
            ui.painter().with_clip_rect(area).text(
                egui::pos2(area.left(), r.top() + y),
                egui::Align2::LEFT_CENTER,
                text,
                font,
                colour,
            );
        };
        let file = e.path.file_name().unwrap_or_default().to_string_lossy();
        let name = e
            .estimate
            .as_deref()
            .filter(|s| self.work.is_some() || *s != "…")
            .unwrap_or(if self.work.is_some() {
                "…"
            } else {
                "Unknown"
            });
        let local = if e.date.is_empty() {
            "Unknown date".to_owned()
        } else {
            format!(
                "{}/{}/{}{}",
                &e.date[8..10],
                &e.date[5..7],
                &e.date[..4],
                &e.date[10..]
            )
        };
        let when = local.as_str();
        if wide {
            cell(0., 0.5, 12., when, false);
            cell(0., 0.5, 30., &file, true);
            cell(0.5, 0.75, 21., name, false);
            cell(0.75, 0.875, 21., e.kind.label(), false);
            cell(0.875, 1., 21., &size(e.size), true);
        } else {
            cell(0., 0.56, 12., when, false);
            cell(0., 0.56, 30., &file, true);
            cell(0.56, 1., 12., name, false);
            cell(
                0.56,
                1.,
                30.,
                &format!("{}  ·  {}", e.kind.label(), size(e.size)),
                true,
            );
        }
        if response.clicked() {
            list_focus::claim(ui.ctx(), "recording_list");
            self.selected = pos;
        }
        let open = response.double_clicked();
        response.on_hover_text(format!(
            "{}\n{when} UTC  ·  {} bytes\nEstimated mod   {name}\n{hint}",
            e.path.display(),
            e.size
        ));
        open.then(|| e.path.clone())
    }
    /// The flag is set only when the user explicitly requests the original
    /// of a paired recording. Ordinary gameplay logs use the opening preference.
    pub(super) fn show(&mut self, ctx: &egui::Context) -> Option<(PathBuf, bool)> {
        if !self.open {
            return None;
        }
        self.poll();
        let mut close = false;
        let mut choice = None;
        let mut explicit_original = false;
        let mut browse = false;
        let mut change = false;
        let rect = ctx.content_rect();
        let modal=egui::Modal::new(egui::Id::unique("recording_browser")).show(ctx,|ui|{
            ui.set_width((rect.width()-54.).clamp(230.,780.));
            ui.spacing_mut().item_spacing.y=6.;
            ui.horizontal_wrapped(|ui|{
                ui.heading("Open recording");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    browse=ui.button("File Explorer…").on_hover_text("Choose a recording anywhere on this computer").clicked();
                });
            });
            ui.horizontal(|ui|{
                change=ui.button("Folder…").clicked();
                if ui.add_enabled(!self.loading&&self.folder.is_some(),egui::Button::new("Refresh")).clicked(){self.refresh()}
                if let Some(p)=&self.folder{
                    ui.add(egui::Label::new(p.display().to_string()).truncate()).on_hover_text(p.display().to_string());
                }
            });
            let search_id=ui.make_persistent_id("search_logs");
            // This picker deliberately starts in its own single-line search.
            // Keep the search-and-open shortcut local to that field.
            let focused = ui.memory(|m| m.focused());
            let active = ui.input(|i| i.focused) && !egui::Popup::is_any_open(ctx);
            let editing = active && focused.is_none_or(|id| id == search_id);
            let enter=editing && ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Enter));
            let step = list_focus::step(ctx, "recording_list");
            let step = if step == 0 && active && focused == Some(search_id) {
                ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE,egui::Key::ArrowDown) as isize-i.consume_key(egui::Modifiers::NONE,egui::Key::ArrowUp) as isize)
            } else {
                step
            };
            let edit=ui.add(egui::TextEdit::singleline(&mut self.query).id(search_id).desired_width(f32::INFINITY).hint_text("Search by file name or date"));
            if std::mem::take(&mut self.focus_search) {
                list_focus::claim(ctx, "recording_list");
                edit.request_focus();
            }
            let mut changed=edit.changed();
            ui.horizontal_wrapped(|ui| {
                for kind in [Kind::All, Kind::Art, Kind::Original, Kind::Part, Kind::Legacy] {
                    changed |= ui.selectable_value(&mut self.filter,kind,kind.label()).changed();
                }
                if !self.query.is_empty() && ui.button("Clear").clicked(){self.query.clear();changed=true}
            });
            if changed{ self.filter_rows(); }
            ui.separator();
            let height=(rect.height()-292.).clamp(65.,370.);
            if self.loading{
                ui.horizontal(|ui|{ui.spinner();ui.label("Finding recordings…");});
                ctx.request_repaint_after(Duration::from_millis(50));
            }else if let Some(msg)=&self.issue{
                ui.colored_label(ui.visuals().warn_fg_color,msg);
            }else if self.matches.is_empty(){
                ui.label(if self.folder.is_none() {"Choose a recording folder or open a file in File Explorer."}
                   else if self.rows.is_empty() {"No recordings found in this folder."}
                   else {"No matches. Try a different date, file name or filter."});
            }else{

                self.selected=self.selected.saturating_add_signed(step).min(self.matches.len()-1);
                let mut scroll=egui::ScrollArea::vertical().id_salt("recording_list").auto_shrink([false,false]).max_height(height);
                let row_height=42.;
                let pitch=row_height+ui.spacing().item_spacing.y;
                if step!=0 || std::mem::take(&mut self.reset_scroll){
                    scroll=scroll.vertical_scroll_offset((self.selected as f32*pitch+pitch*0.5-height*0.5).max(0.));
                }
                let wide=ui.available_width()>=550.;
                let heading=if wide{"Date (UTC) and file name"}else{"Date (UTC)"};
                let title=if wide{format!("{}   ·   {heading}", self.matches.len())}else{heading.into()};
                let hint="Estimate from the first recorded file hashes and installed resource packs. Open the recording for full detection.";
                let (header,resp)=ui.allocate_exact_size(egui::vec2(ui.available_width(),18.),egui::Sense::hover());
                let date_hint="Recorded date in UTC or file modification date if renamed. Newest first.";
                let head=|x:f32,text:&str| {
                    ui.painter().text(egui::pos2(header.left()+x*header.width()+6.,header.center().y),egui::Align2::LEFT_CENTER,text,egui::TextStyle::Small.resolve(ui.style()),ui.visuals().weak_text_color());
                };
                head(0., &title);
                head(if wide {0.5}else{0.56}, "Estimated mod");
                if wide {head(0.75,"Type");head(0.875,"Size");}
                resp.on_hover_text(format!("{date_hint}\n{hint}"));
                scroll.show_rows(ui,row_height,self.matches.len(),|ui,range|{
                    for pos in range{
                        if let Some(path)=self.paint_row(ui,pos,row_height,wide,hint){
                            explicit_original=false;
                            choice=Some(path);
                        }
                    }
                });
            }
            ui.separator();
            let selected=self.matches.get(self.selected).map(|&i|&self.rows[i]);
            if let Some(e)=selected{
                ui.add(egui::Label::new(e.path.display().to_string()).truncate()).on_hover_text(e.path.display().to_string());
                if e.kind==Kind::Part{ui.small("Keep all parts together. Studio checks every part when opening.");}
            }
            ui.horizontal_wrapped(|ui|{
                let title=match selected.map(|e|e.kind){
                    Some(Kind::Art)=>"Open artwork copy",
                    Some(Kind::Original)=>"Open recording",
                    Some(Kind::Part)=>"Open split recording",
                    _=>"Open",
                };

                if ui.add_enabled(selected.is_some(),egui::Button::new(title).fill(ui.visuals().selection.bg_fill)).clicked() || enter {
                    explicit_original=false;
                    choice=selected.map(|e|e.path.clone());
                }
                if let Some(row) = selected.filter(|e| e.kind == Kind::Original) {
                    if ui.button("Open original").on_hover_text("Skip artwork for this recording").clicked() {
                        explicit_original = true;
                        choice = Some(row.path.clone());
                    }
                    if row.paired && let Some(copy) = self.rows.iter().find(|e| e.original.as_ref() == Some(&row.path))
                        && ui.button("Open artwork copy").on_hover_text(copy.path.display().to_string()).clicked()
                    {
                        choice = Some(copy.path.clone());
                    }
                }
                if let Some(raw)=selected.and_then(|e|e.original.as_ref()) && ui.button("Open original").on_hover_text(raw.display().to_string()).clicked(){
                    explicit_original=true;
                    choice=Some(raw.clone());
                }
                close=ui.button("Cancel").clicked();
            });
        });
        if browse || change {
            let mut picker = rfd::FileDialog::new();
            if let Some(p) = &self.folder {
                picker = picker.set_directory(p)
            }
            if browse {
                choice = picker
                    .set_title("Open recording")
                    .add_filter("Telemetry", &["cctlog", "cctpart", "jsonl"])
                    .pick_file();
            } else if let Some(p) = picker.set_title("Choose a recording folder").pick_folder() {
                self.launch(Some(p));
                return None;
            }
        }
        if close || choice.is_some() || modal.should_close() {
            *self = Self::default();
        }
        choice.map(|p| (p, explicit_original))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use castle_telemetry_studio::container;

    #[test]
    fn date_prefers_utc_recording_time_then_utc_file_time() {
        assert_eq!(
            date(
                "telemetry-20260417T092607-100-art.cctlog",
                Some(UNIX_EPOCH)
            ),
            "2026-04-17  09:26:07"
        );
        assert_eq!(
            date(
                "renamed.cctlog",
                Some(UNIX_EPOCH + Duration::from_secs(951782400))
            ),
            "2000-02-29  00:00:00"
        );
        assert_eq!(
            date("telemetry-éééééééé.cctlog", Some(UNIX_EPOCH)),
            "1970-01-01  00:00:00"
        );
        assert_eq!(date("renamed.cctlog", None), "");
    }

    #[test]
    fn recording_order_search_filters_and_no_recursive_walk() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let older = dir.join("telemetry-20261111T010203-2.cctlog");
        let recent = dir.join("telemetry-20261112T010203-1.cctlog");
        fs::write(&recent, b"first").unwrap();
        fs::write(&older, b"second").unwrap();
        fs::File::open(&recent)
            .unwrap()
            .set_modified(UNIX_EPOCH)
            .unwrap();
        fs::write(dir.join("Part 001.cctpart"), b"x").unwrap();
        fs::write(dir.join("art.txt"), b"ignore").unwrap();
        fs::create_dir(dir.join("other")).unwrap();
        fs::write(dir.join("other/test.jsonl"), b"ignore").unwrap();
        let mut b = Browser {
            rows: scan(dir).unwrap(),
            filter: Kind::Original,
            ..Default::default()
        };
        b.filter_rows();
        assert_eq!((b.rows.len(), b.matches.len()), (3, 2));
        assert_eq!(b.rows[b.matches[0]].path, recent);
        assert_eq!(b.rows[b.matches[0]].size, 5);
        b.filter = Kind::Part;
        b.query = "PART".into();
        b.filter_rows();
        assert_eq!(b.matches.len(), 1);
        b.query = "2026-11-11".into();
        b.filter = Kind::All;
        b.filter_rows();
        assert_eq!(b.matches.len(), 1);
        assert_eq!(b.rows[b.matches[0]].path, older);
    }

    #[test]
    fn all_starts_from_the_original_and_keeps_related_copies_available() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("telemetry-logs");
        let out = dir.join("with-artwork");
        fs::create_dir_all(&out).unwrap();
        assert_eq!(root(out.clone()), dir);
        let raw = dir.join("session.cctlog");
        let art = out.join("session-art.cctlog");
        let mut writer = container::Writer::new(Vec::new()).unwrap();
        writer.frame(1, b"recording").unwrap();
        fs::write(&raw, writer.finish().unwrap()).unwrap();
        // A coincidentally matching name must not hide a separate recording.
        fs::write(&art, b"unrelated").unwrap();
        assert!(!scan(&dir).unwrap().iter().any(|r| r.paired));
        let mut writer = container::Writer::with_assets(Vec::new()).unwrap();
        writer.frame(1, b"recording").unwrap();
        writer.frame(3, b"asset").unwrap();
        fs::write(&art, writer.finish().unwrap()).unwrap();
        let mut b = Browser {
            rows: scan(&dir).unwrap(),
            ..Default::default()
        };
        b.filter_rows();
        assert_eq!(b.matches.len(), 1);
        assert_eq!(b.rows[b.matches[0]].path, raw);
        assert!(b.rows[b.matches[0]].paired);
        b.filter = Kind::Art;
        b.filter_rows();
        assert_eq!(b.matches.len(), 1);
        assert_eq!(b.rows[b.matches[0]].path, art);
        assert_eq!(b.rows[b.matches[0]].original.as_ref(), Some(&raw));
        b.filter = Kind::Original;
        b.filter_rows();
        assert_eq!(b.matches.len(), 1);
        assert_eq!(b.rows[b.matches[0]].path, raw);
    }

    #[test]
    fn keyboard_selects_and_opens_the_requested_file() {
        let temp = tempfile::tempdir().unwrap();
        let first = temp.path().join("telemetry-20261116T000000-2.cctlog");
        let second = temp.path().join("telemetry-20261115T000000-1.cctlog");
        fs::write(first, b"a").unwrap();
        fs::write(&second, b"b").unwrap();
        let mut browser = Browser {
            open: true,
            rows: scan(temp.path()).unwrap(),
            focus_search: true,
            ..Default::default()
        };
        browser.filter_rows();
        let ctx = egui::Context::default();
        let mut frame = |key: Option<egui::Key>| {
            let mut result = None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1024., 720.),
                    )),
                    events: key
                        .map(|key| egui::Event::Key {
                            key,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers: egui::Modifiers::NONE,
                        })
                        .into_iter()
                        .collect(),
                    ..Default::default()
                },
                |ui| {
                    if let Some(p) = browser.show(ui.ctx()) {
                        result = Some(p)
                    }
                },
            );
            out.textures_delta.clear();
            result
        };
        assert_eq!(frame(None), None);
        assert_eq!(frame(None), None);
        assert_eq!(frame(Some(egui::Key::ArrowDown)), None);
        assert_eq!(frame(Some(egui::Key::Enter)), Some((second, false)));
        assert!(!browser.is_open());
    }
}
