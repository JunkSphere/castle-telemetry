use super::*;

pub(super) const RECORDER_SETUP: &str = "To record, run Setup and add the recorder and helper. Select the folder containing castle.exe. Setup creates the plugins folder and can install dinput8.dll if missing.";
use castle_telemetry_studio::update::{self, Applied, Install, InstalledUpdate, Online, PRODUCT, Plan, Setup, VerifiedSetup};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Preferences {
    startup: bool,
    keep_backups: bool,
    plugins: Option<PathBuf>,
    update_plugins: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self { startup: false, keep_backups: false, plugins: None, update_plugins: true }
    }
}
impl Preferences {
    fn update_target(&self) -> Option<PathBuf> {
        self.plugins.clone().filter(|_| self.update_plugins)
    }
}

fn plugin_folder(dir: PathBuf) -> anyhow::Result<PathBuf> {
    let path = if dir.join("castle.exe").is_file() { dir.join("plugins") } else { dir };
    update::plugin_pair(&path)?;
    Ok(path)
}
// Only the controls in details() emit edits. Checks, handoffs, downloads
// and the one-shot restart choice are deliberately outside this history.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Change(Edit);

#[derive(Clone, Debug, PartialEq)]
enum Edit {
    Options { before: Preferences, after: Preferences },
    GameCheck { before: bool },
}

