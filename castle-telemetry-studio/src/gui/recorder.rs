//! Recorder configuration stays outside the shareable Studio preferences.
mod config;
mod document;
mod rules;
mod schema;

use super::{egui, i18n::tr, session::Info};
use config::{DEFAULTS, Draft, NAME, Preset, TEMPLATE};
use crate::gui::dialogs::Operation;
use std::path::{Path, PathBuf};

fn format_name(info: &Info) -> &'static str {
    if info.reduced_demo() { tr("Reduced Demo") }
    else if info.demo() { tr("Demo") }
    else { tr("Log") }
}

pub(super) fn badge(ui: &mut egui::Ui, info: &Info) -> bool {
    ui.button(format_name(info)).on_hover_text(tr("Session")).clicked()
}

pub(super) fn capture_details(ui: &mut egui::Ui, info: &Info) {
    ui.strong(format_name(info));
    if info.demo() {
        if info.reduced_demo() {
            ui.label(tr("Some event timestamps were omitted. Tick timing is preserved."));
        }
        ui.label(tr("Demos are a work in progress in 0.9.3. Some visuals may be missing or look wrong."));
    } else {
        ui.label(tr("You can export a smaller Demo and keep the original log."));
    }
    if let Some((context, tick)) = info.first_actor_timeout {
        ui.label(format!("{} {context} · {} {tick} · {}", tr("Context"), tr("Tick"),
            tr("The actor snapshot ran out of time. Some actors may be absent.")));
    }
    ui.separator();
}

#[cfg(any(windows, test))]
pub(super) fn install_demo(path: &Path, reduced: bool) -> anyhow::Result<()> {
    // Fresh Setup has just installed this version's INI. A different file
    // means something else changed it. Leave it untouched, as in the editor.
    let mut d = Draft::new(Some(path.to_owned()))?;
    anyhow::ensure!(
        d.exists() && d.preview()?.replace("\r\n", "\n") == TEMPLATE.replace("\r\n", "\n"),
        "Expected the freshly installed recorder INI."
    );
    d.apply(if reduced { Preset::ReducedDemo } else { Preset::Demo });
    d.save(path)
}

impl Preset {
    fn title(self) -> &'static str {
        match self {
            Self::Log => tr("Log"),
            Self::Demo => tr("Demo"),
            Self::ReducedDemo => tr("Reduced Demo"),
        }
    }
    fn description(self) -> &'static str {
        match self {
            Self::Log => tr("Record RNG, direct actor attributes and changes within each tick for analysis."),
            Self::Demo => tr("Keeps event timestamps and selected actor data for playback. Skips RNG and ordered property changes."),
            Self::ReducedDemo => tr("Smaller playback file. Like Demo, but skips some drawing, camera, player name and call timestamps. Tick timing is kept."),
        }
    }
}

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
    // Choosing a game without an INI only stages a new file.
    pending_folder: Option<PathBuf>,
    proposed: Option<Preset>,
}

enum Change {
    Load(Option<PathBuf>),
    OpenIni(PathBuf),
    GameFolder(PathBuf, PathBuf),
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
        self.proposed = None;
        self.request(Change::Load(resume.or_else(|| installed(plugins))));
        if self.draft.is_none() {
            self.draft = Some(Draft::new(None).expect("shipped INI"));
        }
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
        self.proposed = None;
        let path = match &change {
            Change::Close => {
                self.open = false;
                self.pending_folder = None;
                if let Some(d) = self.draft.as_mut() {
                    d.revert();
                }
                return;
            }
            Change::Load(path) => path.clone(),
            Change::OpenIni(path) | Change::GameFolder(_, path) => Some(path.clone()),
        };
        match Draft::new(path.clone()) {
            Ok(d) => {
                self.pending_folder = None;
                match change {
                    Change::OpenIni(path) if d.exists() => Operation::OpenIni.file(&path),
                    Change::GameFolder(folder, _) => {
                        if d.exists() {
                            Operation::RecorderFolder.folder(&folder);
                        } else {
                            self.pending_folder = Some(folder);
                        }
                    }
                    _ => {}
                }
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
        }
    }

