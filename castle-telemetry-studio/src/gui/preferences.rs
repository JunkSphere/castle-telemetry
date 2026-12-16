use castle_telemetry_studio::vanilla::Edition;
// One input map for file actions, transport, panels, overlays and field pins.
use super::*;
use super::defaults as reset;
use anyhow::{Context, Result, ensure};
use std::io::Write;

type Swatches = [[u8; 3]; 8];

fn base_visuals(light: bool) -> egui::Visuals {
    if light { egui::Visuals::light() } else { egui::Visuals::dark() }
}

fn base_colours(light: bool) -> Swatches {
    let v = base_visuals(light);
    let rgb = |c: Color32| [c.r(), c.g(), c.b()];
    let [canvas, grid, plot, inactive] = if light {
        [[239, 244, 250], [204, 215, 226], [37, 92, 135], [75, 89, 106]]
    } else {
        [[14, 21, 31], [30, 42, 55], [34, 77, 100], [50, 60, 72]]
    };
    [
        rgb(v.panel_fill), rgb(v.window_fill), rgb(v.text_color()), rgb(v.hyperlink_color),
        canvas, grid, plot, inactive,
    ]
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(super) struct Layout {
    pub sidebar: bool,
    pub status: bool,
    pub timeline: bool,
    pub file_tools: bool,
    pub art: bool,
    pub art_width: f32,
    pub sound_tab: bool,
    pub values: Option<bool>,
    pub swap: bool,
    pub art_click: bool,
    pub zoom: f32,
    pub compact: bool,
    pub speed: f64,
    pub delay_ms: u32,
    pub light: bool,
    pub custom: bool,
    pub intelligent_randomise: bool,
    pub panel: [u8; 3],
    pub window: [u8; 3],
    pub text: [u8; 3],
    pub accent: [u8; 3],
    pub canvas: [u8; 3],
    pub grid: [u8; 3],
    pub plot: [u8; 3],
    pub inactive: [u8; 3],
    // An edited palette keeps its original preset for every Default button.
    // Dark and Light already have the light flag. Named presets use stable
    // names so that adding to or reordering the list won't move a reset.
    #[serde(skip_serializing_if = "Option::is_none")]
    colour_preset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    saved_preset: Option<String>,
    // Only present while a hand-edited palette is stored behind a preset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) saved_colours: Option<(bool, Swatches)>,
    pub bindings: BTreeMap<String, String>,
}
impl Default for Layout {
    fn default() -> Self {
        let [panel, window, text, accent, canvas, grid, plot, inactive] = base_colours(false);
        Self {
            sidebar: true,
            status: true,
            timeline: true,
            file_tools: true,
            art: false,
            art_width: 344.,
            sound_tab: false,
            values: None,
            swap: false,
            art_click: true,
            zoom: 1.,
            compact: false,
            speed: 1.,
            delay_ms: 180,
            light: false,
            custom: false,
            intelligent_randomise: true,
            panel,
            window,
            text,
            accent,
            canvas,
            grid,
            plot,
            inactive,
            colour_preset: None,
            saved_preset: None,
            saved_colours: None,
            bindings: defaults(),
        }
    }
}
fn defaults() -> BTreeMap<String, String> {
    [
        ("play", "Space"),
        ("back", "Left"),
        ("next", "Right"),
        ("prev_scene", "PageUp"),
        ("next_scene", "PageDown"),
        ("first", "Home"),
        ("last", "End"),
        ("settings", "Ctrl+Comma"),
        ("help", "F1"),
        ("open", "Ctrl+O"),
        ("camera_home", "C"),
        ("zoom_in", "Plus"),
        ("zoom_out", "Minus"),
        ("select", "Ctrl+E"),
        ("tab0", "Ctrl+1"),
        ("tab1", "Ctrl+2"),
        ("tab2", "Ctrl+3"),
        ("tab3", "Ctrl+4"),
        ("art", "Ctrl+L"),
        ("view", "Ctrl+B"),
        ("targets", "Ctrl+H"),
        ("toggle.hitboxes", "H"),
        ("art_up", "Up"),
        ("art_down", "Down"),
    ]
    .into_iter()
    .map(|(a, b)| (a.into(), b.into()))
    .collect()
}
const COMMANDS: &[(&str, &str, &str)] = &[
    ("Playback", "play", "Play or pause"),
    ("Playback", "back", "Previous tick / hold to reverse"),
    ("Playback", "next", "Next tick / hold to advance"),
    ("Playback", "prev_scene", "Previous scene"),
    ("Playback", "next_scene", "Next scene"),
    ("Playback", "first", "First tick"),
    ("Playback", "last", "Last tick"),
    ("Playback", "slower", "Slower"),
    ("Playback", "faster", "Faster"),
    ("Playback", "speed_reset", "Normal speed"),
    ("Playback", "mark_in", "Set left endpoint"),
    ("Playback", "mark_out", "Set right endpoint"),
    ("View", "settings", "Settings"),
    ("View", "help", "Help"),
    ("View", "updates", "Check for updates"),
    ("View", "view", "Display sidebar"),
    ("View", "status", "Status bar"),
    ("View", "tools", "Quick actions"),
    ("View", "timeline", "Timeline"),
    ("View", "live", "Live values"),
    ("View", "art", "Art library"),
    ("View", "targets", "Hitbox targets"),
    ("View", "display", "Display checklist"),
    ("View", "inspect", "Inspect"),
    ("View", "raw", "Raw fields"),
    ("View", "tab0", "Positions"),
    ("View", "tab1", "Entities"),
    ("View", "tab2", "ActionScript calls"),
    ("View", "tab3", "RNG"),
    ("View", "tab4", "Session"),
    ("View", "tab5", "Unscoped / stats"),
    ("View", "tab6", "Inputs"),
    ("View", "tab7", "Sounds"),
    ("Playback", "mute_audio", "Toggle sound playback"),
    ("Camera", "camera_home", "Centre on camera"),
    ("Camera", "fit_camera", "Fit camera"),
    ("Camera", "follow", "Follow camera"),
    ("Camera", "fit", "Fit entities"),
    ("Camera", "zoom_in", "Zoom in"),
    ("Camera", "zoom_out", "Zoom out"),
    ("Camera", "pan_left", "Pan left"),
    ("Camera", "pan_right", "Pan right"),
    ("Camera", "pan_up", "Pan up"),
    ("Camera", "pan_down", "Pan down"),
    ("Lists", "art_up", "Previous visible row in the selected list"),
    ("Lists", "art_down", "Next visible row in the selected list"),
    ("Library", "art_play", "Play or pause artwork, preview a sound"),
    ("Art", "art_back", "Preview previous frame"),
    ("Art", "art_next", "Preview next frame"),
    ("Library", "art_hide", "Toggle selected artwork or sound"),
    ("Analysis", "graphs", "Graphs"),
    ("Analysis", "custom", "Custom analysis"),
    ("Analysis", "damage", "Damage, DPS and healing"),
    ("Analysis", "zero", "Damage at zero HP"),
    ("Analysis", "rng-coherence", "RNG coherence"),
    ("Analysis", "gear", "Weapon stats"),
    ("Analysis", "crits", "Critical hits"),
    ("Analysis", "items", "Item drops"),
    ("Analysis", "carry", "kill cactus finger grope"),
    ("Files", "open", "Open a recording"),
    ("Files", "recover", "Recover a recording"),
    ("Files", "recorder", "Recording settings (INI)"),
    ("Files", "split", "Split for sharing"),
    ("Files", "extract", "Export original streams"),
    ("Files", "select", "Export selection"),
    ("Files", "compact", "Compact copy"),
    ("Files", "auto", "Auto artwork"),
    ("Files", "embed", "Embed artwork"),
    ("Files", "shared", "Use vanilla pack"),
    ("Files", "mod_pack", "Use Troll Mod 5.1.2 pack"),
    ("Files", "restore", "Make self-contained"),
];
pub(super) fn commands(fields: &[Field]) -> Vec<(String, String)> {
    let mut rows = COMMANDS
        .iter()
        .map(|&(group, key, name)| (key.to_owned(), format!("{group}  /  {name}")))
        .collect::<Vec<_>>();
    for k in TOGGLES {
        rows.push((
            format!("toggle.{k}"),
            format!("Display  /  {}", k.replace('_', " ")),
        ))
    }
    for (key, name) in label_options::TYPES {
        rows.push((format!("label.{key}"), format!("Labels  /  {name}")))
    }
    for (n, k) in ["Melee", "Projectile", "Magic", "Explosion", "Fire"]
        .iter()
        .enumerate()
    {
        rows.push((format!("box{n}"), format!("Hitboxes  /  {k}")))
    }
    for f in fields {
        if let Ok(key) = serde_json::to_string(f) {
            rows.push((
                format!("pin.{key}"),
                format!("Pin  /  {}  /  {}", f.group(), f.name()),
            ))
        }
    }
    rows
}
enum PendingProfile {
    Import(Box<Settings>),
    Defaults,
}

impl PendingProfile {
    fn apply(self, current: &mut Settings) {
        match self {
            Self::Import(mut profile) => {
                // These filters belong to the open recording and aren't
                // exported. Keep the live choices made up to confirmation.
                profile.hidden_types = std::mem::take(&mut current.hidden_types);
                profile.hidden_placements = std::mem::take(&mut current.hidden_placements);
                profile.hidden_label_types = std::mem::take(&mut current.hidden_label_types);
                *current = *profile;
            }
            Self::Defaults => *current = Settings::default(),
        }
    }
}

#[derive(Default)]
pub(super) struct Dialog {
    pub open: bool,
    pub notice: String,
    tab: usize,
    pub(super) listen: Option<String>,
    selected_command: Option<String>,
    command_window: Option<(f32, f32)>,
    search: String,
    applied: Option<Palette>,
    pub(super) zoom_preview: Option<f32>,
    assigned_only: bool,
    pub call: String,
    pending: Option<PendingProfile>,
    cleanup: super::cleanup::Cleanup,
    pub(super) cache_location: super::cache_location::Location,
    pub(super) history: super::settings_undo::History,
    #[cfg(windows)]
    pub(super) shortcut: super::shortcut::Shortcut,
}
#[derive(Clone, Copy, PartialEq)]
struct Palette {
    light: bool,
    custom: bool,
    panel: [u8; 3],
    window: [u8; 3],
    text: [u8; 3],
    accent: [u8; 3],
    compact: bool,
    zoom: f32,
}
pub(super) fn rgb([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}
pub(super) fn chord(key: egui::Key, mods: egui::Modifiers) -> String {
    let mut s = String::new();
    if mods.ctrl || mods.mac_cmd {
        s.push_str("Ctrl+");
    }
    if mods.alt {
        s.push_str("Alt+");
    }
    if mods.shift {
        s.push_str("Shift+");
    }
    s.push_str(key.name());
    s
}
fn valid_chord(s: &str) -> bool {
    let mut part = s;
    for prefix in ["Ctrl+", "Alt+", "Shift+"] {
        part = part.strip_prefix(prefix).unwrap_or(part)
    }
    egui::Key::from_name(part).is_some_and(|k| k != egui::Key::Escape && k.name() == part)
}
fn bind(map: &mut BTreeMap<String, String>, key: &str, value: String) -> Option<String> {
    let old = map
        .iter()
        .find(|(k, v)| *v == &value && *k != key)
        .map(|(k, _)| k.clone());
    if let Some(k) = &old {
        map.remove(k);
    }
    map.insert(key.to_owned(), value);
    old
}
pub(super) fn write_json(p: &std::path::Path, bytes: &[u8]) -> Result<()> {
    let parent = p
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut t = tempfile::NamedTempFile::new_in(parent)?;
    t.write_all(bytes)?;
    t.as_file().sync_all()?;
    t.persist(p)?;
    Ok(())
}
impl Settings {
    pub(super) fn local_save(&self) -> Result<()> {
        if !cfg!(test) {
            write_json(
                &settings_path().context("No configuration directory")?,
                &serde_json::to_vec_pretty(self)?,
            )?;
        }
        Ok(())
    }
    pub(super) fn sanitize(&mut self) -> Result<()> {
        self.styles.sanitize();
        self.ui.normalize_colours();
        self.limit = self.limit.clamp(parts::MIN_LIMIT, split::MAX_LIMIT);
        self.audio_gain=self.audio_gain.clamp(0.,1.);
        self.ui.speed = self.ui.speed.clamp(0.25, 8.);
        self.ui.delay_ms = self.ui.delay_ms.clamp(50, 1000);
        self.ui.zoom = self.ui.zoom.clamp(0.75, 1.75);
        self.ui.art_width = self.ui.art_width.clamp(176., 760.);
        let mut used = BTreeSet::new();
        for (k, v) in &self.ui.bindings {
            ensure!(
                k.len() <= 1024 && valid_chord(v),
                "Invalid shortcut for {k}"
            );
            ensure!(used.insert(v), "Duplicate shortcut {v}");
        }
        Ok(())
    }
    fn encode_profile(&self) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec_pretty(
            &serde_json::json!({"format":"castle-studio-settings","version":1,"preferences":self}),
        )?)
    }
    fn decode_profile(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() <= 4 * 1024 * 1024, "Profile larger than 4 MiB");
        let v: Value = serde_json::from_slice(bytes)?;
        ensure!(
            v["format"] == "castle-studio-settings"
                && v["version"] == 1
                && v["preferences"].is_object(),
            "Expected a Studio settings profile (v1)"
        );
        let mut settings: Self = serde_json::from_value(v["preferences"].clone())?;
        settings.sanitize()?;
        Ok(settings)
    }
    fn import(path: &std::path::Path) -> Result<Self> {
        use std::io::Read;
        let mut bytes = Vec::new();
        std::fs::File::open(path)?
            .take(4 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)?;
        Self::decode_profile(&bytes)
    }
}
impl App {
    pub(super) fn theme(&mut self, ctx: &egui::Context) {
        let u = &self.settings.ui;
        let palette = Palette {
            light: u.light,
            custom: u.custom,
            panel: u.panel,
            window: u.window,
            accent: u.accent,
            text: u.text,
            compact: u.compact,
            zoom: u.zoom,
        };
        if self.prefs.applied == Some(palette) {
            return;
        }
        if self.prefs.applied.as_ref().map(|v| v.zoom) != Some(u.zoom)
            && (u.zoom - ctx.zoom_factor()).abs() > 0.001
        {
            ctx.set_zoom_factor(u.zoom)
        }
        self.prefs.applied = Some(palette);
        let v = u.visuals();
        self.home_icon.refresh(ctx, v.hyperlink_color, v.panel_fill);
        ctx.set_visuals(v);
        ctx.global_style_mut(|style| {
            style.spacing.item_spacing = if u.compact {
                Vec2::new(5., 2.)
            } else {
                Vec2::new(8., 3.)
            };
        });
    }
    pub(super) fn config_menu(&mut self, ui: &mut egui::Ui) {
        super::navigation::toolbar_menu(ui, "View", |ui| {
            let d = &reset::settings().ui;
            let u = &mut self.settings.ui;
            reset::checkbox(ui, &mut u.sidebar, d.sidebar, "Display sidebar");
            reset::checkbox(ui, &mut u.timeline, d.timeline, "Timeline");
            reset::checkbox(ui, &mut u.file_tools, d.file_tools, "Quick actions");
            reset::checkbox(ui, &mut u.status, d.status, "Status bar");
            ui.separator();
            if reset::checkbox(ui, &mut self.world.open, d.art, "Art and sound library").changed()
                && self.world.open
            {
                self.tab = 0;
            }
            ui.horizontal(|ui| {
                if ui.selectable_label(self.live_visible(), "Live values").clicked() {
                    self.tab = 0;
                    self.live.mode = Some(!self.live_visible());
                }
                if reset::button(ui, self.live.mode != d.values, "Restore automatic visibility") {
                    self.live.mode = d.values;
                }
            });
            if reset::checkbox(ui, &mut self.targets.open, false, "Hitbox targets").changed()
                && self.targets.open
            {
                self.tab = 0;
                self.settings.hitboxes = true;
            }
            reset::checkbox(ui, &mut self.settings.ui.swap, d.swap, "Swap left and right panels");
            ui.separator();
            ui.horizontal(|ui| self.settings.ui.schemes(ui));
            if ui.button("Reset layout").clicked() {
                self.reset_layout();
                ui.close();
            }
        });
    }
    fn reset_layout(&mut self) {
        let d = &reset::settings().ui;
        let s = &mut self.settings.ui;
        s.sidebar = d.sidebar;
        s.timeline = d.timeline;
        s.file_tools = d.file_tools;
        s.status = d.status;
        s.swap = d.swap;
        s.zoom = d.zoom;
        s.compact = d.compact;
        s.art_width = d.art_width;
        self.prefs.zoom_preview = None;
        self.world.open = d.art;
        self.world.sound_tab = d.sound_tab;
        self.live.mode = d.values;
        self.targets.open = false;
    }
    pub(super) fn sync_layout(&mut self) {
        self.settings.ui.speed = self.speed;
        self.settings.ui.art = self.world.open;
        self.settings.ui.sound_tab = self.world.sound_tab;
        self.settings.ui.values = self.live.mode;
    }
    pub(super) fn restore_layout(&mut self) {
        self.prefs.applied = None;
        self.settings.ui.normalize_colours();
        self.speed = self.settings.ui.speed;
        self.world.open = self.settings.ui.art;
        self.world.sound_tab = self.settings.ui.sound_tab;
        self.live.mode = self.settings.ui.values;
    }
    pub(super) fn vanilla_copy(&mut self, pack: Option<Edition>) {
        if self.busy {
            return;
        }
        if let Some(info) = &self.info
            && let Some(art) = &info.assets
        {
            if art.pack_preview.is_some() {
                self.status = "A preview stays local. Use File → Auto artwork with matching game files to build a shareable copy.".into();
                return;
            }
            let stem = info.path.file_stem().unwrap_or_default().to_string_lossy();
            if let Some(path) = rfd::FileDialog::new()
                .set_title("Save a new artwork recording")
                .set_file_name(format!(
                    "{stem}-{}.cctlog",
                    match pack {
                        None => "full",
                        Some(Edition::Vanilla0614) => "vanilla",
                        Some(Edition::Mod(_)) => "mod",
                        Some(_) => "troll-mod-5.1.2",
                    }
                ))
                .add_filter("Telemetry", &["cctlog"])
                .save_file()
            {
                self.work(Work::Vanilla(info.path.clone(), path, pack))
            }
        }
    }
    pub(super) fn preferences(&mut self, ctx: &egui::Context) {
        self.sync_layout();
        if !self.prefs.open {
            #[cfg(windows)]
            self.prefs.shortcut.clear();
            self.prefs.pending = None;
            self.prefs.listen = None;
            self.prefs.cleanup.reset();
            self.prefs.cache_location = Default::default();
            return;
        }
        let mut open = true;
        let background_loading = self.background_loading();
        let mut save = false;
        egui::Window::new("Studio settings").collapsible(false).id(egui::Id::unique("studio_preferences"))
          .open(&mut open).default_width(700.).default_height(570.).resizable(true).vscroll(false)
          .show(ctx,|ui|{
            ui.horizontal_wrapped(|ui| {
                for (i, title) in ["Appearance", "Shortcuts", "Sharing", "Recordings"].iter().enumerate() {
                    if ui.selectable_value(&mut self.prefs.tab, i, *title).changed() {
                        self.prefs.cleanup.reset();
                        self.prefs.cache_location = Default::default();
                        self.prefs.listen = None;
                        self.prefs.pending = None;
                        self.prefs.notice.clear();
                    }
                }
            });
            ui.separator();
            let avail=(ui.available_height()-56.).max(180.);
            ui.allocate_ui(Vec2::new(ui.available_width(),avail),|ui|{
               match self.prefs.tab{
                0=>{egui::ScrollArea::vertical().id_salt("settings-appearance").show(ui, |ui| self.appearance(ui));},
                1=>self.key_editor(ui),
                3=>{egui::ScrollArea::vertical().id_salt("settings-recordings").show(ui, |ui| {
                    let current = self.info.as_ref().map(|i| i.path.as_path());
                    ui.heading("Opening recordings");
                    self.opening.reopen_options(ui, current);
                    ui.separator();
                    ui.heading("Artwork");
                    self.opening.options(ui, false, current);
                    reset::checkbox(
                        ui, &mut self.settings.show_artwork_notice,
                        reset::settings().show_artwork_notice, "Ask to cache artwork when none is available",
                    );
                    ui.separator();
                    ui.heading("Artwork cache");
                    self.prefs.cache_location.settings(ui, self.busy || self.playing || background_loading);
                    ui.label("Studio keeps up to 512 MiB of generated artwork for up to 30 days. Clearing it leaves your recordings, open tabs and installed packs intact.");
                    self.prefs.cleanup.ui(ui, self.updates.game_plugins(), current, self.busy || self.playing || background_loading);
                });},
                _=>{
                    ui.heading("Share a Studio profile");
                    ui.label("Includes layout, colours, shortcuts, playback speed, overlays, pinned fields, display filters and split size. Custom field names may identify a mod.");
                    ui.weak("Recordings, artwork, input history and DLL configuration stay separate.");
                    ui.separator();
                    ui.horizontal_wrapped(|ui|{
                        if ui.button("Export settings…").clicked() && let Some(p)=rfd::FileDialog::new().set_file_name("castle-settings.json").add_filter("Studio profile",&["json"]).save_file(){
                            self.prefs.notice=match self.settings.encode_profile().and_then(|v|write_json(&p,&v)){Ok(())=>"Profile exported.".into(),Err(e)=>format!("Export failed · {e}")};
                        }
                        if ui.button("Import settings…").clicked() && let Some(p)=rfd::FileDialog::new().add_filter("Studio profile",&["json"]).pick_file(){
                            self.prefs.pending = None;
                            match Settings::import(&p) {
                                Ok(s) => {
                                    self.prefs.pending = Some(PendingProfile::Import(Box::new(s)));
                                    self.prefs.notice.clear();
                                }
                                Err(e) => self.prefs.notice = format!("Import failed · {e}"),
                            }
                        }
                        if ui.button("Restore defaults…").clicked() {
                            self.prefs.pending = Some(PendingProfile::Defaults);
                            self.prefs.notice.clear();
                        }
                    });
                    if let Some(pending) = &self.prefs.pending {
                        let (question, action) = match pending {
                            PendingProfile::Import(profile) => (
                                format!("Replace your current settings with {} shortcuts and {} pinned fields?",
                                    profile.ui.bindings.len(), profile.attributes.len()),
                                "Apply profile",
                            ),
                            PendingProfile::Defaults => (
                                "Restore the default Studio profile and clear this recording’s visibility filters?".into(),
                                "Restore defaults",
                            ),
                        };
                        ui.group(|ui| { ui.label(question); });
                        ui.horizontal(|ui| {
                            if ui.button(action).clicked() && let Some(pending) = self.prefs.pending.take() {
                                pending.apply(&mut self.settings);
                                self.restore_layout();
                                self.prefs.notice = "Profile applied.".into();
                                save = true;
                            }
                            if ui.button("Cancel").clicked() { self.prefs.pending = None; }
                        });
                    }
                }
               }
            });
            ui.separator();
            ui.horizontal_wrapped(|ui|{
                self.prefs.history.button(ui, !self.updates.working());
                if ui.button("Recording settings (INI)…").on_hover_text("Edit what the game plugin records.").clicked(){
                    self.prefs.open=false;
                    self.prefs.listen=None;
                    self.open_recorder();
                }
                if !self.prefs.notice.is_empty(){ui.label(&self.prefs.notice);}else{ui.weak("Changes apply immediately and save when you close Settings.");}
            });
        });
        if !open || save || !self.prefs.open {
            self.prefs.pending = None;
        }
        if !open || save {
            self.prefs.cleanup.reset();
            self.sync_layout();
            self.prefs.listen = None;
            match self.settings.local_save() {
                Ok(()) => self.prefs.open = false,
                Err(e) => self.prefs.notice = format!("Save failed · {e}"),
            }
        }
    }
    fn appearance(&mut self, ui: &mut egui::Ui) {
        let d = &reset::settings().ui;
        let u = &mut self.settings.ui;
        ui.strong("Colours");
        ui.horizontal_wrapped(|ui| u.schemes(ui));
        u.edit_swatches(ui);
        ui.separator();
        ui.strong("Layout and playback");
        ui.horizontal_wrapped(|ui| {
            let mut value = self.prefs.zoom_preview.unwrap_or(u.zoom);
            let response = ui.add(egui::Slider::new(&mut value, 0.75..=1.75)
                .step_by(0.05).fixed_decimals(2).text("UI scale"));
            // Rescaling the pointer and slider mid-drag makes them chase each other.
            let editing = response.dragged()
                || (response.is_pointer_button_down_on() && !response.drag_stopped());
            if editing {
                self.prefs.zoom_preview = Some(value);
            } else if response.changed() || self.prefs.zoom_preview.is_some() {
                self.prefs.zoom_preview = None;
                u.zoom = value;
            }
            if reset::button(ui, u.zoom != d.zoom, "Restore 100% scale") {
                self.prefs.zoom_preview = None;
                u.zoom = d.zoom;
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::Slider::new(&mut u.delay_ms, 50..=1000).text("Hold delay (ms)"));
            if reset::button(ui, u.delay_ms != d.delay_ms, format!("Restore {} ms", d.delay_ms)) {
                u.delay_ms = d.delay_ms;
            }
        });
        reset::checkbox(ui, &mut u.compact, d.compact, "Compact spacing");
        reset::checkbox(ui, &mut u.swap, d.swap, "Put the checklist on the right and art on the left");
        reset::checkbox(ui, &mut u.art_click, d.art_click, "Select artwork by clicking it in Positions");
        reset::checkbox(ui, &mut u.sidebar, d.sidebar, "Show checklist panel");
        reset::checkbox(ui, &mut u.timeline, d.timeline, "Show timeline");
        reset::checkbox(ui, &mut u.status, d.status, "Show status bar");
        reset::checkbox(ui, &mut u.file_tools, d.file_tools, "Show quick actions");
        reset::checkbox(ui, &mut self.world.open, d.art, "Show art and sound library");
        ui.horizontal_wrapped(|ui| {
            ui.label("Library tab");
            ui.selectable_value(&mut self.world.sound_tab, false, "Art");
            ui.selectable_value(&mut self.world.sound_tab, true, "Sounds");
            if reset::button(ui, self.world.sound_tab != d.sound_tab, "Restore the Art tab") {
                self.world.sound_tab = d.sound_tab;
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::Slider::new(&mut u.art_width, 176. ..=760.).integer().text("Art library width"));
            if reset::button(ui, u.art_width != d.art_width, format!("Restore {} points", d.art_width)) {
                u.art_width = d.art_width;
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Live values");
            ui.selectable_value(&mut self.live.mode, None, "Auto");
            ui.selectable_value(&mut self.live.mode, Some(true), "Show");
            ui.selectable_value(&mut self.live.mode, Some(false), "Hide");
            if reset::button(ui, self.live.mode != d.values, "Restore automatic visibility") {
                self.live.mode = d.values;
            }
        });
        ui.separator();
        if ui.button("Reset layout").clicked() {
            self.reset_layout();
        }
        ui.small("Use Overlays for per-category line and fill opacity.");
    }

    fn key_editor(&mut self, ui: &mut egui::Ui) {
        #[cfg(windows)]
        self.prefs.shortcut.show(ui);
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.prefs.search)
                    .hint_text("Search commands or attribute names")
                    .desired_width(265.),
            );
            if ui.button("Clear").clicked() {
                self.prefs.search.clear();
            }
            ui.checkbox(&mut self.prefs.assigned_only, "Assigned only");
            if ui.button("Reset shortcuts").clicked() {
                self.settings.ui.bindings = defaults();
                self.prefs.listen = None;
            }
        });
        ui.weak("Select a command name to browse the list. Click its shortcut to assign a key combination. Escape cancels. Reassigning a key clears the old binding.");
        let mut rows = commands(&self.reference_fields);
        // A profile can contain a shortcut for a mod field absent from this
        // recording. Keep the binding accessible so it can still be cleared.
        let known = rows.iter().map(|(key, _)| key.as_str()).collect::<BTreeSet<_>>();
        let extra = self.settings.ui.bindings.keys()
            .filter(|key| !known.contains(key.as_str()))
            .map(|key| (key.clone(), format!("Other  /  {key}")))
            .collect::<Vec<_>>();
        rows.extend(extra);
        let rows: Vec<_> = rows
            .iter()
            .filter(|(key, name)| (!self.prefs.assigned_only || self.settings.ui.bindings.contains_key(key)) && attributes::matches_words(&self.prefs.search, name))
            .collect();
        let bindings = &reset::settings().ui.bindings;
        let selected = rows.iter().position(|(key, _)| self.prefs.selected_command.as_ref() == Some(key));
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(("commands", &self.prefs.search, self.prefs.assigned_only))
            .auto_shrink([false; 2]);
        if let Some(next) = list_focus::moved(ui.ctx(), "command-list", selected, rows.len()) {
            self.prefs.selected_command = Some(rows[next].0.clone());
            let pitch = 24. + ui.spacing().item_spacing.y;
            let (offset, height) = self.prefs.command_window.unwrap_or((0., ui.available_height()));
            scroll = scroll.vertical_scroll_offset(list_focus::reveal(next, pitch, offset, height));
        }
        let area = scroll
            .show_rows(ui, 24., rows.len(), |ui, range| {
                for i in range {
                    let (key, title) = rows[i];
                    ui.push_id(key, |ui| {
                        ui.horizontal(|ui| {
                            let listening = self.prefs.listen.as_ref() == Some(key);
                            let mut select = false;
                            let value = self
                                .settings
                                .ui
                                .bindings
                                .get(key)
                                .map(String::as_str)
                                .unwrap_or("Set key");
                            if ui
                                .add_sized(
                                    [148., 22.],
                                    egui::Button::new(if listening {
                                        "Press a key…"
                                    } else {
                                        value
                                    })
                                    .selected(listening),
                                )
                                .clicked()
                            {
                                self.prefs.listen = Some(key.clone());
                                select = true;
                                self.prefs.notice.clear();
                                ui.ctx().memory_mut(|m| m.stop_text_input());
                            }
                            if ui.small_button("Clear").clicked() {
                                self.settings.ui.bindings.remove(key);
                                self.prefs.listen = None;
                                select = true;
                            }
                            let original = bindings.get(key);
                            if reset::button(
                                ui,
                                original != self.settings.ui.bindings.get(key),
                                original.map_or("Unassigned", String::as_str),
                            ) {
                                select = true;
                                if let Some(default) = original {
                                    if let Some(old) = bind(&mut self.settings.ui.bindings, key, default.clone()) {
                                        self.prefs.notice = format!("Restored {default}. Cleared it from {old}.");
                                    }
                                } else {
                                    self.settings.ui.bindings.remove(key);
                                }
                                self.prefs.listen = None;
                            }
                            let selected = self.prefs.selected_command.as_ref() == Some(key);
                            if ui.add(egui::Button::selectable(selected, title.as_str()).truncate())
                                .on_hover_text(title)
                                .clicked()
                            {
                                self.prefs.listen = None;
                                select = true;
                            }
                            if select {
                                self.prefs.selected_command = Some(key.clone());
                                list_focus::claim(ui.ctx(), "command-list");
                            }
                        });
                    });
                }
            });
        self.prefs.command_window = Some((area.state.clamped_offset().y, area.inner_rect.height()));
    }
}

