//! The file paths displayed in this dialog are the ones passed to the reader.
//! Recovery and art embedding are distinct jobs. Both always write new files.
use super::*;
use std::path::Path;

const STEAM_DATA: &str = r"C:\Program Files (x86)\Steam\steamapps\common\CastleCrashers\data";

#[derive(PartialEq, Eq, Clone, Copy)]
enum Step {
    Recover,
    Artwork,
    Finished,
}

pub(super) struct Guide {
    step: Step,
    input: PathBuf,
    data: Option<PathBuf>,
    output: PathBuf,
    recovered: Option<String>,
    error: Option<String>,
    running: bool,
    result: Option<Box<artwork::Report>>,
}

fn suggested(input: &Path, suffix: &str) -> PathBuf {
    if input.as_os_str().is_empty() {
        return PathBuf::new();
    }
    let stem = input.file_stem().unwrap_or_default();
    for i in 1u64.. {
        let mut filename = stem.to_os_string();
        filename.push(suffix);
        if i > 1 {
            filename.push(format!("-{i}"));
        }
        filename.push(".cctlog");
        let path = input.with_file_name(filename);
        if !matches!(path.try_exists(), Ok(true)) {
            return path;
        }
    }
    unreachable!()
}
pub(super) fn folder_for(input: &Path) -> Option<PathBuf> {
    artwork::default_data(input)
        .or_else(|| {
            let adjacent = input.parent()?.join("data");
            adjacent.is_dir().then_some(adjacent)
        })
        .or_else(|| {
            let steam = std::env::var_os("ProgramFiles(x86)").map_or_else(
                || PathBuf::from(STEAM_DATA),
                |root| {
                    PathBuf::from(root)
                        .join("Steam")
                        .join("steamapps")
                        .join("common")
                        .join("CastleCrashers")
                        .join("data")
                },
            );
            steam.is_dir().then_some(steam)
        })
}
fn data_folder(root: PathBuf) -> PathBuf {
    if root.join("data").is_dir()
        && (root.join("castle.exe").is_file()
            || root
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("CastleCrashers")))
    {
        root.join("data")
    } else {
        root
    }
}
fn not_a_game_folder(p: &Path) -> bool {
    p.file_name().is_some_and(|n| {
        ["resource_packs", "plugins", "telemetry-logs"]
            .iter()
            .any(|f| n.eq_ignore_ascii_case(f))
    })
}
fn recovery_note(info: &Info) -> Option<String> {
    let report = info
        .metadata
        .iter()
        .rev()
        .find(|v| v["event"] == "recovery")?;
    Some(
        report["summary"]
            .as_str()
            .unwrap_or("Verified copy saved")
            .to_owned(),
    )
}

