//! Per-user Start menu shortcut. Its presence is the preference, so it is
//! never carried across machines by a shared Studio profile.
use super::*;
use std::path::Path;

#[derive(Clone, Copy)]
#[repr(i32)]
enum Action { Query, Create, Remove, Refresh }

fn shortcut(path: &Path, action: Action) -> Result<bool, String> {
    use std::os::windows::ffi::OsStrExt;
    unsafe extern "C" {
        fn ct_studio_shortcut(target: *const u16, action: i32) -> i32;
    }
    let target = path.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    // The target remains allocated throughout this synchronous Shell operation.
    match unsafe { ct_studio_shortcut(target.as_ptr(), action as i32) } {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err("Could not access the Start menu shortcut. Check folder permissions and whether another shortcut already uses this name.".into()),
    }
}

pub(super) fn refresh(exe: &Path) -> Result<bool, String> {
    shortcut(exe, Action::Refresh)
}

#[derive(Default)]
pub(super) struct Shortcut {
    state: Option<Result<bool, String>>,
    offer: bool,
    suppress: bool,
    notice: String,
}

impl Shortcut {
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

    fn remember(&mut self, value: bool) -> bool {
        let Some(path) = Self::marker() else {
            self.notice = "Cannot find your local settings folder.".into();
            return false;
        };
        match update_view::set_marker(&path, value) {
            Ok(()) => {
                self.suppress = value;
                self.notice.clear();
                true
            }
            Err(e) => {
                self.notice = format!("Could not save the prompt preference. {e}");
                false
            }
        }
    }

    pub fn prompt(&mut self, ctx: &egui::Context) {
        if !self.offer { return; }
        let mut open = true;
        egui::Window::new("Find Studio in Windows Search")
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .open(&mut open).collapsible(false).resizable(false).default_width(400.)
            .show(ctx, |ui| {
                ui.label("Add a Start menu shortcut for Castle Telemetry Studio? It will follow in-app updates.");
                ui.weak("You can change this later in Settings → Shortcuts.");
                let mut skip = self.suppress;
                if ui.checkbox(&mut skip, "Don’t ask again").changed() {
                    self.remember(skip);
                }
                if !self.notice.is_empty() {
                    ui.colored_label(ui.visuals().warn_fg_color, &self.notice);
                }
                ui.horizontal(|ui| {
                    if ui.button("Create shortcut").clicked() {
                        match std::env::current_exe().map_err(|e| e.to_string())
                            .and_then(|exe| shortcut(&exe, Action::Create))
                        {
                            Ok(true) => {
                                self.state = Some(Ok(true));
                                self.offer = false;
                                self.notice.clear();
                            }
                            Ok(false) => self.notice = "Could not create the shortcut.".into(),
                            Err(e) => self.notice = e,
                        }
                    }
                    if ui.button("Not now").clicked() {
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
        let Ok(exe) = std::env::current_exe() else { return };
        let status = self.state.get_or_insert_with(|| shortcut(&exe, Action::Query));
        match status {
            Ok(enabled) => {
                let mut next = *enabled;
                if defaults::checkbox(ui, &mut next, false, "Show Studio in Windows Search").changed() {
                    *status = shortcut(&exe, if next { Action::Create } else { Action::Remove });
                    if matches!(status, Ok(true)) { self.offer = false; }
                }
                ui.weak("Adds Castle Telemetry Studio to your Start menu. Studio updates this shortcut when you install a new version.");
            }
            Err(e) => {
                ui.colored_label(ui.visuals().warn_fg_color, e.as_str());
                if ui.button("Check shortcut again").clicked() { self.clear(); }
            }
        }
        let mut skip = self.suppress;
        if defaults::checkbox(ui, &mut skip, false, "Don’t ask again about the Start menu shortcut").changed()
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
