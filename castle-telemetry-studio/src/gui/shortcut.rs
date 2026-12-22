//! Per-user Start menu shortcut. Its presence is the preference, so it is
//! never carried across machines by a shared Studio profile.
use super::*;
use std::path::Path;

#[derive(Clone, Copy)]
#[repr(i32)]
enum Action { Query, Create, Remove, Refresh, RemoveInstalled, MigrateDefault }

fn shortcut(path: &Path, action: Action) -> Result<bool, String> {
    use std::os::windows::ffi::OsStrExt;
    unsafe extern "C" {
        fn ct_studio_shortcut(target: *const u16, action: i32, icon: *const u16) -> i32;
    }
    let target = path.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let icon = match action {
        Action::Create | Action::Refresh | Action::MigrateDefault => logo::icon_path(),
        _ => None,
    }
        .map(|p| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>());
    let location = icon.as_ref().map_or(std::ptr::null(), |v| v.as_ptr());
    // Both strings remain allocated throughout this synchronous Shell operation.
    match unsafe { ct_studio_shortcut(target.as_ptr(), action as i32, location) } {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err("Could not access the Start menu shortcut. Check folder permissions and whether another shortcut already uses this name.".into()),
    }
}

pub(super) fn migrate_default(exe: &Path) -> Result<bool, String> {
    shortcut(exe, Action::MigrateDefault)
}

pub(super) fn refresh(exe: &Path) -> Result<bool, String> {
    shortcut(exe, Action::Refresh)
}

pub(super) fn install(exe: &Path, enabled: bool) -> Result<(), String> {
    if enabled {
        // Always request creation, even if a managed link already points at
        // a different copy of Studio. A fresh installation can change folders.
        shortcut(exe, Action::Create)?;
    } else if matches!(shortcut(exe, Action::Query), Ok(true)) {
        shortcut(exe, Action::Remove)?;
    }
    Ok(())
}