impl Guide {
    pub(super) fn recover(input: PathBuf) -> Self {
        Self {
            step: Step::Recover,
            output: suggested(&input, "-recovered"),
            input,
            data: None,
            recovered: None,
            error: None,
            running: false,
            result: None,
        }
    }
    fn artwork(info: &Info) -> Self {
        if info.incomplete_container {
            return Self::recover(info.path.clone());
        }
        Self {
            step: Step::Artwork,
            input: info.path.clone(),
            data: folder_for(&info.path),
            output: suggested(
                &info.path,
                if info.assets.is_some() {
                    "-art-updated"
                } else {
                    "-art"
                },
            ),
            recovered: if info.assets.is_none() {
                recovery_note(info)
            } else {
                None
            },
            error: None,
            running: false,
            result: None,
        }
    }
    fn after_open(
        current: Option<Self>,
        info: &Info,
        result: Option<Box<artwork::Report>>,
    ) -> Option<Self> {
        if info.incomplete_container
            && info
                .path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("cctlog"))
        {
            return Some(Self::recover(info.path.clone()));
        }
        let previous = current.filter(|d| d.running && d.output == info.path)?;
        if previous.step == Step::Recover && info.assets.is_none() && !info.ticks.is_empty() {
            let mut next = Self::artwork(info);
            next.data = artwork::default_data(&previous.input).or(next.data);
            return Some(next);
        }
        Some(Self {
            step: Step::Finished,
            input: info.path.clone(),
            data: previous.data,
            output: PathBuf::new(),
            recovered: recovery_note(info),
            error: None,
            running: false,
            result,
        })
    }
    pub(super) fn fail(&mut self, message: &str) {
        if self.running {
            self.running = false;
            self.error = Some(message.to_owned());
        }
    }
    fn validate(&self) -> Result<(), &'static str> {
        if self.input.as_os_str().is_empty() {
            return Err("Choose the interrupted .cctlog to begin.");
        }
        if !self.input.is_file() {
            return Err("The selected recording is unavailable. Check its location.");
        }
        if self.step == Step::Artwork {
            let Some(root) = &self.data else {
                return Err("Choose the game’s data folder to continue.");
            };
            if not_a_game_folder(root) {
                return Err(
                    "This is a tools or recordings folder. Choose CastleCrashers\\data, which contains the game’s PAK files.",
                );
            }
            if !root.is_dir() {
                return Err("The game data folder is unavailable. Choose its current location.");
            }
        }
        if !self
            .output
            .extension()
            .is_some_and(|n| n.eq_ignore_ascii_case("cctlog"))
        {
            return Err("Choose a new filename ending in .cctlog.");
        }
        if self.output == self.input || self.output.exists() {
            return Err(
                "That file already exists. Choose another name. Studio keeps existing files intact.",
            );
        }
        if self
            .output
            .parent()
            .is_some_and(|p| !p.as_os_str().is_empty() && !p.is_dir())
        {
            return Err("The save folder is unavailable. Choose another location.");
        }
        Ok(())
    }
    fn job(&self) -> Option<Work> {
        if self.running || self.validate().is_err() {
            return None;
        }
        match self.step {
            Step::Recover => Some(Work::Recover(self.input.clone(), self.output.clone())),
            Step::Artwork => Some(Work::AutoArt(
                self.input.clone(),
                self.data.clone()?,
                self.output.clone(),
            )),
            Step::Finished => None,
        }
    }
    fn select_input(&mut self, plugins: Option<&Path>) {
        let mut picker = rfd::FileDialog::new()
            .set_title("Choose the interrupted .cctlog from telemetry-logs")
            .add_filter("Telemetry", &["cctlog"]);
        if let Some(folder) = recording_folder::initial(plugins, true)
            .or_else(|| self.input.parent().map(Path::to_owned))
        {
            picker = picker.set_directory(folder);
        }
        if let Some(file) = picker.pick_file() {
            self.output = suggested(&file, "-recovered");
            self.input = file;
            self.error = None;
        }
    }
    fn select_data(&mut self) {
        let mut picker = rfd::FileDialog::new()
            .set_title("Select CastleCrashers → data containing the matching PAKs");
        if let Some(folder) = &self.data {
            picker = picker.set_directory(folder);
        }
        if let Some(folder) = picker.pick_folder() {
            self.data = Some(data_folder(folder));
            self.error = None;
        }
    }
    fn select_output(&mut self) {
        let mut picker = rfd::FileDialog::new()
            .set_title("Save a new recording without replacing the original")
            .add_filter("Telemetry", &["cctlog"]);
        if let Some(folder) = self.output.parent() {
            picker = picker.set_directory(folder);
        }
        if let Some(name) = self.output.file_name() {
            picker = picker.set_file_name(name.to_string_lossy());
        }
        if let Some(path) = picker.save_file() {
            self.output = if path.extension().is_none() {
                path.with_extension("cctlog")
            } else {
                path
            };
            self.error = None;
        }
    }
    fn path(ui: &mut egui::Ui, path: &Path) {
        if !path.as_os_str().is_empty() {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(path.to_string_lossy())
                        .monospace()
                        .small(),
                )
                .wrap()
                .selectable(true),
            );
        }
    }
    fn output_row(&mut self, ui: &mut egui::Ui, title: &str) {
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.strong(title);
            if ui
                .add_enabled(
                    !self.input.as_os_str().is_empty(),
                    egui::Button::new("Save as…"),
                )
                .clicked()
            {
                self.select_output();
            }
        });
        Self::path(ui, &self.output);
        ui.weak("Studio opens the new copy and keeps the original unchanged.");
    }
    fn content(&mut self, ui: &mut egui::Ui, plugins: Option<&Path>) {
        if self.step == Step::Recover {
            ui.label("Wait for Castle Crashers to exit. Studio verifies the saved data and creates a new copy. The last complete tick may be earlier than the crash.");
            ui.add_space(8.);
            ui.strong("1   Interrupted recording");
            ui.label(r"Choose the original .cctlog from CastleCrashers\telemetry-logs, or the copy you downloaded.");
            if ui
                .button(if self.input.as_os_str().is_empty() {
                    "Choose recording…"
                } else {
                    "Change recording…"
                })
                .clicked()
            {
                self.select_input(plugins);
            }
            Self::path(ui, &self.input);
            self.output_row(ui, "2   Recovered copy");
            ui.add_space(6.);
            ui.label("If artwork is missing, Studio will offer to rebuild it after recovery.");
            return;
        }
        if self.step == Step::Finished {
            ui.label("The new recording is open.");
            Self::path(ui, &self.input);
            if let Some(r) = &self.result {
                ui.label(r.summary());
                if !r.skipped.is_empty() {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "Some artwork was skipped. Check the matching mod or game files.",
                    );
                    ui.collapsing("Show skipped artwork", |ui| {
                        for reason in &r.skipped {
                            ui.label(reason);
                        }
                    });
                }
            } else {
                if let Some(note) = &self.recovered {
                    ui.label(note);
                }
                ui.label("This recovery already contains artwork. You can refresh it later with Auto artwork.");
            }
            return;
        }
        if let Some(note) = &self.recovered {
            ui.label(note);
            ui.label(
                "The recovered copy is open. Choose the matching game data below, or continue without artwork and add it later.",
            );
        } else {
            ui.label(
                "Build a copy with scenery and sprites from the game files used for this run.",
            );
        }
        Self::path(ui, &self.input);
        ui.separator();
        ui.strong("1   Game data folder");
        ui.label(r"Choose CastleCrashers\data. Use the same vanilla or mod files you played with. Studio reads the .pak files here.");
        ui.add_space(3.);
        ui.weak("Default Steam location");
        Self::path(ui, Path::new(STEAM_DATA));
        ui.add_space(6.);
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(if self.data.is_some() {
                    "Change folder…"
                } else {
                    "Choose data folder…"
                })
                .clicked()
            {
                self.select_data();
            }
            if self.data.is_some() {
                ui.strong("Selected folder");
            }
        });
        if let Some(p) = &self.data {
            Self::path(ui, p);
        }
        ui.small("For one scene you can also choose its mod level folder. Studio uses matching playback packs automatically to keep the copy small. Everyone opening it needs those packs.");
        self.output_row(ui, "2   Copy with artwork");
    }
}

