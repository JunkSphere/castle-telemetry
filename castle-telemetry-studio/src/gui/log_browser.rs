//! Recording picker with explicit, individual review of unsupported files. Both directory reads and estimates stay off the UI thread.
mod compatibility;
mod names;
pub(super) fn log_key(path: &Path, demo: bool) -> Option<String> {
    if demo { None } else { names::identity(path) }
}
mod session_times;
mod tail;
use castle_telemetry_studio::{container::LoadControl, demo};
use compatibility::{Issue, Stamp};
pub(super) use compatibility::Review;
use super::{egui, list_focus, navigation::{PLAYBACK_COPY, PLAYBACK_HINT}};
use crate::gui::{dialogs::Operation, i18n::tr};
use std::{
    collections::HashMap,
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
    Compressed,
    Part,
    Legacy,
    Unavailable,
}
impl Kind {
    fn standalone(self) -> bool {
        matches!(self, Self::Original | Self::Compressed)
    }

    fn label(self) -> &'static str {
        crate::gui::i18n::tr(match self {
            Self::All => "All",
            Self::Art => "Artwork",
            Self::Original => "Original",
            Self::Compressed => "Compressed",
            Self::Part => "Split",
            Self::Legacy => "JSONL",
            Self::Unavailable => "Unsupported",
        })
    }
}
struct Entry {
    key: Option<String>,
    stamp: Option<Stamp>,
    path: PathBuf,
    kind: Kind,
    demo: bool,
    sort_date: String,
    times: session_times::Times,
    pending_time: bool,
    modified: Option<SystemTime>,
    size: u64,
    search: String,
    estimate: Option<String>,
    paired: bool,
    original: Option<PathBuf>,
    review: Option<Review>,
}
impl Entry {
    fn newest_first(&self, other: &Self) -> std::cmp::Ordering {
        other.sort_date.cmp(&self.sort_date)
            .then(other.modified.cmp(&self.modified))
            .then(self.path.cmp(&other.path))
    }

    fn set_times(&mut self, times: session_times::Times) {
        self.pending_time = false;
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        self.sort_date = if times.start.is_empty() {
            date(&name, self.modified)
        } else {
            times.start.clone()
        };
        self.search = format!("{} {} {} {}", name.to_lowercase(), date(&name, None),
            times.start, times.end);
        self.times = times;
    }

    fn issue(&self) -> Option<Issue> {
        if let Some(r) = &self.review { return Some(r.issue); }
        if self.kind == Kind::Legacy { return Some(Issue::Json); }
        self.original.as_ref().map(|_| Issue::Art)
    }

    fn can_extract(&self) -> bool {
        !self.unavailable() && (self.kind.standalone() || matches!(self.kind, Kind::Art | Kind::Part))
    }

    fn can_split(&self) -> bool {
        self.can_extract() && self.kind != Kind::Part
    }

    fn unavailable(&self) -> bool {
        self.issue().is_some_and(Issue::unavailable)
    }
}

// The filename and file modification time remain fallback sort keys only.
// Session dates shown in the list must come from session_times.
fn date(name: &str, modified: Option<SystemTime>) -> String {
    if let Some((stamp, _)) = castle_telemetry_studio::recording_name::split_timestamp(name) {
        return format!("{}-{}-{}  {}", &stamp[15..], &stamp[12..14], &stamp[9..11], stamp[..8].replace('-', ":"));
    }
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

// A successful native file selection and a successful open from the
// recording list have independent histories. Merely scanning a directory,
// opening from Explorer or restoring a tab must not change either one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Source {
    List,
    File,
    External,
}
impl Source {
    pub(super) fn remember(self, path: &Path) {
        match self {
            Self::List => {
                if let Some(folder) = path.parent() {
                    Operation::BrowseFolder.folder(&root(folder.to_owned()));
                }
            }
            Self::File => Operation::Open.file(path),
            Self::External => {}
        }
    }
}

// Match the names generated by file_guide::suggested(), including the
// collision suffix when a previous artwork copy already exists.
fn artwork_stem(stem: &str) -> Option<&str> {
    let stem = match stem.rsplit_once('-') {
        Some((base, n)) if n.parse::<u64>().is_ok_and(|n| n >= 2) => base,
        _ => stem,
    };
    stem.strip_suffix("-art-updated").or_else(|| stem.strip_suffix("-art"))
}

// 005. Return the list after the bounded compatibility previews. Indexing
// every block just to learn the end times can take longer than opening a file.
fn scan(dir: &Path, load: &LoadControl) -> std::io::Result<Vec<Entry>> {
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
            if load.cancelled() { return Ok(Vec::new()); }
            let path = f.path();
            let ext = path.extension().unwrap_or_default();
            let name = f.file_name().to_string_lossy().into_owned();
            let lower = name.to_lowercase();
            // Studio's suggested export names are a hint for the list only.
            // Opening a recording always checks its actual container.
            let stem = lower.rsplit_once('.').map_or(lower.as_str(), |(s, _)| s);
            let compressed = ["-max", "-compressed", "-linked"].iter().any(|suffix| stem.ends_with(suffix));
            let kind = if ext.eq_ignore_ascii_case("cctpart") {
                Kind::Part
            } else if ext.eq_ignore_ascii_case("jsonl") {
                Kind::Legacy
            } else if compressed && demo::is_recording(&path) {
                Kind::Compressed
            } else if compressed && path.extension().is_none() {
                // A copy missing its extension must still have a recording header.
                if !f.file_type().is_ok_and(|t| t.is_file())
                    || castle_telemetry_studio::container::require_cct(&path).is_err() { continue; }
                Kind::Compressed
            } else if !demo::is_recording(&path) {
                continue;
            } else if named(&location, "with-artwork")
                || named(&location, "ready")
                || artwork_stem(stem).is_some()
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
            let (demo, review, times) = if kind == Kind::Legacy {
                (false, None, session_times::Times::default())
            } else {
                Review::inspect(&path)
            };
            let pending_time = !review.as_ref().is_some_and(|r| r.issue.unavailable());
            let sort_date = if times.start.is_empty() {
                date(&name, modified)
            } else {
                times.start.clone()
            };
            // Retain filename date searches even if the session clock is
            // unknown. A copy's modification time is not a recorded date.
            let search = format!("{lower} {} {} {}", date(&name, None), times.start, times.end);
            entries.push(Entry {
                key: log_key(&path, demo),
                stamp: Stamp::read(&meta),
                demo,
                review,
                path,
                kind,
                search,
                sort_date,
                times,
                pending_time,
                modified,
                size: meta.len(),
                estimate: None,
                paired: false,
                original: None,
            });
        }
    }
    entries.sort_unstable_by(Entry::newest_first);
    // A demo and a classic recording can share a stem. Prefer a matching
    // extension, but verify the telemetry bytes before pairing either one.
    let mut originals = std::collections::BTreeMap::<String, Vec<usize>>::new();
    for (i, row) in entries.iter().enumerate() {
        if row.kind.standalone() && !row.unavailable()
            && let Some(stem) = row.path.file_stem().and_then(|s| s.to_str())
        {
            originals.entry(stem.to_lowercase()).or_default().push(i);
        }
    }
    for i in 0..entries.len() {
        if load.cancelled() { return Ok(Vec::new()); }
        if entries[i].kind != Kind::Art || entries[i].unavailable() {
            continue;
        }
        let p = &entries[i].path;
        if let Some(name) = p.file_stem().and_then(|s| s.to_str()).map(str::to_lowercase)
            && let Some(candidates) = artwork_stem(&name).and_then(|s| originals.get(s))
            && let Some(j) = candidates.iter().copied()
                .filter(|&j| super::file_guide::looks_related(&entries[j].path, p).unwrap_or(false))
                .min_by_key(|&j| demo::extension(&entries[j].path) != demo::extension(p))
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
    Times(usize, session_times::Times),
}

