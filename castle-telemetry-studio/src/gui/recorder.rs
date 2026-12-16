//! Recorder configuration stays outside the shareable Studio preferences.
mod config;
mod document;
mod rules;
mod schema;

use super::{egui, session::Info};
use config::{DEFAULTS, Draft, NAME, TEMPLATE};
use std::path::{Path, PathBuf};

#[derive(Default, Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Tab {
    #[default]
    Rules,
    Custom,
    Preview,
    DefaultIni,
}

#[derive(Default)]
pub(super) struct Editor {
    pub open: bool,
    draft: Option<Draft>,
    tab: Tab,
    group: usize,
    search: String,
    property_search: String,
    observed_only: bool,
    note: String,
    problem: String,
    confirm: Option<Change>,
}

enum Change {
    Load(Option<PathBuf>),
    Close,
}

// Only suggest a live installation. The uninstalled pair in Studio's Windows
// download has a plugins folder too, but no castle.exe next to that folder.
fn game_ini(folder: &Path) -> Option<PathBuf> {
    let plugins = if folder
        .file_name()
        .is_some_and(|f| f.eq_ignore_ascii_case("plugins"))
    {
        folder.to_owned()
    } else {
        folder.join("plugins")
    };
    (plugins.is_dir() && plugins.parent()?.join("castle.exe").is_file()).then(|| plugins.join(NAME))
}

fn installed(plugins: Option<&Path>) -> Option<PathBuf> {
    plugins.and_then(game_ini).or_else(|| {
        if cfg!(test) {
            return None;
        }
        super::recording_folder::game_plugins().and_then(|p| game_ini(&p))
    })
}

impl Editor {
    pub fn launch(&mut self, plugins: Option<&Path>) {
        if self.open {
            return;
        }
        self.open = true;
        // Never write on open, and never let a failed load target a fresh
        // document at the same path.
        let resume = self.draft.as_ref().and_then(|d| d.path.clone());
        self.draft = None;
        self.tab = Tab::Rules;
        self.confirm = None;
        self.request(Change::Load(resume.or_else(|| installed(plugins))));
        if self.draft.is_none() {
            self.draft = Some(Draft::new(None).expect("shipped INI"));
        }
    }

    pub(super) fn show_exit_artwork(&mut self) {
        self.tab = Tab::Rules;
        self.group = 0;
        self.search = "auto_artwork_on_exit".into();
    }

    fn request(&mut self, change: Change) {
        if self.draft.as_ref().is_some_and(Draft::dirty) {
            self.confirm = Some(change);
        } else {
            self.apply(change)
        }
    }
    fn apply(&mut self, change: Change) {
        self.problem.clear();
        self.note.clear();
        match change {
            Change::Close => {
                self.open = false;
                if let Some(d) = self.draft.as_mut() {
                    d.revert();
                }
            }
            Change::Load(path) => match Draft::new(path.clone()) {
                Ok(d) => {
                    self.draft = Some(d);
                    self.group = 0;
                    self.search.clear();
                    self.tab = Tab::Rules;
                }
                Err(e) => {
                    self.problem = format!(
                        "Could not open {}. {e:#}",
                        path.unwrap_or_default().display()
                    )
                }
            },
        }
    }