impl App {
    pub(super) fn start_recovery(&mut self) {
        let path = self
            .info
            .as_ref()
            .filter(|i| i.incomplete_container)
            .map(|i| i.path.clone())
            .unwrap_or_default();
        self.playing = false;
        self.held = None;
        self.guide = Some(Guide::recover(path));
    }
    pub(super) fn start_artwork(&mut self) {
        if let Some(info) = &self.info {
            self.playing = false;
            self.held = None;
            self.guide = Some(Guide::artwork(info));
        }
    }
    pub(super) fn after_file_open(&mut self, info: &Info, result: Option<Box<artwork::Report>>) {
        recording_folder::remember(&info.path);
        self.guide = Guide::after_open(self.guide.take(), info, result);
        self.artwork_notice = (self.guide.is_none()
            && self.settings.show_artwork_notice
            && info.assets.is_none()
            && !info.incomplete_container
            && info.path.extension().is_some_and(|e| {
                e.eq_ignore_ascii_case("cctlog") || e.eq_ignore_ascii_case("cctpart")
            }))
        .then(|| Notice::new(info));
    }
    pub(super) fn file_guide(&mut self, ctx: &egui::Context) {
        let Some(mut guide) = self.guide.take() else {
            return;
        };
        let mut close = false;
        let mut submit = false;
        let rect = ctx.content_rect();
        let modal = egui::Modal::new(egui::Id::unique("recording_files")).show(ctx, |ui| {
            ui.set_width((rect.width() - 64.).clamp(140., 510.));
            ui.spacing_mut().item_spacing.y = 7.;
            let recovered = guide.recovered.is_some();
            let title = match guide.step {
                Step::Recover => "Recover log",
                Step::Artwork if recovered => "Recording recovered",
                Step::Artwork => "Auto artwork",
                Step::Finished if guide.result.is_some() => "Artwork copy saved",
                Step::Finished => "Recording recovered",
            };
            ui.heading(title);
            if guide.running {
                ui.horizontal_wrapped(|ui| {
                    ui.spinner();
                    ui.label(&self.status);
                });
                Self::file_guide_destination(ui, &guide.output);
                return;
            }
            egui::ScrollArea::vertical()
                .id_salt("guide_scroll")
                .max_height((rect.height() - 170.).max(90.))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    guide.content(ui, self.updates.game_plugins());
                    if guide.step == Step::Artwork {
                        ui.separator();
                        self.opening.options(ui, true, self.info.as_ref().map(|i|i.path.as_path()));
                    }
                    if let Some(err) = &guide.error {
                        ui.colored_label(
                            ui.visuals().error_fg_color,
                            "Studio could not finish this step.",
                        );
                        ui.add(egui::Label::new(err).wrap().selectable(true));
                    }
                });
            ui.separator();
            if guide.step == Step::Finished {
                if ui.button("View recording").clicked() {
                    close = true;
                }
                return;
            }
            let check = guide.validate();
            if let Err(msg) = check {
                if guide.input.as_os_str().is_empty()
                    || (guide.step == Step::Artwork && guide.data.is_none())
                {
                    ui.weak(msg);
                } else {
                    ui.colored_label(ui.visuals().error_fg_color, msg);
                }
            }
            ui.horizontal_wrapped(|ui| {
                let action = if guide.step == Step::Recover {
                    "Recover copy"
                } else {
                    "Build artwork copy"
                };
                if ui
                    .add_enabled(
                        !self.busy && check.is_ok(),
                        egui::Button::new(action).fill(ui.visuals().selection.bg_fill),
                    )
                    .clicked()
                {
                    submit = true;
                }
                let dismiss = if guide.step == Step::Artwork && recovered {
                    "Continue without artwork"
                } else {
                    "Cancel"
                };
                if ui.button(dismiss).clicked() {
                    close = true;
                }
            });
        });
        if !guide.running && (close || modal.should_close()) {
            return;
        }
        if submit && let Some(job) = guide.job() {
            self.work(job);
            guide.running = self.busy;
            if guide.running {
                guide.error = None;
            }
        }
        self.guide = Some(guide);
    }
    fn file_guide_destination(ui: &mut egui::Ui, output: &Path) {
        ui.weak("Saving a new copy");
        Guide::path(ui, output);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Duration;

    #[test]
    fn suggested_names_and_folder_selection_are_safe() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path().join("CastleCrashers");
        let logs = game.join("telemetry-logs");
        let data = game.join("data");
        fs::create_dir_all(&logs).unwrap();
        fs::create_dir_all(&data).unwrap();
        let source = logs.join("test run.cctlog");
        let collision = logs.join("test run-recovered.cctlog");
        fs::write(&source, b"raw").unwrap();
        fs::write(&collision, b"previous recovery").unwrap();
        assert_eq!(folder_for(&source), Some(data.clone()));
        assert_eq!(data_folder(game.clone()), data);
        let mut g = Guide::recover(source.clone());
        assert_eq!(g.output, logs.join("test run-recovered-2.cctlog"));
        assert!(matches!(g.job(), Some(Work::Recover(_, _))));
        g.output = source.clone();
        assert!(g.job().is_none());
        g.output = collision;
        assert!(g.job().is_none());
        let mut g = Guide::artwork(&Info {
            path: source,
            ..Default::default()
        });
        assert!(matches!(g.job(), Some(Work::AutoArt(_, _, _))));
        let wrong = game.join("resource_packs");
        fs::create_dir(&wrong).unwrap();
        g.data = Some(wrong);
        assert!(g.job().is_none());
        g.data = Some(data);
        g.running = true;
        assert!(g.job().is_none());
        g.fail("Try a different data folder");
        assert!(g.job().is_some());
        assert!(g.error.is_some());
    }

    fn wait(app: &mut App) {
        let until = Instant::now() + Duration::from_secs(60);
        while app.busy {
            app.poll();
            assert!(Instant::now() < until, "{}", app.status);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!app.error, "{}", app.status);
    }
    fn submit(app: &mut App) {
        let g = app.guide.as_mut().unwrap();
        let job = g.job().unwrap();
        g.running = true;
        app.work(job);
        wait(app);
    }
    fn interrupted(tmp: &Path) -> App {
        let logs = tmp.join("telemetry-logs");
        fs::create_dir_all(&logs).unwrap();
        let source = logs.join("interrupted.cctlog");
        let mut writer = container::Writer::new(Vec::new()).unwrap();
        writer.frame(1,concat!(
            "{\"event\":\"session\",\"schema\":1,\"qpc_frequency\":10000000}\n",
            "{\"event\":\"scene_state\",\"context\":2,\"tick\":6,\"scene\":\"level14\",\"scene_status\":\"loaded\"}\n",
            "{\"event\":\"tick_end\",\"context\":2,\"tick\":6,\"scene\":\"level14\",\"qpc\":10}\n",
            "{\"event\":\"tick_begin\",\"context\":2,\"tick\":7,\"qpc\":11}\n"
        ).as_bytes()).unwrap();
        let raw = writer.finish().unwrap();
        let prefix = &raw[..raw.len() - 32];
        fs::write(&source, prefix).unwrap();
        let mut app = App::from_context(egui::Context::default(), Some(source.clone()));
        wait(&mut app);
        let g = app.guide.as_ref().unwrap();
        assert!(g.step == Step::Recover);
        assert_eq!(g.input, source);
        assert_eq!(g.output, logs.join("interrupted-recovered.cctlog"));
        submit(&mut app);
        assert_eq!(fs::read(&source).unwrap(), prefix);
        app
    }
    #[test]
    fn opening_interrupted_log_offers_recovery_then_optional_art() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        fs::create_dir(&data).unwrap();
        let mut app = interrupted(tmp.path());
        let g = app.guide.as_ref().unwrap();
        assert!(g.step == Step::Artwork);
        assert_eq!(g.data.as_ref().unwrap(), &data);
        assert!(g.recovered.as_ref().unwrap().contains("tick 6"));
        assert!(g.output.ends_with("interrupted-recovered-art.cctlog"));
        let info = app.info.clone().unwrap();
        assert!(!info.incomplete_container);
        assert!(!info.normal_exit);
        assert!(info.assets.is_none());
        assert_eq!(info.ticks.last().unwrap().tick, 6);
        app.guide = None;
        assert!(Guide::after_open(None, &info, None).is_none());
        app.start_artwork();
        assert_eq!(app.guide.as_ref().unwrap().input, info.path);
    }
    #[test]
    #[ignore = "requires a local level14.pak in CT_GUIDE_LEVEL14"]
    fn guided_recovery_embeds_compatible_level() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("data").join("levels");
        fs::create_dir_all(&dir).unwrap();
        fs::copy(
            std::env::var_os("CT_GUIDE_LEVEL14").unwrap(),
            dir.join("level14.pak"),
        )
        .unwrap();
        let mut app = interrupted(tmp.path());
        submit(&mut app);
        let result = app.guide.as_ref().unwrap();
        assert!(result.step == Step::Finished);
        assert!(result.result.as_ref().unwrap().scenes > 0);
        let info = app.info.as_ref().unwrap();
        assert!(
            info.assets
                .as_ref()
                .unwrap()
                .manifest
                .scenes
                .iter()
                .any(|s| s.name == "level14")
        );
        assert!(info.path.ends_with("interrupted-recovered-art.cctlog"));
        assert!(info.path.is_file());
        assert!(recovery_note(info).is_some());
    }
}

