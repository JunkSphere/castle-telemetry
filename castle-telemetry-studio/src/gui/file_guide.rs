//! The file paths displayed in this dialog are the ones passed to the reader.
//! Pack artwork can be cached locally without changing the recording.
//! Only recovery and a confirmed folder build create a new recording.
use super::*;
use std::path::Path;

const STEAM_DATA: &str = r"C:\Program Files (x86)\Steam\steamapps\common\CastleCrashers\data";

#[derive(PartialEq, Eq, Clone, Copy)]
enum Step {
    Recover,
    Artwork,
    Folder,
    Finished,
}

pub(super) struct Guide {
    step: Step,
    input: PathBuf,
    data: Option<PathBuf>,
    output: PathBuf,
    recovered: Option<String>,
    pack_issue: Option<String>,
    preview: Option<artwork::PackPreview>,
    check: Option<artwork::FolderCheck>,
    attached: bool,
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
        filename.push(".");
        filename.push(castle_telemetry_studio::demo::extension(input));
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
            pack_issue: None,
            preview: None,
            check: None,
            attached: false,
            error: None,
            running: false,
            result: None,
        }
    }
    fn artwork(info: &Info) -> Self {
        if info.incomplete_container {
            return Self::recover(info.path.clone());
        }
        let mut guide = Self {
            step: Step::Artwork,
            input: info.path.clone(),
            data: None,
            output: PathBuf::new(),
            recovered: recovery_note(info),
            pack_issue: None,
            preview: None,
            check: None,
            attached: false,
            error: None,
            running: false,
            result: None,
        };
        if info.assets.is_some() {
            guide.recovered = None;
            guide.output = suggested(&info.path, "-art-updated");
            guide.offer_folder(None);
        } else if let Some(offer) = &info.preview_offer {
            guide.offer_folder(None);
            guide.preview = Some(offer.clone());
        }
        guide
    }
    fn offer_folder(&mut self, reason: Option<&str>) {
        self.step = Step::Folder;
        self.running = false;
        self.pack_issue = reason.map(str::to_owned);
        self.preview = None;
        self.error = None;
        self.check = None;
        if self.data.is_none() {
            self.data = folder_for(&self.input);
        }
        if self.output.as_os_str().is_empty() {
            self.output = suggested(&self.input, "-art");
        }
    }
    fn choose_folder(&mut self, path: PathBuf) {
        self.data = Some(data_folder(path));
        self.check = None;
        self.error = None;
    }
    pub(super) fn checked(&mut self, check: artwork::FolderCheck) {
        self.running = false;
        self.error = None;
        self.check = Some(check);
    }
    pub(super) fn attached(&mut self, report: Box<artwork::Report>) {
        self.step = Step::Finished;
        self.running = false;
        self.error = None;
        self.output = PathBuf::new();
        self.attached = true;
        self.result = Some(report);
    }
    fn after_open(
        current: Option<Self>,
        info: &Info,
        result: Option<Box<artwork::Report>>,
    ) -> Option<Self> {
        if info.incomplete_container
            && castle_telemetry_studio::demo::is_recording(&info.path)
        {
            return Some(Self::recover(info.path.clone()));
        }
        let previous = current.filter(|d| d.running && d.output == info.path)?;
        if previous.step == Step::Recover && info.assets.is_none() && !info.ticks.is_empty() {
            let mut next = Self::artwork(info);
            // The recovered file may be saved outside the game directory.
            // Retain the original folder as a suggestion only if packs fail.
            next.data = artwork::default_data(&previous.input);
            return Some(next);
        }
        Some(Self {
            step: Step::Finished,
            input: info.path.clone(),
            data: previous.data,
            output: PathBuf::new(),
            recovered: recovery_note(info),
            pack_issue: None,
            preview: None,
            check: None,
            attached: false,
            error: None,
            running: false,
            result,
        })
    }
    pub(super) fn fail(&mut self, message: &str) {
        if self.running {
            self.running = false;
            self.error = Some(message.to_owned());
            self.check = None;
        }
    }
    fn validate(&self) -> Result<(), &'static str> {
        if self.input.as_os_str().is_empty() {
            return Err("Choose the interrupted .cctlog / .cctdemo to begin.");
        }
        if !self.input.is_file() {
            return Err("The selected recording is unavailable. Check its location.");
        }
        if self.step == Step::Artwork {
            return Ok(());
        }
        if self.step == Step::Folder {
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
            if !self.approved() {
                return Ok(());
            }
        }
        let ext = castle_telemetry_studio::demo::extension(&self.input);
        if !self.output.extension().is_some_and(|n| n.eq_ignore_ascii_case(ext)) {
            return Err(if ext == "cctlog" {
                "Choose a new filename ending in .cctlog."
            } else {
                "Choose a new filename ending in .cctdemo."
            });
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
    fn approved(&self) -> bool {
        self.check.as_ref().is_some_and(|check| check.allowed)
    }
    fn job(&self) -> Option<Work> {
        if self.running || self.validate().is_err() {
            return None;
        }
        match self.step {
            Step::Recover => Some(Work::Recover(self.input.clone(), self.output.clone())),
            Step::Artwork => Some(Work::PackArt(self.input.clone(), None)),
            Step::Folder if self.approved() => Some(Work::AutoArt(
                self.input.clone(),
                self.data.clone()?,
                self.output.clone(),
                self.check.clone()?,
            )),
            Step::Folder => Some(Work::CheckArt(self.input.clone(), self.data.clone()?)),
            Step::Finished => None,
        }
    }
    fn select_input(&mut self, plugins: Option<&Path>) {
        let mut picker = rfd::FileDialog::new()
            .set_title(crate::gui::i18n::tr("Choose the interrupted .cctlog / .cctdemo from telemetry-logs"))
            .add_filter(crate::gui::i18n::tr("Telemetry"), &["cctlog", "cctdemo"]);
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
            .set_title(crate::gui::i18n::tr("Select CastleCrashers → data containing the matching PAKs"));
        if let Some(folder) = &self.data {
            picker = picker.set_directory(folder);
        }
        if let Some(folder) = picker.pick_folder() {
            self.choose_folder(folder);
        }
    }
    fn select_output(&mut self) {
        let mut picker = rfd::FileDialog::new()
            .set_title(crate::gui::i18n::tr("Save a new recording without replacing the original"))
            .add_filter(crate::gui::i18n::tr("Telemetry"), &[castle_telemetry_studio::demo::extension(&self.input)]);
        if let Some(folder) = self.output.parent() {
            picker = picker.set_directory(folder);
        }
        if let Some(name) = self.output.file_name() {
            picker = picker.set_file_name(name.to_string_lossy());
        }
        if let Some(path) = picker.save_file() {
            self.output = if path.extension().is_none() {
                path.with_extension(castle_telemetry_studio::demo::extension(&self.input))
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
                    egui::Button::new(crate::gui::i18n::tr("Save as…")),
                )
                .clicked()
            {
                self.select_output();
            }
        });
        Self::path(ui, &self.output);
        ui.weak(crate::gui::i18n::tr("Studio opens the new copy and keeps the original unchanged."));
    }
    fn content(&mut self, ui: &mut egui::Ui, plugins: Option<&Path>) {
        if self.step == Step::Recover {
            ui.label(crate::gui::i18n::tr("Wait for Castle Crashers to exit. Studio verifies the saved data and creates a new copy. The last complete tick may be earlier than the crash."));
            ui.add_space(8.);
            ui.strong(crate::gui::i18n::tr("1   Interrupted recording"));
            ui.label(r"Choose the original .cctlog or .cctdemo from CastleCrashers\telemetry-logs, or the copy you downloaded.");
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
            ui.label(crate::gui::i18n::tr("If artwork is missing, Studio will offer to load it from your packs after recovery."));
            return;
        }
        if self.step == Step::Finished {
            if self.attached {
                ui.label(crate::gui::i18n::tr("Your original .cctlog / .cctdemo is unchanged. Share it with anyone who has the same packs."));
                ui.small(crate::gui::i18n::tr("Studio caches artwork locally for faster reopening. Use Settings → Recordings → Clear artwork cache to free that space."));
            } else if self.result.is_some() {
                ui.label(crate::gui::i18n::tr("The new copy is open. Share this file with anyone who has the matching packs. The original is unchanged."));
            } else {
                ui.label(crate::gui::i18n::tr("The new recording is open."));
            }
            Self::path(ui, &self.input);
            if let Some(r) = &self.result {
                ui.label(r.summary());
                if !r.details.is_empty() {
                    ui.collapsing(crate::gui::i18n::tr("Artwork details"), |ui| {
                        for line in &r.details {
                            ui.label(line);
                        }
                    });
                }
                if !r.skipped.is_empty() {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        crate::gui::i18n::tr("Some artwork was skipped. Check the matching mod or game files."),
                    );
                    ui.collapsing(crate::gui::i18n::tr("Show skipped artwork"), |ui| {
                        for reason in &r.skipped {
                            ui.label(reason);
                        }
                    });
                }
            } else {
                if let Some(note) = &self.recovered {
                    ui.label(note);
                }
                ui.label(crate::gui::i18n::tr("You can open Auto artwork later to add or refresh artwork."));
            }
            return;
        }
        if let Some(note) = &self.recovered {
            ui.label(note);
            ui.label(crate::gui::i18n::tr("The recovered copy is open. You can continue without artwork and add it later."));
        }
        if self.step == Step::Artwork {
            ui.strong(crate::gui::i18n::tr("Installed resource packs"));
            ui.label(crate::gui::i18n::tr("The first load can take a while. Studio caches artwork on this computer so the recording opens faster next time."));
            cache_location::show_destination(ui);
            ui.label(crate::gui::i18n::tr("This adds 0 bytes to your .cctlog / .cctdemo. Share the original recording with anyone who has the same packs."));
            ui.small(crate::gui::i18n::tr("If artwork is missing from the packs, you can check the original game files before deciding whether to make a separate copy."));
            Self::path(ui, &self.input);
            return;
        }
        if let Some(offer) = &self.preview {
            ui.colored_label(ui.visuals().warn_fg_color, offer.to_string());
            ui.label(crate::gui::i18n::tr("A script change alone can change a PAK hash. Images, positions and animations in a preview may differ from the recording."));
            ui.label(crate::gui::i18n::tr("Use the installed artwork as a preview, or check the original game files below for an exact match."));
            ui.small(crate::gui::i18n::tr("Studio caches the preview locally for this recording. Reopening it uses that preview. Exports leave it out and analysis ignores the substitute scripts."));
        } else if let Some(message) = &self.pack_issue {
            ui.strong(crate::gui::i18n::tr("Artwork unavailable from packs"));
            ui.add(egui::Label::new(message).wrap().selectable(true));
            ui.label(crate::gui::i18n::tr("You can keep using the original recording without artwork or check the game files for missing resources."));
        } else {
            ui.label(crate::gui::i18n::tr("Refresh the artwork in a separate copy using the game files from this recording."));
        }
        Self::path(ui, &self.input);
        ui.separator();
        ui.strong(crate::gui::i18n::tr("Game data folder"));
        ui.label(r"Choose CastleCrashers\data from the same game or mod. Studio compares the PAK files with the hashes in this recording before you decide whether to build a copy.");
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
        if let Some(p) = &self.data {
            Self::path(ui, p);
        } else {
            ui.weak(crate::gui::i18n::tr("Default Steam location"));
            Self::path(ui, Path::new(STEAM_DATA));
        }
        if let Some(check) = &self.check {
            ui.separator();
            ui.strong(crate::gui::i18n::tr("PAK hash results"));
            if check.allowed {
                ui.label(&check.summary);
            } else {
                ui.colored_label(ui.visuals().warn_fg_color, &check.summary);
                ui.label(crate::gui::i18n::tr("Choose another folder or restore the matching files and check again."));
            }
        }
        if self.approved() {
            self.output_row(ui, "Shareable copy with artwork");
            ui.small(crate::gui::i18n::tr("Where possible, Studio uses the installed packs and adds only missing resources to this copy. Anyone opening it will need the same packs."));
        } else {
            ui.weak(crate::gui::i18n::tr("Checking files does not create or change a recording."));
        }
        if let Some(check) = &self.check {
            ui.separator();
            for detail in &check.details {
                ui.add(egui::Label::new(detail).wrap().selectable(true));
            }
        }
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
            && !self.skip_artwork_prompt
            && self.settings.show_artwork_notice
            && info.assets.is_none()
            && !info.incomplete_container
            && info.path.extension().is_some_and(|e| {
                castle_telemetry_studio::demo::is_recording(&info.path) || e.eq_ignore_ascii_case("cctpart")
            }))
        .then(|| Notice::new(info));
    }
    pub(super) fn file_guide(&mut self, ctx: &egui::Context) {
        let Some(mut guide) = self.guide.take() else {
            return;
        };
        let mut close = false;
        let mut submit = false;
        let mut use_preview = false;
        let rect = ctx.content_rect();
        let modal = egui::Modal::new(egui::Id::unique("recording_files")).show(ctx, |ui| {
            ui.set_width((rect.width() - 64.).clamp(140., 510.));
            ui.spacing_mut().item_spacing.y = 7.;
            let recovered = guide.recovered.is_some();
            let title = match guide.step {
                Step::Recover => "Recover log",
                Step::Artwork if recovered => "Recording recovered",
                Step::Artwork => "Auto artwork",
                Step::Folder if guide.check.is_some() => "Review game files",
                Step::Folder if guide.preview.is_some() => "Different PAK files",
                Step::Folder => "Check game files",
                Step::Finished if guide.attached => "Artwork loaded from packs",
                Step::Finished if guide.result.is_some() => "Artwork copy saved",
                Step::Finished => "Recording recovered",
            };
            ui.heading(title);
            if guide.running {
                if guide.step == Step::Artwork && self.load.active() {
                    self.loading_progress(ui);
                    return;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spinner();
                    ui.label(&self.status);
                });
                match guide.step {
                    Step::Artwork => {
                        ui.weak(crate::gui::i18n::tr("Loading artwork from packs. The original recording stays unchanged."));
                    }
                    Step::Folder if !guide.approved() => {
                        ui.weak(crate::gui::i18n::tr("Comparing PAK hashes. No copy will be saved."));
                    }
                    _ => Self::file_guide_destination(ui, &guide.output),
                }
                return;
            }
            egui::ScrollArea::vertical()
                .id_salt(("guide_scroll", title))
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
                            crate::gui::i18n::tr("Studio could not finish this step."),
                        );
                        ui.add(egui::Label::new(err).wrap().selectable(true));
                    }
                });
            ui.separator();
            if guide.step == Step::Finished {
                if ui.button(crate::gui::i18n::tr("View recording")).clicked() {
                    close = true;
                }
                return;
            }
            let check = guide.validate();
            if let Err(msg) = check {
                if guide.input.as_os_str().is_empty()
                    || (guide.step == Step::Folder && guide.data.is_none())
                {
                    ui.weak(msg);
                } else {
                    ui.colored_label(ui.visuals().error_fg_color, msg);
                }
            }
            ui.horizontal_wrapped(|ui| {
                if guide.step == Step::Folder && guide.preview.is_some() {
                    use_preview = ui.add_enabled(!self.busy, egui::Button::new(crate::gui::i18n::tr("Use pack artwork anyway"))).clicked();
                }
                let action = match guide.step {
                    Step::Recover => "Recover copy",
                    Step::Artwork => "Load artwork from packs",
                    Step::Folder if guide.approved() => "Use this folder and build copy",
                    Step::Folder => "Check PAK hashes",
                    Step::Finished => return,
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
                let dismiss = if matches!(guide.step, Step::Artwork | Step::Folder) && recovered {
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
        // This choice does not require a game directory or a writable destination.
        if use_preview && !self.busy && !guide.running
            && let Some(offer) = guide.preview.as_ref()
            && self.info.as_ref().is_some_and(|i| i.path == guide.input && i.assets.is_none())
        {
            self.work(Work::PackArt(guide.input.clone(), Some(offer.clone())));
            if self.busy {
                self.caching_art = true;
                return;
            }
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
        ui.weak(crate::gui::i18n::tr("Saving a new copy"));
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
        assert!(matches!(g.job(), Some(Work::PackArt(_, None))));
        assert!(g.data.is_none() && g.output.as_os_str().is_empty());
        g.offer_folder(Some("No matching pack"));
        assert!(matches!(g.job(), Some(Work::CheckArt(_, _))));
        let wrong = game.join("resource_packs");
        fs::create_dir(&wrong).unwrap();
        g.choose_folder(wrong);
        assert!(g.job().is_none());
        g.choose_folder(data);
        g.running = true;
        assert!(g.job().is_none());
        g.fail("Try a different data folder");
        assert!(g.job().is_some());
        assert!(g.error.is_some());
    }

    fn check(allowed: bool) -> artwork::FolderCheck {
        artwork::FolderCheck {
            allowed,
            summary: String::from(if allowed { "All files match" } else { "Different files" }),
            details: vec![String::from(if allowed { "level14.pak matches" } else { "level14.pak differs" })],
            ..Default::default()
        }
    }

    #[test]
    fn packs_load_on_the_original_without_a_game_folder_or_a_destination() {
        let tmp = tempfile::tempdir().unwrap();
        let raw = tmp.path().join("shared.cctlog");
        fs::write(&raw, b"original").unwrap();
        let mut guide = Guide::artwork(&Info { path: raw.clone(), ..Default::default() });
        assert!(matches!(guide.job(), Some(Work::PackArt(p, None)) if p == raw));
        guide.running = true;
        assert!(guide.job().is_none());
        guide.attached(Box::new(artwork::Report {
            details: vec!["Loaded level14".into()],
            ..Default::default()
        }));
        assert!(guide.step == Step::Finished && guide.attached && !guide.running);
        assert_eq!(guide.input, raw);
        assert!(guide.output.as_os_str().is_empty() && guide.job().is_none());
        assert_eq!(guide.result.unwrap().details[0], "Loaded level14");
        assert_eq!(fs::read(&raw).unwrap(), b"original");
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    }

    #[test]
    fn only_a_checked_folder_can_build_a_copy_and_changing_it_revokes_approval() {
        let tmp = tempfile::tempdir().unwrap();
        let raw = tmp.path().join("raw.cctlog");
        fs::write(&raw, b"original").unwrap();
        let data = tmp.path().join("data");
        let other = tmp.path().join("another-mod");
        fs::create_dir(&data).unwrap();
        fs::create_dir(&other).unwrap();
        let mut app = App::from_context(egui::Context::default(), None);
        app.info = Some(Arc::new(Info { path: raw.clone(), ..Default::default() }));
        app.start_artwork();
        app.guide.as_mut().unwrap().running = true;
        app.offer_matching_folder("Missing level14", None);
        let g = app.guide.as_mut().unwrap();
        assert_eq!(g.pack_issue.as_deref(), Some("Missing level14"));
        assert!(matches!(g.job(), Some(Work::CheckArt(i, d)) if i == raw && d == data));
        g.checked(check(false));
        assert!(matches!(g.job(), Some(Work::CheckArt(_, _))));
        g.checked(check(true));
        let custom = tmp.path().join("custom-art.cctlog");
        g.output = custom.clone();
        assert!(matches!(g.job(), Some(Work::AutoArt(i, d, out, c))
            if i == raw && d == data && out == custom && c == check(true)));
        g.choose_folder(other.clone());
        assert!(g.check.is_none());
        assert!(matches!(g.job(), Some(Work::CheckArt(_, d)) if d == other));
        g.checked(check(true));
        g.running = true;
        g.fail("The folder changed while building");
        assert!(matches!(g.job(), Some(Work::CheckArt(_, _))));
        app.offer_matching_folder("Choose a matching folder", None);
        assert_eq!(app.guide.as_ref().unwrap().output, custom);
        app.guide = None;
        assert!(!custom.exists());
        assert_eq!(fs::read(&raw).unwrap(), b"original");
    }

    #[test]
    fn folder_results_show_the_build_action_only_after_an_allowed_check() {
        let tmp = tempfile::tempdir().unwrap();
        let raw = tmp.path().join("raw.cctlog");
        fs::write(&raw, b"original").unwrap();
        fs::create_dir(tmp.path().join("data")).unwrap();
        let ctx = egui::Context::default();
        let mut app = App::from_context(ctx.clone(), None);
        app.info = Some(Arc::new(Info { path: raw, ..Default::default() }));
        app.offer_matching_folder("Missing level14", None);
        let draw = |app: &mut App| {
            let mut out = egui::FullOutput::default();
            for _ in 0..3 {
                out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000., 900.))),
                        ..Default::default()
                    },
                    |ui| app.file_guide(ui.ctx()),
                );
                out.textures_delta.clear();
            }
            out.shapes.into_iter().filter_map(|s| match s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            }).collect::<Vec<_>>()
        };
        let build = "Use this folder and build copy";
        for allowed in [false, true] {
            let report = check(allowed);
            app.guide.as_mut().unwrap().checked(report.clone());
            let text = draw(&mut app);
            assert!(text.contains(&report.summary) && text.contains(&report.details[0]));
            assert_eq!(text.iter().any(|t| t == build), allowed);
            assert_eq!(text.iter().any(|t| t == "Check PAK hashes"), !allowed);
            assert!(text.iter().any(|t| t == "Cancel"));
            assert!(!app.busy);
        }
        assert!(!tmp.path().join("raw-art.cctlog").exists());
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
        assert!(matches!(g.job(), Some(Work::PackArt(_, None))));
        assert!(g.output.as_os_str().is_empty());
        let info = app.info.clone().unwrap();
        assert!(!info.incomplete_container);
        assert!(!info.normal_exit);
        assert!(info.assets.is_none());
        assert_eq!(info.ticks.last().unwrap().tick, 6);
        app.guide = None;
        assert!(Guide::after_open(None, &info, None).is_none());
        app.start_artwork();
        assert_eq!(app.guide.as_ref().unwrap().input, info.path);
        app.offer_matching_folder("No matching packs", None);
        let g = app.guide.as_ref().unwrap();
        assert!(g.output.ends_with("interrupted-recovered-art.cctlog"));
        assert!(matches!(g.job(), Some(Work::CheckArt(_, _))));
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
        app.offer_matching_folder("Check the original level", None);
        submit(&mut app);
        assert!(app.guide.as_ref().unwrap().approved());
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
    if !castle_telemetry_studio::demo::is_recording(input) {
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
        }
    }
}
impl App {
    pub(super) fn artwork_prompt(&mut self, ctx: &egui::Context) {
        let Some(state) = self.artwork_notice.take() else {
            return;
        };
        if self.info.is_none() || self.guide.is_some() {
            return;
        }
        let (mut open, mut build, mut dismiss, mut check) = (false, false, false, false);
        let preview = self.info.as_ref().and_then(|info| info.preview_offer.as_ref()).cloned();
        let mut hide = !self.settings.show_artwork_notice;
        let rect = ctx.content_rect();
        let modal = egui::Modal::new(egui::Id::unique("recording_without_art")).show(ctx, |ui| {
            ui.set_width((rect.width()-64.).clamp(160.,485.));
            ui.spacing_mut().item_spacing.y = 8.;
            ui.heading(if preview.is_some() { "Different PAK files" } else { "Cache artwork now?" });
            egui::ScrollArea::vertical().max_height((rect.height()-190.).max(80.)).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                if let Some(offer) = &preview {
                    ui.colored_label(ui.visuals().warn_fg_color, offer.to_string());
                    ui.label(crate::gui::i18n::tr("Even a script edit changes a PAK hash. The preview may show different artwork or animations."));
                    ui.label(crate::gui::i18n::tr("Use the pack for a local preview, or check the original game files for an exact match."));
                    ui.small(crate::gui::i18n::tr("Studio reuses the preview for this recording. Exports omit preview artwork and analysis ignores the substitute scripts."));
                } else {
                    ui.label(crate::gui::i18n::tr("Studio can prepare the artwork from your installed packs and keep it on this computer for faster reopening."));
                }
                ui.label(crate::gui::i18n::tr("The first load can take a while. You can switch tabs while it runs. Your .cctlog / .cctdemo stays unchanged."));
                cache_location::show_destination(ui);
                ui.small(crate::gui::i18n::tr("Change the folder in Settings → Recordings. You can also prepare artwork later in File → Auto artwork."));
                if let Some(p) = &state.copy {
                    ui.strong(crate::gui::i18n::tr("Existing artwork copy"));
                    Guide::path(ui, p);
                }
            });
            ui.separator();
            if ui.checkbox(&mut hide, crate::gui::i18n::tr("Do not ask again")).changed() {
                self.settings.show_artwork_notice = !hide;
                self.settings.save();
            }
            ui.horizontal_wrapped(|ui| {
                if preview.is_some() {
                    build = ui.add_enabled(!self.busy, egui::Button::new(crate::gui::i18n::tr("Use pack artwork anyway"))).clicked();
                    check = ui.add_enabled(!self.busy, egui::Button::new(crate::gui::i18n::tr("Check game files…"))).clicked();
                } else {
                    build = ui.add_enabled(!self.busy, egui::Button::new(crate::gui::i18n::tr("Cache artwork now"))
                        .fill(ui.visuals().selection.bg_fill)).clicked();
                }
                dismiss = ui.button(crate::gui::i18n::tr("Continue without artwork")).clicked();
                if state.copy.is_some() {
                    open = ui.add_enabled(!self.busy, egui::Button::new(crate::gui::i18n::tr("Open artwork copy"))).clicked();
                }
            });
        });
        if open {
            if let Some(p) = state.copy {
                self.open_tab(ctx,p);
            }
        } else if check {
            self.start_artwork();
        } else if build {
            self.playing = false;
            self.held = None;
            let path = self.info.as_ref().unwrap().path.clone();
            self.work(Work::PackArt(path, preview));
            self.caching_art = self.busy;
            if !self.caching_art { self.artwork_notice = Some(state); }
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
    assert_eq!(prepare_open(&raw, |_| {}).unwrap(), None);
    assert!(!art.exists() && !art.with_extension("txt").exists());
    let mut copy = container::Writer::with_assets(Vec::new()).unwrap();
    copy.frame(1, b"gameplay").unwrap();
    copy.frame(3, b"art").unwrap();
    let bytes = copy.finish().unwrap();
    fs::write(&art, &bytes[..bytes.len() - 32]).unwrap();
    assert_eq!(find_artwork(&raw), None);
    assert_eq!(prepare_open(&raw, |_| {}).unwrap(), None);
    assert_eq!(fs::read(&art).unwrap(), &bytes[..bytes.len() - 32]);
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

#[cfg(test)]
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
#[cfg(test)]
pub(super) fn prepare_open(
    path: &Path,
    mut progress: impl FnMut(&str),
) -> anyhow::Result<Option<PathBuf>> {
    if !castle_telemetry_studio::demo::is_recording(path) {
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
    // The reader can try packs without consulting a game folder.
    // A new copy always requires confirmation.
    Ok(None)
}
impl App {
    pub(super) fn offer_matching_folder(&mut self, message: &str, preview: Option<artwork::PackPreview>) {
        if let Some(info) = &self.info
            && info.assets.is_none()
            && !info.incomplete_container
        {
            let mut guide = self.guide.take()
                .filter(|g| g.input == info.path && matches!(g.step, Step::Artwork | Step::Folder))
                .unwrap_or_else(|| Guide::artwork(info));
            guide.offer_folder(Some(message));
            guide.preview = preview;
            self.playing = false;
            self.held = None;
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

#[test]
fn suggested_demo_outputs_keep_the_mode() {
    let src = std::path::Path::new("run.CCTDEMO");
    assert_eq!(suggested(src, "-recovered"), std::path::Path::new("run-recovered.cctdemo"));
    assert_eq!(suggested(src, "-art"), std::path::Path::new("run-art.cctdemo"));
}
