//! Both kinds of caching use the same per-user folder. Review a proposed
//! location before changing the preference or enabling background work.
use super::{artwork::cache, defaults, egui};
use std::path::{Path, PathBuf};

fn display(ui: &mut egui::Ui, dir: &Path) {
    ui.add(egui::Label::new(egui::RichText::new(dir.to_string_lossy()).monospace().small())
        .wrap().selectable(true));
}

pub(super) fn show_destination(ui: &mut egui::Ui) {
    match cache::folder() {
        Ok(dir) => {
            ui.small("Artwork cache folder");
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

#[derive(Default)]
pub(super) struct Location {
    // None means the suggested default. Some means the selected parent.
    pending: Option<Option<PathBuf>>,
    enabling: bool,
    notice: String,
}

impl Location {
    fn pick(&mut self) {
        if let Some(parent) = rfd::FileDialog::new()
            .set_title("Choose where to keep the artwork-cache folder")
            .pick_folder()
        {
            self.pending = Some(Some(parent));
            self.notice.clear();
        }
    }

    fn apply(&mut self, selected: Option<&Path>) -> anyhow::Result<()> {
        cache::set_folder(selected)?;
        if self.enabling {
            cache::set_on_exit(true)?;
        }
        self.notice.clear();
        self.pending = None;
        self.enabling = false;
        Ok(())
    }

    fn review(&mut self, ui: &mut egui::Ui, default: &Path, current: Option<&Path>) {
        let Some(selected) = self.pending.clone() else { return };
        let destination = match &selected {
            Some(path) if path.ends_with("artwork-cache") => path.clone(),
            Some(path) => path.join("artwork-cache"),
            None => default.to_owned(),
        };
        ui.group(|ui| {
            ui.strong(if selected.is_some() { "Selected cache folder" } else { "Suggested cache folder" });
            display(ui, &destination);
            ui.label("Studio saves artwork here so recordings open faster. You can clear it without losing recordings or packs.");
            if current.is_some_and(|p| p != destination) {
                ui.small("Existing cache files will stay in the previous folder.");
            }
            ui.horizontal_wrapped(|ui| {
                let accept = if self.enabling { "Use this folder and enable" } else { "Use this folder" };
                if ui.button(accept).clicked() {
                    if let Err(e) = self.apply(selected.as_deref()) {
                        self.notice = format!("Could not save the cache setting. {e:#}");
                    }
                } else if ui.button("Choose folder…").clicked() {
                    self.pick();
                } else if selected.is_some() && ui.button("Default").clicked() {
                    self.pending = Some(None);
                } else if ui.button("Cancel").clicked() {
                    *self = Self::default();
                }
            });
        });
    }

    pub(super) fn settings(&mut self, ui: &mut egui::Ui, busy: bool) {
        let Ok(default) = cache::default_folder() else {
            ui.label("Cannot find the default cache folder.");
            return;
        };
        let current = cache::folder();
        #[cfg(windows)]
        match cache::on_exit_enabled() {
            Ok(mut active) => {
                if self.enabling { active = true; }
                if defaults::checkbox(ui, &mut active, false, "Cache artwork when the game closes").changed() {
                    if active {
                        self.pending = Some(current.as_ref().ok().filter(|p| **p != default).cloned());
                        self.enabling = true;
                    } else {
                        *self = Self::default();
                        if let Err(e) = cache::set_on_exit(false) {
                            self.notice = format!("Could not turn off caching on exit. {e:#}");
                        }
                    }
                }
                ui.small("Requires both game plugins from 0.7.9 or later. After a normal exit the helper uses matching packs, even with Studio closed. Your recording stays unchanged.");
            }
            Err(e) => { ui.colored_label(ui.visuals().warn_fg_color, format!("Cannot read the game setting. {e:#}")); }
        }
        if self.pending.is_some() {
            ui.add_enabled_ui(!busy, |ui| self.review(ui, &default, current.as_deref().ok()));
            if busy { ui.small("Pause playback and wait for loading to finish to confirm this folder."); }
        } else {
            show_destination(ui);
            ui.horizontal_wrapped(|ui| {
                #[cfg(windows)]
                if let Ok(dir) = &current {
                    if dir.is_dir() {
                        if ui.button("Open cache folder").clicked()
                            && let Err(e) = open_directory(dir)
                        {
                            self.notice = format!("Could not open the cache folder. {e}");
                        }
                    } else {
                        ui.small("Studio creates this folder when it first saves artwork.");
                    }
                }
                if ui.add_enabled(!busy, egui::Button::new("Choose folder…")).clicked() {
                    self.pick();
                }
                if ui.add_enabled(!busy && current.as_deref().ok() != Some(default.as_path()),
                    egui::Button::new("Default")).clicked()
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
