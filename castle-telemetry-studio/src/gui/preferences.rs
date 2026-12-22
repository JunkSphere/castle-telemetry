use castle_telemetry_studio::vanilla::Edition;
// One input map for file actions, transport, panels, overlays and field pins.
use super::*;
use super::defaults as reset;
use crate::gui::dialogs::Operation;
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) language: Option<String>,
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
    pub jump_seconds: u32,
    pub jump_percent: u32,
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
    // A modified palette keeps its original preset for every Revert button.
    // Dark and Light already have the light flag. Named presets use stable
    // names so that adding to or reordering the list won't move a reset.
    #[serde(skip_serializing_if = "Option::is_none")]
    colour_preset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    saved_preset: Option<String>,
    // Only present while a hand-edited palette is stored behind a preset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) saved_colours: Option<(bool, Swatches)>,
    #[serde(default)]
    shortcut_version: u8,
    pub bindings: BTreeMap<String, String>,
}
impl Default for Layout {
    fn default() -> Self {
        let [panel, window, text, accent, canvas, grid, plot, inactive] = base_colours(false);
        Self {
            language: None,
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
            jump_seconds: 5,
            jump_percent: 5,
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
            shortcut_version: SHORTCUT_VERSION,
            bindings: defaults(),
        }
    }
}
const SHORTCUT_VERSION: u8 = 3;
const JUMP_KEYS: [(&str, &str); 4] = [
    ("jump_back", "Shift+Left"),
    ("jump_forward", "Shift+Right"),
    ("jump_percent_back", "Ctrl+Shift+Left"),
    ("jump_percent_forward", "Ctrl+Shift+Right"),
];
const FULLSCREEN_KEYS: [(&str, &str); 2] = [
    ("fullscreen", "G"),
    ("fullscreen_playback", "F"),
];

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
    .chain(FULLSCREEN_KEYS)
    .chain(JUMP_KEYS)
    .map(|(a, b)| (a.into(), b.into()))
    .collect()
}
const COMMANDS: &[(&str, &str, &str)] = &[
    ("Playback", "play", "Play or pause"),
    ("Playback", "back", "Previous tick / hold to reverse"),
    ("Playback", "next", "Next tick / hold to advance"),
    ("Playback", "jump_back", "Jump back by seconds"),
    ("Playback", "jump_forward", "Jump forward by seconds"),
    ("Playback", "jump_percent_back", "Jump back by percentage"),
    ("Playback", "jump_percent_forward", "Jump forward by percentage"),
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
    ("View", "fullscreen", "Full screen"),
    ("View", "fullscreen_playback", "Full screen playback"),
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
    ("Files", "save-demo", "Save as Demo…"),
    ("Files", "save-reduced-demo", "Save as Reduced Demo…"),
    ("Files", "compress", "Save compressed copy…"),
    ("Files", "compact", "Compact copy"),
    ("Files", "auto", "Auto artwork"),
    ("Files", "embed", "Embed artwork"),
    ("Files", "shared", "Use vanilla pack"),
    ("Files", "mod_pack", "Use Troll Mod 5.1.2 pack"),
    ("Files", "restore", "Make self-contained"),
];
fn commands(fields: &[Field], windows_integration: bool) -> Vec<(String, String)> {
    let mut rows = COMMANDS
        .iter()
        .map(|&(group, key, name)| {
            let (group, name) = match key {
                "art_play" if !windows_integration => ("Art", "Play or pause"),
                "art_hide" if !windows_integration => ("Art", "Hide"),
                _ => (group, name),
            };
            (key.to_owned(), format!("{}  /  {}", i18n::tr(group), i18n::tr(name)))
        })
        .collect::<Vec<_>>();
    for k in TOGGLES {
        rows.push((
            format!("toggle.{k}"),
            format!("Display  /  {}", k.replace('_', " ")),
        ))
    }
    for (key, name) in label_options::TYPES {
        rows.push((format!("label.{key}"), format!("{}  /  {}", crate::gui::i18n::tr("Labels"), crate::gui::i18n::tr(name))))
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
    Import(Box<Settings>, PathBuf),
    Defaults,
}

impl PendingProfile {
    // 008. Keep the source with the preview until the user approves it.
    // The caller records its directory only after saving the applied settings.
    fn apply(self, current: &mut Settings) -> Option<PathBuf> {
        match self {
            Self::Import(mut profile, source) => {
                // These filters belong to the open recording and aren't
                // exported. Keep the live choices made up to confirmation.
                profile.hidden_types = std::mem::take(&mut current.hidden_types);
                profile.hidden_placements = std::mem::take(&mut current.hidden_placements);
                profile.hidden_label_types = std::mem::take(&mut current.hidden_label_types);
                *current = *profile;
                Some(source)
            }
            Self::Defaults => {
                *current = Settings::default();
                None
            }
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
    colour_preview: Option<ColourPreview>,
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
// A disposable copy keeps keyboard browsing out of profile saves, Undo
// and the user's stored Custom palette, even if Studio exits mid-preview.
struct ColourPreview {
    layout: Layout,
    pass: u64,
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
    icon: (Color32, Color32),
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
        self.ui.jump_seconds = self.ui.jump_seconds.clamp(1, 300);
        self.ui.jump_percent = self.ui.jump_percent.clamp(1, 100);
        self.ui.zoom = self.ui.zoom.clamp(0.75, 1.75);
        self.ui.art_width = self.ui.art_width.clamp(176., 760.);
        // Add the new defaults to older profiles once. Preserve both occupied
        // keys and deliberate unbindings when the updated profile is reopened.
        if self.ui.shortcut_version == 0 {
            let bindings = &mut self.ui.bindings;
            for (action, key) in FULLSCREEN_KEYS {
                if !bindings.contains_key(action) && !bindings.values().any(|v| v == key) {
                    bindings.insert(action.into(), key.into());
                }
            }
        } else if self.ui.shortcut_version == 1 {
            // Only migrate the 0.9.5 default. A customised or cleared shortcut
            // and a G assigned to another action both take precedence.
            let bindings = &mut self.ui.bindings;
            if bindings.get("fullscreen").is_some_and(|v| v == "F11")
                && !bindings.values().any(|v| v == "G")
            {
                bindings.insert("fullscreen".into(), "G".into());
            }
        }
        if self.ui.shortcut_version < 3 {
            let bindings = &mut self.ui.bindings;
            for (action, key) in JUMP_KEYS {
                if !bindings.contains_key(action) && !bindings.values().any(|v| v == key) {
                    bindings.insert(action.into(), key.into());
                }
            }
        }
        self.ui.shortcut_version = self.ui.shortcut_version.max(SHORTCUT_VERSION);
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
    pub(super) fn display_colours(&self) -> &Layout {
        self.prefs.colour_preview.as_ref().map_or(&self.settings.ui, |p| &p.layout)
    }

    pub(super) fn finish_colour_preview(&mut self, ctx: &egui::Context) {
        // A parent menu or the entire Settings window can disappear
        // without drawing the ComboBox again.
        if self.prefs.colour_preview.as_ref().is_some_and(|p| p.pass != ctx.cumulative_pass_nr()) {
            self.prefs.colour_preview = None;
            ctx.request_repaint();
        }
        self.theme(ctx);
    }

    pub(super) fn theme(&mut self, ctx: &egui::Context) {
        let u = self.prefs.colour_preview.as_ref().map_or(&self.settings.ui, |p| &p.layout);
        let palette = Palette {
            light: u.light,
            custom: u.custom,
            panel: u.panel,
            window: u.window,
            accent: u.accent,
            text: u.text,
            compact: self.settings.ui.compact,
            zoom: self.settings.ui.zoom,
            // Windows persists shortcut and file icons. Only refresh those
            // from the confirmed colours, including a confirmed preview.
            icon: self.settings.ui.icon_colours(),
        };
        if self.prefs.applied == Some(palette) {
            return;
        }
        if self.prefs.applied.as_ref().map(|v| v.zoom) != Some(palette.zoom)
            && (palette.zoom - ctx.zoom_factor()).abs() > 0.001
        {
            ctx.set_zoom_factor(palette.zoom)
        }
        self.prefs.applied = Some(palette);
        let v = u.visuals();
        let (shell, visor) = palette.icon;
        self.home_icon.refresh(ctx, shell, visor);
        ctx.set_visuals(v);
        ctx.global_style_mut(|style| {
            style.spacing.item_spacing = if palette.compact {
                Vec2::new(5., 2.)
            } else {
                Vec2::new(8., 3.)
            };
        });
    }
    pub(super) fn config_menu(&mut self, ui: &mut egui::Ui) {
        super::navigation::toolbar_menu(ui, crate::gui::i18n::tr("View"), |ui| {
            let mut nav = dropdown::Cursor::controls(ui);
            let d = &reset::settings().ui;
            let u = &mut self.settings.ui;
            for (value, default, label) in [
                (&mut u.sidebar, d.sidebar, "Display sidebar"),
                (&mut u.timeline, d.timeline, "Timeline"),
                (&mut u.file_tools, d.file_tools, "Quick actions"),
                (&mut u.status, d.status, "Status bar"),
            ] {
                let row = reset::checkbox(ui, value, default, crate::gui::i18n::tr(label));
                nav.control(ui, &row);
            }
            ui.separator();
            let art = reset::checkbox(ui, &mut self.world.open, d.art, crate::gui::i18n::tr("Art and sound library"));
            nav.control(ui, &art);
            if art.changed() && self.world.open {
                self.tab = 0;
            }
            ui.horizontal(|ui| {
                let live = ui.selectable_label(self.live_visible(), crate::gui::i18n::tr("Live values"));
                if nav.activate(ui, &live, false) {
                    self.tab = 0;
                    self.live.mode = Some(!self.live_visible());
                }
                if reset::button(ui, self.live.mode != d.values, crate::gui::i18n::tr("Restore automatic visibility")) {
                    self.live.mode = d.values;
                }
            });
            let targets = reset::checkbox(ui, &mut self.targets.open, false, crate::gui::i18n::tr("Hitbox targets"));
            nav.control(ui, &targets);
            if targets.changed() && self.targets.open {
                self.tab = 0;
                self.settings.hitboxes = true;
            }
            let swap = reset::checkbox(ui, &mut self.settings.ui.swap, d.swap, crate::gui::i18n::tr("Swap left and right panels"));
            nav.control(ui, &swap);
            ui.separator();
            for (action, caption, playback) in [
                ("fullscreen", i18n::tr("Full screen"), false),
                ("fullscreen_playback", i18n::tr("Full screen playback"), true),
            ] {
                let mut button = egui::Button::new(caption).selected(!playback && self.fullscreen.application);
                if let Some(key) = self.settings.ui.bindings.get(action) {
                    button = button.shortcut_text(key);
                }
                let row = ui.add_enabled(!playback || self.can_expand_playback(), button);
                if nav.activate(ui, &row, false) {
                    self.toggle_fullscreen(ui.ctx(), playback);
                    ui.close();
                }
            }
            ui.separator();
            let presets = ui.horizontal(|ui| self.settings.ui.schemes(ui, &mut self.prefs.colour_preview)).inner;
            nav.control(ui, &presets);
            let reset = ui.button(crate::gui::i18n::tr("Reset layout"));
            if nav.activate(ui, &reset, false) {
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
            if let Some(path) = Operation::Vanilla.dialog(info.path.parent())
                .set_title(crate::gui::i18n::tr("Save a new artwork recording"))
                .set_file_name(format!(
                    "{stem}-{}.{}",
                    match pack {
                        None => "full",
                        Some(Edition::Vanilla0614) => "vanilla",
                        Some(Edition::Mod(_)) => "mod",
                        Some(_) => "troll-mod-5.1.2",
                    },
                    info.recording_extension()
                ))
                .add_filter(crate::gui::i18n::tr("Telemetry"), &[info.recording_extension()])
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
        let mut imported_from = None;
        egui::Window::new(crate::gui::i18n::tr("Studio settings")).collapsible(false).id(egui::Id::unique("studio_preferences"))
          .open(&mut open).default_width(700.).default_height(570.).resizable(true).vscroll(false)
          .show(ctx,|ui|{
            ui.horizontal_wrapped(|ui| {
                for (i, title) in ["Appearance", "Shortcuts", "Sharing", "Recordings"].iter().enumerate() {
                    if ui.selectable_value(&mut self.prefs.tab, i, crate::gui::i18n::tr(title)).changed() {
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
                    ui.heading(crate::gui::i18n::tr("Opening recordings"));
                    self.opening.reopen_options(ui, current);
                    reset::checkbox(
                        ui, &mut self.settings.suggest_playback, reset::settings().suggest_playback,
                        crate::gui::i18n::tr("Suggest extraction for slow recordings"),
                    );
                    ui.separator();
                    ui.heading(crate::gui::i18n::tr("Artwork"));
                    self.opening.options(ui, false, current);
                    reset::checkbox(
                        ui, &mut self.settings.show_artwork_notice,
                        reset::settings().show_artwork_notice, crate::gui::i18n::tr("Ask to cache artwork when none is available"),
                    );
                    ui.separator();
                    ui.heading(crate::gui::i18n::tr("Artwork cache"));
                    self.prefs.cache_location.settings(ui, self.busy || self.playing || background_loading);
                    ui.label(crate::gui::i18n::tr("Studio keeps up to 512 MiB of generated artwork for up to 30 days. Clearing it leaves your recordings, open tabs and installed packs intact."));
                    self.prefs.cleanup.ui(ui, self.updates.game_plugins(), current, self.busy || self.playing || background_loading);
                });},
                _=>{
                    ui.heading(crate::gui::i18n::tr("Share a Studio profile"));
                    ui.label(crate::gui::i18n::tr("Includes layout, colours, shortcuts, playback speed, overlays, pinned fields, display filters and split size. Custom field names may identify a mod."));
                    ui.weak(crate::gui::i18n::tr("Recordings, artwork, input history and DLL configuration stay separate."));
                    ui.separator();
                    ui.horizontal_wrapped(|ui|{
                        if ui.button(crate::gui::i18n::tr("Export settings…")).clicked()
                            && let Some(p) = Operation::ExportSettings.dialog(None)
                                .set_file_name("castle-settings.json")
                                .add_filter(crate::gui::i18n::tr("Studio profile"), &["json"]).save_file()
                        {
                            self.prefs.notice = match self.settings.encode_profile().and_then(|v| write_json(&p, &v)) {
                                Ok(()) => {
                                    Operation::ExportSettings.file(&p);
                                    "Profile exported.".into()
                                }
                                Err(e) => format!("Export failed · {e}"),
                            };
                        }
                        if ui.button(crate::gui::i18n::tr("Import settings…")).clicked()
                            && let Some(p) = Operation::ImportSettings.dialog(None)
                                .add_filter(crate::gui::i18n::tr("Studio profile"), &["json"]).pick_file()
                        {
                            self.prefs.pending = None;
                            match Settings::import(&p) {
                                Ok(s) => {
                                    self.prefs.pending = Some(PendingProfile::Import(Box::new(s), p));
                                    self.prefs.notice.clear();
                                }
                                Err(e) => self.prefs.notice = format!("Import failed · {e}"),
                            }
                        }
                        if ui.button(crate::gui::i18n::tr("Restore defaults…")).clicked() {
                            self.prefs.pending = Some(PendingProfile::Defaults);
                            self.prefs.notice.clear();
                        }
                    });
                    if let Some(pending) = &self.prefs.pending {
                        let (question, action) = match pending {
                            PendingProfile::Import(profile, _) => (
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
                                imported_from = pending.apply(&mut self.settings);
                                self.restore_layout();
                                self.prefs.notice = "Profile applied.".into();
                                save = true;
                            }
                            if ui.button(crate::gui::i18n::tr("Cancel")).clicked() { self.prefs.pending = None; }
                        });
                    }
                }
               }
            });
            ui.separator();
            ui.horizontal_wrapped(|ui|{
                self.prefs.history.button(ui, !self.updates.working());
                if self.windows_integration
                    && ui.button(crate::gui::i18n::tr("Recording settings (INI)…"))
                        .on_hover_text(crate::gui::i18n::tr("Edit what the game plugin records."))
                        .clicked()
                {
                    self.prefs.open=false;
                    self.prefs.listen=None;
                    self.open_recorder();
                }
                if !self.prefs.notice.is_empty(){ui.label(crate::gui::i18n::tr(&self.prefs.notice));}else{ui.weak(crate::gui::i18n::tr("Changes apply immediately and save when you close Settings."));}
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
                Ok(()) => {
                    if let Some(path) = imported_from {
                        Operation::ImportSettings.file(&path);
                    }
                    self.prefs.open = false;
                }
                Err(e) => self.prefs.notice = format!("Save failed · {e}"),
            }
        }
    }
    fn appearance(&mut self, ui: &mut egui::Ui) {
        let d = &reset::settings().ui;
        let u = &mut self.settings.ui;
        i18n::picker(ui, &mut u.language);
        ui.strong(crate::gui::i18n::tr("Colours"));
        ui.horizontal_wrapped(|ui| { u.schemes(ui, &mut self.prefs.colour_preview); });
        self.prefs.colour_preview.as_mut().map_or(&mut *u, |p| &mut p.layout).edit_swatches(ui);
        ui.separator();
        ui.strong(crate::gui::i18n::tr("Layout and playback"));
        ui.horizontal_wrapped(|ui| {
            let mut value = self.prefs.zoom_preview.unwrap_or(u.zoom);
            let response = ui.add(egui::Slider::new(&mut value, 0.75..=1.75)
                .step_by(0.05).fixed_decimals(2).text(crate::gui::i18n::tr("UI scale")));
            // Rescaling the pointer and slider mid-drag makes them chase each other.
            let editing = response.dragged()
                || (response.is_pointer_button_down_on() && !response.drag_stopped());
            if editing {
                self.prefs.zoom_preview = Some(value);
            } else if response.changed() || self.prefs.zoom_preview.is_some() {
                self.prefs.zoom_preview = None;
                u.zoom = value;
            }
            if reset::button(ui, u.zoom != d.zoom, crate::gui::i18n::tr("Restore 100% scale")) {
                self.prefs.zoom_preview = None;
                u.zoom = d.zoom;
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::Slider::new(&mut u.delay_ms, 50..=1000).text(crate::gui::i18n::tr("Hold delay (ms)")));
            if reset::button(ui, u.delay_ms != d.delay_ms, format!("Restore {} ms", d.delay_ms)) {
                u.delay_ms = d.delay_ms;
            }
        });
        reset::checkbox(ui, &mut u.compact, d.compact, crate::gui::i18n::tr("Compact spacing"));
        reset::checkbox(ui, &mut u.swap, d.swap, crate::gui::i18n::tr("Put the checklist on the right and art on the left"));
        reset::checkbox(ui, &mut u.art_click, d.art_click, crate::gui::i18n::tr("Select artwork by clicking it in Positions"));
        reset::checkbox(ui, &mut u.sidebar, d.sidebar, crate::gui::i18n::tr("Show checklist panel"));
        reset::checkbox(ui, &mut u.timeline, d.timeline, crate::gui::i18n::tr("Show timeline"));
        reset::checkbox(ui, &mut u.status, d.status, crate::gui::i18n::tr("Show status bar"));
        reset::checkbox(ui, &mut u.file_tools, d.file_tools, crate::gui::i18n::tr("Show quick actions"));
        reset::checkbox(ui, &mut self.world.open, d.art, crate::gui::i18n::tr("Show art and sound library"));
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::gui::i18n::tr("Library tab"));
            ui.selectable_value(&mut self.world.sound_tab, false, crate::gui::i18n::tr("Art"));
            ui.selectable_value(&mut self.world.sound_tab, true, crate::gui::i18n::tr("Sounds"));
            if reset::button(ui, self.world.sound_tab != d.sound_tab, crate::gui::i18n::tr("Restore the Art tab")) {
                self.world.sound_tab = d.sound_tab;
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::Slider::new(&mut u.art_width, 176. ..=760.).integer().text(crate::gui::i18n::tr("Art library width")));
            if reset::button(ui, u.art_width != d.art_width, format!("Restore {} points", d.art_width)) {
                u.art_width = d.art_width;
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::gui::i18n::tr("Live values"));
            ui.selectable_value(&mut self.live.mode, None, crate::gui::i18n::tr("Auto"));
            ui.selectable_value(&mut self.live.mode, Some(true), crate::gui::i18n::tr("Show"));
            ui.selectable_value(&mut self.live.mode, Some(false), crate::gui::i18n::tr("Hide"));
            if reset::button(ui, self.live.mode != d.values, crate::gui::i18n::tr("Restore automatic visibility")) {
                self.live.mode = d.values;
            }
        });
        ui.separator();
        if ui.button(crate::gui::i18n::tr("Reset layout")).clicked() {
            self.reset_layout();
        }
        ui.small(crate::gui::i18n::tr("Use Overlays for per-category line and fill opacity."));
    }

    fn key_editor(&mut self, ui: &mut egui::Ui) {
        #[cfg(windows)]
        self.prefs.shortcut.show(ui);
        ui.horizontal_wrapped(|ui| {
            let u = &mut self.settings.ui;
            ui.add(egui::Slider::new(&mut u.jump_seconds, 1..=300)
                .text(crate::gui::i18n::tr("Jump (seconds)")));
            ui.add(egui::Slider::new(&mut u.jump_percent, 1..=100)
                .text(crate::gui::i18n::tr("Jump (% of timeline)")));
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.prefs.search)
                    .hint_text(crate::gui::i18n::tr("Search commands or attribute names"))
                    .desired_width(265.),
            );
            if ui.button(crate::gui::i18n::tr("Clear")).clicked() {
                self.prefs.search.clear();
            }
            ui.checkbox(&mut self.prefs.assigned_only, crate::gui::i18n::tr("Assigned only"));
            if ui.button(crate::gui::i18n::tr("Reset shortcuts")).clicked() {
                self.settings.ui.bindings = defaults();
                self.settings.ui.jump_seconds = reset::settings().ui.jump_seconds;
                self.settings.ui.jump_percent = reset::settings().ui.jump_percent;
                self.prefs.listen = None;
            }
        });
        ui.weak(crate::gui::i18n::tr("Select a command name to browse the list. Click its shortcut to assign a key combination. Escape cancels. Reassigning a key clears the old binding."));
        let mut rows = commands(&self.reference_fields, self.windows_integration);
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
            .filter(|(key, _)| self.command_supported(key))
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
                            if ui.small_button(crate::gui::i18n::tr("Clear")).clicked() {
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
    // Leave imported Windows shortcuts in the profile, but neither offer them
    // nor consume their key events on other platforms.
    fn command_supported(&self, key: &str) -> bool {
        self.windows_integration || !matches!(key, "updates" | "recorder" | "mute_audio")
    }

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
                    if *key == egui::Key::Escape && *modifiers == egui::Modifiers::NONE
                        && self.fullscreen.active() && !self.updates.visible() && self.pack_form.is_none()
                    {
                        if !repeat {
                            pressed.push(("exit_fullscreen".to_string(), *key, *modifiers));
                        }
                        return false;
                    }
                    let code = chord(*key, *modifiers);
                    if let Some((cmd, _)) =
                        self.settings.ui.bindings.iter().find(|(_, v)| **v == code)
                    {
                        if !self.command_supported(cmd)
                            || matches!(cmd.as_str(), "art_up" | "art_down")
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
            // Playback and camera controls still work with the panels hidden.
            // Reveal the workspace before opening another view or dialog.
            if self.fullscreen.playback()
                && !matches!(cmd.as_str(), "fullscreen" | "fullscreen_playback" | "exit_fullscreen")
                && !cmd.starts_with("toggle.") && !cmd.starts_with("box")
                && !COMMANDS.iter().any(|&(group, action, _)| action == cmd && matches!(group, "Playback" | "Camera"))
            {
                self.exit_playback(ctx);
            }
            let ui = &mut self.settings.ui;
            match cmd.as_str() {
                "fullscreen" => self.toggle_fullscreen(ctx, false),
                "fullscreen_playback" => self.toggle_fullscreen(ctx, true),
                "exit_fullscreen" if self.fullscreen.active() => self.toggle_fullscreen(ctx, self.fullscreen.playback()),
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
                "jump_back" | "jump_forward" | "jump_percent_back" | "jump_percent_forward" if loaded => {
                    self.jump_playback(cmd.ends_with("_back"), cmd.starts_with("jump_percent_"));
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
                "open" | "recover" | "split" | "extract" | "auto" | "embed" | "compact" | "compress" | "save-demo" | "save-reduced-demo"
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
    "hitbox_labels",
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
            "hitbox_labels" => self.hitbox_labels ^= true,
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
    fn issue_008_profile_source_survives_apply_and_filters_stay_private() {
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
        let source = PathBuf::from("settings/imported.json");
        let pending = PendingProfile::Import(Box::new(imported), source.clone());
        assert_eq!(pending.apply(&mut current), Some(source));
        assert!(current == expected);
        assert_eq!(PendingProfile::Defaults.apply(&mut current), None);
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
    fn viewer_ignores_imported_windows_shortcuts_and_keeps_the_profile() {
        let ctx = egui::Context::default();
        let mut app = App::from_context(ctx.clone(), None);
        app.windows_integration = false;
        app.settings.play_sounds = true;
        let bindings = [
            ("recorder", egui::Key::F2),
            ("updates", egui::Key::F3),
            ("mute_audio", egui::Key::F4),
        ];
        app.settings.ui.bindings = bindings
            .iter()
            .map(|&(action, key)| (action.to_owned(), chord(key, egui::Modifiers::NONE)))
            .collect();
        let previous = app.settings.ui.bindings.clone();
        let events = bindings
            .iter()
            .map(|&(_, key)| egui::Event::Key {
                key,
                pressed: true,
                physical_key: None,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            })
            .collect();
        let input = egui::RawInput { focused: true, events, ..Default::default() };
        ctx.run_ui(input, |ui| app.shortcuts(ui.ctx())).textures_delta.clear();
        assert!(!app.recorder.open && !app.updates.visible());
        assert!(app.settings.play_sounds);
        assert_eq!(app.settings.ui.bindings, previous);
        assert!(app.command_supported("tab7") && app.command_supported("play"));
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
    fn jump_defaults_respect_custom_bindings_and_unbound_commands() {
        let mut s: Settings = serde_json::from_str(
            r#"{"ui":{"shortcut_version":2,"bindings":{"fit":"Shift+Left","next":"Right"}}}"#,
        ).unwrap();
        s.sanitize().unwrap();
        assert_eq!(s.ui.bindings["fit"], "Shift+Left");
        assert!(!s.ui.bindings.contains_key("jump_back"));
        assert_eq!(s.ui.bindings["jump_forward"], "Shift+Right");
        assert_eq!(s.ui.bindings["jump_percent_back"], "Ctrl+Shift+Left");
        s.ui.bindings.remove("jump_forward");
        s.ui.jump_seconds = 12;
        s.ui.jump_percent = 3;
        let restored = Settings::decode_profile(&s.encode_profile().unwrap()).unwrap();
        assert_eq!(restored.ui, s.ui);
    }

    #[test]
    fn jump_shortcuts_follow_recorded_time_and_keep_play_state() {
        use egui::Key::{ArrowLeft, ArrowRight};
        let ctx = egui::Context::default();
        let mut app = App::from_context(ctx.clone(), None);
        app.settings = Settings::default();
        app.info = Some(Arc::new(Info {
            frequency: 1000,
            ticks: [0, 100, 5100, 5400, 6100, 20100, 90000].into_iter()
                .map(|qpc| session::Tick { qpc, ..Default::default() }).collect(),
            ..Default::default()
        }));
        app.indices = (1..=5).collect();
        let jump = |app: &mut App, key, ctrl| {
            let modifiers = egui::Modifiers { ctrl, shift: true, ..Default::default() };
            let events = [true, false].into_iter().map(|pressed| egui::Event::Key {
                key, pressed, modifiers, physical_key: None, repeat: false,
            }).collect();
            let input = egui::RawInput { focused: true, modifiers, events, ..Default::default() };
            ctx.run_ui(input, |ui| app.shortcuts(ui.ctx())).textures_delta.clear();
            assert!(app.held.is_none());
            assert_eq!(app.play_cursor, app.cursor);
        };
        jump(&mut app, ArrowRight, false);
        assert_eq!(app.cursor, 1);
        assert!(!app.playing);
        app.playing = true;
        jump(&mut app, ArrowRight, true);
        assert_eq!(app.cursor, 3);
        jump(&mut app, ArrowLeft, true);
        assert_eq!(app.cursor, 1);
        app.settings.ui.jump_seconds = 12;
        jump(&mut app, ArrowLeft, false);
        assert_eq!(app.cursor, 0);
        app.settings.ui.jump_percent = 100;
        jump(&mut app, ArrowRight, true);
        assert_eq!(app.cursor, 4);
        assert!(app.playing);
    }

    #[test]
    fn fullscreen_defaults_migrate_once_without_stealing_custom_keys() {
        let mut settings: Settings = serde_json::from_str(
            r#"{"ui":{"bindings":{"fit":"F","play":"Space"}}}"#,
        ).unwrap();
        settings.sanitize().unwrap();
        assert_eq!(settings.ui.bindings["fit"], "F");
        assert_eq!(settings.ui.bindings["fullscreen"], "G");
        assert!(!settings.ui.bindings.contains_key("fullscreen_playback"));
        settings.ui.bindings.remove("fullscreen");
        settings.ui.bindings.remove("fit");
        let restored = Settings::decode_profile(&settings.encode_profile().unwrap()).unwrap();
        assert_eq!(restored.ui.bindings, settings.ui.bindings);
    }

    #[test]
    fn laptop_fullscreen_key_migrates_the_old_default_only_once() {
        for (old, occupied, expected) in [
            (Some("F11"), false, Some("G")),
            (Some("F11"), true, Some("F11")),
            (Some("F9"), false, Some("F9")),
            (None, false, None),
        ] {
            let mut settings = Settings::default();
            settings.ui.shortcut_version = 1;
            let keys = &mut settings.ui.bindings;
            keys.remove("fullscreen");
            if let Some(key) = old { keys.insert("fullscreen".into(), key.into()); }
            if occupied { keys.insert("fit".into(), "G".into()); }
            let mut restored = Settings::decode_profile(&settings.encode_profile().unwrap()).unwrap();
            let keys = &mut restored.ui.bindings;
            assert_eq!(keys.get("fullscreen").map(String::as_str), expected);
            assert_eq!(keys["fullscreen_playback"], "F");
            if occupied { assert_eq!(keys["fit"], "G"); }
            keys.remove("fit");
            keys.insert("fullscreen".into(), "F11".into());
            restored.sanitize().unwrap();
            assert_eq!(restored.ui.bindings["fullscreen"], "F11");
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
// Light helmet presets share the faceplate, ink and neutral playfield.
const fn knight(name: &'static str, panel: u32, accent: u32, tag: u32, aura: u32) -> Scheme {
    Scheme(name, true, [panel, 0xffffff, 0x000000, accent, 0x101010, 0x303030, tag, aura])
}

// Profiles store eight literal colours, even for unedited presets. Match
// the original swatches exactly so one hand-edited colour keeps the whole set.
const PREVIOUS_CHARACTER_PRESETS: &[Scheme] = &[
    Scheme("King", true, [0xffda54, 0xfff5d5, 0x2f153e, 0x58228d, 0x130d1b, 0x493657, 0xfe682b, 0x552480]),
    Scheme("King", false, [0x421965, 0x5b238e, 0xffffff, 0xffcc00, 0x150b1e, 0x46235c, 0xfe682b, 0x702db3]),
    Scheme("King", false, [0x632b95, 0x411b66, 0xf8f6f4, 0xffda4a, 0x130d1b, 0x493657, 0xfe682b, 0x552480]),
    Scheme("Cultist", false, [0x262918, 0x40442a, 0xf7f6e7, 0xe5aa9e, 0x100e0d, 0x48343d, 0xa34a44, 0xd4d4a0]),
    Scheme("Thief", false, [0x21150f, 0x462e20, 0xfff2df, 0xd9a34a, 0x0d0906, 0x38271c, 0xc5a252, 0x916747]),
    Scheme("Snakey", true, [0x98c355, 0xe0f7af, 0x101a08, 0x1d3b13, 0x0d1608, 0x34411d, 0xa2ed54, 0x969431]),
    Scheme("Saracen", true, [0xd8ae85, 0xf4dfc6, 0x211611, 0x573613, 0x1b1613, 0x453a31, 0x715226, 0xab937f]),
    knight("Blacksmith", 0xb59ade, 0x381654, 0x683b61, 0xb36bce),
    knight("Blue Knight", 0x98c0fe, 0x0e2856, 0x6599fe, 0xe5f2f9),
    knight("Green Knight", 0x97e491, 0x143f1d, 0x67ce75, 0x99fd80),
    knight("Orange Knight", 0xfdbb66, 0x593200, 0xfeac00, 0xf9cd63),
    knight("Pink Knight", 0xffb4b2, 0x69263c, 0xef7a99, 0xffb7df),
    knight("Red Knight", 0xfd7979, 0x640000, 0xfe0000, 0xfec2d0),
    Scheme("Lethal", false, [0x31040d, 0x56041d, 0xffffff, 0xff544e, 0x080101, 0x3e0013, 0xcf0d0d, 0x6f0527]),
    Scheme("Cultist", false, [0x262918, 0x40442a, 0xf7f6e7, 0xffb9b7, 0x100e0d, 0x48343d, 0xf30101, 0x740e0e]),
    Scheme("Necromancer", false, [0x171517, 0x322b30, 0xfff3f5, 0xff7771, 0x090709, 0x432135, 0xe41217, 0x6f1b4e]),
];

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
    Scheme("Blacksmith", false, [0x5b3487, 0x412561, 0xfdf9ff, 0xe9c9ff, 0x14131b, 0x383545, 0x9563cb, 0xedcffd]),
    Scheme("Blue Knight", false, [0x20589f, 0x163f73, 0xf7fcff, 0xbce9ff, 0x101620, 0x2c3b50, 0x397ac7, 0xc3efff]),
    knight("Gray Knight", 0xc2c4c8, 0x30323c, 0x9d9d9d, 0xfdfdfd),
    Scheme("Green Knight", false, [0x19673b, 0x12492c, 0xf6fff7, 0xcff8a4, 0x101a16, 0x304239, 0x347e48, 0xd2f498]),
    knight("Open Face Gray Knight", 0xd9dbe2, 0x793510, 0x9c9c9c, 0xeb9d73),
    Scheme("Orange Knight", false, [0xa5440e, 0x7d350c, 0xfffbf3, 0xffe7ac, 0x1b1510, 0x44362a, 0xc65d18, 0xffe094]),
    Scheme("Pink Knight", true, [0xe6aec5, 0xf9e2e8, 0x371d2a, 0x762645, 0x1b1319, 0x45323d, 0xac406b, 0xf5cdd7]),
    Scheme("Red Knight", false, [0xa52a39, 0x7b1e30, 0xfff9f8, 0xffcedb, 0x1c1216, 0x442e34, 0xc53a44, 0xeed7fc]),
    Scheme("Alien", false, [0x14111b, 0x321c52, 0xfdfdfd, 0xfefd33, 0x010101, 0x271b32, 0x4efb7f, 0x4c2a7e]),
    Scheme("Barbarian", false, [0x342412, 0x393923, 0xfff6d8, 0xe2a54a, 0x100e08, 0x443c27, 0xc4a252, 0x986633]),
    Scheme("Bear", true, [0xf2f0f0, 0xfefefe, 0x171417, 0xc0000a, 0xf9f7f7, 0xcccccc, 0xff0000, 0xfe9cc6]),
    Scheme("Beekeeper", false, [0x2c2c2c, 0x414757, 0xf7f8ff, 0xefbf51, 0x101117, 0x3f3349, 0xca9933, 0x36313e]),
    Scheme("Brute", false, [0x20281f, 0x354331, 0xf5f4e8, 0xe4bc9a, 0x101410, 0x343a30, 0x52684e, 0x323433]),
    Scheme("Civilian", true, [0xc5a252, 0xffcc99, 0x1b1001, 0x4e240b, 0x231a0d, 0x48381d, 0x996633, 0xe8be8a]),
    Scheme("Conehead", true, [0xcbcbcb, 0xe7e7e7, 0x161616, 0x821550, 0x242424, 0x474747, 0x951c64, 0x555555]),
    Scheme("Cultist", false, [0x262918, 0x40442a, 0xf7f6e7, 0xe5aa9e, 0x100e0d, 0x48343d, 0xa34a44, 0xc55071]),
    Scheme("Fencer", false, [0x241c2b, 0x3d3047, 0xf6f3f8, 0xe4b4db, 0x110c19, 0x49374d, 0x999999, 0x683654]),
    Scheme("Fire Demon", false, [0x3a100b, 0x5f2222, 0xf4ead1, 0xfeff2b, 0x180905, 0x4b1d15, 0xb42103, 0x5a3325]),
    Scheme("Gold", false, [0x3b2a09, 0x513805, 0xfff9dc, 0xffda4a, 0x1d1506, 0x57400e, 0xf8b431, 0x89601b]),
    Scheme("Hatty", false, [0x232323, 0x404040, 0xfefefe, 0xf4c165, 0x0d0d0e, 0x363638, 0x910611, 0x86bcce]),
    Scheme("Iceskimo", true, [0xa1e6fc, 0xe6f4fd, 0x082236, 0x005577, 0x0c2430, 0x204758, 0x32cafb, 0x2c8eb6]),
    Scheme("Industrialist", false, [0x12132f, 0x292b4e, 0xe6e6ff, 0x6ec5fa, 0x00002b, 0x292b4e, 0x999acc, 0x3e3148]),
    Scheme("King", true, [0xffda54, 0xf4b929, 0x2f153e, 0x58228d, 0x130d1b, 0x493657, 0xfe682b, 0x552480]),
    Scheme("Necromancer", false, [0x171517, 0x322b30, 0xfff3f5, 0xe89398, 0x090709, 0x432135, 0xa84050, 0x54203f]),
    Scheme("Ninja", false, [0x1d2542, 0x303e67, 0xffffff, 0xbacbf8, 0x080b14, 0x253152, 0x506299, 0x252b51]),
    Scheme("Peasant", true, [0xffcd9a, 0xfae5c6, 0x241909, 0x773b17, 0x1f180c, 0x483b23, 0x856a3f, 0xbf944e]),
    Scheme("Royal Guard", false, [0x262423, 0x413b33, 0xfff4dc, 0xe6bc74, 0x131313, 0x383532, 0xab7b2b, 0x505050]),
    Scheme("Saracen", true, [0xefe3cb, 0xfff8ed, 0x302219, 0x70411e, 0x191615, 0x423833, 0x87522b, 0xe5bb7b]),
    Scheme("Skeleton", true, [0xdedede, 0xffffff, 0x000000, 0x47333e, 0x111011, 0x302a2e, 0x45343e, 0x9c9c9c]),
    Scheme("Snakey", false, [0x455929, 0x303e20, 0xfbffeb, 0xdcf4a2, 0x10160d, 0x303c25, 0x96be61, 0x334622]),
    Scheme("Stove Face", false, [0x282828, 0x525152, 0xffffff, 0xffc4e6, 0x101010, 0x333333, 0x931c64, 0x4f4f4f]),
    Scheme("Thief", false, [0x5c392b, 0x402a24, 0xfff5e4, 0xffce88, 0x1a1411, 0x43332b, 0x9e6541, 0xeec68a]),
    Scheme("Lethal", false, [0x31040d, 0x56041d, 0xffffff, 0xed8ba4, 0x080101, 0x3e0013, 0xc2355a, 0x6f0527]),
];

pub(super) fn preset_choices(custom: Option<Swatches>) -> Vec<(&'static str, Swatches)> {
    let mut choices = vec![("Dark", base_colours(false)), ("Light", base_colours(true))];
    if let Some(palette) = custom {
        choices.push(("Custom", palette));
    }
    choices.extend(SCHEMES.iter().map(|s| (s.0, s.2.map(colours))));
    // Sort by the displayed label while keeping stable profile names.
    choices[2..].sort_unstable_by_key(|&(name, _)| crate::gui::i18n::tr(name));
    choices
}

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
    // A link needs high contrast on a large panel. On the small helmet
    // use the armour colour itself, with a separate dark visor.
    pub(super) fn icon_colours(&self) -> (Color32, Color32) {
        let custom = (rgb(self.accent), rgb(self.panel));
        let Some(preset) = self.preset() else { return custom };
        if self.panel != colours(preset.2[0]) || self.accent != colours(preset.2[3]) {
            return custom;
        }
        let (shell, visor) = match preset.0 {
            "Blue Knight" => (0x5bacff, 0x091e3a),
            "Green Knight" => (0x64d57c, 0x102b1c),
            "Orange Knight" => (0xffa335, 0x341d0c),
            "Red Knight" => (0xff6261, 0x380f19),
            "Blacksmith" => (0xb18ae8, 0x25132f),
            "Pink Knight" => (0xba3469, 0xfff2f7),
            "Lethal" => (0xd95b7d, 0x270713),
            "Cultist" => (0xabae7d, 0x271a20),
            "King" => (0xffce18, 0x512080),
            "Necromancer" => (0xcb8893, 0x1e121b),
            "Saracen" => (0x875834, 0xfff0d2),
            "Snakey" => (0xabce6e, 0x202c11),
            "Thief" => (0xcc9162, 0x261914),
            _ => return custom,
        };
        (rgb(colours(shell)), rgb(colours(visor)))
    }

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
        // Profiles use the displayed name as the key for Revert.
        for name in [&mut self.colour_preset, &mut self.saved_preset] {
            if name.as_deref() == Some("Open Faced Gray Knight") {
                *name = Some("Open Face Gray Knight".into());
            }
        }
        if self.custom {
            if let Some(name) = self.colour_preset.as_deref()
                && PREVIOUS_CHARACTER_PRESETS.iter().any(|s| s.0 == name && s.1 == self.light)
                && let Some(current) = SCHEMES.iter().find(|s| s.0 == name)
            {
                // Keep Revert linked to the same character even if its base
                // switched from light to dark. Edited colours stay untouched.
                if PREVIOUS_CHARACTER_PRESETS.iter().any(|old| {
                    old.0 == name && old.1 == self.light && old.2.map(colours) == self.swatches()
                }) {
                    self.apply_colours(current.1, true, current.2.map(colours));
                } else {
                    self.light = current.1;
                }
            }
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
                    ui.label(crate::gui::i18n::tr(name));
                    let [r, g, b] = base[i];
                    if revert_colour(
                        ui,
                        palette[i] != base[i],
                        format!("{} · {} #{r:02X}{g:02X}{b:02X}",
                            crate::gui::i18n::tr(name), crate::gui::i18n::tr(theme)),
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
            if ui.add_enabled(self.swatches() != base, egui::Button::new(crate::gui::i18n::tr("Reset colours")))
                .on_hover_text(crate::gui::i18n::tr(theme))
                .clicked()
            {
                self.edit_colours(base);
            }
            if ui.button(crate::gui::i18n::tr("Randomise colours"))
                .on_hover_text(crate::gui::i18n::tr("Generate a new palette. Reset colours returns to the original preset."))
                .clicked()
            {
                self.randomise_colours(random_swatches());
                ui.ctx().request_repaint();
            }
            ui.checkbox(&mut self.intelligent_randomise, crate::gui::i18n::tr("Intelligent randomise"))
                .on_hover_text(crate::gui::i18n::tr("Try light and dark palettes with contrasting text, buttons and timeline labels. Untick to randomise every colour freely."));
        });
    }

    fn choose_scheme(&mut self, label: &str) {
        match label {
            "Dark" => self.base(false),
            "Light" => self.base(true),
            "Custom" => self.use_custom(),
            _ => {
                if let Some(s) = SCHEMES.iter().find(|s| s.0 == label) {
                    self.scheme(s);
                }
            }
        }
    }

    fn schemes(&mut self, ui: &mut egui::Ui, preview: &mut Option<ColourPreview>) -> egui::Response {
        let (name, base) = self.preset_colours();
        let edited = self.swatches() != base;
        let visible = crate::gui::i18n::tr(name);
        let title = if edited { format!("{visible} ({})", crate::gui::i18n::tr("modified")) } else { visible.to_owned() };
        let font = egui::TextStyle::Button.resolve(ui.style());
        let title_width = ui.painter().layout_no_wrap(
            title.clone(), font.clone(), ui.visuals().text_color(),
        ).size().x;
        let combo = egui::ComboBox::from_label(crate::gui::i18n::tr("Presets"))
            .selected_text(title)
            .width((title_width + 36.).max(230.))
            .height(310.)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| {
                let custom = if edited { Some(self.swatches()) } else { self.saved_colours.map(|c| c.1) };
                let applied = if edited { "Custom" } else { name };
                let mut nav = dropdown::Cursor::new(ui);
                let mut picked = None;
                let mut browse = None;
                let choices = preset_choices(custom);
                // Leave room for five swatches even on longer character names.
                let width = choices.iter().map(|&(label, _)| {
                    let text = crate::gui::i18n::tr(label);
                    let size = ui.painter().layout_no_wrap(text.into(), font.clone(), ui.visuals().text_color()).size();
                    size.x.ceil() + 100. + ui.spacing().button_padding.x * 2.
                }).fold(ui.available_width().max(198.), f32::max);
                for (label, palette) in choices {
                    let active = label == applied;
                    let highlighted = nav.highlighted(active);
                    // The pointer can be stationary over a different row
                    // when the list scrolls. Paint only the cursor's frame.
                    let button = egui::Button::selectable(highlighted, "")
                        .left_text(crate::gui::i18n::tr(label));
                    let button = if highlighted {
                        button.fill(ui.visuals().selection.bg_fill).stroke(ui.visuals().selection.stroke)
                    } else {
                        button.fill(Color32::TRANSPARENT).stroke(Stroke::NONE)
                    };
                    let response = ui.add_sized([width, 24.], button)
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if nav.preset(ui, &response, active) {
                        picked = Some(label);
                    }
                    if highlighted && nav.navigated() {
                        browse = Some(label);
                    }
                    let rect = response.rect;
                    for (n, j) in [0, 1, 6, 3, 2].into_iter().enumerate() {
                        let centre = egui::pos2(rect.right() - 81. + 16. * n as f32, rect.center().y);
                        ui.painter().rect_filled(
                            Rect::from_center_size(centre, Vec2::splat(14.)), 3., rgb(palette[j]),
                        );
                    }
                }
                if let Some(choice) = picked {
                    self.choose_scheme(choice);
                    *preview = None;
                    ui.ctx().request_repaint();
                } else if let Some(choice) = browse {
                    let mut layout = self.clone();
                    layout.choose_scheme(choice);
                    *preview = Some(ColourPreview { layout, pass: ui.ctx().cumulative_pass_nr() });
                    ui.ctx().request_repaint();
                }
            });
        if combo.inner.is_some() && let Some(p) = preview {
            if egui::ComboBox::is_open(ui.ctx(), combo.response.id) {
                p.pass = ui.ctx().cumulative_pass_nr();
            } else {
                *preview = None;
                ui.ctx().request_repaint();
            }
        }
        if revert_colour(ui, edited, format!("{} · {visible}", crate::gui::i18n::tr("Reset colours"))) {
            self.edit_colours(base);
        }
        combo.response
    }
}

// 003. The target is the selected palette, not the global application default.
fn revert_colour(ui: &mut egui::Ui, changed: bool, hint: String) -> bool {
    ui.add_enabled(changed, egui::Button::new(crate::gui::i18n::tr("Revert")).small())
        .on_hover_text(hint.clone())
        .on_disabled_hover_text(hint)
        .clicked()
}

#[test]
fn presets_pin_dark_and_light_then_sort_visible_names() {
    use crate::gui::i18n;
    for language in ["en-GB", "de", "fr", "ja"] {
        i18n::activate(Some(language));
        for custom in [None, Some([[17; 3]; 8])] {
            let choices = preset_choices(custom);
            assert_eq!((choices[0].0, choices[1].0), ("Dark", "Light"));
            assert_eq!(choices.len(), 2 + SCHEMES.len() + usize::from(custom.is_some()));
            assert_eq!(choices.iter().find(|c| c.0 == "Custom").map(|c| c.1), custom);
            assert!(choices[2..].windows(2).all(|w| i18n::tr(w[0].0) < i18n::tr(w[1].0)));
        }
    }
    i18n::activate(None);
}

#[test]
fn lethal_keeps_white_text_on_the_interface_and_timeline() {
    let mut layout = Layout::default();
    layout.scheme(SCHEMES.iter().find(|s| s.0 == "Lethal").unwrap());
    assert_eq!(layout.text, [255; 3]);
    assert_eq!(layout.visuals().override_text_color, Some(Color32::WHITE));
    for (_, text) in layout.timeline_colours() {
        assert_eq!(text, Color32::WHITE);
    }
}

#[test]
fn all_presets_keep_both_text_and_accent_legible() {
    for (name, accent) in [
        ("Afterglow", [255, 128, 121]), ("Green Knight", [207, 248, 164]),
        ("Hominid", [100, 254, 104]), ("Lethal", [237, 139, 164]),
        ("Gold", [255, 218, 74]),
    ] {
        let mut layout = Layout::default();
        layout.scheme(SCHEMES.iter().find(|s| s.0 == name).unwrap());
        assert_eq!(layout.accent, accent);
    }
    for scheme in SCHEMES {
        let mut layout = Layout::default();
        layout.scheme(scheme);
        for bg in [layout.panel, layout.window] {
            assert!(contrast(layout.text, bg) >= 4.5, "{} text", scheme.0);
            assert!(contrast(layout.accent, bg) >= 4.5, "{} accent", scheme.0);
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
        assert!(!s.0.is_empty() && s.0 == s.0.trim());
        assert!(!matches!(s.0, "Dark" | "Light" | "Custom"));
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
    for name in ["Abyss", "Arcade"] {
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
fn issue_003_inline_revert_preserves_other_swatches_and_profile() {
    for (name, width) in [("Dark", 640.), ("Light", 340.), ("Plum", 640.), ("Peach", 340.), ("Afterglow", 340.), ("Hominid", 640.), ("Lethal", 340.), ("Green Knight", 340.)] {
        let mut settings = Settings::default();
        let u = &mut settings.ui;
        if let Some(s) = SCHEMES.iter().find(|s| s.0 == name) {
            u.scheme(s);
        } else {
            u.base(name == "Light");
            u.use_custom();
        }
        let original = u.swatches();
        let mut modified = original;
        for swatch in &mut modified {
            swatch[0] ^= 1;
        }
        u.edit_colours(modified);
        let mut expected = u.clone();
        let ctx = egui::Context::default();
        let frame = |u: &mut Layout, events| {
            let mut out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 540.))),
                events,
                ..Default::default()
            }, |ui| u.edit_swatches(ui));
            out.textures_delta.clear();
            out
        };
        for _ in 0..3 { let _ = frame(u, Vec::new()); }
        for (i, swatch) in original.into_iter().enumerate() {
            let out = frame(u, Vec::new());
            let buttons = out.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "Revert" => Some(t.visual_bounding_rect().center()),
                _ => None,
            }).collect::<Vec<_>>();
            assert_eq!(buttons.len(), 8);
            let labels = out.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            }).collect::<Vec<_>>();
            assert!(!labels.contains(&"Default"));
            for label in ["Reset colours", "Randomise colours", "Intelligent randomise"] {
                assert!(labels.contains(&label));
            }
            let pos = buttons[i];
            let button = |pressed| egui::Event::PointerButton {
                pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
            };
            let _ = frame(u, vec![egui::Event::PointerMoved(pos), button(true)]);
            let _ = frame(u, vec![button(false)]);
            modified[i] = swatch;
            expected.edit_colours(modified);
            assert_eq!(*u, expected);
        }
        let reopened = Settings::decode_profile(&settings.encode_profile().unwrap()).unwrap();
        assert_eq!(reopened.ui, expected);
    }
}

#[test]
fn issue_003_preset_revert_removes_modified_marker_and_keeps_toggle() {
    let mut u = Layout::default();
    u.scheme(SCHEMES.iter().find(|s| s.0 == "Oak").unwrap());
    u.intelligent_randomise = false;
    let original = u.clone();
    u.randomise_colours([[80, 42, 11]; 8]);
    let ctx = egui::Context::default();
    let mut frame = |events| {
        let mut out = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
            ui.horizontal(|ui| u.schemes(ui, &mut None));
        });
        out.textures_delta.clear();
        out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some((t.galley.text().to_owned(), t.visual_bounding_rect().center())),
            _ => None,
        }).collect::<Vec<_>>()
    };
    let _ = frame(vec![]);
    let before = frame(vec![]);
    assert!(before.iter().any(|(text, _)| text == "Oak (modified)"));
    let pos = before.iter().find(|(text, _)| text == "Revert").unwrap().1;
    for pressed in [true, false] {
        let _ = frame(vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
            pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
        }]);
    }
    assert!(frame(vec![]).iter().any(|(text, _)| text == "Oak"));
    assert_eq!(u, original);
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
fn character_presets_update_without_overwriting_hand_edited_colours() {
    for old in PREVIOUS_CHARACTER_PRESETS {
        let current = SCHEMES.iter().find(|s| s.0 == old.0).unwrap();
        let mut profile = Settings::default();
        profile.ui.scheme(old);
        let reopen = |settings: &Settings| {
            Settings::decode_profile(&settings.encode_profile().unwrap()).unwrap().ui
        };
        let updated = reopen(&profile);
        assert_eq!(updated.swatches(), current.2.map(colours), "{}", old.0);
        assert_eq!(updated.preset().unwrap().0, old.0);
        let (shell, visor) = updated.icon_colours();
        let channels = |c: Color32| [c.r(), c.g(), c.b()];
        assert!(contrast(channels(shell), channels(visor)) >= 4.5, "{}", old.0);
        assert_ne!(shell, rgb(updated.accent), "{}", old.0);
        if old.0 == "Cultist" {
            // Keep the requested red and rose pair. The high-contrast ink
            // also marks the vertical boundary between adjacent segments.
            assert_eq!([updated.plot, updated.inactive], [colours(0xa34a44), colours(0xc55071)]);
        } else {
            assert!(contrast(updated.plot, updated.inactive) >= 2., "{}", old.0);
        }
        if old.0 == "King" {
            assert_eq!(updated.panel, colours(0xffda54));
            assert_eq!(updated.window, colours(0xf4b929));
            assert_eq!(updated.plot, colours(0xfe682b));
            assert_eq!((channels(shell), channels(visor)), (colours(0xffce18), colours(0x512080)));
        }
        for (track, ink) in updated.timeline_colours() {
            let rgb = |c: Color32| [c.r(), c.g(), c.b()];
            assert!(contrast(rgb(track), rgb(ink)) >= 4.5, "{}", old.0);
        }

        profile.ui.panel[0] ^= 1;
        let mut edited = reopen(&profile);
        assert_eq!(edited.swatches(), profile.ui.swatches(), "{}", old.0);
        assert_eq!(edited.icon_colours(), (rgb(edited.accent), rgb(edited.panel)));
        let (name, reset) = edited.preset_colours();
        assert_eq!(name, old.0);
        edited.edit_colours(reset);
        assert_eq!(edited, updated);
    }
}

#[test]
fn open_face_rename_keeps_active_and_saved_edits_linked_to_the_preset() {
    let preset = SCHEMES.iter().find(|s| s.0 == "Open Face Gray Knight").unwrap();
    for saved in [false, true] {
        let mut settings = Settings::default();
        settings.ui.scheme(preset);
        settings.ui.colour_preset = Some("Open Faced Gray Knight".into());
        settings.ui.grid = [1, 2, 3];
        let edited = settings.ui.swatches();
        if saved {
            settings.ui.base(false);
        }
        let mut ui = Settings::decode_profile(&settings.encode_profile().unwrap()).unwrap().ui;
        if saved {
            assert_eq!(ui.saved_preset.as_deref(), Some(preset.0));
            ui.use_custom();
        }
        assert_eq!(ui.swatches(), edited);
        assert_eq!(ui.preset_colours(), (preset.0, preset.2.map(colours)));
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