// Only the last folder's completed clocks are reusable. Check names, file
// identity, compatibility and artwork pairings afresh on every listing.
struct SavedTimes {
    stamp: Stamp,
    key: Option<String>,
    times: session_times::Times,
}
type PreviousTimes = HashMap<PathBuf, SavedTimes>;

// All messages for a listing use stable row IDs. Only the visible index
// is sorted again when a previously unknown start time arrives.
fn list_recordings(
    path: &Path,
    load: &LoadControl,
    send: &mpsc::Sender<Event>,
    mut previous: PreviousTimes,
    mut resolve: impl FnMut(&Path, Kind, &LoadControl) -> session_times::Times,
) {
    let mut rows = match scan(path, load) {
        Ok(rows) => rows,
        Err(e) => { let _ = send.send(Event::List(Err(e))); return; }
    };
    for row in &mut rows {
        if row.pending_time && let Some(saved) = previous.remove(&row.path)
            && row.stamp.as_ref() == Some(&saved.stamp) && row.key == saved.key
            && (row.times.start == saved.times.start || (row.times.start.is_empty() && row.key.is_some()))
        {
            row.set_times(saved.times);
        }
    }
    drop(previous);
    let mut dates: Vec<_> = rows.iter().enumerate().filter(|(_, e)| e.pending_time)
        .map(|(i, e)| (i, e.path.clone(), e.kind)).collect();
    if load.cancelled() || send.send(Event::List(Ok(rows))).is_err() { return; }
    // A split set requires full validation. Do the cheaper files first.
    dates.sort_by_key(|(_, _, kind)| *kind == Kind::Part);
    for (i, path, kind) in dates {
        if load.cancelled() { return; }
        let result = resolve(&path, kind, load);
        if send.send(Event::Times(i, result)).is_err() { return; }
    }
}

struct Listing(LoadControl);
impl Drop for Listing {
    fn drop(&mut self) { self.0.cancel(); }
}

/// An export always carries the selected file. It never falls back to the active tab.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Action {
    Open { path: PathBuf, original: bool, source: Source },
    InspectExport(PathBuf),
    Export(super::recording_export::Job),
    Extract(PathBuf),
    Split(PathBuf),
}

