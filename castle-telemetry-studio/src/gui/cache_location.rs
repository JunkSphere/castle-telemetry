//! Both kinds of caching use the same per-user folder. Review a proposed
//! location before changing the preference or enabling background work.
use super::{artwork::cache, egui};
use crate::gui::dialogs::Operation;
#[cfg(windows)]
use super::defaults;
use std::path::{Path, PathBuf};

fn display(ui: &mut egui::Ui, dir: &Path) {
    ui.add(egui::Label::new(egui::RichText::new(dir.to_string_lossy()).monospace().small())
        .wrap().selectable(true));
}

pub(super) fn show_destination(ui: &mut egui::Ui) {
    match cache::folder() {
        Ok(dir) => {
            ui.small(crate::gui::i18n::tr("Artwork cache folder"));
            display(ui, &dir);
        }
        Err(e) => { ui.colored_label(ui.visuals().warn_fg_color, format!("Cache unavailable. {e:#}")); }
    }
}

#[cfg(windows)]
fn open_directory(dir: &Path) -> anyhow::Result<()> {
    let root = std::env::var_os("SystemRoot").map(PathBuf::from)
        .filter(|p| p.is_absolute()).ok_or_else(|| anyhow::anyhow!("Cannot locate Windows"))?;
    std::process::Command::new(root.join("explorer.exe")).arg(dir).spawn()?;
    Ok(())
}

// Only touched preferences belong in this snapshot. The inner None represents
// Studio's default folder, so undo can remove a custom path rather than pin it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Change {
    folder: Option<Option<PathBuf>>,
    on_exit: Option<bool>,
}

fn destination(selected: Option<&Path>, default: &Path) -> PathBuf {
    match selected {
        Some(path) if path.file_name().is_some_and(|n| n.eq_ignore_ascii_case("artwork-cache")) => {
            path.to_owned()
        }
        Some(path) => path.join("artwork-cache"),
        None => default.to_owned(),
    }
}

impl Change {
    // The picker and undo use the same validated preference APIs. Never move
    // or delete any cached artwork, even if the folder selection is reverted.
    fn apply(self) -> anyhow::Result<Self> {
        let mut before = Self::default();
        if let Some(enabled) = self.on_exit {
            let active = cache::on_exit_enabled()?;
            before.on_exit = (active != enabled).then_some(active);
        }
        if let Some(selected) = self.folder {
            let default = cache::default_folder()?;
            let current = cache::folder().ok();
            let next = destination(selected.as_deref(), &default);
            if current.as_ref() != Some(&next) {
                // It is still possible to repair an unreadable location. An
                // invalid path must never be restored by a later undo.
                cache::set_folder(selected.as_deref())?;
                before.folder = current.map(|p| (p != default).then_some(p));
            }
        }
        if let Some(active) = before.on_exit
            && let Err(e) = cache::set_on_exit(!active)
        {
            if let Some(old) = before.folder
                && let Err(rollback) = cache::set_folder(old.as_deref())
            {
                anyhow::bail!("{e:#}. Could not restore the previous folder. {rollback:#}");
            }
            return Err(e);
        }
        Ok(before)
    }
}

#[derive(Default)]
pub(super) struct Location {
    // None means the suggested default. Some means the selected parent.
    pending: Option<Option<PathBuf>>,
    picked: bool,
    enabling: bool,
    notice: String,
    before: Option<Change>,
}

impl Location {
    pub(super) fn take_undo(&mut self) -> Option<Change> {
        self.before.take()
    }

    pub(super) fn undo(&mut self, change: Change) -> Result<(), String> {
        change.apply().map_err(|e| format!("Could not restore cache settings. {e:#}"))?;
        *self = Self::default();
        Ok(())
    }

    fn pick(&mut self) {
        let current = cache::folder().ok();
        if let Some(parent) = Operation::CacheFolder.dialog(current.as_deref().and_then(Path::parent))
            .set_title(crate::gui::i18n::tr("Choose where to keep the artwork-cache folder"))
            .pick_folder()
        {
            self.pending = Some(Some(parent));
            self.picked = true;
            self.notice.clear();
        }
    }

    fn apply(&mut self, change: Change) -> anyhow::Result<()> {
        let commit_folder = self.picked && change.folder.is_some();
        let before = change.apply()?;
        // 008. Enabling the existing cache and restoring the default do
        // not constitute a folder selection. Failed changes stay pending.
        if commit_folder && let Some(Some(parent)) = &self.pending {
            Operation::CacheFolder.folder(parent);
        }
        self.picked = false;
        if before != Change::default() {
            self.before = Some(before);
        }
        self.notice.clear();
        self.pending = None;
        self.enabling = false;
        Ok(())
    }