    fn modes(&mut self, ui: &mut egui::Ui) {
        let d = self.draft.as_mut().unwrap();
        let current = d.preset();
        ui.horizontal_wrapped(|ui| {
            ui.strong(tr("Recording presets"));
            for preset in Preset::ALL {
                let active = current == Some(preset);
                if ui.selectable_label(active, preset.title())
                    .on_hover_text(preset.description()).clicked() && !active
                {
                    self.proposed = Some(preset);
                }
            }
            if ui.small_button(tr("Edit actor fields")).clicked() {
                self.tab = Tab::Custom;
            }
        });
        if !d.on("enabled") {
            ui.small(tr("Recording off"));
        } else if d.on("diagnostic_only") {
            ui.small(tr("Startup checks only"));
        } else {
            if let Some(preset) = current {
                ui.small(preset.description());
            } else if !d.on("demo") {
                ui.small(tr("Log"));
            }
            if d.on("demo") {
                ui.small(tr("Demos are a work in progress in 0.9.3. Some visuals may be missing or look wrong."));
            }
        }
        ui.separator();
    }

    fn review_mode(&mut self, ui: &mut egui::Ui, mode: Preset) {
        ui.heading(mode.title());
        ui.label(mode.description());
        ui.label(tr("These changes replace the listed values in your draft. Edit any rule before saving the INI."));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Apply to draft")).clicked() {
                self.draft.as_mut().unwrap().apply(mode);
                self.proposed = None;
                self.tab = Tab::Rules;
                self.group = 0;
                self.search.clear();
                self.problem.clear();
                self.note.clear();
            }
            if ui.button(tr("Keep editing")).clicked() {
                self.proposed = None;
            }
        });
        ui.separator();
        ui.strong(tr("INI key    Draft  →  Preset"));
        egui::ScrollArea::vertical().id_salt("mode_changes").show(ui, |ui| {
            let draft = &self.draft.as_ref().unwrap().values;
            for (key, next) in mode.values() {
                let current = &draft[key];
                if current != next {
                    ui.monospace(format!("{key}    {current}  →  {next}"));
                }
            }
        });
    }

    fn files(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("New INI")).on_hover_text(tr("Start a new file with the plugin defaults.")).clicked(){
                self.request(Change::Load(None));
            }
            let dir = self.draft.as_ref().and_then(|d| d.path.as_deref()?.parent()).map(Path::to_owned);
            if ui.button(tr("Open INI…")).clicked()
                && let Some(path)=Operation::OpenIni.dialog(dir.as_deref()).add_filter(tr("Recorder settings"),&["ini"]).pick_file(){
                self.request(Change::OpenIni(path));
            }
            if ui.button(tr("Choose game folder…")).on_hover_text(tr("Open the installed INI, or prepare one beside the game plugins.")).clicked()
                && let Some(p)=Operation::RecorderFolder.dialog(dir.as_deref().filter(|dir| game_ini(dir).is_some())).set_title(tr("Choose CastleCrashers or its plugins folder")).pick_folder(){
                if let Some(path)=game_ini(&p) {
                    self.request(Change::GameFolder(p, path));
                }else if p.join("castle.exe").is_file(){
                    self.problem=tr(super::update_view::RECORDER_SETUP).into();
                }else{self.problem=tr("Choose the CastleCrashers folder containing castle.exe and plugins, or its plugins folder.").into();}
            }
            if let Some(d)=&self.draft && let Some(path)=d.path.clone() && ui.button(tr("Reload")).clicked() {
                self.request(Change::Load(Some(path)));
            }
        });
        if let Some(d) = &self.draft {
            if let Some(p) = &d.path {
                let prefix = tr(if d.exists() { "Editing" } else { "New file" });
                ui.small(format!("{prefix}   {}", p.display()));
            } else {
                ui.small(tr("New file   ·   Choose your game folder to edit its INI, or use Save as to create a copy."));
            }
        }
        ui.separator();
    }

    fn save(&mut self, as_copy: bool) {
        let d = self.draft.as_mut().unwrap();
        let picked = as_copy || d.path.is_none();
        let path = if picked {
            let dialog = Operation::SaveIni.dialog(d.path.as_deref().and_then(Path::parent))
                .set_title(tr("Save recorder settings"))
                .add_filter(tr("Recorder settings"), &["ini"])
                .set_file_name(NAME);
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
                if picked {
                    Operation::SaveIni.file(&path);
                }
                if let Some(folder) = self.pending_folder.take()
                    && game_ini(&folder).as_ref() == Some(&path)
                {
                    Operation::RecorderFolder.folder(&folder);
                }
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
                    egui::Button::new(tr(if original {
                        "Copy default INI"
                    } else {
                        "Copy INI"
                    })),
                )
                .clicked()
                && let Ok(text) = &result
            {
                ui.ctx().copy_text(text.clone());
                self.note = "Copied to the clipboard.".into();
            }
            ui.small(tr(if original {
                "Read only   ·   The original file supplied with the recorder."
            } else {
                "Read only   ·   Changes appear here before you save."
            }));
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
                            "{} ({})", tr("Differences from defaults"),
                            differences.len()
                        ))
                        .show(ui, |ui| {
                            ui.small(tr("INI key    Default  →  Draft"));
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
        let rect = ctx.content_rect();
        let size = egui::vec2(738., 678.).min(rect.size() * 0.9);
        egui::Window::new(tr("Recording settings  ·  castle-telemetry.ini"))
            .id(egui::Id::unique("recorder_ini"))
            .collapsible(false)
            .open(&mut open)
            .default_pos(rect.center()-size*0.5)
            .default_size(size)
            .min_width(340.)
            .resizable(true)
            .show(ctx,|ui|{
                if self.confirm.is_some(){
                    ui.strong(tr("Discard the unsaved changes to this INI?"));
                    ui.horizontal(|ui|{
                        if ui.button(tr("Keep editing")).clicked(){self.confirm=None;}
                        if ui.button(tr("Discard changes")).clicked() && let Some(c)=self.confirm.take(){self.apply(c);}
                    });
                    return;
                }
                if let Some(mode) = self.proposed {
                    self.review_mode(ui, mode);
                    return;
                }
                self.files(ui);
                self.modes(ui);
                ui.horizontal_wrapped(|ui|{
                    for (tab,title) in [(Tab::Rules,"Standard rules"),(Tab::Custom,"Custom rules"),(Tab::Preview,"INI preview"),(Tab::DefaultIni,"Default INI")] {
                        if ui.selectable_value(&mut self.tab,tab,tr(title)).changed(){self.note.clear();}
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
                        if target && ui.add_enabled(enabled && (dirty||creating),egui::Button::new(tr("Save INI"))).clicked(){self.save(false);}
                        if ui.add_enabled(enabled,egui::Button::new(tr("Save as…"))).clicked(){self.save(true);}
                        if ui.add_enabled(dirty,egui::Button::new(tr("Undo all edits"))).clicked(){
                            self.draft.as_mut().unwrap().revert();self.note.clear();self.problem.clear();
                        }
                        ui.strong(tr(summary));
                        if dirty {ui.weak(tr("Unsaved"));}
                    } else if ui.add_enabled(self.draft.as_ref().unwrap().preset() != Some(Preset::Log), egui::Button::new(tr("Use defaults in draft"))).on_hover_text(tr("Restore standard values. Keep comments and unknown settings. Review before saving.")).clicked(){
                        self.proposed = Some(Preset::Log);
                    }
                });
                if !self.problem.is_empty(){
                    ui.colored_label(ui.visuals().error_fg_color,tr(&self.problem));
                }else if let Some(msg)=issue.filter(|_|!locked) {
                    ui.colored_label(ui.visuals().error_fg_color,msg);
                }else if !self.note.is_empty(){ui.label(tr(&self.note));}
                else if locked {ui.weak(tr("Viewing this file leaves your draft and installed settings unchanged."));}
                else{ui.weak(tr("Save beside the DLL in CastleCrashers\\plugins. Changes apply on the next game launch."));}
            });
        if !open {
            self.request(Change::Close);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn issue_008_game_folder_waits_for_confirmation_and_successful_save() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().to_owned();
        std::fs::create_dir(folder.join("plugins")).unwrap();
        std::fs::write(folder.join("castle.exe"), []).unwrap();
        let ini = game_ini(&folder).unwrap();
        let mut editor = Editor::default();
        editor.launch(None);
        editor.draft.as_mut().unwrap().values.insert("enabled".into(), "0".into());
        editor.request(Change::GameFolder(folder.clone(), ini.clone()));
        assert!(editor.confirm.is_some() && editor.pending_folder.is_none());
        let confirmed = editor.confirm.take().unwrap();
        editor.apply(confirmed);
        assert_eq!(editor.pending_folder.as_ref(), Some(&folder));
        std::fs::write(&ini, b"changed elsewhere").unwrap();
        editor.save(false);
        assert!(!editor.problem.is_empty());
        assert_eq!(editor.pending_folder.as_ref(), Some(&folder));
        std::fs::remove_file(&ini).unwrap();
        editor.save(false);
        assert!(editor.problem.is_empty() && editor.pending_folder.is_none());
        assert!(ini.is_file());
    }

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