#[derive(Default)]
pub(super) struct Browser {
    pub(super) export_options: Option<super::recording_export::Options>,
    pub(super) compressed_copy: Option<PathBuf>,
    names: names::Names,
    editor: Option<names::Editor>,
    open: bool,
    folder: Option<PathBuf>,
    work: Option<mpsc::SyncSender<(usize, PathBuf)>>,
    events: Option<mpsc::Receiver<Event>>,
    listing: Option<Listing>,
    pending_times: usize,
    previous_times: PreviousTimes,
    rows: Vec<Entry>,
    matches: Vec<usize>,
    filter: Kind,
    query: String,
    selected: usize,
    loading: bool,
    issue: Option<String>,
    reset_scroll: bool,
    focus_search: bool,
    review: Option<Review>,
    confirm: bool,
    feedback: Option<&'static str>,
}
impl Browser {
    pub(super) fn is_open(&self) -> bool {
        self.open || self.review.is_some() || self.editor.is_some()
    }
    fn take_times(&mut self) -> PreviousTimes {
        if self.rows.is_empty() { return std::mem::take(&mut self.previous_times); }
        // An unchanged part can acquire or lose sibling files. Always check
        // the complete set again. Never cache pending or missing end times.
        self.rows.drain(..)
            .filter(|e| !matches!(e.kind, Kind::Part | Kind::Legacy)
                && !e.pending_time && !e.times.start.is_empty() && !e.times.end.is_empty())
            .filter_map(|e| Some((e.path, SavedTimes { stamp: e.stamp?, key: e.key, times: e.times })))
            .take(1024).collect()
    }
    pub(super) fn reset(&mut self) {
        // An external open also resets the browser. Consume the saved path
        // only after a visit to Manage recordings or an explicit folder change.
        let compressed_copy = if self.open { None } else { self.compressed_copy.take() };
        *self = Self { compressed_copy, previous_times: self.take_times(),
            names: std::mem::take(&mut self.names), ..Self::default() };
    }
    pub(super) fn swap_shared(&mut self, other: &mut Self) {
        std::mem::swap(&mut self.names, &mut other.names);
        std::mem::swap(&mut self.compressed_copy, &mut other.compressed_copy);
        std::mem::swap(&mut self.previous_times, &mut other.previous_times);
    }
    pub(super) fn has_name_editor(&self) -> bool {
        self.editor.is_some()
    }
    pub(super) fn unsupported(&mut self, review: Review) {
        self.confirm = false;
        self.feedback = None;
        self.review = Some(review);
    }
    pub(super) fn launch(&mut self, initial: Option<PathBuf>) {
        self.reset();
        self.names.load();
        self.open = true;
        // A compressed recording keeps its original session date, possibly
        // many screens down. Reveal it once without changing folder history.
        self.compressed_copy = self.compressed_copy.take().filter(|p| p.is_file());
        self.folder = self.compressed_copy.as_deref().and_then(Path::parent)
            .map(Path::to_owned).or(initial).map(root);
        self.focus_search = true;
        self.refresh();
    }
    fn refresh(&mut self) {
        // Retire the previous folder's receiver before discarding its row
        // indices, even when starting a replacement worker fails.
        self.listing = None;
        self.pending_times = 0;
        self.events = None;
        self.work = None;
        self.loading = false;
        self.issue = None;
        let previous = self.take_times();
        self.filter_rows();
        let Some(path) = self.folder.clone() else {
            return;
        };
        let (send, recv) = mpsc::channel();
        let (ask, jobs) = mpsc::sync_channel::<(usize, PathBuf)>(1);
        let load = LoadControl::default();
        load.begin();
        self.listing = Some(Listing(load.clone()));
        let dates = send.clone();
        let worker = std::thread::Builder::new()
            .name("recording-list".to_owned())
            .spawn(move || {
                let mut clocks = session_times::Scan::default();
                list_recordings(&path, &load, &dates, previous, |file, kind, control|
                    clocks.read(file, kind, control));
            });
        if let Err(e) = worker {
            self.listing = None;
            self.issue = Some(format!("{} {e}", crate::gui::i18n::tr("Could not start recording search.")));
            return;
        }
        // A slow split set must not block mod estimates for visible rows.
        let estimates = std::thread::Builder::new()
            .name("recording-estimates".to_owned())
            .spawn(move || {
                while let Ok((row, file)) = jobs.recv() {
                    let name =
                        super::mod_estimate::estimate(&file).unwrap_or_else(|| "Unknown".into());
                    if send.send(Event::Estimate(row, name)).is_err() {
                        break;
                    }
                }
            });
        if estimates.is_ok() { self.work = Some(ask); }
        self.loading = true;
        self.events = Some(recv);
    }
    fn filter_rows(&mut self) {
        self.selected = 0;
        self.reset_scroll = true;
        self.rebuild_matches();
    }
    fn rebuild_matches(&mut self) {
        let q = self.query.trim().to_lowercase();
        let raw = q.clone();
        let uk = q.split('/').collect::<Vec<_>>();
        let q = if let [day, month, year] = uk.as_slice()
            && !day.is_empty() && !month.is_empty()
        {
            format!("{year}-{month:0>2}-{day:0>2}")
        } else {
            q
        };
        self.matches = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                (if self.filter == Kind::All {
                    // Group copies in the default view, but let the user find
                    // a paired copy by searching for its actual filename.
                    e.original.is_none() || !q.is_empty() || self.compressed_copy.as_ref() == Some(&e.path)
                } else if self.filter == Kind::Unavailable {
                    e.unavailable()
                } else {
                    e.kind == self.filter
                }) && (e.search.contains(&q) || e.search.contains(&raw)
                    || self.names.get(e.key.as_deref()).is_some_and(|n| n.to_lowercase().contains(&raw)))
            })
            .map(|(i, _)| i)
            .collect();
        self.matches.sort_unstable_by(|&a, &b| self.rows[a].newest_first(&self.rows[b]));
    }
    fn poll(&mut self) {
        let mut recheck = false;
        while let Some(rx) = &self.events {
            match rx.try_recv() {
                Ok(Event::List(res)) => {
                    self.loading = false;
                    match res {
                        Ok(mut rows) => {
                            // A custom export name may omit Studio's usual suffix.
                            if let Some(path) = &self.compressed_copy
                                && let Some(row) = rows.iter_mut().find(|row| row.path == *path)
                                && row.kind == Kind::Original
                            {
                                row.kind = Kind::Compressed;
                            }
                            self.pending_times = rows.iter().filter(|e| e.pending_time).count();
                            self.rows = rows;
                        }
                        Err(e) => {
                            self.issue = Some(format!("{} {e}", crate::gui::i18n::tr("Cannot read the recording folder.")))
                        }
                    }
                    self.filter_rows();
                    if let Some(copy) = &self.compressed_copy
                        && let Some(pos) = self.matches.iter().position(|&i| self.rows[i].path == *copy)
                    {
                        self.selected = pos;
                    }
                }
                Ok(Event::Estimate(i, name)) => self.rows[i].estimate = Some(name),
                Ok(Event::Times(i, times)) => {
                    let row = &mut self.rows[i];
                    recheck |= times.start != row.times.start || !self.query.is_empty();
                    row.set_times(times);
                    self.pending_times -= 1;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.events = None;
                    self.work = None;
                    self.pending_times = 0;
                    if self.loading {
                        self.issue =
                            Some(crate::gui::i18n::tr("Recording search stopped. Choose Refresh to retry.").into());
                    }
                    self.loading = false;
                }
            }
        }
        if recheck {
            let active = self.matches.get(self.selected).copied();
            self.rebuild_matches();
            let pos = active.and_then(|i| self.matches.iter().position(|&j| i == j)).unwrap_or(0);
            if self.selected != pos {
                self.selected = pos;
                self.reset_scroll = true;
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
        if e.unavailable() {
            e.estimate = Some("—".into());
        }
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
        let name = if name == "Unknown" { crate::gui::i18n::tr("Unknown") } else { name };
        let pending = e.pending_time && self.pending_times > 0;
        let missing = e.times.start.is_empty() || e.times.end.is_empty();
        let reading_both = pending && e.times.start.is_empty() && e.times.end.is_empty();
        let stamp = |value: &str| {
            if value.is_empty() {
                return tr(if pending { "Loading" } else { "Unknown" }).to_owned();
            }
            let prefix = if e.times.approximate { "≈ " } else { "" };
            format!("{prefix}{}/{}/{}{}", &value[8..10], &value[5..7], &value[..4], &value[10..])
        };
        let start = stamp(&e.times.start);
        let end = stamp(&e.times.end);
        let when = if reading_both {
            tr("Reading session times…").to_owned()
        } else {
            format!("{start}  →  {end}")
        };
        let issue = e.issue();
        let alias = self.names.get(e.key.as_deref());
        if wide {
            if let Some(alias) = alias {
                cell(0., 0.5, 11., alias, false);
                cell(0., 0.5, 29., &when, true);
            } else {
                cell(0., 0.5, 12., &when, false);
            }
            cell(0., 0.5, if alias.is_some() { 47. } else { 30. }, &file, true);
            if let Some(issue) = issue {
                cell(0.5, 0.75, 12., name, false);
                cell(0.5, 0.75, 30., issue.label(), true);
            } else {
                cell(0.5, 0.75, 21., name, false);
            }
            cell(0.75, 0.875, 21., e.kind.label(), false);
            cell(0.875, 1., 21., &size(e.size), true);
        } else {
            // Keep the complete calendar date on both lines across midnight.
            let split = (180. / r.width()).clamp(0.56, 0.82);
            if reading_both {
                cell(0., split, 20., &when, false);
            } else {
                cell(0., split, 11., &start, false);
                cell(0., split, 29., &format!("→ {end}"), false);
            }
            if let Some(alias) = alias { cell(0., 1., 47., alias, false); }
            cell(0., 1., if alias.is_some() { 65. } else { 47. }, &file, true);
            cell(split, 1., 11., if e.unavailable() { Kind::Unavailable.label() } else { name }, false);
            cell(split, 1., 29., &format!("{}  ·  {}", e.kind.label(), size(e.size)), true);
        }
        if response.clicked() {
            list_focus::claim(ui.ctx(), "recording_list");
            self.selected = pos;
        }
        let open = response.double_clicked();
        response.on_hover_ui(|ui| {
            if missing {
                ui.label(tr(if pending {
                    "Studio is reading the recorded start and end times. Large or split recordings can take longer."
                } else {
                    "Unknown means Studio could not determine this time from the recording."
                }));
            }
            if name == "…" {
                ui.label(tr("Studio is checking the recording to estimate which mod was used."));
            }
            ui.label(e.path.display().to_string());
            if !reading_both { ui.label(format!("{when} UTC")); }
            ui.label(format!("{} B  ·  {}   {name}", e.size, tr("Estimated mod")));
            if let Some(issue) = issue { ui.label(issue.note()); }
            else if name != "…" { ui.label(hint); }
        });
        open.then(|| e.path.clone())
    }
    // A directly opened file and a browser selection share this review.
    // Enter on a selected row can only show the review, never confirm removal.
    fn review_dialog(&mut self, ctx: &egui::Context) {
        let Some(review) = &self.review else { return };
        let mut keep = false;
        let mut recycle = false;
        let modal = egui::Modal::new(egui::Id::unique("unsupported_recording")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 54.).clamp(230., 460.));
            ui.heading(crate::gui::i18n::tr("Unsupported recording"));
            ui.label(review.message());
            ui.add(egui::Label::new(review.path.display().to_string()).selectable(true).wrap());
            if let Some(note) = self.feedback {
                ui.label(crate::gui::i18n::tr(note));
                keep = ui.button(crate::gui::i18n::tr("Close")).clicked();
            } else if self.confirm {
                ui.strong(crate::gui::i18n::tr("Move only this file to the Recycle Bin?"));
                ui.horizontal_wrapped(|ui| {
                    keep = ui.button(crate::gui::i18n::tr("Keep file")).clicked();
                    recycle = ui.button(crate::gui::i18n::tr("Move to Recycle Bin")).clicked();
                });
            } else {
                ui.horizontal_wrapped(|ui| {
                    keep = ui.button(crate::gui::i18n::tr("Keep file")).clicked();
                    if cfg!(windows) && review.removable() && ui.button(crate::gui::i18n::tr("Delete…")).clicked() {
                        self.confirm = true;
                    }
                });
            }
        });
        if keep || modal.should_close() {
            self.review = None;
            self.feedback = None;
            self.confirm = false;
        } else if recycle {
            self.confirm = false;
            self.feedback = Some(if review.recycle() {
                "Moved to the Recycle Bin."
            } else {
                "Could not confirm recycling. Check the file and refresh the list."
            });
            if self.open { self.refresh(); }
        }
    }

    pub(super) fn show(&mut self, ctx: &egui::Context, can_export: bool) -> Option<Action> {
        if let Some(options) = self.export_options.as_mut() {
            let (close, job) = options.show(ctx);
            if close { self.export_options = None; }
            return job.map(Action::Export);
        }
        if self.editor.is_some() {
            self.edit_name(ctx);
            return None;
        }
        if self.review.is_some() {
            self.review_dialog(ctx);
            return None;
        }
        if !self.open {
            return None;
        }
        self.poll();
        if self.pending_times > 0 {
            ctx.request_repaint_after(Duration::from_millis(90));
        }
        let mut close = false;
        let mut choice = None;
        let mut export = None;
        let mut explicit_original = false;
        let mut unsupported = None;
        let mut browse = false;
        let mut change = false;
        let rect = ctx.content_rect();
        let modal=egui::Modal::new(egui::Id::unique("recording_browser")).show(ctx,|ui|{
            ui.set_width((rect.width()-54.).clamp(230.,780.));
            ui.spacing_mut().item_spacing.y=6.;
            ui.horizontal_wrapped(|ui|{
                ui.heading(crate::gui::i18n::tr("Manage recordings"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    let label = if cfg!(windows) { "File Explorer…" } else { "Open recording…" };
                    browse = ui.button(crate::gui::i18n::tr(label))
                        .on_hover_text(crate::gui::i18n::tr("Choose a recording anywhere on this computer"))
                        .clicked();
                });
            });
            ui.horizontal(|ui|{
                change=ui.button(crate::gui::i18n::tr("Folder…")).clicked();
                if ui.add_enabled(!self.loading&&self.folder.is_some(),egui::Button::new(crate::gui::i18n::tr("Refresh"))).clicked(){self.refresh()}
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
            let edit=ui.add(egui::TextEdit::singleline(&mut self.query).id(search_id).desired_width(f32::INFINITY).hint_text(crate::gui::i18n::tr("Search by name, filename or date")));
            if std::mem::take(&mut self.focus_search) {
                list_focus::claim(ctx, "recording_list");
                edit.request_focus();
            }
            let mut changed=edit.changed();
            ui.horizontal_wrapped(|ui| {
                for kind in [Kind::All, Kind::Art, Kind::Original, Kind::Compressed, Kind::Part, Kind::Legacy, Kind::Unavailable] {
                    changed |= ui.selectable_value(&mut self.filter,kind,kind.label()).changed();
                }
                if !self.query.is_empty() && ui.button(crate::gui::i18n::tr("Clear")).clicked(){self.query.clear();changed=true}
            });
            if changed{ self.filter_rows(); }
            ui.separator();
            let height=(rect.height()-345.).clamp(65.,370.);
            if self.loading{
                ui.horizontal(|ui|{ui.spinner();ui.label(crate::gui::i18n::tr("Finding recordings…"));});
                ctx.request_repaint_after(Duration::from_millis(50));
            }else if let Some(msg)=&self.issue{
                ui.colored_label(ui.visuals().warn_fg_color,msg);
            }else if self.matches.is_empty(){
                ui.label(crate::gui::i18n::tr(if self.folder.is_none() && !cfg!(windows) {"Choose a recording folder"}
                   else if self.folder.is_none() {"Choose a recording folder or open a file in File Explorer."}
                   else if self.rows.is_empty() {"No recordings found in this folder."}
                   else {"No matches. Try a different date, file name or filter."}));
            }else{

                self.selected=self.selected.saturating_add_signed(step).min(self.matches.len()-1);
                let mut scroll=egui::ScrollArea::vertical().id_salt("recording_list").auto_shrink([false,false]).max_height(height);
                let wide=ui.available_width()>=690.;
                let named = self.rows.iter().any(|e| self.names.get(e.key.as_deref()).is_some());
                let row_height=match (wide, named) {
                    (true, false) => 42., (false, true) => 76., _ => 58.,
                };
                let pitch=row_height+ui.spacing().item_spacing.y;
                if step!=0 || std::mem::take(&mut self.reset_scroll){
                    scroll=scroll.vertical_scroll_offset((self.selected as f32*pitch+pitch*0.5-height*0.5).max(0.));
                }
                let heading=crate::gui::i18n::tr("Start → End (UTC)");
                let title=if wide{format!("{}   ·   {heading}", self.matches.len())}else{heading.into()};
                let hint=crate::gui::i18n::tr("Estimate from the first recorded file hashes and installed resource packs. Open the recording for full detection.");
                let (header,resp)=ui.allocate_exact_size(egui::vec2(ui.available_width(),18.),egui::Sense::hover());
                let date_hint=crate::gui::i18n::tr("Session start and end in UTC. ≈ uses the original filename and recorded clock. Missing times are unknown.");
                let head=|x:f32,text:&str| {
                    ui.painter().text(egui::pos2(header.left()+x*header.width()+6.,header.center().y),egui::Align2::LEFT_CENTER,text,egui::TextStyle::Small.resolve(ui.style()),ui.visuals().weak_text_color());
                };
                head(0., &title);
                if header.width() > 360. {
                    head(if wide {0.5}else{0.56}, crate::gui::i18n::tr("Estimated mod"));
                }
                if wide {head(0.75,crate::gui::i18n::tr("Type"));head(0.875,crate::gui::i18n::tr("Size"));}
                resp.on_hover_text(format!("{date_hint}\n{hint}"));
                scroll.show_rows(ui,row_height,self.matches.len(),|ui,range|{
                    for pos in range{
                        if let Some(path)=self.paint_row(ui,pos,row_height,wide,hint){
                            explicit_original=false;
                            let row = &self.rows[self.matches[pos]];
                            if row.unavailable() {
                                unsupported = row.review.clone();
                            } else {
                                choice=Some(path);
                            }
                        }
                    }
                });
            }
            ui.separator();
            let selected=self.matches.get(self.selected).map(|&i|&self.rows[i]);
            if let Some(e)=selected{
                ui.add(egui::Label::new(e.path.display().to_string()).truncate()).on_hover_text(e.path.display().to_string());
                if e.demo && !e.unavailable() {
                    ui.small(crate::gui::i18n::tr("Demo (work in progress)"));
                }
                if let Some(issue) = e.issue() {
                    if issue.unavailable() {
                        ui.colored_label(ui.visuals().warn_fg_color, issue.note());
                    } else {
                        ui.small(issue.note());
                    }
                } else if e.paired {
                    ui.small(Issue::Art.note());
                } else if e.kind==Kind::Part{ui.small(crate::gui::i18n::tr("Keep all parts together. Studio checks every part when opening."));}
            }
            ui.horizontal_wrapped(|ui|{
                if let Some(e) = selected.filter(|e| e.unavailable()) {
                    if ui.button(crate::gui::i18n::tr("Review file…")).clicked() || enter {
                        unsupported = e.review.clone();
                    }
                    close = ui.button(crate::gui::i18n::tr("Cancel")).clicked();
                    return;
                }
                let title=match selected.map(|e|e.kind){
                    Some(Kind::Art)=>"Open artwork copy",
                    Some(Kind::Original | Kind::Compressed)=>"Open recording",
                    Some(Kind::Part)=>"Open split recording",
                    _=>"Open",
                };

                if ui.add_enabled(selected.is_some(),egui::Button::new(crate::gui::i18n::tr(title)).fill(ui.visuals().selection.bg_fill)).clicked() || enter {
                    explicit_original=false;
                    choice=selected.map(|e|e.path.clone());
                }
                if let Some(row) = selected.filter(|e| e.kind.standalone()) {
                    if ui.button(crate::gui::i18n::tr("Open original")).on_hover_text(crate::gui::i18n::tr("Skip artwork for this recording")).clicked() {
                        explicit_original = true;
                        choice = Some(row.path.clone());
                    }
                    if row.paired && let Some(copy) = self.rows.iter().find(|e| e.original.as_ref() == Some(&row.path))
                        && ui.button(crate::gui::i18n::tr("Open artwork copy")).on_hover_text(copy.path.display().to_string()).clicked()
                    {
                        choice = Some(copy.path.clone());
                    }
                }
                if let Some(raw)=selected.and_then(|e|e.original.as_ref()) && ui.button(crate::gui::i18n::tr("Open original")).on_hover_text(raw.display().to_string()).clicked(){
                    explicit_original=true;
                    choice=Some(raw.clone());
                }
                if let Some(row) = selected && let Some(key) = row.key.as_deref()
                    && ui.button(crate::gui::i18n::tr("Rename…")).clicked()
                {
                    self.editor = Some(names::Editor::new(&row.path, key, self.names.get(Some(key)), false));
                }
                if let Some(row) = selected.filter(|row| row.can_extract()) {
                    if ui.add_enabled(can_export, egui::Button::new(format!("{}…", crate::gui::i18n::tr("Export")))).clicked() {
                        export = Some(Action::InspectExport(row.path.clone()));
                    }
                    if ui.add_enabled(can_export, egui::Button::new(crate::gui::i18n::tr(PLAYBACK_COPY)))
                        .on_hover_text(crate::gui::i18n::tr(PLAYBACK_HINT)).clicked()
                    {
                        export = Some(Action::Extract(row.path.clone()));
                    }
                    if row.can_split() && ui.add_enabled(can_export,
                        egui::Button::new(crate::gui::i18n::tr("Split for sharing…")))
                        .on_hover_text(crate::gui::i18n::tr("Set the maximum size in MiB and choose where to save the parts.")).clicked()
                    {
                        export = Some(Action::Split(row.path.clone()));
                    }
                }
                close=ui.button(crate::gui::i18n::tr("Cancel")).clicked();
            });
        });
        if let Some(review) = unsupported {
            self.unsupported(review);
            return None;
        }
        if browse || change {
            let operation = if browse { Operation::Open } else { Operation::BrowseFolder };
            let picker = operation.dialog(self.folder.as_deref());
            if browse {
                choice = picker
                    .set_title(crate::gui::i18n::tr("Open recording"))
                    .add_filter(crate::gui::i18n::tr("Telemetry"), &[demo::EXTENSION, "cctlog", "cctpart", "jsonl"])
                    .pick_file();
            } else if let Some(p) = picker.set_title(crate::gui::i18n::tr("Choose a recording folder")).pick_folder() {
                self.launch(Some(p));
                return None;
            }
        }
        // Let cancelling the native save dialog return to this selection.
        if export.is_some() { return export; }
        if close || choice.is_some() || modal.should_close() {
            self.reset();
        }
        choice.map(|path| Action::Open {
            path, original: explicit_original, source: if browse { Source::File } else { Source::List },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use castle_telemetry_studio::container;

    fn scan(dir: &Path) -> std::io::Result<Vec<Entry>> {
        super::scan(dir, &LoadControl::default())
    }

    #[test]
    fn reopening_reuses_only_completed_times_for_unchanged_recordings() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("session-max.cctlog");
        let part = dir.path().join("first.cctpart");
        let unfinished = dir.path().join("live.cctlog");
        let mut writer = container::Writer::new(Vec::new()).unwrap();
        writer.frame(1, br#"{"event":"session","schema":1,"start_utc_ms":1609459199000,"start_qpc":100,"qpc_frequency":1000}
{"event":"stopped","qpc":2100}
"#).unwrap();
        fs::write(&log, writer.finish().unwrap()).unwrap();
        fs::write(&part, b"CCTPART1").unwrap();
        fs::write(&unfinished, sample(false, false)).unwrap();
        let mut browser = Browser::default();
        let list = |browser: &mut Browser| {
            let (tx, rx) = mpsc::channel();
            browser.events = Some(rx);
            let mut reads = Vec::new();
            let mut clocks = session_times::Scan::default();
            list_recordings(dir.path(), &LoadControl::default(), &tx, browser.take_times(), |path, kind, load| {
                reads.push(path.to_owned());
                clocks.read(path, kind, load)
            });
            browser.poll();
            reads
        };
        assert_eq!(list(&mut browser).len(), 3);
        browser.reset();
        assert_eq!(browser.previous_times.len(), 1);
        assert_eq!(list(&mut browser), [unfinished.as_path(), part.as_path()]);
        browser.query = "1/1/2021".into();
        browser.filter_rows();
        assert_eq!(browser.matches.len(), 1);
        let row = &browser.rows[browser.matches[0]];
        assert_eq!(row.path, log);
        assert_eq!(row.times.end, "2021-01-01  00:00:01");
        assert!(!row.pending_time);
        // Keep the length and modification time identical. The fresh recording
        // key must still reject a different file at the same path.
        let modified = row.modified.unwrap();
        let mut bytes = fs::read(&log).unwrap();
        bytes[40] ^= 1; // First frame CRC.
        fs::write(&log, bytes).unwrap();
        fs::File::options().write(true).open(&log).unwrap().set_modified(modified).unwrap();
        assert_eq!(list(&mut browser).len(), 3);
        assert!(browser.matches.is_empty());
    }

    #[test]
    fn issue_005_list_is_usable_before_split_validation_and_refresh_cancels_it() {
        let dir = tempfile::tempdir().unwrap();
        let part = dir.path().join("recording.cctpart");
        fs::write(&part, b"CCTPART1").unwrap();
        fs::write(dir.path().join("second.cctpart"), b"CCTPART1").unwrap();
        let (tx, rx) = mpsc::channel();
        let load = LoadControl::default();
        assert!(load.begin());
        let mut browser = Browser {
            loading: true, events: Some(rx), listing: Some(Listing(load.clone())),
            ..Default::default()
        };
        let mut reads = 0;
        list_recordings(dir.path(), &load, &tx, PreviousTimes::new(), |_, kind, control| {
            reads += 1;
            assert!(kind == Kind::Part);
            // Resolve nothing until the UI has consumed the first message.
            browser.poll();
            assert!(!browser.loading);
            assert_eq!(browser.pending_times, 2);
            assert_eq!(browser.matches.len(), 2);
            assert!(browser.rows.iter().any(|e| e.path == part));
            browser.refresh();
            assert!(control.cancelled());
            session_times::Times::default()
        });
        browser.poll();
        assert_eq!(reads, 1);
        assert!(browser.rows.is_empty());
        assert_eq!(browser.pending_times, 0);
    }

    #[test]
    fn issue_005_late_dates_keep_the_selected_file_and_mod_and_update_search() {
        let dir = tempfile::tempdir().unwrap();
        let newer = dir.path().join("telemetry-20261111T010203-2.cctlog");
        let older = dir.path().join("telemetry-20261110T010203-1.cctlog");
        for path in [&newer, &older] { fs::write(path, sample(false, false)).unwrap(); }
        let (tx, rx) = mpsc::channel();
        let mut browser = Browser { events: Some(rx), ..Default::default() };
        tx.send(Event::List(scan(dir.path()))).unwrap();
        browser.poll();
        assert_eq!(browser.rows[browser.matches[0]].path, newer);
        tx.send(Event::Times(1, session_times::Times {
            start: "2026-12-11  00:00:01".into(), ..Default::default()
        })).unwrap();
        tx.send(Event::Estimate(0, "BossR".into())).unwrap();
        browser.poll();
        assert_eq!(browser.matches, [1, 0]);
        assert_eq!(browser.selected, 1);
        let selected = &browser.rows[browser.matches[browser.selected]];
        assert_eq!(selected.path, newer);
        assert_eq!(selected.estimate.as_deref(), Some("BossR"));
        browser.query = "12/11/2026".into();
        browser.filter_rows();
        assert!(browser.matches.is_empty());
        tx.send(Event::Times(0, session_times::Times {
            start: "2026-11-11  23:59:59".into(),
            end: "2026-11-12  00:00:01".into(),
            approximate: false,
        })).unwrap();
        browser.poll();
        assert_eq!(browser.matches, [0]);
        assert_eq!(browser.pending_times, 0);
    }

    #[test]
    fn issue_005_fallback_sort_keys_use_filename_then_utc_file_time() {
        assert_eq!(date("19-18-55_29-12-2026-2-max.cctlog", Some(UNIX_EPOCH)), "2026-12-29  19:18:55");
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
    fn issue_005_picker_displays_and_finds_both_dates_without_file_time() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("renamed.cctlog");
        let mut writer = container::Writer::new(Vec::new()).unwrap();
        writer.frame(1, br#"{"event":"session","schema":1,"start_utc_ms":1609459199000,"start_qpc":100,"qpc_frequency":1000}
{"event":"stopped","qpc":2100}
"#).unwrap();
        std::fs::write(&path, writer.finish().unwrap()).unwrap();
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(UNIX_EPOCH).unwrap();
        let mut browser = Browser {
            rows: scan(temp.path()).unwrap(),
            ..Default::default()
        };
        assert_eq!(browser.rows[0].times.start, "2020-12-31  23:59:59");
        assert!(browser.rows[0].pending_time && browser.rows[0].times.end.is_empty());
        let times = session_times::Scan::default().read(&path, Kind::Original, &LoadControl::default());
        browser.rows[0].set_times(times);
        for (date, count) in [("1970-01-01", 0), ("31/12/2020", 1), ("1/1/2021", 1)] {
            browser.query = date.into();
            browser.filter_rows();
            assert_eq!(browser.matches.len(), count);
        }
        let ctx = egui::Context::default();
        for wide in [false, true] {
            let mut out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO, egui::vec2(if wide {780.} else {390.}, 300.),
                )),
                ..Default::default()
            }, |ui| {
                browser.paint_row(ui, 0, if wide {42.} else {58.}, wide, "");
            });
            out.textures_delta.clear();
            for stamp in ["31/12/2020  23:59:59", "01/01/2021  00:00:01"] {
                assert!(out.shapes.iter().any(|s| matches!(&s.shape,
                    egui::Shape::Text(t) if t.galley.text().contains(stamp)
                        && s.clip_rect.contains(t.visual_bounding_rect().center()))), "{stamp}");
            }
        }
    }

    #[test]
    fn saved_copy_only_changes_the_next_visit_and_never_overrides_a_folder_choice() {
        let temp = tempfile::tempdir().unwrap();
        let logs = temp.path().join("telemetry-logs");
        let save = temp.path().join("Exported");
        for dir in [&logs, &save] { fs::create_dir(dir).unwrap(); }
        let copy = save.join("Custom.cctlog");
        fs::write(&copy, sample(false, false)).unwrap();
        let mut b = Browser { compressed_copy: Some(copy.clone()), ..Default::default() };
        b.reset();
        b.launch(Some(logs.clone()));
        assert_eq!(b.folder, Some(save));
        b.launch(Some(logs.clone()));
        assert_eq!(b.folder.as_ref(), Some(&logs));
        assert!(b.compressed_copy.is_none());
        b.reset();
        b.compressed_copy = Some(copy.with_file_name("gone.cctlog"));
        b.launch(Some(logs.clone()));
        assert_eq!(b.folder, Some(logs));
    }

    #[test]
    fn compressed_search_finds_both_file_extensions_and_verified_extensionless_exports() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("telemetry-logs");
        fs::create_dir(&dir).unwrap();
        let stem = "telemetry-20261229T191855-12345-1000000000000-max";
        let log = dir.join(format!("{stem}.cctlog"));
        let old = dir.join(stem);
        let demo = dir.join("19-18-55_29-12-2026-compressed.CCTDEMO");
        fs::write(&log, sample(false, false)).unwrap();
        fs::copy(&log, &old).unwrap();
        fs::write(&demo, sample(true, false)).unwrap();
        fs::write(dir.join("unrelated-max"), b"ignore").unwrap();
        fs::write(dir.join("unrelated-max.tmp"), sample(false, false)).unwrap();
        fs::write(dir.join("19-18-55_29-12-2026.cctlog"), sample(false, false)).unwrap();
        let mut browser = Browser { rows: scan(&dir).unwrap(), ..Default::default() };
        browser.filter_rows();
        assert_eq!(browser.matches.len(), 4);
        browser.query = stem.into();
        browser.filter_rows();
        assert_eq!(browser.matches.len(), 2);
        for path in [&log, &old] {
            assert!(browser.matches.iter().any(|&i| browser.rows[i].path == *path));
        }
        browser.filter = Kind::Compressed;
        browser.query = "29/12/2026".into();
        browser.filter_rows();
        assert_eq!(browser.matches.len(), 3);
        assert!(browser.matches.iter().all(|&i| browser.rows[i].can_split()));
        browser.query = "compressed".into();
        browser.filter_rows();
        assert_eq!(browser.rows[browser.matches[0]].path, demo);
    }

    #[test]
    fn row_hover_explains_pending_and_unknown_times() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("session-max.cctlog"), sample(false, false)).unwrap();
        let mut browser = Browser { rows: scan(dir.path()).unwrap(), pending_times: 1, ..Default::default() };
        browser.filter_rows();
        let ctx = egui::Context::default();
        ctx.global_style_mut(|style| {
            style.interaction.tooltip_delay = 0.;
            style.interaction.show_tooltips_only_when_still = false;
            style.animation_time = 0.;
        });
        let frame = |browser: &mut Browser, wide: bool| {
            let mut out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO,
                    egui::vec2(if wide { 780. } else { 390. }, 350.))),
                events: vec![egui::Event::PointerMoved(egui::pos2(32., 24.))],
                ..Default::default()
            }, |ui| { browser.paint_row(ui, 0, 58., wide, ""); });
            out.textures_delta.clear();
            out.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            }).collect::<Vec<_>>().join("\n")
        };
        for wide in [false, true] {
            // Let egui register the row and measure the tooltip before painting.
            for _ in 0..3 { frame(&mut browser, wide); }
            let text = frame(&mut browser, wide);
            assert!(text.contains("Reading session times…") && !text.contains("…  →  …"), "{text}");
            assert!(text.contains("Large or split recordings can take longer."), "{text}");
        }
        browser.rows[0].times.start = "2026-12-29  19:18:55".into();
        assert!(frame(&mut browser, true).contains("29/12/2026  19:18:55  →  Loading"));
        browser.rows[0].pending_time = false;
        let text = frame(&mut browser, true);
        assert!(text.contains("Unknown means Studio could not determine this time"), "{text}");
    }

    #[test]
    fn recording_order_search_filters_and_no_recursive_walk() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let older = dir.join("telemetry-20261111T010203-2.cctlog");
        let recent = dir.join("telemetry-20261112T010203-1.cctlog");
        fs::write(&recent, b"first").unwrap();
        fs::write(&older, b"second").unwrap();
        fs::File::options().write(true).open(&recent)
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
    fn unpadded_recording_dates_match_and_refresh_retires_old_estimates() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("telemetry-20260203T000000-1.cctlog"), b"raw").unwrap();
        let (tx, rx) = mpsc::channel();
        let mut picker = Browser {
            rows: scan(temp.path()).unwrap(),
            events: Some(rx),
            query: "3/2/2026".into(),
            ..Default::default()
        };
        picker.filter_rows();
        assert_eq!(picker.matches, [0]);
        tx.send(Event::Estimate(0, "Previous folder".into())).unwrap();
        picker.refresh();
        picker.poll();
        assert!(picker.rows.is_empty() && picker.events.is_none() && !picker.loading);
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

        let numbered = dir.join("session-art-2.cctlog");
        fs::copy(&art, &numbered).unwrap();
        b.rows = scan(&dir).unwrap();
        b.filter = Kind::All;
        b.filter_rows();
        assert_eq!(b.matches.len(), 1);
        b.query = "session-art-2.cctlog".into();
        b.filter_rows();
        assert_eq!(b.matches.len(), 1);
        let copy = &b.rows[b.matches[0]];
        assert!(copy.kind == Kind::Art);
        assert_eq!(copy.path, numbered);
        assert_eq!(copy.original.as_ref(), Some(&raw));
        assert_eq!(artwork_stem("session-art-updated-3"), Some("session"));
        assert_eq!(artwork_stem("session-part-2"), None);
    }

    fn sample(demo: bool, artwork: bool) -> Vec<u8> {
        let mut writer = if artwork {
            container::Writer::with_assets(Vec::new())
        } else {
            container::Writer::new(Vec::new())
        }.unwrap();
        let session = serde_json::json!({"event": "session", "schema": 1, "demo": demo});
        if demo {
            let block = format!("{session}\n{{\"event\":\"tick_end\",\"tick\":1}}\n");
            writer.demo_frame(block.as_bytes()).unwrap();
        } else {
            writer.frame(1, format!("{session}\n").as_bytes()).unwrap();
        }
        if artwork { writer.frame(3, b"artwork").unwrap(); }
        writer.finish().unwrap()
    }

    #[test]
    fn demo_header_controls_classification_and_both_extensions_pair_artwork() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let demo = dir.join("run.CcTdEmO");
        let log = dir.join("run.cctlog");
        let copy = dir.join("run-art.cctdemo");
        let legacy_copy = dir.join("run-art-2.CCTLOG");
        let renamed = dir.join("renamed.cctlog");
        let other = dir.join("other.cctdemo");
        fs::write(&demo, sample(true, false)).unwrap();
        fs::write(&log, sample(false, false)).unwrap();
        fs::write(&copy, sample(true, true)).unwrap();
        fs::write(&legacy_copy, sample(true, true)).unwrap();
        fs::write(&renamed, sample(true, false)).unwrap();
        fs::write(&other, sample(false, false)).unwrap();
        fs::write(dir.join("run.cctdemo.tmp"), sample(true, false)).unwrap();
        let rows = scan(dir).unwrap();
        assert_eq!(rows.len(), 6);
        let row = |path: &Path| rows.iter().find(|e| e.path == path).unwrap();
        assert!(row(&demo).demo && row(&demo).kind == Kind::Original && row(&demo).paired);
        assert!(!row(&log).demo && !row(&log).paired);
        assert!(row(&renamed).demo && !row(&other).demo);
        for path in [copy, legacy_copy] {
            assert!(row(&path).kind == Kind::Art && row(&path).demo);
            assert_eq!(row(&path).original.as_ref(), Some(&demo));
        }
    }

    #[test]
    fn unsupported_filter_separates_readable_legacy_and_interrupted_logs() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("unsupported.cctlog");
        let mut w = container::Writer::new(Vec::new()).unwrap();
        w.frame(1, b"{\"event\":\"session\",\"schema\":8}\n").unwrap();
        fs::write(&path, w.finish().unwrap()).unwrap();
        fs::write(temp.path().join("convert.jsonl"), b"{}").unwrap();
        fs::write(temp.path().join("partial.cctlog"), b"CCTLOG01").unwrap();
        let mut browser = Browser {
            open: true,
            rows: scan(temp.path()).unwrap(),
            filter: Kind::Unavailable,
            ..Default::default()
        };
        browser.filter_rows();
        assert_eq!(browser.matches.len(), 1);
        assert_eq!(browser.rows[browser.matches[0]].path, path);
        let review = browser.rows[browser.matches[0]].review.clone().unwrap();
        browser.unsupported(review);
        assert!(browser.is_open() && !browser.confirm);
        assert!(path.is_file());
    }

    #[test]
    fn manage_recordings_offers_exports_for_the_selected_row() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("selected.cctlog");
        fs::write(&log, sample(false, false)).unwrap();
        fs::write(dir.path().join("another.cctlog"), sample(false, false)).unwrap();
        fs::write(dir.path().join("part.cctpart"), b"CCTPART1").unwrap();
        fs::write(dir.path().join("old.jsonl"), b"{}").unwrap();
        let rows = scan(dir.path()).unwrap();
        let part = rows.iter().find(|e| e.kind == Kind::Part).unwrap();
        assert!(part.can_extract() && !part.can_split());
        let old = rows.iter().find(|e| e.kind == Kind::Legacy).unwrap();
        assert!(!old.can_extract() && !old.can_split());
        let mut browser = Browser { open: true, rows, query: "selected".into(), ..Default::default() };
        browser.filter_rows();
        assert_eq!(browser.matches.len(), 1);
        let ctx = egui::Context::default();
        let mut frame = |events| {
            let mut action = None;
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100., 800.))),
                events, ..Default::default()
            }, |ui| {
                if let Some(a) = browser.show(ui.ctx(), true) { action = Some(a); }
            });
            output.textures_delta.clear();
            (output, action)
        };
        frame(vec![]);
        for (label, expected) in [
            ("Export…", Action::InspectExport(log.clone())),
            (PLAYBACK_COPY, Action::Extract(log.clone())),
            ("Split for sharing…", Action::Split(log.clone())),
        ] {
            let (out, _) = frame(vec![]);
            let pos = out.shapes.iter().find_map(|shape| {
                let egui::Shape::Text(t) = &shape.shape else { return None };
                (t.galley.text() == label).then(|| t.visual_bounding_rect().center())
            }).expect("visible export button");
            let button = |pressed| egui::Event::PointerButton {
                pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
            };
            frame(vec![egui::Event::PointerMoved(pos), button(true)]);
            assert_eq!(frame(vec![button(false)]).1, Some(expected));
        }
    }

    #[test]
    fn keyboard_selects_and_opens_the_requested_file() {
        let temp = tempfile::tempdir().unwrap();
        let first = temp.path().join("telemetry-20261116T000000-2.cctlog");
        let second = temp.path().join("telemetry-20261115T000000-1.CCTDEMO");
        fs::write(first, b"a").unwrap();
        fs::write(&second, sample(true, false)).unwrap();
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
                    if let Some(p) = browser.show(ui.ctx(), true) {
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
        assert_eq!(frame(Some(egui::Key::Enter)), Some(Action::Open { path: second, original: false, source: Source::List }));
        assert!(!browser.is_open());
    }
}