pub(super) struct Notice {
    copy: Option<PathBuf>,
    checked: Instant,
    auto: Option<bool>,
    interrupted: bool,
}

// Auto artwork preserves compressed telemetry frames and appends stream 3.
// Check both ends of the recording and the stream boundary, without indexing
// another long session just to offer a button. Opening still uses the full reader.
pub(super) fn looks_related(input: &Path, candidate: &Path) -> std::io::Result<bool> {
    use std::fs::File;
    use std::io::{Read, Seek, SeekFrom};
    let mut art = File::open(candidate)?;
    let mut raw = File::open(input)?;
    let len = raw.metadata()?.len();
    if len <= 48 || art.metadata()?.len() <= len + 32 {
        return Ok(false);
    }
    let mut header = [0u8; 16];
    art.read_exact(&mut header)?;
    if &header != b"CCTLOG02\x02\0\0\0\x10\0\0\0" {
        return Ok(false);
    }
    let boundary = len - 32;
    let n = (boundary - 16).min(4096) as usize;
    let mut a = [0; 4096];
    let mut b = [0; 4096];
    for at in [16, boundary - n as u64] {
        raw.seek(SeekFrom::Start(at))?;
        art.seek(SeekFrom::Start(at))?;
        raw.read_exact(&mut a[..n])?;
        art.read_exact(&mut b[..n])?;
        if a[..n] != b[..n] {
            return Ok(false);
        }
    }
    art.read_exact(&mut header)?;
    if header[..4] != 3u32.to_le_bytes() {
        return Ok(false);
    }
    art.seek(SeekFrom::End(-32))?;
    art.read_exact(&mut header)?;
    Ok(header == [0; 16])
}
fn find_artwork(input: &Path) -> Option<PathBuf> {
    if !input.extension()?.eq_ignore_ascii_case("cctlog") {
        return None;
    }
    let dst = artwork::ready_path(input).ok()?;
    let dir = input.parent()?;
    let file = dst.file_name()?;
    let old = dir.join("ready").join(file);
    let manual = dir.join(file);
    [dst, old, manual]
        .into_iter()
        .find(|p| p.is_file() && looks_related(input, p).unwrap_or(false))
}
impl Notice {
    fn new(info: &Info) -> Self {
        Self {
            copy: find_artwork(&info.path),
            checked: Instant::now(),
            auto: info
                .metadata
                .iter()
                .find_map(|v| v["auto_artwork"].as_bool()),
            interrupted: info.closed && !info.normal_exit || recovery_note(info).is_some(),
        }
    }
}
impl App {
    pub(super) fn artwork_prompt(&mut self, ctx: &egui::Context) {
        let Some(mut state) = self.artwork_notice.take() else {
            return;
        };
        let Some(info) = &self.info else { return };
        if self.guide.is_some() {
            return;
        }
        if state.copy.is_none()
            && info
                .path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("cctlog"))
        {
            if state.checked.elapsed() >= Duration::from_secs(2) {
                state.copy = find_artwork(&info.path);
                state.checked = Instant::now();
            }
            ctx.request_repaint_after(Duration::from_secs(2));
        }
        let (mut open, mut build, mut dismiss) = (false, false, false);
        let mut hide = !self.settings.show_artwork_notice;
        let rect = ctx.content_rect();
        let modal = egui::Modal::new(egui::Id::unique("recording_without_art")).show(ctx, |ui| {
            ui.set_width((rect.width()-64.).clamp(160.,485.));
            ui.spacing_mut().item_spacing.y = 8.;
            ui.heading("Recording without artwork");
            egui::ScrollArea::vertical().max_height((rect.height()-190.).max(80.)).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label("You opened the gameplay log. To see the level and character artwork, open the copy ending in -art.cctlog.");
                if let Some(p) = &state.copy {
                    ui.strong("Artwork copy found");
                    Guide::path(ui, p);
                } else {
                    ui.strong(r"Look in CastleCrashers\telemetry-logs\with-artwork");
                    ui.small("For a shared recording, ask the sender for the artwork copy.");
                }
                ui.label("After a normal game exit, the recorder closes the log and starts the artwork helper if enabled. The helper reads the game’s data folder and saves a separate copy. Studio can stay closed.");
                if state.copy.is_none() {
                    if state.interrupted {
                        ui.label("An interrupted session may have no automatic copy. Use Auto artwork with the same game or mod files.");
                    } else if state.auto == Some(false) {
                        ui.label("Auto artwork was disabled or the helper was unavailable for this session. Use Auto artwork with the matching data folder.");
                    } else {
                        ui.label("If you just quit, wait for the helper to finish before changing mods. This window checks for the copy automatically. If it never appears, use Auto artwork with the original game or mod files.");
                    }
                }
            });
            ui.separator();
            if ui.checkbox(&mut hide, "do not show this again").changed() {
                self.settings.show_artwork_notice = !hide;
                self.settings.save();
            }
            ui.horizontal_wrapped(|ui| {
                if state.copy.is_some() {
                    open = ui.add_enabled(!self.busy, egui::Button::new("Open artwork copy").fill(ui.visuals().selection.bg_fill)).clicked();
                } else {
                    build = ui.add_enabled(!self.busy,egui::Button::new("Auto artwork…")).clicked();
                }
                dismiss = ui.button("Continue without artwork").clicked();
            });
        });
        if open {
            if let Some(p) = state.copy {
                self.open_tab(ctx,p);
            }
        } else if build {
            self.start_artwork();
        } else if !dismiss && !modal.should_close() {
            self.artwork_notice = Some(state);
        }
    }
}

