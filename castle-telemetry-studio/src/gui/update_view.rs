use super::*;
use castle_telemetry_studio::update::{self, Applied, Install, Online, PRODUCT, Plan};
use std::sync::atomic::{AtomicBool, Ordering};
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Preferences {
    startup: bool,
    keep_backups: bool,
    plugins: Option<PathBuf>,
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
    plan: Option<Plan>,
    done: Option<Applied>,
    cancel: Arc<AtomicBool>,
    rx: Option<mpsc::Receiver<Event>>,
}
fn location() -> Option<PathBuf> {
    super::settings_path().map(|p| p.with_file_name("updates.json"))
}
const STEAM_OPTION: &str = "-cct-check-updates";

impl Panel {
    pub(super) fn game_plugins(&self) -> Option<&std::path::Path> {
        self.prefs.plugins.as_deref()
    }

    fn steam_option(&mut self, ui: &mut egui::Ui) -> egui::Response {
        ui.strong("Check when Castle Crashers starts");
        ui.label("In your Steam Library, right-click Castle Crashers. Open Properties, then find Launch Options under General.");
        let copy = ui
            .horizontal_wrapped(|ui| {
                ui.code(STEAM_OPTION);
                let copy = ui.button("Copy launch option");
                let now = ui.input(|i| i.time);
                if copy.clicked() {
                    ui.ctx().copy_text(STEAM_OPTION.to_owned());
                    self.copied_until = Some(now + 2.0);
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_secs(2));
                }
                if self.copied_until.is_some_and(|end| now < end) {
                    ui.strong("Copied");
                }
                copy
            })
            .inner;
        ui.label(
            "Paste this option after any others, separated by a space. Remove it to stop checking.",
        );
        ui.weak("Requires both game plugins from 0.7.6 or later. The helper checks GitHub in the background and only shows a notice for a newer release. Close the game and use Studio to install it.");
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
    pub(super) fn show(&mut self, ctx: &egui::Context, busy: bool) {
        self.poll();
        if !self.open {
            return;
        }
        if self.working && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose)
        }
        let mut open = true;
        let mut later = false;
        let mut start = false;
        let mut check = false;
        egui::Window::new("Studio updates").collapsible(false).open(&mut open).default_pos(ctx.content_rect().center()-egui::vec2(296.,(ctx.content_rect().height()*0.45).min(326.))).default_width(576.).default_height((ctx.content_rect().height()*0.86).min(608.)).vscroll(true).show(ctx,|ui|{
   ui.set_max_width(600.);
   ui.horizontal_wrapped(|ui|{
    ui.strong(format!("Castle Telemetry {PRODUCT}"));
    if let Some(plan)=&self.plan{ui.label(format!("Available  {}",plan.release.version));}
    if self.rx.is_some(){ui.spinner();}
   });
   ui.add_space(3.);
   if let Some(done)=&self.done{
    ui.heading("Update installed");
    ui.label("The files have been verified. Restart Studio to reload the packs and program.");
    for path in &done.backups{ui.label(format!("Backup folder  {}",path.display()));}
    for path in &done.leftovers{ui.label(format!("Could not remove temporary file  {}",path.display()));}
    if ui.add_enabled(!busy,egui::Button::new("Restart Studio")).clicked(){
     if let Some(exe)=done.restart.clone().or_else(||std::env::current_exe().ok()){
      match std::process::Command::new(exe).spawn(){Ok(_)=>ctx.send_viewport_cmd(egui::ViewportCommand::Close),Err(e)=>self.error=format!("Start Studio manually. {e}")}
     }
    }
    if !self.error.is_empty(){ui.label(&self.error);}
    return
   }
   if ui.checkbox(&mut self.prefs.startup,"Check when Studio starts and ask before updating").changed(){self.save()}
   ui.label("Studio checks public releases on GitHub. The check sends no recordings, player names, local paths or settings. Only release information is fetched before you approve.");
   ui.separator();
   self.steam_option(ui);
   ui.separator();
   ui.strong("Game plugins");
   ui.add_enabled_ui(self.rx.is_none(),|ui|{
    if let Some(dir)=self.prefs.plugins.clone(){
     ui.label(dir.display().to_string());
     ui.label("Also replace the matching recorder DLL and artwork helper here. Close the game and let the helper finish first.");
     if ui.button("Stop updating the game folder").clicked(){self.prefs.plugins=None;self.save();self.plan=None;check=true;}
    }else{
     ui.label("Game folder updates are off. To update an installed DLL and helper, select the plugins folder beside castle.exe.");
     if ui.button("Choose game plugins folder…").clicked() && let Some(dir)=rfd::FileDialog::new().set_title("Choose CastleCrashers\\plugins with the existing telemetry pair").pick_folder(){
      match update::plugin_pair(&dir){
       Ok(_)=>{self.prefs.plugins=Some(dir);self.save();self.plan=None;check=true;},
       Err(e)=>{self.error=format!("{e:#}");self.plan=None}
      }
     }
    }
   });
   ui.separator();
   ui.strong("What will change");
   if ui.add_enabled(!self.working, egui::Checkbox::new(&mut self.prefs.keep_backups,"Keep backups after updating")).changed(){self.save()}
   if self.prefs.keep_backups {
    ui.weak("Previous versions of replaced files stay in telemetry-update-backups for manual recovery.");
   } else {
    ui.weak("Studio keeps temporary copies for rollback until installation succeeds. Existing backups stay in place.");
   }
   ui.label("After approval, Studio downloads the changed files and new official packs and checks their SHA-256 hashes. If partial downloads are unavailable it may fetch the entire ZIP.");
   ui.label("Your INI, loader, other plugins, custom packs, game data and recordings stay in place. Close the game and let the artwork helper finish first. Studio needs write access and never asks for administrator rights.");
   if let Some(plan)=&self.plan{
    ui.separator();ui.strong(format!("{} file changes · {:.1} MB download · up to {:.1} MB",plan.changes.len(),plan.download_bytes()as f64/1e6,plan.release.zip_size as f64/1e6));
    egui::ScrollArea::vertical().id_salt("update-paths").max_height(182.).show(ui,|ui|{
     for c in &plan.changes{
      let verb=if c.old.is_some(){"Replace"}else{"Add"};
      ui.strong(format!("{verb}  {}",c.entry.title()));
      if let Some(old)=&c.old && old!=&c.new{ui.label(format!("From  {}",old.display()));}
      ui.label(format!("To  {}",c.new.display()));ui.add_space(3.);
     }
    });
   }
   if !self.note.is_empty(){ui.label(&self.note);}
   for issue in [&self.error,&self.config_error]{if !issue.is_empty(){ui.colored_label(ui.visuals().warn_fg_color,issue);}}
   if busy&&!self.working{ui.label("Pause playback and finish any file operations to update.");}
   ui.separator();
   ui.horizontal_wrapped(|ui|{
    if self.working{
     if !self.note.starts_with("Installing")&&ui.button("Cancel download").clicked(){self.cancel.store(true,Ordering::Relaxed);}
    }else{
     if self.plan.is_some() && ui.add_enabled(!busy&&self.rx.is_none(),egui::Button::new("Download and install").selected(true)).clicked(){start=true}
     if ui.add_enabled(self.rx.is_none(),egui::Button::new("Check for updates")).clicked(){check=true}
     if ui.button(if self.plan.is_some(){"Not now"}else{"Close"}).clicked(){later=true}
     ui.hyperlink_to("Release notes","https://github.com/JunkSphere/castle-telemetry/releases/latest");
    }
   });
  });
        if check {
            self.check(ctx, true)
        }
        if start {
            self.install(ctx)
        }
        if !self.working && (!open || later) {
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