impl App {
    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
        self.prefs.call.clear();
        if !ctx.input(|i| i.focused) {
            self.held = None;
            self.prefs.listen = None;
            return;
        }
        if self.prefs.open {
            self.held = None;
            // Assignment starts on button release. A later click elsewhere,
            // including in Search, mustn't turn typing into a new shortcut.
            if ctx.input(|i| i.pointer.any_pressed()) || ctx.text_edit_focused() {
                self.prefs.listen = None;
            }
            if let Some(action) = self.prefs.listen.clone() {
                let mut found = None;
                ctx.input_mut(|i| {
                    i.events.retain(|e| match e {
                        egui::Event::Key {
                            key,
                            modifiers,
                            pressed: true,
                            repeat: false,
                            ..
                        } => {
                            found = Some((*key, *modifiers));
                            false
                        }
                        egui::Event::Text(_) | egui::Event::Paste(_) => false,
                        _ => true,
                    })
                });
                if let Some((key, mods)) = found {
                    self.prefs.listen = None;
                    if key != egui::Key::Escape {
                        let value = chord(key, mods);
                        self.prefs.notice = if let Some(old) =
                            bind(&mut self.settings.ui.bindings, &action, value.clone())
                        {
                            format!("Assigned {value}. Cleared it from {old}.")
                        } else {
                            format!("Assigned {value}.")
                        };
                    }
                }
            } else if ctx.input(|i| i.key_pressed(egui::Key::Escape))
                && !ctx.text_edit_focused()
                && !egui::Popup::is_any_open(ctx)
            {
                self.prefs.open = false;
            }
            return;
        }
        if ctx.text_edit_focused() || self.show_help || egui::Popup::is_any_open(ctx) {
            self.held = None;
            return;
        }
        let now = ctx.input(|i| i.time);
        let mut pressed = Vec::new();
        ctx.input_mut(|i| {
            i.events.retain(|e| {
                if let egui::Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat,
                    ..
                } = e
                {
                    let code = chord(*key, *modifiers);
                    if let Some((cmd, _)) =
                        self.settings.ui.bindings.iter().find(|(_, v)| **v == code)
                    {
                        if matches!(cmd.as_str(), "art_up" | "art_down")
                            || cmd.starts_with("art_") && (!self.world.open || self.tab != 0)
                        {
                            return true;
                        }
                        if !repeat {
                            pressed.push((cmd.clone(), *key, *modifiers));
                        }
                        return false;
                    }
                }
                true
            })
        });
        for (cmd, key, mods) in pressed {
            let loaded = !self.indices.is_empty();
            let ui = &mut self.settings.ui;
            match cmd.as_str() {
                "settings" => self.prefs.open = true,
                "recorder" if !self.busy => self.open_recorder(),
                "help" => self.show_help = true,
                "updates" => self.updates.check(ctx,true),
                "view" => ui.sidebar ^= true,
                "status" => ui.status ^= true,
                "timeline" => ui.timeline ^= true,
                "tools" => ui.file_tools ^= true,
                "display" | "inspect" | "raw" => {
                    ui.sidebar = true;
                    self.sidebar = match cmd.as_str() {
                        "inspect" => Sidebar::Inspect,
                        "raw" => Sidebar::Raw,
                        _ => Sidebar::Display,
                    };
                }
                "targets" => {
                    self.targets.open ^= true;
                    if self.targets.open {
                        self.settings.hitboxes = true;
                    }
                }
                "live" => {
                    self.tab = 0;
                    self.live.mode = Some(!self.live_visible());
                }
                "art" => {
                    self.tab = 0;
                    self.world.open ^= true;
                }
                "shared" => self.vanilla_copy(Some(Edition::Vanilla0614)),
                "mod_pack" => self.vanilla_copy(Some(Edition::Troll512v0614)),
                "restore" => self.vanilla_copy(None),
                "select" if loaded && !self.busy => {
                    self.selection = self.selection.is_none().then(|| self.current_scene_range());
                }
                "mark_in" | "mark_out" if loaded => {
                    self.mark_endpoint(cmd == "mark_in");
                }
                "back" | "next" if loaded => {
                    self.playing = false;
                    let reverse = cmd == "back";
                    self.cursor = if reverse {
                        self.cursor.saturating_sub(1)
                    } else {
                        (self.cursor + 1).min(self.indices.len() - 1)
                    };
                    self.held = Some(ArrowHold {
                        key,
                        mods,
                        reverse,
                        from: self.cursor,
                        start: now,
                    });
                }
                "play" if loaded => self.toggle_play(),
                "prev_scene" | "next_scene" | "first" | "last" if loaded => {
                    self.playing = false;
                    self.held = None;
                    let i = self
                        .scenes
                        .partition_point(|s| s.start <= self.cursor)
                        .saturating_sub(1);
                    self.cursor = match cmd.as_str() {
                        "first" => 0,
                        "last" => self.indices.len() - 1,
                        "prev_scene" => self.scenes.get(i.saturating_sub(1)).map_or(0, |s| s.start),
                        _ => self.scenes.get(i + 1).map_or(self.cursor, |s| s.start),
                    };
                }
                "slower" | "faster" | "speed_reset" => {
                    self.speed = match cmd.as_str() {
                        "slower" => (self.speed / 2.).max(0.25),
                        "faster" => (self.speed * 2.).min(8.),
                        _ => 1.,
                    };
                    self.play_at = Instant::now();
                    self.play_cursor = self.cursor;
                }
                "camera_home" | "fit_camera" => {
                    self.fit_camera = cmd == "fit_camera" && !self.fit_camera;
                    self.follow = true;
                    self.fit = true;
                }
                "follow" => {
                    self.follow ^= true;
                    self.fit_camera = false;
                }
                "fit" => {
                    self.fit_camera = false;
                    self.follow = false;
                    self.fit = true;
                }
                "zoom_in" | "zoom_out" => {
                    self.fit_camera = false;
                    self.fit = false;
                    self.span =
                        (self.span * if cmd == "zoom_in" { 0.8 } else { 1.25 }).clamp(50., 100000.);
                }
                "pan_left" | "pan_right" | "pan_up" | "pan_down" => {
                    self.fit_camera = false;
                    self.follow = false;
                    self.fit = false;
                    let axis = usize::from(matches!(cmd.as_str(), "pan_up" | "pan_down"));
                    self.center[axis] += self.span
                        * if matches!(cmd.as_str(), "pan_left" | "pan_up") {
                            -0.08
                        } else {
                            0.08
                        };
                }
                s if s.starts_with("toggle.") => {
                    self.settings.toggle(&s[7..]);
                }
                s if s.starts_with("box") => {
                    if let Ok(n) = s[3..].parse::<usize>()
                        && let Some(v) = self.settings.styles.enabled.get_mut(n)
                    {
                        *v = !*v;
                    }
                }
                s if s.starts_with("pin.") => {
                    if let Ok(field) = serde_json::from_str::<Field>(&s[4..])
                        && !self.settings.attributes.remove(&field)
                    {
                        self.settings.attributes.insert(field);
                    }
                }
                s if s.starts_with("label.") => {
                    self.settings.toggle_label_type(&s[6..]);
                }
                "mute_audio" => {self.settings.play_sounds ^= true; self.audio.stop();},
                s if s.starts_with("tab") => {
                    if let Ok(v) = s[3..].parse::<usize>()
                        && v < 8
                    {
                        self.tab = v;
                    }
                }
                s if s.starts_with("art_") => self.world.art_shortcut(s),
                "graphs" | "custom" if loaded => self.open_graph(cmd == "custom"),
                "damage" | "zero" | "crits" | "gear" | "rng-coherence" | "items" | "carry" if loaded => {
                    self.open_analysis(&cmd)
                }
                "open" | "recover" | "split" | "extract" | "auto" | "embed" | "compact"
                    if !self.busy
                        && (matches!(cmd.as_str(), "open" | "recover") || self.info.is_some()) =>
                {
                    self.prefs.call = cmd;
                }
                _ => {}
            }
            ctx.request_repaint();
        }
        if let Some(hold) = self.held {
            if self.indices.is_empty()
                || !ctx.input(|i| {
                    i.key_down(hold.key) && i.modifiers == hold.mods && !i.pointer.any_down()
                })
            {
                self.held = None;
                return;
            }
            let delay = f64::from(self.settings.ui.delay_ms) / 1000.;
            if now >= hold.start + delay {
                let count = 1
                    + ((now - hold.start - delay) * 30. * self.speed)
                        .floor()
                        .max(0.) as usize;
                self.cursor = if hold.reverse {
                    hold.from.saturating_sub(count)
                } else {
                    hold.from.saturating_add(count).min(self.indices.len() - 1)
                };
            }
            ctx.request_repaint_after(Duration::from_millis(8));
        }
    }
}
const TOGGLES: &[&str] = &[
    "gameplay_only",
    "hide_labels",
    "players",
    "enemies",
    "allies",
    "animals",
    "drops",
    "projectiles",
    "splash",
    "magic_jump",
    "aura",
    "dust",
    "boomerang_trails",
    "explosions",
    "impacts",
    "other_fx",
    "damage_numbers",
    "player_inputs",
    "motion",
    "origin",
    "world_grid",
    "position_markers",
    "entity_circles",
    "offscreen_arrows",
    "view_legend",
    "artwork",
    "sky",
    "background",
    "foreground",
    "vignettes",
    "hud",
    "menus",
    "hud_values",
    "characters",
    "bosses",
    "geometry",
    "waypoints",
    "frame2_other",
    "screen_shake",
    "orb_shadows",
    "inactive",
    "health",
    "labels",
    "by_slot",
    "compare_slot",
    "camera",
    "hitboxes",
    "hurt_targets",
    "body_height",
    "height_guides",
    "height_values",
    "animations",
];
impl Settings {
    fn toggle(&mut self, action: &str) {
        self.reset_type_filter(action);
        match action {
            "gameplay_only" => self.gameplay_only ^= true,
            "hide_labels" => self.toggle_all_labels(),
            "players" => self.players ^= true,
            "enemies" => self.enemies ^= true,
            "allies" => self.allies ^= true,
            "animals" => self.animals ^= true,
            "drops" => self.drops ^= true,
            "projectiles" => self.projectiles ^= true,
            "splash" => self.splash ^= true,
            "magic_jump" => self.magic_jump ^= true,
            "aura" => self.aura ^= true,
            "dust" => self.dust ^= true,
            "boomerang_trails" => self.boomerang_trails ^= true,
            "explosions" => self.explosions ^= true,
            "impacts" => self.impacts ^= true,
            "other_fx" => self.other_fx ^= true,
            "damage_numbers" => self.damage_numbers ^= true,
            "player_inputs" => self.player_inputs ^= true,
            "motion" => self.motion ^= true,
            "origin" => self.origin ^= true,
            "world_grid" => self.world_grid ^= true,
            "position_markers" => self.position_markers ^= true,
            "entity_circles" => self.entity_circles ^= true,
            "offscreen_arrows" => self.offscreen_arrows ^= true,
            "view_legend" => self.view_legend ^= true,
            "artwork" => self.artwork ^= true,
            "sky" => self.sky ^= true,
            "background" => self.background ^= true,
            "foreground" => self.foreground ^= true,
            "vignettes" => self.vignettes ^= true,
            "hud" => self.hud ^= true,
            "menus" => self.menus ^= true,
            "hud_values" => self.hud_values ^= true,
            "characters" => self.characters ^= true,
            "bosses" => self.bosses ^= true,
            "geometry" => self.geometry ^= true,
            "waypoints" => self.waypoints ^= true,
            "frame2_other" => self.frame2_other ^= true,
            "screen_shake" => self.screen_shake ^= true,
            "orb_shadows" => self.orb_shadows ^= true,
            "inactive" => self.inactive ^= true,
            "health" => self.health ^= true,
            "labels" => self.labels ^= true,
            "by_slot" => self.by_slot ^= true,
            "compare_slot" => self.compare_slot ^= true,
            "camera" => self.camera ^= true,
            "hitboxes" => self.hitboxes ^= true,
            "hurt_targets" => self.hurt_targets ^= true,
            "body_height" => self.body_height ^= true,
            "height_guides" => self.height_guides ^= true,
            "height_values" => self.height_values ^= true,
            "animations" => self.animations ^= true,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portable_round_trip_and_reassignment() {
        let mut s = Settings::default();
        s.ui.swap = true;
        s.ui.zoom = 1.25;
        s.hitboxes = true;
        assert_eq!(
            bind(&mut s.ui.bindings, "live", "Space".into()).as_deref(),
            Some("play")
        );
        let t = Settings::decode_profile(&s.encode_profile().unwrap()).unwrap();
        assert!(t.hitboxes && t.ui.swap);
        assert_eq!(s.ui, t.ui);
        assert_eq!(s.styles.items[0].line, t.styles.items[0].line);
        s.ui.bindings.insert("play".into(), "Space".into());
        assert!(Settings::decode_profile(&s.encode_profile().unwrap()).is_err());
        assert!(Settings::decode_profile(b"{}").is_err());
    }
    #[test]
    fn sharing_a_profile_keeps_the_open_recordings_private_filters() {
        let mut current = Settings::default();
        current.hidden_placements.insert((2, 17));
        current.hidden_types.insert("impact".into(), BTreeSet::from(["impact1".into()]));
        current.hidden_label_types.insert("enemy".into(), BTreeSet::from(["target".into()]));
        let mut other = Settings::default();
        other.ui.zoom = 1.5;
        other.hidden_placements.insert((1, 99));
        let imported = Settings::decode_profile(&other.encode_profile().unwrap()).unwrap();
        let mut expected = current.clone();
        expected.ui.zoom = other.ui.zoom;
        PendingProfile::Import(Box::new(imported)).apply(&mut current);
        assert!(current == expected);
        PendingProfile::Defaults.apply(&mut current);
        assert!(current == Settings::default());
    }

    #[test]
    fn leaving_settings_abandons_a_pending_reset() {
        let ctx = egui::Context::default();
        let mut app = App::from_context(ctx.clone(), None);
        app.settings.ui.zoom = 1.25;
        app.prefs.tab = 2;
        app.prefs.open = true;
        app.prefs.pending = Some(PendingProfile::Defaults);
        ctx.run_ui(egui::RawInput {
            focused: true,
            events: vec![egui::Event::Key {
                key: egui::Key::Escape, pressed: true, physical_key: None, repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        }, |ui| {
            app.shortcuts(ui.ctx());
            app.preferences(ui.ctx());
        }).textures_delta.clear();
        assert!(!app.prefs.open);
        assert!(app.prefs.pending.is_none());
        assert_eq!(app.settings.ui.zoom, 1.25);
    }

    #[test]
    fn clicking_elsewhere_disarms_shortcut_assignment_before_typing() {
        let ctx = egui::Context::default();
        let mut app = App::from_context(ctx.clone(), None);
        app.prefs.open = true;
        app.prefs.tab = 1;
        app.prefs.listen = Some("play".into());
        let previous = app.settings.ui.bindings.clone();
        let events = vec![
            egui::Event::PointerButton {
                pos: Pos2::new(10., 10.), button: egui::PointerButton::Primary,
                pressed: true, modifiers: egui::Modifiers::NONE,
            },
            egui::Event::Key {
                key: egui::Key::S, pressed: true, repeat: false,
                physical_key: None, modifiers: egui::Modifiers::NONE,
            },
            egui::Event::Text("s".into()),
        ];
        ctx.run_ui(egui::RawInput { focused: true, events, ..Default::default() }, |ui| {
            app.shortcuts(ui.ctx());
            assert!(ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Text(text) if text == "s"))));
        }).textures_delta.clear();
        assert!(app.prefs.listen.is_none());
        assert_eq!(app.settings.ui.bindings, previous);
    }

    #[test]
    fn all_default_bindings_readable() {
        for c in defaults().values() {
            assert!(valid_chord(c), "{c}");
        }
    }

    #[test]
    fn intelligent_palettes_have_contrast_on_both_themes() {
        // The boundary between these two greys catches rounding the ratio up.
        assert!(contrast([118; 3], [255; 3]) >= 4.5);
        assert!(contrast([119; 3], [255; 3]) < 4.5);
        let mut layout: Layout = serde_json::from_str("{}").unwrap();
        assert!(layout.intelligent_randomise);
        let bytes = |c: Color32| [c.r(), c.g(), c.b()];
        for light in [false, true] {
            layout.base(light);
            let origin = layout.clone();
            let mut dark_text = false;
            let mut light_text = false;
            for hue in 0_u8..=255 {
                for tint in [0, 128, 255] {
                    let mut samples = [[hue, hue.wrapping_mul(17), tint]; 8];
                    samples[1][0] = tint;
                    layout.randomise_colours(samples);
                    assert!(layout.custom && layout.light == light);
                    let v = layout.visuals();
                    let dark = dark_ink(&[layout.panel, layout.window]);
                    assert_eq!(dark, !v.dark_mode);
                    assert_eq!(v.override_text_color, Some(rgb(layout.text)));
                    assert_ne!(layout.text, [255; 3]);
                    dark_text |= dark && contrast(layout.text, [255; 3]) >= 4.5;
                    light_text |= !dark && contrast(layout.text, [0; 3]) >= 4.5;
                    for bg in [layout.panel, layout.window] {
                        for fg in [layout.text, layout.accent, bytes(v.warn_fg_color), bytes(v.error_fg_color)] {
                            assert!(contrast(fg, bg) >= 4.5);
                        }
                    }
                    assert!(contrast(layout.text, bytes(v.selection.bg_fill)) >= 4.5);
                    for state in [v.widgets.inactive, v.widgets.hovered, v.widgets.active, v.widgets.open] {
                        for bg in [state.bg_fill, state.weak_bg_fill] {
                            assert!(contrast(layout.text, bytes(bg)) >= 4.5);
                            assert!(contrast(bytes(state.fg_stroke.color), bytes(bg)) >= 4.5);
                        }
                    }
                    for (track, ink) in layout.timeline_colours() {
                        assert!(contrast(bytes(ink), bytes(track)) >= 4.5);
                    }
                    assert_ne!(layout.canvas, layout.grid);
                    assert_ne!(layout.plot, layout.inactive);
                }
            }
            assert!(dark_text && light_text);
            layout.edit_colours(layout.preset_colours().1);
            assert_eq!(layout, origin);
        }
    }

    #[test]
    fn timeline_labels_follow_each_track_independently() {
        let mut layout = Layout::default();
        layout.plot = [255; 3];
        layout.inactive = [0; 3];
        layout.text = [123; 3];
        let [(_, first), (_, second)] = layout.timeline_colours();
        assert_eq!(first, Color32::BLACK);
        assert_ne!(second, Color32::BLACK);
    }

    #[test]
    fn free_randomisation_preserves_raw_colours_and_other_preferences() {
        let mut settings = Settings::default();
        let u = &mut settings.ui;
        u.base(true);
        u.zoom = 1.25;
        u.intelligent_randomise = false;
        let mut expected = u.clone();
        let samples = [[127; 3], [127; 3], [128; 3], [128; 3], [22; 3], [20; 3], [255; 3], [250; 3]];
        expected.apply_colours(true, true, samples);
        u.randomise_colours(samples);
        assert_eq!(*u, expected);
        u.scheme(&SCHEMES[0]);
        u.use_custom();
        assert_eq!(*u, expected);
        let reopened = Settings::decode_profile(&settings.encode_profile().unwrap()).unwrap();
        assert_eq!(reopened.ui, expected);
    }
}

struct Scheme(&'static str, bool, [u32; 8]);
const SCHEMES: &[Scheme] = &[
    // Panel, window, text, accent, canvas, grid, timeline and inactive segments.
    Scheme("Oak", false, [0x302219,0x453123,0xffedcc,0xa7da79,0x1e1710,0x463627,0x55753e,0x604533]),
    Scheme("Arcade", false, [0x170e32,0x301459,0xffedfa,0xff61cc,0x0d0921,0x39205c,0x077781,0x492866]),
    Scheme("Venom", false, [0x132114,0x243321,0xefffd0,0xc3ff35,0x0a100d,0x28422b,0x674596,0x304c2a]),
    Scheme("Inferno", false, [0x2b1016,0x471621,0xffedcf,0xffa52c,0x1b080f,0x4c1924,0xb53723,0x672031]),
    Scheme("Abyss", false, [0x031c30,0x092b44,0xdcfff6,0x34facb,0x030f21,0x0b334a,0x135ab3,0x113c50]),
    Scheme("Nebula", false, [0x22152c,0x38244b,0xffeffc,0xd598ff,0x130b21,0x3c2056,0xc1346c,0x573465]),
    Scheme("Voltage", false, [0x101a47,0x162864,0xeef7ff,0xffee40,0x080f2d,0x263975,0x275ad6,0x344074]),
    Scheme("Lagoon", true, [0xd3f7ed,0xf2fffa,0x0b3442,0x006c71,0x112f41,0x214960,0x037e88,0x24475c]),
    Scheme("Sorbet", true, [0xffdcd2,0xfff1e5,0x492035,0xa02959,0x30172e,0x61314b,0xa74854,0x553246]),
    Scheme("Honey", true, [0xffedab,0xfff8dd,0x39230c,0x885107,0x201812,0x4e3824,0x99631b,0x593c22]),
    Scheme(
        "Midnight",
        false,
        [
            0x121928, 0x172133, 0xdceaff, 0x64d8e1, 0x0e151f, 0x1e2a37, 0x245476, 0x233344,
        ],
    ),
    Scheme(
        "Forest",
        false,
        [
            0x132720, 0x20362e, 0xe7f5e9, 0x91dfa2, 0x0a1b16, 0x1e372c, 0x236348, 0x263e33,
        ],
    ),
    Scheme(
        "Plum",
        false,
        [
            0x261d36, 0x35294a, 0xf4eaff, 0xffadcb, 0x171323, 0x302341, 0x5c3f77, 0x372943,
        ],
    ),
    Scheme(
        "Ember",
        false,
        [
            0x2a1e1a, 0x402c25, 0xffeddd, 0xffb277, 0x17110e, 0x3d2923, 0x78452b, 0x43342d,
        ],
    ),
    Scheme(
        "Contrast",
        false,
        [
            0x000000, 0x0a0a0a, 0xffffff, 0xffe66a, 0x000000, 0x292929, 0x144f7a, 0x242424,
        ],
    ),
    Scheme(
        "Paper",
        true,
        [
            0xeae7db, 0xfaf8f0, 0x283132, 0x176673, 0xfffbec, 0xdad6c9, 0x2a595b, 0x405257,
        ],
    ),
    Scheme(
        "Glacier",
        true,
        [
            0xe0edf5, 0xf4faff, 0x192c44, 0x075895, 0xeef7fe, 0xc7d7e6, 0x164d70, 0x384d61,
        ],
    ),
    Scheme(
        "Rose",
        true,
        [
            0xf6e6ec, 0xfff7fb, 0x3d1b32, 0x8b2553, 0xfff9f8, 0xe9d4dc, 0x773353, 0x5a404c,
        ],
    ),
    Scheme("Graphite", false, [0x202225, 0x2c2f35, 0xf0f2f5, 0xffd37a, 0x111315, 0x32363e, 0x4d5767, 0x33393f]),
    Scheme("Moss", false, [0x232918, 0x303b22, 0xf8f4cd, 0xcfe884, 0x151a0e, 0x404b2a, 0x566b35, 0x3d4227]),
    Scheme("Copper", false, [0x31201e, 0x432e2c, 0xffece0, 0x80e2d8, 0x201310, 0x52332c, 0x8e4834, 0x4d3831]),
    Scheme("Horizon", false, [0x11233e, 0x183453, 0xe7f4ff, 0xffab84, 0x08162b, 0x224869, 0x225c80, 0x4c405a]),
    Scheme("Orchid", false, [0x321632, 0x452144, 0xffeaf4, 0x8ff4d3, 0x200d24, 0x572854, 0x883f79, 0x533254]),
    Scheme("Cobalt", false, [0x111f56, 0x1d316d, 0xeff4ff, 0x71e6ff, 0x081438, 0x2c4587, 0x274fb0, 0x29396b]),
    Scheme("Linen", true, [0xf3ebd9, 0xfdf9f0, 0x31261b, 0x784620, 0xf7f1e6, 0xd8cbb2, 0x735433, 0x4d483e]),
    Scheme("Sage", true, [0xe0efe0, 0xf6fcf4, 0x1b372d, 0x16664d, 0xeff6ec, 0xbed4bf, 0x20614e, 0x415b50]),
    Scheme("Lilac", true, [0xe9e3fb, 0xf9f7ff, 0x2f2050, 0x6137a7, 0xf4f0ff, 0xd0c4e7, 0x584197, 0x504a6c]),
    Scheme("Peach", true, [0xffe6d6, 0xfff6ee, 0x472016, 0x8a3921, 0xfff0e7, 0xe2c2b1, 0x984528, 0x68463c]),
    Scheme("Afterglow", false, [0x332734, 0x473748, 0xfaecfc, 0xff8079, 0x221923, 0x4a3c4c, 0xc55049, 0x564357]),
    Scheme("Hominid", false, [0x271935, 0x382449, 0xf4edfd, 0x64fe68, 0x1a1023, 0x3c2c4b, 0x338734, 0x4c4157]),
];
fn colours(n: u32) -> [u8; 3] {
    [(n >> 16) as u8, (n >> 8) as u8, n as u8]
}

// WCAG relative luminance, measured on the actual 8-bit sRGB swatches.
fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let luminance = |rgb: [u8; 3]| {
        let [r, g, b] = rgb.map(|byte| {
            let c = f64::from(byte) / 255.;
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn random_swatches() -> Swatches {
    use std::hash::{BuildHasher, RandomState};
    // A fresh randomly keyed hash supplies independent RGB samples per click.
    let random = RandomState::new();
    std::array::from_fn(|i| colours(random.hash_one(i) as u32))
}

// Pick the direction that gives the better worst-case contrast across the
// actual surfaces. This is independent of the preset used for Default.
fn dark_ink(surfaces: &[[u8; 3]]) -> bool {
    let worst = |ink| surfaces.iter().map(|&bg| contrast(ink, bg)).fold(f64::INFINITY, f64::min);
    worst([0; 3]) >= worst([255; 3])
}

fn readable_ink(tint: [u8; 3], surfaces: &[[u8; 3]]) -> [u8; 3] {
    let end = if dark_ink(surfaces) { 0_u16 } else { 255 };
    for step in 0..32 {
        let ink = tint.map(|c| ((u16::from(c) * (32 - step) + end * step) / 32) as u8);
        if surfaces.iter().all(|&bg| contrast(ink, bg) >= 4.5) {
            return ink;
        }
    }
    [end as u8; 3]
}

fn readable_palette(samples: Swatches) -> Swatches {
    // Randomise surface brightness separately from hue. Starting with a dark
    // preset must still allow a light palette and dark, coloured lettering.
    let unit = |n: u8| f32::from(n) / 255.;
    let [hue, offset, tint] = samples[0].map(unit);
    let [tone, depth, saturation] = samples[1].map(unit);
    let highlight = (hue + 0.09 + 0.82 * offset).fract();
    let hsv = |h, s, v| egui::ecolor::Hsva::new(h, s, v, 1.).to_srgb();
    let (panel, window, canvas, grid) = if tone >= 0.5 {
        let s = 0.08 + 0.29 * tint;
        (
            hsv(hue, s, 0.76 + 0.16 * depth), hsv(hue, s * 0.5, 1.),
            hsv(hue, s * 0.65, 0.94), hsv(hue, s, 0.69),
        )
    } else {
        let s = 0.35 + 0.55 * tint;
        (
            hsv(hue, s, 0.015 + 0.034 * depth), hsv(hue, s, 0.052 + 0.039 * depth),
            hsv(hue, s, 0.017), hsv(hue, s * 0.9, 0.073),
        )
    };
    let surfaces = [panel, window];
    let (text, accent, plot, inactive) = if dark_ink(&surfaces) {
        (
            hsv(hue, 0.48 + 0.48 * saturation, 0.025 + 0.095 * depth),
            hsv(highlight, 0.93, 0.33),
            hsv(highlight, 0.66, 0.90), hsv(hue, 0.32, 0.69),
        )
    } else {
        (
            hsv(hue, 0.12 + 0.48 * saturation, 0.96),
            hsv(highlight, 0.88, 1.),
            hsv(highlight, 0.88, 0.35), hsv(hue, 0.42, 0.095),
        )
    };
    [
        panel, window, readable_ink(text, &surfaces), readable_ink(accent, &surfaces),
        canvas, grid, plot, inactive,
    ]
}

impl Layout {
    pub(super) fn timeline_colours(&self) -> [(Color32, Color32); 2] {
        [self.plot, self.inactive].map(|fill| {
            let ink = if contrast(self.text, fill) >= 4.5 {
                self.text
            } else if dark_ink(&[fill]) {
                [0; 3]
            } else {
                [255; 3]
            };
            (rgb(fill), rgb(ink))
        })
    }

    fn visuals(&self) -> egui::Visuals {
        if !self.custom {
            return base_visuals(self.light);
        }
        let surfaces = [self.panel, self.window];
        let mut v = base_visuals(dark_ink(&surfaces));
        let text = rgb(self.text);
        let accent = rgb(self.accent);
        v.panel_fill = rgb(self.panel);
        v.window_fill = rgb(self.window);
        v.extreme_bg_color = v.window_fill;
        v.override_text_color = Some(text);
        v.hyperlink_color = accent;
        v.warn_fg_color = rgb(readable_ink([255, 181, 32], &surfaces));
        v.error_fg_color = rgb(readable_ink([255, 86, 86], &surfaces));

        // Opaque fills give the same contrast on a panel, window or popup.
        // Keep the user's text colour and limit the amount of highlighting.
        let fill = |tint, amount: f32| {
            for step in (1..=16).rev() {
                let c = rgb(self.panel).lerp_to_gamma(tint, amount * step as f32 / 16.);
                if contrast(self.text, [c.r(), c.g(), c.b()]) >= 4.5 {
                    return c;
                }
            }
            rgb(self.panel)
        };
        v.selection.bg_fill = fill(accent, 0.42);
        v.selection.stroke.color = text;
        v.widgets.noninteractive.fg_stroke.color = text;
        v.widgets.hovered.bg_stroke.color = accent;
        for (widget, background) in [
            (&mut v.widgets.inactive, fill(text, 0.09)),
            (&mut v.widgets.hovered, fill(accent, 0.22)),
            (&mut v.widgets.active, fill(accent, 0.32)),
            (&mut v.widgets.open, fill(accent, 0.36)),
        ] {
            widget.weak_bg_fill = background;
            widget.bg_fill = background;
            widget.fg_stroke.color = text;
        }
        v
    }

    fn swatches(&self) -> Swatches {
        [
            self.panel, self.window, self.text, self.accent,
            self.canvas, self.grid, self.plot, self.inactive,
        ]
    }

    fn apply_colours(&mut self, light: bool, custom: bool, swatches: Swatches) {
        self.light = light;
        self.custom = custom;
        [
            self.panel, self.window, self.text, self.accent,
            self.canvas, self.grid, self.plot, self.inactive,
        ] = swatches;
    }

    fn preset(&self) -> Option<&'static Scheme> {
        if !self.custom {
            return None;
        }
        SCHEMES.iter().find(|s| {
            self.light == s.1 && match self.colour_preset.as_deref() {
                Some(name) => name == s.0,
                // Before 0.8.1 profiles kept just the eight swatches.
                None => self.swatches() == s.2.map(colours),
            }
        })
    }

    fn preset_colours(&self) -> (&'static str, Swatches) {
        match self.preset() {
            Some(s) => (s.0, s.2.map(colours)),
            None => (if self.light { "Light" } else { "Dark" }, base_colours(self.light)),
        }
    }

    fn edit_colours(&mut self, palette: Swatches) {
        let named = self.preset();
        self.colour_preset = named.map(|s| s.0.to_owned());
        self.apply_colours(self.light, named.is_some() || palette != base_colours(self.light), palette);
    }

    fn remember_custom(&mut self) {
        if self.custom && self.swatches() != self.preset_colours().1 {
            self.saved_colours = Some((self.light, self.swatches()));
            self.saved_preset.clone_from(&self.colour_preset);
        }
    }

    fn base(&mut self, light: bool) {
        self.remember_custom();
        self.colour_preset = None;
        self.apply_colours(light, false, base_colours(light));
    }

    fn scheme(&mut self, s: &Scheme) {
        self.remember_custom();
        self.colour_preset = Some(s.0.to_owned());
        self.apply_colours(s.1, true, s.2.map(colours));
    }

    fn use_custom(&mut self) {
        if self.custom && self.swatches() != self.preset_colours().1 {
            return;
        }
        let (light, swatches) = self.saved_colours.take()
            .unwrap_or_else(|| (self.light, self.preset_colours().1));
        self.colour_preset = self.saved_preset.take();
        self.apply_colours(light, true, swatches);
        self.normalize_colours();
    }

    fn normalize_colours(&mut self) {
        if self.custom {
            self.colour_preset = self.preset().map(|s| s.0.to_owned());
            return;
        }
        self.colour_preset = None;
        let current = self.swatches();
        let mut base = base_colours(self.light);
        if current == base {
            return;
        }
        // Old Dark/Light buttons changed just the two flags. A full named
        // palette left behind is stale even when its light flag differs.
        let legacy: [[u8; 3]; 4] = [[27; 3], [30; 3], [215; 3], [92, 190, 240]];
        let dark = base_colours(false);
        if current[..4] == legacy {
            // Editing the last four swatches used to leave Custom off.
            if current[4..] != dark[4..] {
                base[4..].copy_from_slice(&current[4..]);
                self.apply_colours(self.light, true, base);
                return;
            }
        } else if current != base_colours(!self.light)
            && !SCHEMES.iter().any(|s| current == s.2.map(colours))
            && self.saved_colours.is_none()
        {
            self.saved_colours = Some((self.light, current));
        }
        self.apply_colours(self.light, false, base);
    }
    fn randomise_colours(&mut self, samples: Swatches) {
        let palette = if self.intelligent_randomise {
            readable_palette(samples)
        } else {
            samples
        };
        self.edit_colours(palette);
    }

    fn edit_swatches(&mut self, ui: &mut egui::Ui) {
        let names = [
            "Panels", "Windows", "Text", "Accent",
            "World canvas", "World grid", "Timeline", "Inactive segments",
        ];
        let (theme, base) = self.preset_colours();
        let mut palette = self.swatches();
        let per_row = if ui.available_width() >= 460. { 2 } else { 1 };
        egui::Grid::new(("custom_colours", per_row))
            .num_columns(3 * per_row)
            .spacing([8., 6.])
            .show(ui, |ui| {
                for (i, name) in names.into_iter().enumerate() {
                    ui.color_edit_button_srgb(&mut palette[i]);
                    ui.label(name);
                    let [r, g, b] = base[i];
                    if reset::button(
                        ui,
                        palette[i] != base[i],
                        format!("Restore {name} to {theme} #{r:02X}{g:02X}{b:02X}"),
                    ) {
                        palette[i] = base[i];
                    }
                    if (i + 1) % per_row == 0 {
                        ui.end_row();
                    }
                }
            });
        if palette != self.swatches() {
            self.edit_colours(palette);
        }
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(self.swatches() != base, egui::Button::new("Reset colours"))
                .on_hover_text(format!("Restore all eight colours to {theme}."))
                .clicked()
            {
                self.edit_colours(base);
            }
            if ui.button("Randomise colours")
                .on_hover_text("Generate a new palette. Reset colours returns to the original preset.")
                .clicked()
            {
                self.randomise_colours(random_swatches());
                ui.ctx().request_repaint();
            }
            reset::checkbox(
                ui, &mut self.intelligent_randomise,
                reset::settings().ui.intelligent_randomise, "Intelligent randomise",
            ).on_hover_text("Try light and dark palettes with contrasting text, buttons and timeline labels. Untick to randomise every colour freely.");
        });
    }

    fn schemes(&mut self, ui: &mut egui::Ui) {
        let (name, base) = self.preset_colours();
        let edited = self.swatches() != base;
        let title = if edited { format!("{name} (edited)") } else { name.to_owned() };
        // This cursor belongs only to the open popup. Moving it must not
        // change the theme, the saved custom palette or the Undo history.
        let cursor_id = ui.make_persistent_id("preset-cursor");
        let popup = egui::ComboBox::from_label("Presets")
            .selected_text(title)
            .width(230.)
            .height(310.)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| {
                let mut choices = vec![("Dark", base_colours(false)), ("Light", base_colours(true))];
                let custom = if edited { Some(self.swatches()) } else { self.saved_colours.map(|c| c.1) };
                if let Some(palette) = custom {
                    choices.push(("Custom", palette));
                }
                choices.extend(SCHEMES.iter().map(|s| (s.0, s.2.map(colours))));
                let applied = if edited { "Custom" } else { name };
                let active = choices.iter().position(|&(label, _)| label == applied).unwrap_or(0);
                let pass = ui.ctx().cumulative_pass_nr();
                let previous = ui.ctx().data(|d| d.get_temp::<(u64, usize)>(cursor_id))
                    .filter(|&(last, i)| pass.saturating_sub(last) <= 1 && i < choices.len());
                let mut cursor = previous.map_or(active, |(_, i)| i);
                let mut reveal = previous.is_none();
                let mut apply = false;
                if previous.is_some() && ui.is_enabled() && !ui.ctx().text_edit_focused() {
                    ui.input_mut(|input| {
                        if !input.focused { return; }
                        input.events.retain(|event| {
                            let egui::Event::Key { key, modifiers, pressed: true, repeat, .. } = event else {
                                return true;
                            };
                            if *modifiers != egui::Modifiers::NONE { return true; }
                            match key {
                                egui::Key::ArrowUp => cursor = cursor.saturating_sub(1),
                                egui::Key::ArrowDown => cursor = (cursor + 1).min(choices.len() - 1),
                                egui::Key::Enter => apply |= !repeat,
                                _ => return true,
                            }
                            reveal = true;
                            false
                        });
                    });
                }
                let mut clicked = None;
                for (i, &(label, palette)) in choices.iter().enumerate() {
                    let width = ui.available_width().max(198.);
                    let response = ui.add_sized(
                        [width, 24.],
                        egui::Button::selectable(i == active, "").left_text(label),
                    );
                    if response.clicked() && !apply {
                        clicked = Some(i);
                    }
                    let rect = response.rect;
                    for (n, j) in [0, 1, 6, 3, 2].into_iter().enumerate() {
                        let centre = egui::pos2(rect.right() - 81. + 16. * n as f32, rect.center().y);
                        ui.painter().rect_filled(
                            Rect::from_center_size(centre, Vec2::splat(14.)), 3., rgb(palette[j]),
                        );
                    }
                    if i == cursor {
                        if reveal {
                            response.request_focus();
                            response.scroll_to_me(None);
                        }
                        ui.memory_mut(|m| m.set_focus_lock_filter(response.id, egui::EventFilter {
                            vertical_arrows: true, ..Default::default()
                        }));
                        if cursor != active {
                            ui.painter().rect_stroke(
                                rect, 3., ui.visuals().selection.stroke, egui::StrokeKind::Inside,
                            );
                        }
                    }
                }
                if let Some(index) = clicked {
                    cursor = index;
                    apply = true;
                }
                if apply {
                    // Keep the list open for comparisons, just like a mouse click.
                    match choices[cursor].0 {
                        "Dark" => self.base(false),
                        "Light" => self.base(true),
                        "Custom" => self.use_custom(),
                        label => {
                            if let Some(s) = SCHEMES.iter().find(|s| s.0 == label) {
                                self.scheme(s);
                            }
                        }
                    }
                    ui.ctx().request_repaint();
                }
                ui.ctx().data_mut(|d| d.insert_temp(cursor_id, (pass, cursor)));
            });
        if popup.inner.is_none() {
            ui.ctx().data_mut(|d| d.remove::<(u64, usize)>(cursor_id));
        }
        if reset::button(ui, edited, format!("Restore all eight colours to {name}.")) {
            self.edit_colours(base);
        }
    }
}
#[test]
fn sampled_presets_keep_both_text_and_accent_legible() {
    for (name, accent) in [("Afterglow", [255, 128, 121]), ("Hominid", [100, 254, 104])] {
        let mut layout = Layout::default();
        layout.scheme(SCHEMES.iter().find(|s| s.0 == name).unwrap());
        assert_eq!(layout.accent, accent);
        for bg in [layout.panel, layout.window] {
            assert!(contrast(layout.text, bg) >= 4.5);
            assert!(contrast(layout.accent, bg) >= 4.5);
        }
    }
}

#[test]
fn schemes_retain_controls() {
    let mut u = Layout::default();
    let keys = u.bindings.clone();
    let mut names = BTreeSet::new();
    for s in SCHEMES {
        u.scheme(s);
        assert!(names.insert(s.0));
        assert_eq!(u.swatches(), s.2.map(colours));
        assert_eq!(u.preset().unwrap().0, s.0);
        assert_eq!(u.bindings, keys);
        assert_ne!(u.panel, u.text);
        assert_eq!(s.0.split_whitespace().count(),1);
    }
}

#[test]
fn preview_multiple_schemes_and_escape_only_closes_the_list() {
    let ctx = egui::Context::default();
    let mut app = App::from_context(ctx.clone(), None);
    app.prefs.open = true;
    let frame = |app: &mut App, events| {
        let mut out = ctx.run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1360., 860.))),
            events,
            focused: true,
            ..Default::default()
        }, |ui| app.render(ui));
        out.textures_delta.clear();
        out
    };
    let click = |app: &mut App, label: &str, offset: f32| {
        for _ in 0..2 {
            let _ = frame(app, vec![]);
        }
        let out = frame(app, vec![]);
        let pos = out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == label => Some(t.visual_bounding_rect().center()),
            _ => None,
        }).unwrap_or_else(|| panic!("Missing {label}")) + Vec2::new(offset, 0.);
        let button = |pressed| egui::Event::PointerButton {
            pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
        };
        let _ = frame(app, vec![egui::Event::PointerMoved(pos), button(true)]);
        let _ = frame(app, vec![button(false)]);
    };
    click(&mut app, "Presets", -72.);
    for name in ["Oak", "Arcade"] {
        click(&mut app, name, 0.);
        let _ = frame(&mut app, vec![]);
        assert_eq!(app.settings.ui.preset().unwrap().0, name);
        assert_eq!(app.prefs.applied.unwrap().panel, app.settings.ui.panel);
        assert!(egui::Popup::is_any_open(&ctx));
    }
    let _ = frame(&mut app, vec![egui::Event::Key {
        key: egui::Key::Escape, physical_key: None, pressed: true,
        repeat: false, modifiers: egui::Modifiers::NONE,
    }]);
    assert!(!egui::Popup::is_any_open(&ctx));
    assert!(app.prefs.open);
    assert_eq!(app.settings.ui.preset().unwrap().0, "Arcade");
}