    fn files(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("New INI").on_hover_text("Start a new file with the plugin defaults.").clicked(){
                self.request(Change::Load(None));
            }
            if ui.button("Open INI…").clicked()
                && let Some(path)=rfd::FileDialog::new().add_filter("Recorder settings",&["ini"]).pick_file(){
                self.request(Change::Load(Some(path)));
            }
            if ui.button("Choose game folder…").on_hover_text("Open the installed INI, or prepare one beside the game plugins.").clicked()
                && let Some(p)=rfd::FileDialog::new().set_title("Choose CastleCrashers or its plugins folder").pick_folder(){
                if let Some(path)=game_ini(&p) {
                    self.request(Change::Load(Some(path)));
                }else{self.problem="Choose the CastleCrashers folder containing castle.exe and plugins, or its plugins folder.".into();}
            }
            if let Some(d)=&self.draft && let Some(path)=d.path.clone() && ui.button("Reload").clicked() {
                self.request(Change::Load(Some(path)));
            }
        });
        if let Some(d) = &self.draft {
            if let Some(p) = &d.path {
                let prefix = if d.exists() { "Editing" } else { "New file" };
                ui.small(format!("{prefix}   {}", p.display()));
            } else {
                ui.small("New file   ·   Choose your game folder to edit its INI, or use Save as to create a copy.");
            }
        }
        ui.separator();
    }

    fn save(&mut self, as_copy: bool) {
        let d = self.draft.as_mut().unwrap();
        let path = if as_copy || d.path.is_none() {
            let mut dialog = rfd::FileDialog::new()
                .set_title("Save recorder settings")
                .add_filter("Recorder settings", &["ini"])
                .set_file_name(NAME);
            if let Some(dir) = d.path.as_deref().and_then(Path::parent) {
                dialog = dialog.set_directory(dir);
            }
            let Some(mut p) = dialog.save_file() else {
                return;
            };
            if p.extension().is_none() {
                p.set_extension("ini");
            }
            p
        } else {
            d.path.clone().unwrap()
        };
        self.problem.clear();
        self.note.clear();
        match d.save(&path) {
            Ok(()) => {
                self.note = if path.parent().and_then(game_ini).as_ref() == Some(&path) {
                    "Saved. The recorder reads this INI next time the game starts.".into()
                } else {
                    format!(
                        "Saved. To use this file, copy it to CastleCrashers\\plugins as {NAME}."
                    )
                };
            }
            Err(e) => self.problem = format!("Could not save. {e:#}"),
        }
    }

    fn preview(&mut self, ui: &mut egui::Ui, height: f32) {
        let original = self.tab == Tab::DefaultIni;
        let result = if original {
            Ok(TEMPLATE.to_owned())
        } else {
            self.draft.as_ref().unwrap().preview()
        };
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    result.is_ok(),
                    egui::Button::new(if original {
                        "Copy default INI"
                    } else {
                        "Copy INI"
                    }),
                )
                .clicked()
                && let Ok(text) = &result
            {
                ui.ctx().copy_text(text.clone());
                self.note = "Copied to the clipboard.".into();
            }
            ui.small(if original {
                "Read only   ·   The original file supplied with the recorder."
            } else {
                "Read only   ·   Changes appear here before you save."
            });
        });
        egui::ScrollArea::vertical()
            .id_salt(self.tab)
            .auto_shrink([false, false])
            .max_height((height - 32.).max(70.))
            .show(ui, |ui| match result {
                Ok(text) => {
                    let d = self.draft.as_ref().unwrap();
                    let differences = DEFAULTS
                        .iter()
                        .filter(|(k, v)| d.values[*k] != **v)
                        .map(|(k, v)| format!("{k}   {v}  →  {}", d.values[k]))
                        .collect::<Vec<_>>();
                    if !differences.is_empty() {
                        egui::CollapsingHeader::new(format!(
                            "Differences from defaults ({})",
                            differences.len()
                        ))
                        .show(ui, |ui| {
                            ui.small("INI key    Default  →  Draft");
                            for line in differences {
                                ui.monospace(line);
                            }
                        });
                        ui.separator();
                    }
                    ui.add(
                        egui::Label::new(egui::RichText::new(text).monospace())
                            .wrap()
                            .selectable(true),
                    );
                }
                Err(e) => {
                    ui.colored_label(ui.visuals().error_fg_color, e.to_string());
                }
            });
    }

    pub fn show(&mut self, ctx: &egui::Context, info: Option<&Info>) {
        if !self.open {
            return;
        }
        let mut open = true;
        let mut close = false;
        let rect = ctx.content_rect();
        let size = egui::vec2(738., 610.).min(rect.size() * 0.9);
        super::window_size::fit(ctx,"ini",egui::Window::new("Recording settings  ·  castle-telemetry.ini")
            .id(egui::Id::unique("recorder_ini"))
            .open(&mut open)
            .default_pos(rect.center()-size*0.5)
            .default_size(size)
            .min_width(340.)
            .resizable(true))
            .show(ctx,|ui|{
                if self.confirm.is_some(){
                    ui.strong("Discard the unsaved changes to this INI?");
                    ui.horizontal(|ui|{
                        if ui.button("Keep editing").clicked(){self.confirm=None;}
                        if ui.button("Discard changes").clicked() && let Some(c)=self.confirm.take(){self.apply(c);}
                    });
                    return;
                }
                self.files(ui);
                ui.horizontal_wrapped(|ui|{
                    super::window_size::button(ui,"ini");
                    for (tab,title) in [(Tab::Rules,"Standard rules"),(Tab::Custom,"Custom rules"),(Tab::Preview,"INI preview"),(Tab::DefaultIni,"Default INI")] {
                        if ui.selectable_value(&mut self.tab,tab,title).changed(){self.note.clear();}
                    }
                });
                ui.separator();
                let h=(ui.available_height()-88.).max(140.);
                let previous=self.draft.as_ref().unwrap().values.clone();
                ui.allocate_ui(egui::vec2(ui.available_width(),h),|ui|{
                    match self.tab{
                        Tab::Rules=>self.rules(ui),
                        Tab::Custom=>self.custom(ui,info),
                        _=>self.preview(ui,h)
                    }
                });
                ui.separator();
                let d=self.draft.as_ref().unwrap();
                if previous!=d.values{self.note.clear();self.problem.clear();}
                let issue=d.error();
                let locked=self.tab==Tab::DefaultIni;
                let enabled=issue.is_none() && !locked;
                let dirty=d.dirty();
                let target=d.path.is_some();
                let summary=if issue.is_some() {
                    "Check the rules"
                } else if !d.on("enabled") {
                    "Recording off"
                } else if d.on("diagnostic_only") {
                    "Startup checks only"
                } else if d.on("paranoid") {
                    "Paranoid recording"
                }else{
                    "Recording on"
                };
                let creating=target && !d.exists();
                ui.horizontal_wrapped(|ui|{
                    if !locked {
                        if target && ui.add_enabled(enabled && (dirty||creating),egui::Button::new("Save INI")).clicked(){self.save(false);}
                        if ui.add_enabled(enabled,egui::Button::new("Save as…")).clicked(){self.save(true);}
                        if ui.add_enabled(dirty,egui::Button::new("Undo all edits")).clicked(){
                            self.draft.as_mut().unwrap().revert();self.note.clear();self.problem.clear();
                        }
                        ui.strong(summary);
                        if dirty {ui.weak("Unsaved");}
                    } else if ui.button("Use defaults in draft").on_hover_text("Restore standard values. Keep comments and unknown settings. Review before saving.").clicked(){
                        self.draft.as_mut().unwrap().reset();self.tab=Tab::Preview;self.note="Standard values restored in the draft. Review before saving.".into();
                    }
                    if ui.button("Close").clicked(){close=true;}
                });
                if !self.problem.is_empty(){
                    ui.colored_label(ui.visuals().error_fg_color,&self.problem);
                }else if let Some(msg)=issue.filter(|_|!locked) {
                    ui.colored_label(ui.visuals().error_fg_color,msg);
                }else if !self.note.is_empty(){ui.label(&self.note);}
                else if locked {ui.weak("Viewing this file leaves your draft and installed settings unchanged.");}
                else{ui.weak("Save beside the DLL in CastleCrashers\\plugins. Changes apply on the next game launch.");}
            });
        if close || !open {
            self.request(Change::Close);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn open_folder_with_or_without_an_ini_never_creates_or_overwrites_it() {
        let temp = tempfile::tempdir().unwrap();
        let plugins = temp.path().join("plugins");
        std::fs::create_dir(&plugins).unwrap();
        assert_eq!(game_ini(temp.path()), None);
        std::fs::write(temp.path().join("castle.exe"), []).unwrap();
        let path = plugins.join(NAME);
        assert_eq!(game_ini(temp.path()), Some(path.clone()));
        let mut e = Editor::default();
        e.launch(Some(&plugins));
        assert!(!path.exists());
        let d = e.draft.as_mut().unwrap();
        assert_eq!(d.path.as_ref(), Some(&path));
        d.values.insert("enabled".into(), "0".into());
        e.request(Change::Close);
        assert!(e.confirm.is_some() && e.open && !path.exists());
        e.confirm = None;
        e.save(false);
        e.request(Change::Close);
        e.launch(Some(&plugins));
        assert!(!e.draft.as_ref().unwrap().on("enabled"));
        std::fs::write(&path, "[unrelated]\nvalue=1").unwrap();
        e.request(Change::Close);
        e.launch(Some(&plugins));
        assert!(e.draft.unwrap().path.is_none());
        assert!(!e.problem.is_empty());
    }
}
