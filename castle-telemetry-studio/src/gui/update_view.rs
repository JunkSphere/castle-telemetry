use super::*;
use castle_telemetry_studio::update::{self, Applied, Install, Online, PRODUCT, Plan};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Preferences {
    startup: bool,
    keep_backups: bool,
    plugins: Option<PathBuf>,
}
enum Action {
    Check,
    Install,
    Later,
    Restart,
}
enum Event {
    Progress(String),
    Checked(Result<Plan, String>),
    Installed(Result<Applied, String>),
}
#[derive(Default)]
pub(super) struct Panel {
    prefs: Preferences,
    open: bool,
    automatic: bool,
    working: bool,
    note: String,
    error: String,
    config_error: String,
    copied_until: Option<f64>,
    copy_failed: bool,
    game_check: bool,
    game_check_error: String,
    plan: Option<Plan>,
    done: Option<Applied>,
    reopen_recording: bool,
    cancel: Arc<AtomicBool>,
    rx: Option<mpsc::Receiver<Event>>,
}
fn location() -> Option<PathBuf> {
    super::settings_path().map(|p| p.with_file_name("updates.json"))
}
const STEAM_OPTION: &str = "-cct-check-updates";

// Kept outside shared profiles and the game directory. The recorder checks
// this marker before it reads any recording options, including enabled=0.
fn game_check_path() -> Option<PathBuf> {
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    if !base.is_absolute() {
        return None;
    }
    #[cfg(windows)]
    if !matches!(
        base.components().next(),
        Some(std::path::Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_))
    ) {
        return None;
    }
    Some(
        base.join("CastleTelemetryStudio")
            .join("game-update-check.enabled"),
    )
}