#[cfg(test)]
#[test]
fn artwork_match_checks_stream_and_old_and_new_folders() {
    use std::fs;
    let t = tempfile::tempdir().unwrap();
    let logs = t.path().join("telemetry-logs");
    let data = t.path().join("data");
    fs::create_dir_all(&data).unwrap();
    let raw = logs.join("telemetry-23.cctlog");
    let art = artwork::ready_path(&raw).unwrap();
    assert_eq!(art, logs.join("with-artwork/telemetry-23-art.cctlog"));
    let old = logs.join("ready/telemetry-23-art.cctlog");
    let side = logs.join("telemetry-23-art.cctlog");
    fs::create_dir_all(art.parent().unwrap()).unwrap();
    fs::create_dir_all(old.parent().unwrap()).unwrap();
    let mut w = container::Writer::new(Vec::new()).unwrap();
    w.frame(1, b"gameplay").unwrap();
    let src = w.finish().unwrap();
    fs::write(&raw, &src).unwrap();
    let mut copy = container::Writer::with_assets(Vec::new()).unwrap();
    copy.frame(1, b"gameplay").unwrap();
    copy.frame(3, b"art").unwrap();
    let bytes = copy.finish().unwrap();
    fs::write(&art, &bytes[..bytes.len() - 32]).unwrap();
    assert_eq!(find_artwork(&raw), None);
    for file in [side, old, art] {
        fs::write(&file, &bytes).unwrap();
        assert_eq!(artwork::default_data(&file), Some(data.clone()));
        assert_eq!(find_artwork(&raw), Some(file));
    }
    let mut changed = src;
    changed[40] ^= 1;
    fs::write(&raw, changed).unwrap();
    assert_eq!(find_artwork(&raw), None);
}