pub(super) fn uninstall(exe: &Path) -> Result<(), String> {
    shortcut(exe, Action::RemoveInstalled).map(|_| ())
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Change {
    enabled: Option<bool>,
    suppress: Option<bool>,
}

#[derive(Default)]
pub(super) struct Shortcut {
    state: Option<Result<bool, String>>,
    offer: bool,
    suppress: bool,
    notice: String,
    before: Change,
}

impl Shortcut {
    pub(super) fn take_undo(&mut self) -> Option<Change> {
        let before = std::mem::take(&mut self.before);
        (before != Change::default()).then_some(before)
    }

    pub(super) fn undo(&mut self, change: Change) -> Result<(), String> {
        let previous = if let Some(skip) = change.suppress {
            self.set_suppressed(skip)?
        } else {
            None
        };
        if let Some(enabled) = change.enabled
            && let Err(e) = self.set_enabled(enabled)
        {
            if let Some(old) = previous
                && let Err(rollback) = self.set_suppressed(old)
            {
                return Err(format!("{e} {rollback}"));
            }
            return Err(e);
        }
        self.notice.clear();
        Ok(())
    }

    fn marker() -> Option<PathBuf> {
        castle_telemetry_studio::update::game_check_path()
            .map(|p| p.with_file_name("skip-shortcut-prompt"))
    }

    pub fn on_launch(&mut self) {
        if cfg!(test) { return; }
        let Some(path) = Self::marker() else { return };
        let Ok(suppressed) = update_view::check_marker(&path) else { return };
        self.suppress = suppressed;
        self.offer = !suppressed && std::env::current_exe()
            .is_ok_and(|exe| matches!(shortcut(&exe, Action::Query), Ok(false)));
    }

    fn set_suppressed(&mut self, value: bool) -> Result<Option<bool>, String> {
        let path = Self::marker().ok_or_else(|| "Cannot find your local settings folder.".to_owned())?;
        let previous = update_view::check_marker(&path)
            .map_err(|e| format!("Could not check the prompt preference. {e}"))?;
        if previous != value {
            update_view::set_marker(&path, value)
                .map_err(|e| format!("Could not save the prompt preference. {e}"))?;
        }
        self.suppress = value;
        Ok((value != previous).then_some(previous))
    }

    fn remember(&mut self, value: bool) -> bool {
        match self.set_suppressed(value) {
            Ok(previous) => {
                self.before.suppress = self.before.suppress.or(previous);
                self.notice.clear();
                true
            }
            Err(e) => {
                self.notice = e;
                false
            }
        }
    }

    // Re-check ownership on the actual click, including an undo. The native
    // manager rejects unrelated links and never resolves their targets.
    fn set_enabled(&mut self, value: bool) -> Result<Option<bool>, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let previous = shortcut(&exe, Action::Query)?;
        if value != previous {
            let actual = shortcut(&exe, if value { Action::Create } else { Action::Remove })?;
            if actual != value {
                return Err("Could not change the Start menu shortcut.".into());
            }
        }
        self.state = Some(Ok(value));
        if value { self.offer = false; }
        Ok((value != previous).then_some(previous))
    }

    fn change_enabled(&mut self, value: bool) {
        match self.set_enabled(value) {
            Ok(previous) => {
                self.before.enabled = self.before.enabled.or(previous);
                self.notice.clear();
            }
            Err(e) => {
                self.state = None;
                self.notice = e;
            }
        }
    }

    pub fn prompt(&mut self, ctx: &egui::Context) {
        if !self.offer { return; }
        let mut open = true;
        egui::Window::new(crate::gui::i18n::tr("Find Studio in Windows Search"))
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .open(&mut open).collapsible(false).resizable(false).default_width(400.)
            .show(ctx, |ui| {
                ui.label(crate::gui::i18n::tr("Add a Start menu shortcut for Castle Telemetry Studio? It will follow in-app updates."));
                ui.weak(crate::gui::i18n::tr("You can change this later in Settings → Shortcuts."));
                let mut skip = self.suppress;
                if ui.checkbox(&mut skip, crate::gui::i18n::tr("Don’t ask again")).changed() {
                    self.remember(skip);
                }
                if !self.notice.is_empty() {
                    ui.colored_label(ui.visuals().warn_fg_color, &self.notice);
                }
                ui.horizontal(|ui| {
                    if ui.button(crate::gui::i18n::tr("Create shortcut")).clicked() {
                        self.change_enabled(true);
                    }
                    if ui.button(crate::gui::i18n::tr("Not now")).clicked() {
                        self.offer = false;
                    }
                });
            });
        self.offer &= open;
    }

    pub fn clear(&mut self) {
        self.state = None;
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        if cfg!(test) { return; }
        let status = self.state.get_or_insert_with(|| {
            std::env::current_exe().map_err(|e| e.to_string())
                .and_then(|exe| shortcut(&exe, Action::Query))
        });
        match status {
            Ok(enabled) => {
                let mut next = *enabled;
                if defaults::checkbox(ui, &mut next, false, crate::gui::i18n::tr("Show Studio in Windows Search")).changed() {
                    self.change_enabled(next);
                }
                ui.weak(crate::gui::i18n::tr("Adds Castle Telemetry Studio to your Start menu. Studio updates this shortcut when you install a new version."));
            }
            Err(e) => {
                ui.colored_label(ui.visuals().warn_fg_color, e.as_str());
                if ui.button(crate::gui::i18n::tr("Check shortcut again")).clicked() { self.clear(); }
            }
        }
        let mut skip = self.suppress;
        if defaults::checkbox(ui, &mut skip, false, crate::gui::i18n::tr("Don’t ask again about the Start menu shortcut")).changed()
            && self.remember(skip) && skip
        {
            self.offer = false;
        }
        if !self.notice.is_empty() {
            ui.colored_label(ui.visuals().warn_fg_color, &self.notice);
        }
        ui.separator();
    }
}