    fn review(&mut self, ui: &mut egui::Ui, default: &Path, current: Option<&Path>) {
        let Some(selected) = self.pending.clone() else { return };
        let destination = destination(selected.as_deref(), default);
        ui.group(|ui| {
            ui.strong(if selected.is_some() { "Selected cache folder" } else { "Suggested cache folder" });
            display(ui, &destination);
            ui.label(crate::gui::i18n::tr("Studio saves artwork here so recordings open faster. You can clear it without losing recordings or packs."));
            if current.is_some_and(|p| p != destination) {
                ui.small(crate::gui::i18n::tr("Existing cache files will stay in the previous folder."));
            }
            ui.horizontal_wrapped(|ui| {
                let accept = if self.enabling { "Use this folder and enable" } else { "Use this folder" };
                if ui.button(accept).clicked() {
                    let change = Change {
                        folder: Some(selected.clone()),
                        on_exit: self.enabling.then_some(true),
                    };
                    if let Err(e) = self.apply(change) {
                        self.notice = format!("Could not save the cache setting. {e:#}");
                    }
                } else if ui.button(crate::gui::i18n::tr("Choose folder…")).clicked() {
                    self.pick();
                } else if selected.is_some() && ui.button(crate::gui::i18n::tr("Default")).clicked() {
                    self.pending = Some(None);
                } else if ui.button(crate::gui::i18n::tr("Cancel")).clicked() {
                    *self = Self::default();
                }
            });
        });
    }

    pub(super) fn settings(&mut self, ui: &mut egui::Ui, busy: bool) {
        let Ok(default) = cache::default_folder() else {
            ui.label(crate::gui::i18n::tr("Cannot find the default cache folder."));
            return;
        };
        let current = cache::folder();
        #[cfg(windows)]
        match cache::on_exit_enabled() {
            Ok(mut active) => {
                let was_active = active;
                if self.enabling { active = true; }
                if defaults::checkbox(ui, &mut active, false, crate::gui::i18n::tr("Cache artwork when the game closes")).changed() {
                    if active {
                        self.pending = Some(current.as_ref().ok().filter(|p| **p != default).cloned());
                        self.picked = false;
                        self.enabling = true;
                    } else if !was_active {
                        // Cancelling the folder review did not change a setting.
                        *self = Self::default();
                    } else if let Err(e) = self.apply(Change { on_exit: Some(false), folder: None }) {
                        self.notice = format!("Could not turn off caching on exit. {e:#}");
                    }
                }
                ui.small(crate::gui::i18n::tr("Requires both game plugins from 0.7.9 or later. After a normal exit the helper uses matching packs, even with Studio closed. Your recording stays unchanged."));
            }
            Err(e) => { ui.colored_label(ui.visuals().warn_fg_color, format!("Cannot read the game setting. {e:#}")); }
        }
        if self.pending.is_some() {
            ui.add_enabled_ui(!busy, |ui| self.review(ui, &default, current.as_deref().ok()));
            if busy { ui.small(crate::gui::i18n::tr("Pause playback and wait for loading to finish to confirm this folder.")); }
        } else {
            show_destination(ui);
            ui.horizontal_wrapped(|ui| {
                #[cfg(windows)]
                if let Ok(dir) = &current {
                    if dir.is_dir() {
                        if ui.button(crate::gui::i18n::tr("Open cache folder")).clicked()
                            && let Err(e) = open_directory(dir)
                        {
                            self.notice = format!("Could not open the cache folder. {e}");
                        }
                    } else {
                        ui.small(crate::gui::i18n::tr("Studio creates this folder when it first saves artwork."));
                    }
                }
                if ui.add_enabled(!busy, egui::Button::new(crate::gui::i18n::tr("Choose folder…"))).clicked() {
                    self.pick();
                }
                if ui.add_enabled(!busy && current.as_deref().ok() != Some(default.as_path()),
                    egui::Button::new(crate::gui::i18n::tr("Default"))).clicked()
                {
                    self.pending = Some(None);
                }
            });
        }
        if !self.notice.is_empty() {
            ui.colored_label(ui.visuals().warn_fg_color, &self.notice);
        }
    }
}