#[test]
fn inline_panel_default_preserves_other_swatches_and_profile() {
    for (name, width) in [("Dark", 640.), ("Light", 340.), ("Plum", 640.), ("Peach", 340.), ("Afterglow", 340.), ("Hominid", 640.)] {
        let mut settings = Settings::default();
        let u = &mut settings.ui;
        if let Some(s) = SCHEMES.iter().find(|s| s.0 == name) {
            u.scheme(s);
        } else {
            u.base(name == "Light");
            u.use_custom();
        }
        let original_panel = u.panel;
        u.panel = [42, 36, 37];
        u.canvas = [41, 54, 87];
        let mut expected = u.clone();
        expected.panel = original_panel;
        let ctx = egui::Context::default();
        let mut frame = |events| {
            let mut out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 540.))),
                events,
                ..Default::default()
            }, |ui| u.edit_swatches(ui));
            out.textures_delta.clear();
            out
        };
        for _ in 0..3 {
            let _ = frame(Vec::new());
        }
        let out = frame(Vec::new());
        let buttons = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "Default" => Some(t.visual_bounding_rect().center()),
            _ => None,
        }).collect::<Vec<_>>();
        assert_eq!(buttons.len(), 9);
        let pos = buttons[0];
        let button = |pressed| egui::Event::PointerButton {
            pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
        };
        let _ = frame(vec![egui::Event::PointerMoved(pos), button(true)]);
        let _ = frame(vec![button(false)]);
        assert_eq!(*u, expected);
        let reopened = Settings::decode_profile(&settings.encode_profile().unwrap()).unwrap();
        assert_eq!(reopened.ui, expected);
    }
}