fn check_marker(path: &Path) -> std::io::Result<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => Ok(true),
        Ok(_) => Err(std::io::Error::other("Unexpected update setting file type")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn set_game_check(path: &Path, enable: bool) -> std::io::Result<()> {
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

#[cfg(all(windows, not(test)))]
fn copy_launch_option(_: &egui::Context) -> bool {
    use clipboard_win::{Clipboard, Unicode, get, set};
    // Supply the foreground Studio window as the clipboard owner. Verify
    // our own write before releasing the lock, without reading prior content.
    let owner = unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow() };
    if owner.is_null() {
        return false;
    }
    let Ok(_guard) = Clipboard::new_attempts_for(owner, 10) else {
        return false;
    };
    set(Unicode, STEAM_OPTION).is_ok() && get::<String, _>(Unicode).is_ok_and(|s| s == STEAM_OPTION)
}

#[cfg(any(not(windows), test))]
fn copy_launch_option(ctx: &egui::Context) -> bool {
    ctx.copy_text(STEAM_OPTION.to_owned());
    true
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
                }
                Err(e) => {
                    self.game_check_error = format!("Cannot read the game update setting. {e}")
                }
            }
        }
    }

    fn game_startup_option(&mut self, ui: &mut egui::Ui) {
        let path = game_check_path();
        let mut next = self.game_check;
        if ui
            .add_enabled(
                path.is_some(),
                egui::Checkbox::new(&mut next, "Check when Castle Crashers starts"),
            )
            .changed()
            && let Some(p) = &path
        {
            match set_game_check(p, next) {
                Ok(()) => {
                    self.game_check = next;
                    self.game_check_error.clear();
                }
                Err(e) => {
                    self.game_check_error = format!("Cannot save the game update setting. {e}")
                }
            }
        }
        if path.is_none() {
            ui.weak("The local Windows settings folder is unavailable. You can use the Steam option below.");
        }
        if !self.game_check_error.is_empty() {
            ui.colored_label(ui.visuals().warn_fg_color, &self.game_check_error);
        }
        ui.weak("Applies to this Windows account with both game plugins from 0.7.7 or later. The helper checks GitHub in the background and only shows a notice for a newer release. Close the game and use Studio to install it.");
        ui.weak("If you already set -cct-check-updates in Steam, it still enables checks even when this box is unticked.");
        ui.collapsing("Optional Steam launch option", |ui| self.steam_option(ui));
    }

    pub(super) fn game_plugins(&self) -> Option<&std::path::Path> {
        self.prefs.plugins.as_deref()
    }

    fn steam_option(&mut self, ui: &mut egui::Ui) -> egui::Response {
        ui.label("Use this alternative with the 0.7.6 plugins or to enable checks for a particular Steam installation.");
        ui.label("In your Steam Library, right-click Castle Crashers. Open Properties, then find Launch Options under General.");
        let copy = ui
            .horizontal_wrapped(|ui| {
                ui.code(STEAM_OPTION);
                let copy = ui.button("Copy launch option");
                let now = ui.input(|i| i.time);
                if copy.clicked() {
                    self.copy_failed = !copy_launch_option(ui.ctx());
                    self.copied_until = (!self.copy_failed).then_some(now + 2.0);
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_secs(2));
                }
                if self.copied_until.is_some_and(|end| now < end) {
                    ui.strong("Copied");
                }
                copy
            })
            .inner;
        if self.copy_failed {
            ui.colored_label(ui.visuals().warn_fg_color,
                "Could not copy to the Windows clipboard. Try again or select the text and press Ctrl+C.");
            let mut text = STEAM_OPTION;
            ui.add(egui::TextEdit::singleline(&mut text).font(egui::TextStyle::Monospace));
        }
        ui.label("Paste this option after any others, separated by a space. Remove it and untick the game startup check to turn checks off.");
        copy
    }

    pub(super) fn new(ctx: &egui::Context) -> Self {
        let mut view = Self::default();
        if !cfg!(test) {
            #[cfg(windows)]
            let _ = std::thread::Builder::new()
                .name("update-cleanup".into())
                .spawn(update::cleanup_after_restart);
            view.prefs = location()
                .and_then(|p| std::fs::read(p).ok())
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default();
            view.read_game_check();
            if view.prefs.startup {
                view.check(ctx, false)
            }
        }
        view
    }
    fn save(&mut self) {
        if cfg!(test) {
            return;
        }
        let result = (|| -> anyhow::Result<()> {
            let p = location().ok_or_else(|| anyhow::anyhow!("Settings folder unavailable"))?;
            preferences::write_json(&p, &serde_json::to_vec_pretty(&self.prefs)?)
        })();
        self.config_error = result
            .err()
            .map(|e| format!("Could not save update settings. {e}"))
            .unwrap_or_default()
    }
    pub(super) fn check(&mut self, ctx: &egui::Context, manual: bool) {
        if manual {
            self.read_game_check();
            self.open = true;
            self.automatic = false
        }
        if self.rx.is_some() || self.done.is_some() {
            return;
        }
        self.automatic = !manual;
        self.plan = None;
        self.error.clear();
        self.note = "Checking the latest stable GitHub release…".into();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let plugins = self.prefs.plugins.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = (|| -> anyhow::Result<Plan> {
                let release = update::latest(&Online)?;
                let _ = tx.send(Event::Progress(
                    "Comparing installed files on this computer…".into(),
                ));
                ctx.request_repaint();
                Plan::make(
                    release,
                    Install {
                        studio: std::env::current_exe()?,
                        plugins,
                    },
                )
            })()
            .map_err(|e| format!("{e:#}"));
            let _ = tx.send(Event::Checked(result));
            ctx.request_repaint();
        });
    }
    fn install(&mut self, ctx: &egui::Context) {
        let Some(plan) = self.plan.clone() else {
            return;
        };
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
            let result = plan
                .apply_with_backups(&Online, &cancel, keep_backups, |s| {
                    let _ = tx.send(Event::Progress(s));
                    ctx.request_repaint();
                })
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(Event::Installed(result));
            ctx.request_repaint()
        });
    }
    fn poll(&mut self) {
        while let Some(rx) = &self.rx {
            let ev = match rx.try_recv() {
                Ok(e) => e,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(_) => {
                    self.error = "The update worker stopped. Check the installed files.".into();
                    self.rx = None;
                    self.working = false;
                    break;
                }
            };
            match ev {
                Event::Progress(note) => self.note = note,
                Event::Checked(res) => {
                    self.rx = None;
                    self.note.clear();
                    match res {
                        Ok(plan) => {
                            if plan.changes.is_empty() {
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
    pub(super) fn working(&self) -> bool {
        self.working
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

    fn details(&mut self, ui: &mut egui::Ui) -> bool {
        let mut check = false;
        if let Some(done) = &self.done {
            ui.heading("Update installed");
            ui.label(
                "The files have been verified. Restart Studio to reload the packs and program.",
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
        if let Some(plan) = &self.plan {
            ui.strong(format!(
                "Castle Telemetry {PRODUCT} to {}",
                plan.release.version
            ));
            ui.label(format!(
                "{} file changes · {:.1} MB download · up to {:.1} MB",
                plan.changes.len(),
                plan.download_bytes() as f64 / 1e6,
                plan.release.zip_size as f64 / 1e6
            ));
        } else {
            ui.strong(format!("Castle Telemetry {PRODUCT}"));
        }
        ui.add_space(3.);
        if ui
            .checkbox(
                &mut self.prefs.startup,
                "Check when Studio starts and ask before updating",
            )
            .changed()
        {
            self.save()
        }
        ui.label("Studio checks public releases on GitHub. The check sends no recordings, player names, local paths or settings. Only release information is fetched before you approve.");
        ui.separator();
        self.game_startup_option(ui);
        ui.separator();
        ui.strong("Game plugins");
        ui.add_enabled_ui(self.rx.is_none(), |ui| {
            if let Some(dir) = &self.prefs.plugins {
                ui.label(dir.display().to_string());
                ui.label("Also replace the matching recorder DLL and artwork helper here. Close the game and let the helper finish first.");
                if ui.button("Stop updating the game folder").clicked() {
                    self.prefs.plugins = None;
                    self.save();
                    self.plan = None;
                    check = true;
                }
            } else {
                ui.label("Game folder updates are off. To update an installed DLL and helper, select the plugins folder beside castle.exe.");
                if ui.button("Choose game plugins folder…").clicked()
                    && let Some(dir) = rfd::FileDialog::new()
                        .set_title("Choose CastleCrashers\\plugins with the existing telemetry pair")
                        .pick_folder()
                {
                    self.plan = None;
                    match update::plugin_pair(&dir) {
                        Ok(_) => {
                            self.prefs.plugins = Some(dir);
                            self.save();
                            check = true;
                        }
                        Err(e) => self.error = format!("{e:#}"),
                    }
                }
            }
        });
        ui.separator();
        ui.strong("What will change");
        if ui
            .add_enabled(
                !self.working,
                egui::Checkbox::new(&mut self.prefs.keep_backups, "Keep backups after updating"),
            )
            .changed()
        {
            self.save()
        }
        if self.prefs.keep_backups {
            ui.weak("Previous versions of replaced files stay in telemetry-update-backups for manual recovery.");
        } else {
            ui.weak("Studio keeps temporary copies for rollback until installation succeeds. Existing backups stay in place.");
        }
        ui.label("After approval, Studio downloads the changed files and new official packs and checks their SHA-256 hashes. If partial downloads are unavailable it may fetch the entire ZIP.");
        ui.label("Your INI, loader, other plugins, custom packs, game data and recordings stay in place. Close the game and let the artwork helper finish first. Studio needs write access and never asks for administrator rights.");
        if let Some(plan) = &self.plan {
            ui.separator();
            ui.strong("Files to update");
            for c in &plan.changes {
                let verb = if c.old.is_some() { "Replace" } else { "Add" };
                ui.strong(format!("{verb}  {}", c.entry.title()));
                if let Some(old) = &c.old
                    && old != &c.new
                {
                    ui.label(format!("From  {}", old.display()));
                }
                ui.label(format!("To  {}", c.new.display()));
                ui.add_space(3.);
            }
        }
        check
    }

    fn footer(&mut self, ui: &mut egui::Ui, busy: bool, current: Option<&Path>) -> Option<Action> {
        let mut action = None;
        if self.done.is_some() {
            if ui
                .add_enabled(!busy, egui::Button::new("Restart Studio").selected(true))
                .clicked()
            {
                action = Some(Action::Restart);
            }
            if let Some(path) = current {
                ui.checkbox(&mut self.reopen_recording, "Reopen current recording")
                    .on_hover_text(path.display().to_string());
            }
        } else if self.working {
            if !self.note.starts_with("Installing") && ui.button("Cancel download").clicked() {
                self.cancel.store(true, Ordering::Relaxed);
            }
        } else {
            let can_check = self.rx.is_none();
            let has_plan = self.plan.is_some();
            let narrow = has_plan && ui.available_width() < 440.;
            let other = |ui: &mut egui::Ui| {
                let check = ui
                    .add_enabled(can_check, egui::Button::new("Check for updates"))
                    .clicked();
                ui.hyperlink_to(
                    "Release notes",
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
                            egui::Button::new("Download and install").selected(true),
                        )
                        .clicked()
                {
                    action = Some(Action::Install);
                }
                if ui
                    .button(if has_plan { "Not now" } else { "Close" })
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
                ui.add(egui::Label::new(&self.note).truncate())
                    .on_hover_text(&self.note);
            });
        }
        if busy && !self.working {
            ui.label("Pause playback and finish any file operations to update.");
        }
        for issue in [&self.error, &self.config_error] {
            if !issue.is_empty() {
                let warning = egui::RichText::new(issue).color(ui.visuals().warn_fg_color);
                ui.add(egui::Label::new(warning).truncate())
                    .on_hover_text(issue);
            }
        }
        action
    }

    pub(super) fn show(&mut self, ctx: &egui::Context, busy: bool, current: Option<&Path>) {
        self.poll();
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
        super::window_size::fit(
            ctx,
            "updates",
            egui::Window::new("Studio updates")
                .collapsible(false)
                .open(&mut open)
                .default_pos(bounds.center() - size * 0.5)
                .default_size(size)
                .min_size(egui::vec2(336., 192.).min(bounds.size())),
        )
        .show(ctx, |ui| {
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
                            super::window_size::button(ui, "updates");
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
mod steam_tests {
    use super::*;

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
            root: PathBuf::new(),
        };
        for size in [egui::vec2(380., 228.), egui::vec2(900., 360.)] {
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
        set_game_check(&marker, false).unwrap();
        assert!(!marker.parent().unwrap().exists());
        for enabled in [true, true, false, false] {
            set_game_check(&marker, enabled).unwrap();
            assert_eq!(check_marker(&marker).unwrap(), enabled);
        }
        std::fs::create_dir(&marker).unwrap();
        assert!(set_game_check(&marker, false).is_err());
        assert!(marker.is_dir());
    }

    #[test]
    fn copy_button_copies_only_the_game_option() {
        let ctx = egui::Context::default();
        let mut panel = Panel::default();
        let mut frame = |events| {
            let mut centre = egui::Pos2::ZERO;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(480.0, 460.0),
                    )),
                    ..Default::default()
                },
                |ui| centre = panel.steam_option(ui).rect.center(),
            );
            output.textures_delta.clear();
            (centre, output.platform_output.commands)
        };
        let (pos, first) = frame(vec![]);
        assert!(first.is_empty());
        let click = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(pos), click(true)]);
        let (_, commands) = frame(vec![click(false)]);
        assert_eq!(
            commands,
            [egui::OutputCommand::CopyText("-cct-check-updates".into())]
        );
        assert!(!panel.prefs.startup);
        assert!(panel.rx.is_none());
        assert!(panel.copied_until.is_some());
    }
}