// Cheap edge samples suffice for offering a link. Before automatically
// substituting a second recording, compare every compressed gameplay byte.
fn same_gameplay(input: &Path, copy: &Path) -> std::io::Result<bool> {
    use std::io::{Read, Seek, SeekFrom};
    if !looks_related(input, copy)? {
        return Ok(false);
    }
    let mut src = std::fs::File::open(input)?;
    let mut dst = std::fs::File::open(copy)?;
    let mut remaining = src.metadata()?.len().saturating_sub(48);
    src.seek(SeekFrom::Start(16))?;
    dst.seek(SeekFrom::Start(16))?;
    let mut a = vec![0; 256 * 1024];
    let mut b = vec![0; 256 * 1024];
    while remaining > 0 {
        let size = remaining.min(a.len() as u64) as usize;
        src.read_exact(&mut a[..size])?;
        dst.read_exact(&mut b[..size])?;
        if a[..size] != b[..size] {
            return Ok(false);
        }
        remaining -= size as u64;
    }
    Ok(true)
}
pub(super) fn prepare_open(
    path: &Path,
    mut progress: impl FnMut(&str),
) -> anyhow::Result<Option<PathBuf>> {
    if !path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("cctlog"))
    {
        return Ok(None);
    }
    // Leave interrupted captures to the normal recovery dialogue.
    let Ok(c) = container::Container::open(path) else {
        return Ok(None);
    };
    if !c.clean || c.lengths[2] != 0 {
        return Ok(None);
    }
    drop(c);
    if let Some(copy) = find_artwork(path) {
        progress("Checking the existing artwork copy…");
        anyhow::ensure!(
            same_gameplay(path, &copy)?,
            "The artwork copy belongs to a different recording. Choose a new location."
        );
        return Ok(Some(copy));
    }
    if artwork::default_data(path).is_none()
        || !path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("telemetry-"))
    {
        anyhow::bail!("Choose the matching Castle Crashers data folder for this recording.");
    }
    let copy = artwork::ready_path(path)?;
    progress("Preparing artwork for first open…");
    if let Err(err) = artwork::on_first_open(path, &mut progress) {
        // A helper that was already running may have completed first.
        if !same_gameplay(path, &copy).unwrap_or(false) {
            return Err(err);
        }
    }
    Ok(Some(copy))
}
impl App {
    pub(super) fn offer_matching_folder(&mut self, message: &str) {
        if let Some(info) = &self.info
            && info.assets.is_none()
            && !info.incomplete_container
        {
            let mut guide = Guide::artwork(info);
            guide.error = Some(message.into());
            self.artwork_notice = None;
            self.guide = Some(guide);
        }
    }
}
#[test]
fn auto_open_verifies_the_middle_of_the_recording_and_skips_art() {
    let root = tempfile::tempdir().unwrap();
    let raw = root.path().join("some.cctlog");
    let copy = root.path().join("some-art.cctlog");
    let mut a = container::Writer::new(Vec::new()).unwrap();
    let mut b = container::Writer::with_assets(Vec::new()).unwrap();
    let bytes: Vec<u8> = (0..30000u32)
        .flat_map(|v| v.wrapping_mul(912387).to_be_bytes())
        .collect();
    a.frame(1, &bytes).unwrap();
    b.frame(1, &bytes).unwrap();
    b.frame(3, b"art").unwrap();
    std::fs::write(&raw, a.finish().unwrap()).unwrap();
    let mut full = b.finish().unwrap();
    assert!(full.len() > 16000);
    std::fs::write(&copy, &full).unwrap();
    assert_eq!(prepare_open(&raw, |_| {}).unwrap(), Some(copy.clone()));
    assert_eq!(prepare_open(&copy, |_| {}).unwrap(), None);
    full[10000] ^= 1;
    std::fs::write(&copy, &full).unwrap();
    assert!(looks_related(&raw, &copy).unwrap());
    assert!(prepare_open(&raw, |_| {}).is_err());
}