#[test]
fn edited_colours_keep_their_origin_after_randomising_switching_and_reopening() {
    for s in SCHEMES {
        let mut settings = Settings::default();
        let u = &mut settings.ui;
        u.scheme(s);
        let original = u.clone();
        u.randomise_colours([[73, 34, 119]; 8]);
        assert_ne!(u.swatches(), original.swatches());
        let edited = u.clone();
        u.base(!u.light);
        let mut opened = Settings::decode_profile(&settings.encode_profile().unwrap()).unwrap();
        opened.ui.use_custom();
        assert_eq!(opened.ui, edited);
        let mut reopened = Settings::decode_profile(&opened.encode_profile().unwrap()).unwrap();
        let (name, base) = reopened.ui.preset_colours();
        assert_eq!(name, s.0);
        reopened.ui.edit_colours(base);
        assert_eq!(reopened.ui, original);
    }
}

#[test]
fn pre_preset_profiles_recognise_the_named_palette_before_editing() {
    let mut layout = Layout::default();
    let plum = SCHEMES.iter().find(|s| s.0 == "Plum").unwrap();
    layout.apply_colours(false, true, plum.2.map(colours));
    assert!(layout.colour_preset.is_none());
    layout.normalize_colours();
    layout.text = [251, 251, 251];
    assert_eq!(layout.preset_colours(), (plum.0, plum.2.map(colours)));
}