enum Action {
    Check,
    Install,
    Later,
    Restart,
}
enum Event {
    Progress(String),
    Current,
    OfferSetup(Setup),
    Downloaded(Result<VerifiedSetup, String>),
    Checked(Result<Plan, String>),
    Installed(Result<Applied, String>),
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum StartupStatus {
    Checking,
    Current,
    GameUpdate,
    Failed,
}
#[derive(Default)]
pub(super) struct Panel {
    prefs: Preferences,
    undo: std::collections::VecDeque<Change>,
    open: bool,
    automatic: bool,
    working: bool,
    note: String,
    error: String,
    config_error: String,
    load_error: Option<String>,
    game_check: bool,
    game_check_error: String,
    #[cfg(windows)]
    game_notice: update::GameUpdateNotice,
    game_update_pending: bool,
    plan: Option<Plan>,
    installer: Option<Setup>,
    ready: Option<VerifiedSetup>,
    setup_started: bool,
    done: Option<Applied>,
    reopen_recording: bool,
    cancel: Arc<AtomicBool>,
    rx: Option<mpsc::Receiver<Event>>,
}
fn location() -> Option<PathBuf> {
    super::settings_path().map(|p| p.with_file_name("updates.json"))
}

// Kept outside shared profiles and the game directory. The recorder checks
// this marker before it reads any recording options, including enabled=0.
use update::game_check_path;

pub(super) fn check_marker(path: &Path) -> std::io::Result<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => Ok(true),
        Ok(_) => Err(std::io::Error::other("Unexpected setting file type")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

pub(super) fn set_marker(path: &Path, enable: bool) -> std::io::Result<()> {
    if check_marker(path)? == enable {
        return Ok(());
    }
    if enable {
        std::fs::create_dir_all(
            path.parent()
                .ok_or_else(|| std::io::Error::other("Missing settings directory"))?,
        )?;
        std::fs::File::create_new(path)?;
    } else {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

impl Panel {
    fn read_game_check(&mut self) {
        if cfg!(test) {
            return;
        }
        if let Some(path) = game_check_path() {
            match check_marker(&path) {
                Ok(enabled) => {
                    self.game_check = enabled;
                    self.game_check_error.clear();
                    if enabled {
                        self.register_studio(&path);
                    }
                }
                Err(e) => {
                    self.game_check_error = format!("Cannot read the game update setting. {e}")
                }
            }
        }
    }

    fn register_studio(&mut self, marker: &Path) {
        let result = if self.game_check {
            std::env::current_exe().map_err(anyhow::Error::from)
                .and_then(|path| update::remember_studio(marker, Some(&path)))
        } else {
            update::remember_studio(marker, None)
        };
        if let Err(e) = result {
            self.game_check_error = format!("Cannot save the Studio update shortcut. {e}");
        }
    }

    fn game_startup_option(&mut self, ui: &mut egui::Ui) {
        let path = game_check_path();
        let mut next = self.game_check;
        if ui.add_enabled_ui(path.is_some(), |ui| {
            defaults::checkbox(ui, &mut next, false, crate::gui::i18n::tr("Check when Castle Crashers starts")).changed()
        }).inner
            && let Some(p) = &path
        {
            match check_marker(p).and_then(|before| set_marker(p, next).map(|_| before)) {
                Ok(before) => {
                    self.game_check = next;
                    self.game_check_error.clear();
                    self.register_studio(p);
                    if before != next {
                        self.undo.push_back(Change(Edit::GameCheck { before }));
                    }
                }
                Err(e) => {
                    self.game_check_error = format!("Cannot save the game update setting. {e}")
                }
            }
        }
        if path.is_none() {
            ui.weak(crate::gui::i18n::tr("Game startup checks need access to the local Windows settings folder."));
        }
        if !self.game_check_error.is_empty() {
            ui.colored_label(ui.visuals().warn_fg_color, &self.game_check_error);
        }
        ui.weak(crate::gui::i18n::tr("The helper checks GitHub when the game starts. If Studio is open, its toolbar shows available updates. Otherwise, the helper waits for the game window before offering to close the game and open Studio."));
    }

    pub(super) fn game_plugins(&self) -> Option<&std::path::Path> {
        self.prefs.plugins.as_deref()
    }

    pub(super) fn new() -> Self {
        let mut view = Self::default();
        if cfg!(all(windows, not(test))) {
            #[cfg(windows)]
            {
                // Only the primary panel calls new(). Other tabs use the inert default.
                view.game_notice = update::GameUpdateNotice::listen();
                let _ = std::thread::Builder::new()
                    .name("update-cleanup".into())
                    .spawn(update::cleanup_after_restart);
            }
            view.load_preferences(location().as_deref());
            view.read_game_check();
        }
        view
    }

    fn load_preferences(&mut self, path: Option<&Path>) {
        let read = || -> anyhow::Result<Preferences> {
            let path = path.ok_or_else(|| anyhow::anyhow!("Settings folder unavailable"))?;
            match std::fs::read(path) {
                Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
                // Only discover a recorder for a new profile. A saved viewer-only
                // choice, or a file we cannot read, must not select another game.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Preferences {
                    plugins: recording_folder::game_plugins().and_then(|p| plugin_folder(p).ok()),
                    ..Preferences::default()
                }),
                Err(e) => Err(e.into()),
            }
        };
        match read() {
            Ok(prefs) => self.prefs = prefs,
            Err(e) => self.load_error = Some(format!("updates.json · {e}")),
        }
    }

    fn settings_warning(&self) -> Option<String> {
        self.load_error.as_ref().map(|reason| format!("{} {reason}",
            i18n::tr("Could not read update settings. Studio startup checks are off.")))
    }

    pub(super) fn on_launch(&mut self, ctx: &egui::Context, from_game: Option<PathBuf>) {
        if !cfg!(windows) {
            return;
        }
        if let Some(dir) = from_game {
            // A handoff can only request a review. Never start an installation
            // from command-line arguments or override a disabled checkbox.
            match plugin_folder(dir) {
                Ok(path) => {
                    self.prefs.plugins = Some(path);
                    self.check(ctx, true);
                }
                Err(e) => {
                    self.open = true;
                    self.error = format!("Choose the game's plugins folder to continue. {e}");
                }
            }
        } else if self.prefs.startup {
            self.check(ctx, false);
        }
    }
    fn save(prefs: &Preferences) -> Result<(), String> {
        if cfg!(test) {
            return Ok(());
        }
        let result = (|| -> anyhow::Result<()> {
            let p = location().ok_or_else(|| anyhow::anyhow!("Settings folder unavailable"))?;
            preferences::write_json(&p, &serde_json::to_vec_pretty(prefs)?)
        })();
        result.map_err(|e| format!("Could not save update settings. {e}"))
    }
    fn record_edit(&mut self, before: Preferences) {
        if self.prefs == before {
            return;
        }
        match Self::save(&self.prefs) {
            Ok(()) => {
                self.config_error.clear();
                self.load_error = None;
                self.undo.push_back(Change(Edit::Options { before, after: self.prefs.clone() }));
            }
            Err(reason) => {
                self.config_error = reason;
                self.prefs = before;
            }
        }
    }
    pub(super) fn take_undo(&mut self) -> Option<Change> {
        self.undo.pop_front()
    }
    pub(super) fn undo(&mut self, ctx: &egui::Context, change: Change) -> Result<(), String> {
        if self.working || self.done.is_some() {
            return Err("Update settings cannot change during installation or before restart.".into());
        }
        let stale = "Update settings have changed since this edit.";
        match change.0 {
            Edit::GameCheck { before } => {
                if self.game_check == before {
                    return Err(stale.into());
                }
                if cfg!(test) {
                    self.game_check = before;
                    return Ok(());
                }
                let path = game_check_path().ok_or("Game update settings folder unavailable.")?;
                if check_marker(&path).map_err(|e| e.to_string())? != self.game_check {
                    return Err(stale.into());
                }
                set_marker(&path, before).map_err(|e| format!("Cannot restore game update checks. {e}"))?;
                self.game_check = before;
                self.game_check_error.clear();
                self.register_studio(&path);
            }
            Edit::Options { before, after } => {
                if self.prefs != after {
                    return Err(stale.into());
                }
                if !cfg!(test) {
                    let current = location().and_then(|p| std::fs::read(p).ok())
                        .and_then(|data| serde_json::from_slice::<Preferences>(&data).ok());
                    if current.as_ref() != Some(&after) {
                        return Err(stale.into());
                    }
                }
                let target_changed = before.plugins != after.plugins
                    || before.update_plugins != after.update_plugins;
                if target_changed && let Some(folder) = &before.plugins
                    && (before.update_plugins || before.plugins != after.plugins)
                {
                    update::plugin_pair(folder)
                        .map_err(|e| format!("Cannot restore the previous game plugins folder. {e}"))?;
                }
                Self::save(&before)?;
                self.prefs = before;
                self.config_error.clear();
                if target_changed {
                    // An in-flight comparison was built for a different folder.
                    // Drop its receiver so a late reply cannot restore that plan.
                    self.rx = None;
                    self.plan = None;
                    self.installer = None;
                    self.note.clear();
                    self.error.clear();
                    if self.open && !cfg!(test) {
                        self.check(ctx, true);
                    }
                }
            }
        }
        ctx.request_repaint();
        Ok(())
    }
    fn begin_check(&mut self, manual: bool) -> Option<mpsc::Sender<Event>> {
        if !cfg!(any(windows, test)) {
            return None;
        }
        if manual {
            // First show the failed check. Only an explicit retry inside the
            // window should replace its diagnostic with a new request.
            let review_failure = self.startup_status() == Some(StartupStatus::Failed);
            self.game_update_pending = false;
            // Reopening the restart prompt must not register the old executable
            // in place of the updated Studio.
            if self.done.is_none() && !self.working {
                self.read_game_check();
            }
            self.open = true;
            self.automatic = false;
            if review_failure {
                return None;
            }
        }
        if self.rx.is_some() || self.done.is_some() {
            return None;
        }
        self.automatic = !manual;
        self.plan = None;
        self.installer = None;
        self.error.clear();
        self.note = "Checking the latest stable GitHub release…".into();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        Some(tx)
    }
    pub(super) fn check(&mut self, ctx: &egui::Context, manual: bool) {
        let Some(tx) = self.begin_check(manual) else { return };
        let plugins = self.prefs.update_target();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = (|| -> anyhow::Result<Event> {
                let release = match update::available(&Online)? {
                    InstalledUpdate::Current => return Ok(Event::Current),
                    InstalledUpdate::Installer(setup) => return Ok(Event::OfferSetup(setup)),
                    InstalledUpdate::Patch(archive) => archive,
                };
                let _ = tx.send(Event::Progress(
                    "Comparing installed files on this computer…".into(),
                ));
                ctx.request_repaint();
                let plan = Plan::make(
                    release,
                    Install {
                        studio: std::env::current_exe()?,
                        plugins,
                    },
                )?;
                Ok(Event::Checked(Ok(plan)))
            })();
            let _ = tx.send(result.unwrap_or_else(|e| Event::Checked(Err(format!("{e:#}")))));
            ctx.request_repaint();
        });
    }
    fn install(&mut self, ctx: &egui::Context) {
        if self.plan.is_none() && self.installer.is_none() {
            return;
        }
        let plan = self.plan.clone();
        let installer = self.installer.clone();
        self.working = true;
        self.error.clear();
        self.note = "Preparing download…".into();
        self.cancel = Default::default();
        let cancel = self.cancel.clone();
        let keep_backups = self.prefs.keep_backups;
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let progress = |s| {
                let _ = tx.send(Event::Progress(s));
                ctx.request_repaint();
            };
            let event = if let Some(setup) = installer {
                Event::Downloaded(setup.download(&Online, &cancel, progress)
                    .map_err(|e| format!("{e:#}")))
            } else if let Some(plan) = plan {
                Event::Installed(plan.apply_with_backups(&Online, &cancel, keep_backups, progress)
                    .map_err(|e| format!("{e:#}")))
            } else {
                return;
            };
            let _ = tx.send(event);
            ctx.request_repaint()
        });
    }
    #[cfg(any(windows, test))]
    fn notice_game_update(&mut self) {
        // A helper signal is only a hint. It carries no trusted release or path
        // and must never start a check or interrupt playback or an update.
        if self.game_check && !self.reviewing_update() && !self.setup_started && self.rx.is_none() {
            self.game_update_pending = true;
        }
    }

    pub(super) fn poll(&mut self) {
        #[cfg(windows)]
        if self.game_notice.take() {
            self.notice_game_update();
        }
        while let Some(rx) = &self.rx {
            let ev = match rx.try_recv() {
                Ok(e) => e,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(_) => {
                    self.error = "The update worker stopped. Check the installed files.".into();
                    self.note.clear();
                    self.rx = None;
                    self.working = false;
                    break;
                }
            };
            match ev {
                Event::Progress(note) => self.note = note,
                Event::Current => {
                    self.rx = None;
                    self.note = format!("Studio {PRODUCT} is up to date. Run Setup to repair this installation.");
                }
                Event::OfferSetup(setup) => {
                    self.rx = None;
                    self.note.clear();
                    self.installer = Some(setup);
                    self.open = true;
                }
                Event::Downloaded(result) => {
                    self.rx = None;
                    self.working = false;
                    self.note.clear();
                    match result {
                        Ok(_) if self.cancel.load(Ordering::Relaxed) => {
                            self.note = "Setup cancelled. Nothing was installed.".into();
                        }
                        Ok(ready) => self.ready = Some(ready),
                        Err(e) => self.error = e,
                    }
                }
                Event::Checked(res) => {
                    self.rx = None;
                    self.note.clear();
                    match res {
                        Ok(plan) => {
                            if plan.changes.is_empty() && plan.obsolete_helpers.is_empty() {
                                self.note = format!(
                                    "Studio {} and the selected packs and plugins are up to date.",
                                    PRODUCT
                                )
                            } else {
                                if self.automatic {
                                    self.open = true
                                }
                                self.plan = Some(plan)
                            }
                        }
                        Err(e) => self.error = e,
                    }
                }
                Event::Installed(result) => {
                    self.rx = None;
                    self.working = false;
                    self.note.clear();
                    match result {
                        Ok(done) => {
                            // A failed or declined installation never changes the shortcut.
                            #[cfg(windows)]
                            if !cfg!(test) && let Some(path) = &done.restart {
                                if let Err(e) = super::shortcut::refresh(path) {
                                    self.config_error = format!("Update installed. {e}");
                                }
                                if self.game_check && let Some(marker) = game_check_path()
                                    && let Err(e) = update::remember_studio(&marker, Some(path))
                                {
                                    self.game_check_error = format!("Open the updated Studio to register it. {e}");
                                }
                            }
                            self.reopen_recording = true;
                            self.done = Some(done);
                            self.plan = None
                        }
                        Err(e) => self.error = e,
                    }
                }
            }
        }
    }
    fn startup_status(&self) -> Option<StartupStatus> {
        if self.visible() {
            None
        } else if self.load_error.is_some() {
            Some(StartupStatus::Failed)
        } else if self.automatic && self.rx.is_some() {
            Some(StartupStatus::Checking)
        } else if self.automatic && !self.error.is_empty() {
            Some(StartupStatus::Failed)
        } else if self.game_update_pending {
            Some(StartupStatus::GameUpdate)
        } else if self.automatic && !self.note.is_empty() {
            Some(StartupStatus::Current)
        } else {
            None
        }
    }

    pub(super) fn toolbar_button(&self, ui: &mut egui::Ui, compact: bool) -> bool {
        use super::i18n::tr;
        let Some(status) = self.startup_status() else {
            // In a compact toolbar the regular command lives in More.
            return !compact && ui.button(tr("Check for updates"))
                .on_hover_text(tr("Check GitHub releases and configure startup checks."))
                .clicked();
        };
        let warning = self.settings_warning();
        let (mark, detail) = match status {
            StartupStatus::Checking => ("…", tr(&self.note)),
            StartupStatus::Current => ("✓", tr(&self.note)),
            StartupStatus::GameUpdate => ("↑", tr("The game helper found a newer release. Check for updates to review it.")),
            StartupStatus::Failed => ("!", warning.as_deref().unwrap_or_else(|| tr(&self.error))),
        };
        let title = tr("Studio updates");
        let mut label = egui::RichText::new(if compact { mark.to_owned() } else { format!("{title}  {mark}") });
        if status == StartupStatus::Failed {
            label = label.strong().color(ui.visuals().warn_fg_color);
        }
        ui.button(label).on_hover_text(format!("{title}\n{detail}")).clicked()
    }

    pub(super) fn visible(&self) -> bool {
        self.open || self.working
    }
    #[cfg(any(windows, test))]
    pub(super) fn reviewing_update(&self) -> bool {
        // Keep the old executable from offering to install its own shortcut
        // after an update, without capturing keys once the window closes.
        self.visible() || self.done.is_some()
    }
    pub(super) fn working(&self) -> bool {
        self.working
    }
    pub(super) fn setup_started(&self) -> bool {
        self.setup_started
    }
    // Always pass one positional path or the explicit opt-out. A relative
    // filename could otherwise be read as a command or switch by Studio.
    fn restart_command(&self, current: Option<&Path>) -> std::io::Result<std::process::Command> {
        let exe = match self.done.as_ref().and_then(|done| done.restart.clone()) {
            Some(path) => path,
            None => std::env::current_exe()?,
        };
        let mut command = std::process::Command::new(exe);
        if let Some(file) = current.filter(|_| self.reopen_recording) {
            command.arg(std::path::absolute(file)?);
        } else {
            command.arg("--no-reopen");
        }
        Ok(command)
    }

    // Setup owns the game location and installation. A game with only
    // castle.exe is a valid first install and needs no updater target.
    fn game_options(&mut self, ui: &mut egui::Ui) -> bool {
        use super::i18n::tr;
        ui.strong(tr("Game plugins"));
        let Some(folder) = self.prefs.plugins.as_deref() else {
            ui.label(tr(RECORDER_SETUP));
            ui.hyperlink_to(tr("Get Windows Setup"), "https://github.com/JunkSphere/castle-telemetry/releases/latest");
            return false;
        };
        ui.label(folder.parent().unwrap_or(folder).display().to_string());
        let before = self.prefs.update_plugins;
        ui.add_enabled_ui(self.rx.is_none(), |ui| {
            defaults::checkbox(ui, &mut self.prefs.update_plugins, Preferences::default().update_plugins,
                tr("Update game plugins"));
        });
        if self.installer.is_none() && self.prefs.update_plugins {
            ui.weak(tr("Includes the recorder DLL and helper in this folder. Close Castle Crashers before installing. Your INI, loader and other plugins stay in place."));
        } else if self.prefs.update_plugins {
            ui.weak(tr("Setup updates the recorder and helper in this game folder. It keeps your INI, loader and other plugins."));
        } else if self.installer.is_some() {
            ui.weak(tr("Only the Studio folder will be updated. The installed game plugins stay as they are. Studio remembers your folder and the startup check is unchanged."));
        }
        before != self.prefs.update_plugins
    }

    fn setup_backups(ui: &mut egui::Ui) {
        use super::i18n::tr;
        ui.separator();
        ui.strong(tr("What will change"));
        ui.label(tr("When replacing an older recorder, Setup temporarily renames its DLL. If setup fails, it restores the DLL. After success it deletes the old DLL. Recordings and custom packs stay in place."));
        ui.label(tr("During a new installation or when adding the recorder, Studio keeps a copy of its settings in memory until it finishes applying your choices."));
    }

    fn details(&mut self, ui: &mut egui::Ui) -> bool {
        use super::i18n::tr;
        if let Some(done) = &self.done {
            ui.heading(crate::gui::i18n::tr("Update installed"));
            ui.label(
                crate::gui::i18n::tr("The files have been verified. Restart Studio to reload the packs and program."),
            );
            for path in &done.backups {
                ui.label(format!("Backup folder  {}", path.display()));
            }
            for path in &done.leftovers {
                ui.label(format!(
                    "Could not remove temporary file  {}",
                    path.display()
                ));
            }
            return false;
        }
        if let Some(setup) = &self.installer {
            ui.heading(format!("Castle Telemetry {PRODUCT} to {}", setup.version()));
            ui.strong(format!("Windows installer · {} MB", setup.size().div_ceil(1_000_000)));
            if setup.resets_preferences() {
                ui.colored_label(ui.visuals().warn_fg_color, crate::gui::i18n::tr("Fresh start · Installation resets all user settings"));
                ui.label(crate::gui::i18n::tr("Choose your language, folders and preferences again in Setup. Installing replaces previous Studio settings, shortcuts and recorder preferences. Recordings and custom packs stay in place."));
            }
            ui.label(crate::gui::i18n::tr("Close Castle Crashers first. Studio checks the installer’s size and SHA-256 against the official GitHub release. It closes only after Setup starts."));
            ui.label(crate::gui::i18n::tr("Review the choices in Setup before installing. You can cancel there and keep your current version."));
            Self::setup_backups(ui);
            if let Ok(path) = Setup::location() {
                ui.separator();
                ui.strong(crate::gui::i18n::tr("Saved installer"));
                ui.label(path.display().to_string());
                ui.weak(crate::gui::i18n::tr("Run this file again to repair the installation. The next verified installer replaces this copy."));
            }
            if !setup.resets_preferences() && self.prefs.plugins.is_some() {
                ui.separator();
                let before = self.prefs.clone();
                self.game_options(ui);
                self.record_edit(before);
            }
            return false;
        }
        if let Some(plan) = &self.plan {
            ui.strong(format!("Castle Telemetry {PRODUCT} → {}", plan.release.version));
            ui.label(format!(
                "{}  {} · {:.1} MB",
                tr("Files to update"),
                plan.changes.len() + plan.obsolete_helpers.len(),
                plan.download_bytes() as f64 / 1e6
            ));
        } else {
            ui.strong(format!("Castle Telemetry {PRODUCT}"));
        }
        ui.add_space(3.);
        let before = self.prefs.clone();
        defaults::checkbox(ui, &mut self.prefs.startup, Preferences::default().startup,
            crate::gui::i18n::tr("Check when Studio starts and ask before updating"));
        ui.label(crate::gui::i18n::tr("Studio checks public releases on GitHub. The check sends no recordings, player names, local paths or settings. Only release information is fetched before you approve."));
        // Adding the recorder is a separate operation. Do not offer Setup
        // alongside a viewer-only update awaiting approval.
        let check = if self.prefs.plugins.is_some() || self.plan.is_none() {
            ui.separator();
            if self.prefs.plugins.is_some() {
                self.game_startup_option(ui);
                ui.separator();
            }
            self.game_options(ui) && self.plan.is_some()
        } else {
            false
        };
        if check {
            self.plan = None;
        }
        ui.separator();
        ui.label(tr("After approval, Studio downloads the changed files and new official packs and checks their SHA-256 hashes. If partial downloads are unavailable it may fetch the entire ZIP."));
        if let Some(plan) = &self.plan {
            ui.weak(format!("ZIP · {:.1} MB", plan.release.zip_size as f64 / 1e6));
        } else {
            self.record_edit(before);
            return check;
        }
        ui.separator();
        ui.strong(crate::gui::i18n::tr("What will change"));
        ui.add_enabled_ui(!self.working, |ui| {
            defaults::checkbox(ui, &mut self.prefs.keep_backups, Preferences::default().keep_backups,
                crate::gui::i18n::tr("Keep backups after updating"));
        });
        self.record_edit(before);
        ui.label(crate::gui::i18n::tr("Studio backs up only the files it replaces below, such as Studio, notices, official packs, the recorder DLL and the helper."));
        if self.prefs.keep_backups {
            ui.weak(crate::gui::i18n::tr("Previous versions of replaced files stay in telemetry-update-backups for manual recovery."));
        } else {
            ui.weak(crate::gui::i18n::tr("If the update fails, Studio restores those files. After success, it removes the temporary backups and keeps any earlier backups."));
        }
        ui.label(crate::gui::i18n::tr("Your recordings, custom packs and game data stay in place. Studio needs write access and never asks for administrator rights."));
        if let Some(plan) = &self.plan {
            ui.separator();
            ui.strong(crate::gui::i18n::tr("Files to update"));
            for (path, _) in &plan.obsolete_helpers {
                ui.strong(crate::gui::i18n::tr("Remove obsolete helper after a successful update"));
                ui.label(path.display().to_string());
            }
            for c in &plan.changes {
                let verb = tr(if c.old.is_some() { "Replace" } else { "Add" });
                ui.strong(format!("{verb}  {}", c.entry.title()));
                if let Some(old) = &c.old
                    && old != &c.new
                {
                    ui.label(format!("{}  {}", tr("From"), old.display()));
                }
                ui.label(format!("{}  {}", tr("To"), c.new.display()));
                ui.add_space(3.);
            }
        }
        check
    }

    fn footer(&mut self, ui: &mut egui::Ui, busy: bool, current: Option<&Path>) -> Option<Action> {
        let mut action = None;
        if self.done.is_some() {
            if ui
                .add_enabled(!busy, egui::Button::new(crate::gui::i18n::tr("Restart Studio")).selected(true))
                .clicked()
            {
                action = Some(Action::Restart);
            }
            if let Some(path) = current {
                ui.checkbox(&mut self.reopen_recording, crate::gui::i18n::tr("Reopen current recording"))
                    .on_hover_text(path.display().to_string());
            }
        } else if self.working {
            if !self.note.starts_with("Installing") {
                if self.cancel.load(Ordering::Relaxed) {
                    ui.label(crate::gui::i18n::tr("Cancelling download…"));
                } else if ui.button(crate::gui::i18n::tr("Cancel download")).clicked() {
                    self.cancel.store(true, Ordering::Relaxed);
                }
            }
        } else {
            let can_check = self.rx.is_none();
            let has_plan = self.plan.is_some() || self.installer.is_some();
            let install = if self.installer.is_some() { "Download and run Setup" } else { "Download and install" };
            let narrow = has_plan && ui.available_width() < 440.;
            let other = |ui: &mut egui::Ui| {
                let check = ui
                    .add_enabled(can_check, egui::Button::new(crate::gui::i18n::tr("Check for updates")))
                    .clicked();
                ui.hyperlink_to(
                    crate::gui::i18n::tr("Release notes"),
                    "https://github.com/JunkSphere/castle-telemetry/releases/latest",
                );
                check
            };
            if narrow && ui.horizontal(other).inner {
                action = Some(Action::Check);
            }
            ui.horizontal(|ui| {
                if has_plan
                    && ui
                        .add_enabled(
                            !busy && can_check,
                            egui::Button::new(crate::gui::i18n::tr(install)).selected(true),
                        )
                        .clicked()
                {
                    action = Some(Action::Install);
                }
                if ui
                    .button(crate::gui::i18n::tr(if has_plan { "Not now" } else { "Close" }))
                    .clicked()
                {
                    action = Some(Action::Later);
                }
                if !narrow && other(ui) {
                    action = Some(Action::Check);
                }
            });
        }
        if !self.note.is_empty() {
            ui.horizontal(|ui| {
                if self.rx.is_some() {
                    ui.spinner();
                }
                let note = crate::gui::i18n::tr(&self.note);
                ui.add(egui::Label::new(note).truncate())
                    .on_hover_text(note);
            });
        }
        if busy && !self.working {
            ui.label(crate::gui::i18n::tr("Pause playback and finish any file operations to update."));
        }
        let warning = self.settings_warning();
        for issue in [&self.error, &self.config_error].into_iter().chain(warning.as_ref()) {
            if !issue.is_empty() {
                let issue = i18n::tr(issue);
                let warning = egui::RichText::new(issue).color(ui.visuals().warn_fg_color);
                ui.add(egui::Label::new(warning).truncate())
                    .on_hover_text(issue);
            }
        }
        action
    }

    pub(super) fn show(&mut self, ctx: &egui::Context, busy: bool, current: Option<&Path>) {
        if let Some(ready) = self.ready.take() {
            if busy {
                self.error = "Finish the current operation and choose Setup again to use the verified download.".into();
            } else {
                match ready.launch(self.prefs.update_plugins) {
                    Ok(()) => {
                        self.setup_started = true;
                        self.open = false;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        return;
                    }
                    Err(e) => self.error = format!("{e:#}"),
                }
            }
        }
        if !self.open {
            return;
        }
        if self.working && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose)
        }
        let mut open = true;
        let mut action = None;
        let bounds = ctx.content_rect();
        let size = egui::vec2(600., (bounds.height() * 0.86).min(608.)).min(bounds.size());
        let window = egui::Window::new(crate::gui::i18n::tr("Studio updates"))
            .collapsible(false)
            .resizable(true)
            .open(&mut open)
            .default_pos(bounds.center() - size * 0.5)
            .default_size(size)
            .min_size(egui::vec2(336., 192.).min(bounds.size()));
        window.show(ctx, |ui| {
            // Reserve the actions first, including their actual row heights.
            // Only the remaining area scrolls, even with hundreds of changes.
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                egui::Frame::NONE
                    .fill(ui.visuals().faint_bg_color)
                    .inner_margin(6)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        action = self.footer(ui, busy, current);
                    });
                ui.separator();
                ui.vertical(|ui| {
                    egui::ScrollArea::vertical()
                        .id_salt(("update-details", self.done.is_some(), self.plan.is_some()))
                        .auto_shrink([false, false])
                        .min_scrolled_height(0.)
                        .show(ui, |ui| {
                            if self.details(ui) {
                                action = Some(Action::Check);
                            }
                        });
                });
            });
        });
        match action {
            Some(Action::Check) => self.check(ctx, true),
            Some(Action::Install) => self.install(ctx),
            Some(Action::Restart) => match self
                .restart_command(current)
                .and_then(|mut cmd| cmd.spawn())
            {
                Ok(_) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Err(e) => self.error = format!("Start Studio manually. {e}"),
            },
            Some(Action::Later) => open = false,
            None => {}
        }
        if !self.working && !open {
            self.open = false;
            self.automatic = false;
        }
    }
}
#[cfg(test)]
impl Panel {
    pub(super) fn preview(&mut self) {
        self.open = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(windows))]
    #[test]
    fn viewer_skips_automatic_updates_and_game_handoffs() {
        let ctx = egui::Context::default();
        let mut panel = Panel::new();
        panel.prefs.startup = true;
        panel.on_launch(&ctx, None);
        panel.on_launch(&ctx, Some(PathBuf::from("plugins")));
        assert!(panel.rx.is_none() && !panel.visible());
        assert!(panel.game_plugins().is_none());
    }

    #[test]
    fn unreadable_settings_warn_without_enabling_either_startup_check() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("updates.json");
        std::fs::write(&path, r#"{"startup":true}"#).unwrap();
        let mut saved = Panel::default();
        saved.load_preferences(Some(&path));
        assert!(saved.prefs.startup && saved.load_error.is_none());
        assert!(saved.game_plugins().is_none());

        std::fs::write(&path, r#"{"startup":true,"plugins":"#).unwrap();
        for source in [Some(path.as_path()), Some(tmp.path()), None] {
            let mut panel = Panel::default();
            panel.load_preferences(source);
            panel.on_launch(&egui::Context::default(), None);
            assert!(!panel.prefs.startup && !panel.game_check && panel.rx.is_none());
            assert_eq!(panel.startup_status(), Some(StartupStatus::Failed));
            assert!(panel.settings_warning().unwrap().contains("updates.json"));
            assert!(panel.begin_check(true).is_none() && panel.visible());
            let before = panel.prefs.clone();
            panel.prefs.startup = true;
            panel.record_edit(before);
            assert!(panel.settings_warning().is_none());
        }
    }

    #[test]
    fn startup_failures_survive_opening_the_window_until_retry() {
        for disconnect in [false, true] {
            let mut panel = Panel::default();
            let tx = panel.begin_check(false).unwrap();
            tx.send(Event::Progress("Comparing installed files on this computer…".into())).unwrap();
            panel.poll();
            assert_eq!(panel.startup_status(), Some(StartupStatus::Checking));
            if !disconnect {
                tx.send(Event::Checked(Err("GitHub returned HTTP 503.".into()))).unwrap();
            }
            drop(tx);
            panel.poll();
            assert!(!panel.visible() && panel.rx.is_none() && panel.note.is_empty());
            assert_eq!(panel.startup_status(), Some(StartupStatus::Failed));
            let reason = panel.error.clone();
            assert!(reason.contains(if disconnect { "worker stopped" } else { "503" }));
            assert!(panel.begin_check(true).is_none());
            assert!(panel.visible() && panel.rx.is_none());
            assert_eq!(panel.error, reason);
            let retry = panel.begin_check(true).unwrap();
            assert!(panel.error.is_empty());
            retry.send(Event::Checked(Ok(studio_patch()))).unwrap();
            panel.poll();
            assert!(panel.visible() && panel.plan.is_some() && !panel.working());
        }
    }

    #[test]
    fn game_update_is_only_a_toolbar_hint_until_the_user_checks() {
        let mut panel = Panel::new();
        panel.notice_game_update();
        assert_eq!(panel.startup_status(), None);

        panel.game_check = true;
        let before = panel.prefs.clone();
        for _ in 0..2 {
            panel.notice_game_update();
            panel.poll();
            assert_eq!(panel.startup_status(), Some(StartupStatus::GameUpdate));
            assert!(!panel.visible() && panel.rx.is_none() && panel.plan.is_none());
            assert!(panel.game_check && panel.take_undo().is_none());
            assert_eq!(panel.prefs, before);
        }
        for compact in [false, true] {
            let mut out = egui::Context::default().run_ui(egui::RawInput::default(), |ui| {
                assert!(!panel.toolbar_button(ui, compact));
            });
            out.textures_delta.clear();
            let expected = if compact { "↑" } else { "Studio updates  ↑" };
            assert!(out.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Text(t) if t.galley.text() == expected)));
        }
        let tx = panel.begin_check(true).unwrap();
        assert!(panel.visible() && !panel.game_update_pending);
        panel.notice_game_update();
        tx.send(Event::Current).unwrap();
        panel.poll();
        panel.open = false;
        assert_eq!(panel.startup_status(), None);
    }

    #[test]
    fn game_notice_replaces_an_old_success_but_preserves_check_progress_and_errors() {
        let mut panel = Panel { game_check: true, ..Default::default() };
        let tx = panel.begin_check(false).unwrap();
        panel.notice_game_update();
        assert_eq!(panel.startup_status(), Some(StartupStatus::Checking));
        tx.send(Event::Current).unwrap();
        panel.poll();
        assert_eq!(panel.startup_status(), Some(StartupStatus::Current));
        panel.notice_game_update();
        assert_eq!(panel.startup_status(), Some(StartupStatus::GameUpdate));

        let mut panel = Panel { game_check: true, ..Default::default() };
        let tx = panel.begin_check(false).unwrap();
        tx.send(Event::Checked(Err("Offline".into()))).unwrap();
        panel.poll();
        panel.notice_game_update();
        assert_eq!(panel.startup_status(), Some(StartupStatus::Failed));
        assert!(panel.begin_check(true).is_none());
        assert!(panel.visible() && panel.rx.is_none());
        assert_eq!(panel.error, "Offline");
    }

    #[test]
    fn startup_status_is_quiet_when_current_and_opens_an_available_patch_for_review() {
        let mut empty = studio_patch();
        empty.changes.clear();
        for current in [Event::Current, Event::Checked(Ok(empty))] {
            let mut panel = Panel::default();
            assert_eq!(panel.startup_status(), None);
            let tx = panel.begin_check(false).unwrap();
            tx.send(current).unwrap();
            panel.poll();
            assert!(!panel.visible() && panel.note.contains("up to date"));
            assert_eq!(panel.startup_status(), Some(StartupStatus::Current));
            assert!(panel.begin_check(true).is_some() && panel.visible());
        }
        let mut panel = Panel::default();
        let tx = panel.begin_check(false).unwrap();
        tx.send(Event::Checked(Ok(studio_patch()))).unwrap();
        panel.poll();
        assert!(panel.visible() && panel.plan.is_some() && !panel.working());
        assert_eq!(panel.startup_status(), None);
    }

    #[test]
    fn only_edits_enter_history_and_undo_does_not_record_itself() {
        let ctx = egui::Context::default();
        let mut panel = Panel::new();
        panel.preview();
        let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| panel.show(ui.ctx(), false, None));
        frame.textures_delta.clear();
        assert!(panel.take_undo().is_none());
        let original = panel.prefs.clone();
        panel.prefs.startup = true;
        panel.record_edit(original.clone());
        let startup = panel.prefs.clone();
        panel.prefs.keep_backups = true;
        panel.record_edit(startup.clone());
        let first = panel.take_undo().unwrap();
        let second = panel.take_undo().unwrap();
        assert!(panel.undo(&ctx, first.clone()).is_err());
        panel.undo(&ctx, second).unwrap();
        assert_eq!(panel.prefs, startup);
        panel.undo(&ctx, first).unwrap();
        assert_eq!(panel.prefs, original);
        assert!(panel.take_undo().is_none());
        panel.game_check = true;
        let game = Change(Edit::GameCheck { before: false });
        panel.undo(&ctx, game.clone()).unwrap();
        assert!(!panel.game_check);
        assert!(panel.undo(&ctx, game).is_err());
    }

    #[test]
    fn undo_drops_comparisons_for_the_wrong_target_and_checks_the_previous_folder() {
        let ctx = egui::Context::default();
        let mut panel = Panel::default();
        let original = panel.prefs.clone();
        panel.prefs.update_plugins = false;
        panel.record_edit(original.clone());
        let edit = panel.take_undo().unwrap();
        let (tx, rx) = mpsc::channel();
        panel.rx = Some(rx);
        panel.working = true;
        assert!(panel.undo(&ctx, edit.clone()).is_err());
        panel.working = false;
        panel.undo(&ctx, edit).unwrap();
        assert!(tx.send(Event::Progress("Stale results".into())).is_err());
        assert_eq!(panel.prefs, original);
        let tmp = tempfile::tempdir().unwrap();
        let before = Preferences { plugins: Some(tmp.path().join("plugins")), ..original };
        panel.record_edit(before);
        let folder = panel.take_undo().unwrap();
        assert!(panel.undo(&ctx, folder).is_err());
        assert!(panel.game_plugins().is_none());
    }

    #[test]
    fn stopped_worker_clears_stale_progress_and_releases_controls() {
        let (tx, rx) = mpsc::channel();
        let mut panel = Panel {
            rx: Some(rx),
            working: true,
            note: "Preparing download…".into(),
            ..Default::default()
        };
        drop(tx);
        panel.poll();
        assert!(panel.rx.is_none() && !panel.working && panel.note.is_empty());
        assert!(!panel.error.is_empty());
    }

    #[test]
    fn restart_reopens_a_single_file_by_default_and_can_opt_out() {
        let (tx, rx) = mpsc::channel();
        let mut panel = Panel {
            rx: Some(rx),
            ..Default::default()
        };
        let exe = PathBuf::from("Studio update.exe");
        tx.send(Event::Installed(Ok(Applied {
            restart: Some(exe.clone()),
            backups: vec![],
            leftovers: vec![],
        })))
        .unwrap();
        panel.poll();
        assert!(panel.reopen_recording);
        assert!(panel.reviewing_update());
        assert!(!panel.visible());
        panel.check(&egui::Context::default(), true);
        assert!(panel.visible() && panel.rx.is_none());
        let file = Path::new("local recordings").join("one session.cctlog");
        let cmd = panel.restart_command(Some(&file)).unwrap();
        assert_eq!(cmd.get_program(), exe.as_os_str());
        assert_eq!(
            cmd.get_args().collect::<Vec<_>>(),
            [std::path::absolute(&file).unwrap().as_os_str()]
        );
        for (reopen, path) in [(false, Some(file.as_path())), (true, None)] {
            panel.reopen_recording = reopen;
            let cmd = panel.restart_command(path).unwrap();
            assert_eq!(
                cmd.get_args().collect::<Vec<_>>(),
                [std::ffi::OsStr::new("--no-reopen")]
            );
        }
    }

    fn studio_patch() -> Plan {
        let entry = update::Entry {
            kind: update::Kind::Studio,
            name: "castle-telemetry-studio-v1.0.1.exe".into(),
            offset: 0,
            compressed: 12_500_000,
            size: 24_000_000,
            sha256: String::new(),
            pack: None,
        };
        Plan {
            release: update::Release {
                schema: 1,
                version: "1.0.1".into(),
                zip_size: 1_464_000_000,
                zip_sha256: String::new(),
                files: vec![entry.clone()],
            },
            changes: vec![update::Change {
                entry,
                new: "Studio/castle-telemetry-studio.exe".into(),
                old: Some("Studio/castle-telemetry-studio.exe".into()),
                backup_root: "Studio".into(),
            }],
            plugins: None,
            obsolete_helpers: vec![],
            root: "Studio".into(),
        }
    }

    #[test]
    fn patch_review_keeps_setup_separate_and_shows_both_download_sizes() {
        let mut panel = Panel {
            plan: Some(studio_patch()),
            ..Default::default()
        };
        for (game, enabled) in [(false, false), (true, false), (true, true)] {
            panel.prefs.plugins = game.then(|| PathBuf::from("CastleCrashers/plugins"));
            panel.prefs.update_plugins = enabled;
            let mut out = egui::Context::default().run_ui(egui::RawInput::default(), |ui| {
                assert!(!panel.details(ui));
            });
            out.textures_delta.clear();
            let labels = out.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            }).collect::<Vec<_>>().join("\n");
            assert!(labels.contains("12.5 MB") && labels.contains("ZIP · 1464.0 MB"), "{labels}");
            assert!(labels.contains("Keep backups after updating") && labels.contains("SHA-256"), "{labels}");
            assert!(!labels.contains("Setup") && !labels.contains("Only the Studio folder"), "{labels}");
            assert_eq!(labels.contains("Includes the recorder DLL"), enabled, "{labels}");
            assert!(!panel.working && panel.rx.is_none());
        }
    }

    #[test]
    fn update_responses_are_visible_without_scrolling_on_short_screens() {
        let entry = update::Entry {
            kind: update::Kind::Dll,
            name: "test.dll".into(),
            offset: 0,
            compressed: 32,
            size: 64,
            sha256: String::new(),
            pack: None,
        };
        let plan = Plan {
            release: update::Release {
                schema: 1,
                version: "1.2.3".into(),
                zip_size: 256,
                zip_sha256: String::new(),
                files: vec![entry.clone()],
            },
            changes: vec![
                update::Change {
                    entry,
                    new: "Plugin Folder/test.dll".into(),
                    old: Some("Plugin Folder/old.dll".into()),
                    backup_root: PathBuf::new(),
                };
                100
            ],
            plugins: None,
            obsolete_helpers: vec![],
            root: PathBuf::new(),
        };
        for size in [
            egui::vec2(380., 228.),
            egui::vec2(900., 360.),
            egui::vec2(1172., 757.),
        ] {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            let ctx = egui::Context::default();
            let mut panel = Panel {
                open: true,
                plan: Some(plan.clone()),
                ..Default::default()
            };
            let mut render = |pass| {
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        time: Some(pass as f64 * 0.15),
                        ..Default::default()
                    },
                    |ui| panel.show(ui.ctx(), false, None),
                )
            };
            for i in 0..3 {
                render(i).textures_delta.clear();
            }
            let mut out = render(3);
            out.textures_delta.clear();
            for label in [
                "Download and install",
                "Not now",
                "Check for updates",
                "Release notes",
            ] {
                assert!(
                    out.shapes.iter().any(|shape| {
                        let egui::Shape::Text(t) = &shape.shape else {
                            return false;
                        };
                        t.galley.text() == label
                            && screen
                                .intersect(shape.clip_rect)
                                .contains_rect(t.visual_bounding_rect())
                    }),
                    "{label} is clipped at {size:?}"
                );
            }
        }
    }

    #[test]
    fn plugin_updates_start_enabled_and_opt_out_keeps_the_selected_folder() {
        assert!(Preferences::default().update_plugins);
        let mut prefs: Preferences = serde_json::from_str(r#"{"plugins":"game/plugins"}"#).unwrap();
        let folder = PathBuf::from("game/plugins");
        assert_eq!(prefs.update_target().as_ref(), Some(&folder));
        prefs.update_plugins = false;
        let mut restored: Preferences = serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
        assert!(restored.update_target().is_none());
        assert_eq!(restored.plugins.as_ref(), Some(&folder));
        restored.update_plugins = true;
        assert_eq!(restored.update_target(), Some(folder));
    }

    #[test]
    fn clean_game_needs_setup_and_viewer_updates_do_not_create_game_files() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        std::fs::write(game.join("castle.exe"), []).unwrap();
        assert!(plugin_folder(game.to_owned()).is_err());
        let ctx = egui::Context::default();
        for enabled in [false, true] {
            let mut panel = Panel::default();
            panel.prefs.update_plugins = enabled;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                assert!(!panel.details(ui));
            });
            out.textures_delta.clear();
            let mut labels = String::new();
            for shape in &out.shapes {
                if let egui::Shape::Text(t) = &shape.shape {
                    labels.push_str(t.galley.text());
                }
            }
            assert!(labels.contains("castle.exe") && labels.contains("dinput8.dll"), "{labels}");
            assert!(!labels.contains("No game folder found"));
            assert!(labels.contains("downloads the changed files") && labels.contains("SHA-256"), "{labels}");
            assert!(!labels.contains("temporarily renames its DLL") && !labels.contains("settings in memory"), "{labels}");
            assert!(!labels.contains("Keep backups after updating"));
            assert!(panel.prefs.update_target().is_none());
        }
        assert!(!game.join("plugins").exists() && !game.join("dinput8.dll").exists());
    }

    #[test]
    fn game_handoff_accepts_game_or_plugins_but_requires_a_matching_pair() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("plugins");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(tmp.path().join("castle.exe"), []).unwrap();
        std::fs::write(dir.join("castle-telemetry-v0.7.7.dll"), []).unwrap();
        assert!(plugin_folder(dir.clone()).is_err());
        std::fs::write(dir.join("castle-telemetry-art-v0.7.7.exe"), []).unwrap();
        assert_eq!(plugin_folder(tmp.path().to_owned()).unwrap(), dir);
        assert_eq!(plugin_folder(dir.clone()).unwrap(), dir);
    }

    #[test]
    fn retaining_backups_is_opt_in_for_new_and_existing_settings() {
        assert!(!Preferences::default().keep_backups);
        let mut previous: Preferences = serde_json::from_str(r#"{"startup":true}"#).unwrap();
        assert!(previous.startup && !previous.keep_backups);
        previous.keep_backups = true;
        let saved = serde_json::to_vec(&previous).unwrap();
        assert!(
            serde_json::from_slice::<Preferences>(&saved)
                .unwrap()
                .keep_backups
        );
    }

    #[test]
    fn local_game_check_is_opt_in_reversible_and_separate_from_profiles() {
        let tmp = tempfile::tempdir().unwrap();
        let marker = tmp
            .path()
            .join("CastleTelemetryStudio")
            .join("game-update-check.enabled");
        assert!(!check_marker(&marker).unwrap());
        set_marker(&marker, false).unwrap();
        assert!(!marker.parent().unwrap().exists());
        for enabled in [true, true, false, false] {
            set_marker(&marker, enabled).unwrap();
            assert_eq!(check_marker(&marker).unwrap(), enabled);
        }
        std::fs::create_dir(&marker).unwrap();
        assert!(set_marker(&marker, false).is_err());
        assert!(marker.is_dir());
    }
}