#[test]
fn leaving_plum_restores_all_eight_base_colours() {
    let plum = SCHEMES.iter().find(|s| s.0 == "Plum").unwrap();
    let mut u = Layout::default();
    assert_eq!(u.swatches(), base_colours(false));
    u.zoom = 1.25;
    for light in [false, true] {
        u.scheme(plum);
        u.base(light);
        let v = base_visuals(light);
        assert!(!u.custom && u.light == light);
        assert_eq!(rgb(u.panel), v.panel_fill);
        assert_eq!(rgb(u.window), v.window_fill);
        assert_eq!(rgb(u.text), v.text_color());
        assert_eq!(rgb(u.accent), v.hyperlink_color);
        assert_eq!(u.swatches(), base_colours(light));
        for (value, previous) in u.swatches().into_iter().zip(plum.2.map(colours)) {
            assert_ne!(value, previous);
        }
        assert_eq!(u.zoom, 1.25);
        assert!(u.saved_colours.is_none());
    }
}

#[test]
fn hand_edits_survive_presets_base_themes_and_reopening_a_profile() {
    let mut settings = Settings::default();
    assert!(serde_json::json!(&settings)["ui"].get("saved_colours").is_none());
    settings.ui.base(true);
    settings.ui.use_custom();
    settings.ui.accent = [65, 30, 114];
    settings.ui.grid = [122, 153, 189];
    let edited = settings.ui.clone();
    settings.ui.scheme(&SCHEMES[0]);
    settings.ui.scheme(&SCHEMES[1]);
    settings.ui.base(false);
    let mut restored = Settings::decode_profile(&settings.encode_profile().unwrap()).unwrap();
    restored.ui.use_custom();
    assert_eq!(restored.ui, edited);
    restored.ui.scheme(&SCHEMES[0]);
    restored.ui.use_custom();
    assert_eq!(restored.ui, edited);
}

#[test]
fn old_profiles_drop_stale_presets_but_keep_edited_canvas_colours() {
    let mut settings = Settings::default();
    settings.ui.scheme(SCHEMES.iter().find(|s| s.0 == "Plum").unwrap());
    settings.ui.custom = false;
    settings.ui.light = true;
    settings.sanitize().unwrap();
    assert_eq!(settings.ui.swatches(), base_colours(true));
    assert!(settings.ui.saved_colours.is_none());
    let legacy: Layout = serde_json::from_str(r#"{
        "panel":[27,27,27], "window":[30,30,30], "text":[215,215,215],
        "accent":[92,190,240], "canvas":[7,16,26]
    }"#).unwrap();
    settings.ui = legacy;
    settings.sanitize().unwrap();
    assert!(settings.ui.custom);
    assert_eq!(settings.ui.canvas, [7, 16, 26]);
    settings.ui.base(true);
    settings.ui.use_custom();
    assert_eq!(settings.ui.canvas, [7, 16, 26]);
}
