use castle_telemetry_studio::{
    artwork, assets, container, parts, scenes, reference::Select as ModChoice,
    session::{self, Detail, Info, Session},
    slots::{Occupant, Slot},
};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke, Vec2};
use serde::{Deserialize, Serialize};
use serde_json::Value;
mod analysis;
mod attributes;
mod capture_details;
mod changes;
mod coherence;
mod eligibility;
mod equipment;
mod file_guide;
mod fullscreen;
mod graphs;
mod game_font;
mod guides;
mod hitboxes;
mod hurt_targets;
mod inspect;
mod i18n;
mod label_options;
mod labels;
mod list_focus;
mod dropdown;
mod live;
mod logo;
mod overlays;
mod pages;
mod panels;
mod playback;
mod player_inputs;
mod preferences;
mod cleanup;
mod cache_location;
mod random_view;
mod scripts;
mod recorder;
mod recording_folder;
mod dialogs;
mod documents;
#[cfg(windows)]
mod external;
mod defaults;
mod settings_undo;
mod log_browser;
mod recording_export;
mod mod_estimate;
mod selection;
mod split;
mod scope;
#[cfg(any(windows, test))]
pub(crate) mod setup;
mod visibility_filter;
#[cfg(windows)]
mod shortcut;
mod sounds;
mod mods;
mod navigation;
mod update_view;
mod tree;
mod type_filters;
mod world;
#[cfg(test)]
use attributes::actors;
use attributes::{Actor, Field, Identity, health_fields};
use inspect::Sidebar;
use castle_telemetry_studio::names;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{Arc, mpsc},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
pub(crate) use world::audit::run as audit;
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default = "Settings::profile_defaults")]
struct Settings {
    play_sounds:bool,
    muted_sounds: BTreeSet<String>,
    sound_key_preview: bool,
    match_sound_speed: bool,
    restart_music_mid_level: bool,
    show_artwork_notice: bool,
    suggest_playback: bool,
    audio_gain:f32,
    ui: preferences::Layout,
    limit: u64,
    hidden: BTreeSet<String>,
    players: bool,
    enemies: bool,
    allies: bool,
    animals: bool,
    drops: bool,
    projectiles: bool,
    splash: bool,
    magic_jump: bool,
    aura: bool,
    dust: bool,
    boomerang_trails: bool,
    explosions: bool,
    impacts: bool,
    other_fx: bool,
    damage_numbers: bool,
    player_inputs: bool,
    motion: bool,
    origin: bool,
    world_grid: bool,
    position_markers: bool,
    entity_circles: bool,
    offscreen_arrows: bool,
    view_legend: bool,
    artwork: bool,
    sky: bool,
    background: bool,
    foreground: bool,
    vignettes: bool,
    hud: bool,
    menus: bool,
    hud_values: bool,
    characters: bool,
    bosses: bool,
    geometry: bool,
    waypoints: bool,
    frame2_other: bool,
    screen_shake: bool,
    orb_shadows: bool,
    inactive: bool,
    health: bool,
    labels: bool,
    hide_labels: bool,
    steady_labels: bool,
    label_scale: u16,
    gameplay_only: bool,
    hidden_labels: BTreeSet<String>,
    #[serde(skip)]
    hidden_types: type_filters::Exclusions,
    #[serde(skip)]
    hidden_placements: BTreeSet<(u32, u64)>,
    #[serde(skip)]
    hidden_label_types: type_filters::Exclusions,
    attributes: BTreeSet<Field>,
    by_slot: bool,
    compare_slot: bool,
    camera: bool,
    hitboxes: bool,
    hitbox_labels: bool,
    hurt_targets: bool,
    styles: overlays::Styles,
    #[serde(rename = "elevated_sprites")]
    body_height: bool,
    height_guides: bool,
    height_values: bool,
    animations: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            ui: Default::default(),
            play_sounds:false,
            muted_sounds: BTreeSet::new(),
            sound_key_preview: true,
            match_sound_speed: false,
            restart_music_mid_level: false,
            show_artwork_notice: true,
            suggest_playback: true,
            audio_gain:0.55,
            limit: parts::DEFAULT_LIMIT,
            hidden: BTreeSet::new(),
            players: true,
            enemies: true,
            allies: true,
            animals: true,
            drops: true,
            projectiles: true,
            splash: true,
            magic_jump: true,
            aura: true,
            dust: true,
            boomerang_trails: true,
            explosions: true,
            impacts: true,
            other_fx: true,
            damage_numbers: true,
            player_inputs: true,
            motion: true,
            origin: false,
            world_grid: false,
            position_markers: false,
            entity_circles: false,
            offscreen_arrows: false,
            view_legend: false,
            artwork: true,
            sky: true,
            background: true,
            foreground: true,
            vignettes: true,
            hud: true,
            menus: true,
            hud_values: false,
            characters: true,
            bosses: true,
            geometry: false,
            waypoints: false,
            frame2_other: false,
            screen_shake: false,
            orb_shadows: true,
            inactive: false,
            health: true,
            labels: true,
            hide_labels: true,
            steady_labels: true,
            label_scale: 100,
            gameplay_only: false,
            hidden_labels: BTreeSet::new(),
            hidden_types: Default::default(),
            hidden_placements: Default::default(),
            hidden_label_types: Default::default(),
            attributes: health_fields(),
            by_slot: false,
            compare_slot: true,
            camera: true,
            hitboxes: false,
            hitbox_labels: true,
            hurt_targets: false,
            styles: Default::default(),
            body_height: true,
            height_guides: false,
            height_values: false,
            animations: true,
        }
    }
}
struct ActorLayout {
    size: Vec2,
    pivot: Vec2,
    offset: Vec2,
    mirrored: bool,
}
#[cfg(test)]
fn actor_layout(v: &Value, rule: &assets::Sprite, zoom: f64, show_facing: bool) -> ActorLayout {
    layout(v, rule, zoom, show_facing, None)
}
fn layout(
    v: &Value,
    rule: &assets::Sprite,
    zoom: f64,
    show_facing: bool,
    frame: Option<castle_telemetry_studio::animation::Selected<'_>>,
) -> ActorLayout {
    let property = |key: &str, otherwise: f64| {
        v[key]
            .as_f64()
            .filter(|f| f.is_finite() && f.abs() <= 10000.)
            .unwrap_or(otherwise)
    };
    let portrait = rule.source_id().starts_with("actor-portrait-");
    let world = matches!(rule.role.as_str(), "animal" | "drop");
    let local = frame.map_or(
        world || rule.role == "projectile" || rule.properties.contains_key("helmet"),
        |f| f.pose.body_total > 0,
    );
    let (size, pivot) = if let Some(f) = frame {
        let [x, y, u, v] = f.tile.bounds.map(f64::from);
        ([u - x, v - y], [-x / (u - x), -y / (v - y)])
    } else {
        (rule.size, rule.pivot)
    };
    let mut factor = [1., 1.];
    let mut offset = [0., 0.];
    if !portrait {
        for (i, axis) in ["x", "y"].into_iter().enumerate() {
            let root = property(&format!("{axis}_scale"), 100.) / 100.;
            let body = property(&format!("body_{axis}_scale"), 100.) / 100.;
            let selector = property(&format!("selector_{axis}_scale"), 100.) / 100.;
            // External NPC sprites already include the authored body transform.
            // Human stand artwork starts in body space. Orbs and drops start
            // one level deeper, at the type selector.
            factor[i] = root.abs()
                * if local { body.abs() } else { 1. }
                * if world { selector.abs() } else { 1. };
            if world {
                offset[i] = zoom
                    * root
                    * (property(&format!("body_offset_{axis}"), 0.)
                        + body * property(&format!("selector_offset_{axis}"), 0.));
            }
        }
    }
    let mirrored = show_facing && !portrait && rule.role != "drop" && v["facing"] == "left";
    let pivot_x = if mirrored { 1. - pivot[0] } else { pivot[0] };
    // Click targets and labels are screen-space. The artwork is world-space.
    ActorLayout {
        size: Vec2::new(
            (zoom * size[0] * factor[0]).min(1e6) as f32,
            (zoom * size[1] * factor[1]).min(1e6) as f32,
        ),
        pivot: Vec2::new(pivot_x as f32, pivot[1] as f32),
        offset: Vec2::new(
            offset[0].clamp(-1e6, 1e6) as f32,
            offset[1].clamp(-1e6, 1e6) as f32,
        ),
        mirrored,
    }
}

/// Keep numeric controls and their neighbours in place as the playhead moves.
/// The range is already known, so no scan of the recording is needed.
fn tick_input_size(ui: &egui::Ui, last: impl ToString) -> Vec2 {
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let digits = ui.painter().layout_no_wrap(last.to_string(), font, ui.visuals().text_color());
    let padding = 2. * ui.spacing().button_padding.x;
    Vec2::new(
        (digits.size().x.ceil() + padding).max(ui.spacing().interact_size.x),
        ui.spacing().interact_size.y,
    )
}

fn playback_row(ui: &mut egui::Ui, key: &'static str, draw: impl FnOnce(&mut egui::Ui)) {
    egui::ScrollArea::horizontal().id_salt(key).show(ui, |ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        ui.horizontal(draw);
    });
}

// The y coordinate is the ground contact. body_y and body._y describe
// the same displacement in two spaces and must never be added together.
fn lift(v: &Value, enabled: bool) -> [f64; 2] {
    if !enabled || matches!(v["role"].as_str(), Some("drop" | "animal")) {
        return [0.; 2];
    }
    let value = |n: &str| v[n].as_f64().filter(|x| x.is_finite() && x.abs() <= 10000.);
    let sx = value("x_scale").unwrap_or(100.) / 100.;
    let sy = value("y_scale").unwrap_or(100.) / 100.;
    // A root animation with an unnamed child replaces the body. The last
    // physics body_y may survive the transition, even during a ground fall.
    if v["child_frames"].as_u64().is_some_and(|n| n > 0)
        && v.get("body_frame").is_none()
        && value("body_offset_y").is_none()
    {
        return [0.; 2];
    }
    let local_y = value("body_offset_y")
        .or_else(|| session::property(v, "body_y"))
        .unwrap_or_default();
    [
        sx * value("body_offset_x").unwrap_or_default(),
        sy * local_y,
    ]
}
// A verified enterFrame binding can rotate a nested visual while the root
// playhead stays fixed. The pivot is in the same local space as the tile.
fn bound_rotation(
    v: &Value,
    frame: Option<castle_telemetry_studio::animation::Selected<'_>>,
    rect: Rect,
    mirrored: bool,
) -> Option<(f32, Pos2)> {
    let f = frame?;
    let binding = f.pose.rotation.as_ref()?;
    let degrees = session::property(v, &binding.property)?;
    let [l, t, r, b] = f.tile.bounds;
    let [x, y] = binding.pivot;
    let px = (x - l) / (r - l);
    let py = (y - t) / (b - t);
    let pivot = rect.min + Vec2::new(if mirrored { 1. - px } else { px }, py) * rect.size();
    let angle = ((degrees % 360.).to_radians()
        * if mirrored != binding.reflected {
            -1.
        } else {
            1.
        }) as f32;
    Some((angle, pivot))
}
// Body rotation comes from the explicit Flash _rotation getter. Mirroring
// the parent reverses the angle. Rotate about the body's registration point.
fn shot_angle(v: &Value, mirrored: bool) -> f32 {
    let value = v["body_rotation"]
        .as_f64()
        .filter(|x| x.is_finite())
        .unwrap_or_default();
    ((value % 360.).to_radians() * if mirrored { -1. } else { 1. }) as f32
}
fn uv(frame: Option<castle_telemetry_studio::animation::Selected<'_>>, mirror: bool) -> Rect {
    let [l, t, r, b] = frame.map_or([0., 0., 1., 1.], |f| f.tile.uv);
    Rect::from_min_max(
        Pos2::new(if mirror { r } else { l }, t),
        Pos2::new(if mirror { l } else { r }, b),
    )
}
// Align each separated part to the same registration point as the whole
// body. If a sheet is unavailable the caller draws the original whole pose.
fn draw_sprite(
    p: &egui::Painter,
    id: egui::TextureId,
    rect: Rect,
    coords: Rect,
    rotation: (f32, Pos2),
) -> Rect {
    let (angle, at) = rotation;
    if angle == 0. {
        p.image(id, rect, coords, Color32::WHITE);
        rect
    } else {
        let mut m = egui::Mesh::with_texture(id);
        m.add_rect_with_uv(rect, coords, Color32::WHITE);
        m.rotate(egui::emath::Rot2::from_angle(angle), at);
        let bounds = m.calc_bounds();
        p.add(m);
        bounds
    }
}
fn layered_sprite(
    painter: &egui::Painter,
    frame: Option<castle_telemetry_studio::animation::Selected<'_>>,
    record: &Value,
    base: Rect,
    mirror: bool,
    rotation: (f32, Pos2),
    texture: impl Fn(&str) -> Option<egui::TextureId>,
) -> Option<Rect> {
    let frame = frame?;
    let layers = frame.layers(record)?;
    let [x, y, u, v] = frame.tile.bounds;
    let sx = base.width() / (u - x);
    let sy = base.height() / (v - y);
    let mut bounds = Rect::NOTHING;
    let mut parts = Vec::with_capacity(layers.len());
    for (tile, [dx, dy]) in layers {
        if tile.blank {
            continue;
        }
        let [l, t, r, b] = tile.bounds;
        let left = if mirror {
            base.right() - (r + dx - x) * sx
        } else {
            base.left() + (l + dx - x) * sx
        };
        let top = base.top() + (t + dy - y) * sy;
        let rect = Rect::from_min_size(Pos2::new(left, top), Vec2::new((r - l) * sx, (b - t) * sy));
        let coords = uv(
            Some(castle_telemetry_studio::animation::Selected { tile, ..frame }),
            mirror,
        );
        parts.push((texture(&tile.sheet)?, rect, coords));
        bounds = bounds.union(rect);
    }
    for (id, rect, coords) in parts {
        draw_sprite(painter, id, rect, coords, rotation);
    }
    Some(if bounds.is_positive() { bounds } else { base })
}
fn settings_path() -> Option<PathBuf> {
    directories::ProjectDirs::from("org", "CastleCrashersCommunity", "CastleTelemetryStudio")
        .map(|d| d.config_dir().join("settings.json"))
}
impl Settings {
    // Older profiles had a permanent grid, actor markers and a legend.
    // Keep their layout when opening a saved or shared profile.
    fn profile_defaults() -> Self {
        Self {
            world_grid: true, position_markers: true, view_legend: true,
            origin: true, geometry: true, waypoints: true,
            height_guides: true, hide_labels: false, ..Self::default()
        }
    }
    fn load() -> Self {
        if cfg!(test) {
            return Self::default();
        }
        settings_path()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|data| {
                let mut s: Self = serde_json::from_slice(&data).ok()?;
                s.sanitize().ok()?;
                Some(s)
            })
            .unwrap_or_default()
    }
    fn save(&self) {
        let _ = self.local_save();
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DemoExport {
    Standard,
    Reduced,
}

impl DemoExport {
    fn available(self, info: &Info) -> bool {
        info.closed && !info.ticks.is_empty() && match self {
            Self::Standard => !info.demo(),
            Self::Reduced => !info.reduced_demo(),
        }
    }

    fn options(self) -> castle_telemetry_studio::demo::Options {
        castle_telemetry_studio::demo::Options {
            compact_timing: self == Self::Reduced,
            ..Default::default()
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Standard => "Save as Demo…",
            Self::Reduced => "Save as Reduced Demo…",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Self::Standard => "Save a smaller playback copy without RNG or ordered property changes. The original recording stays unchanged. New Demos require Studio 0.9.2 or newer.",
            Self::Reduced => "Smaller playback file. Like Demo, but skips some drawing, camera, player name and call timestamps. Tick timing is kept.",
        }
    }
}

struct OpenRequest {
    path: PathBuf,
    use_cache: bool,
    source: log_browser::Source,
}

enum Work {
    Open { request: OpenRequest, suggest_playback: bool },
    Seek(usize),
    Ahead(playback::Batch),
    PauseFrame(usize),
    Reference(Slot, Occupant),
    Global(usize),
    InspectExport(PathBuf),
    ExportFile(recording_export::Job),
    Split(PathBuf, PathBuf, u64),
    Selection { context: u32, first: u64, last: u64, out: PathBuf, link_code: Option<ModChoice> },
    ScriptExport(Arc<Info>, PathBuf),
    Recover(PathBuf, PathBuf),
    PackMod(PathBuf,String),
    Vanilla(
        PathBuf,
        PathBuf,
        Option<castle_telemetry_studio::vanilla::Edition>,
    ),
    Demo { out: PathBuf, range: Option<(u32, u64, u64)>, mode: DemoExport },
    PlaybackCopy { input: PathBuf, output: PathBuf, open_after: bool, progress: &'static str },
    // Resolve the progress label on the UI thread, where the language is selected.
    Compress {
        maximum: bool,
        link_code: Option<ModChoice>,
        input: PathBuf,
        output: PathBuf,
        progress: &'static str,
    },
    Compact(PathBuf, PathBuf),
    Convert(PathBuf, PathBuf, log_browser::Source),
    Extract(PathBuf),
    PackArt(PathBuf, Option<artwork::PackPreview>),
    CheckArt(PathBuf, PathBuf),
    AutoArt(PathBuf, PathBuf, PathBuf, artwork::FolderCheck),
    Bundle(PathBuf, Vec<PathBuf>, PathBuf),
}
impl Work {
    fn cancellable(&self) -> bool {
        matches!(self, Self::Open { .. } | Self::PlaybackCopy { .. } | Self::Split(..) | Self::InspectExport(_) | Self::ExportFile(_) | Self::Convert(..) | Self::PackArt(..))
    }
}
enum Reply {
    OfferPlayback(OpenRequest),
    Cancelled(egui::Context),
    Progress(String),
    Opened(Arc<Info>, Option<Box<artwork::Report>>),
    Loaded(Arc<Info>, Option<Arc<game_font::Atlas>>, egui::Context, Option<String>),
    ArtworkNeeded(String, Option<artwork::PackPreview>),
    ArtChecked(artwork::FolderCheck),
    ArtAttached(Arc<Info>, Box<artwork::Report>, Option<Arc<game_font::Atlas>>, egui::Context),
    Interrupted(PathBuf, String),
    Unsupported(log_browser::Review),
    Detail(Detail, pages::Textures),
    Ahead(usize, Option<(Detail, pages::Textures)>),
    PauseFrame(usize, Option<Detail>),
    Reference(Slot, Occupant, Arc<Detail>),
    Global(Vec<Value>),
    ExportOptions(recording_export::Options),
    Done(String),
    SavedCopy(String, Option<usize>, PathBuf),
    Compressed(container::compression::Report, PathBuf),
    PlaybackReady(PathBuf, u64, egui::Context, bool),
    Error(String),
}
fn attach_catalog(info: &mut Arc<Info>, catalog: assets::Catalog, report: &artwork::Report) {
    let info = Arc::make_mut(info);
    if let Some(pack) = &catalog.pack_preview {
        info.warnings.push(format!("Artwork preview in use. {pack} Studio excludes substitute scripts and omits preview art from exports."));
    }
    info.preview_offer = None;
    info.assets = Some(Arc::new(catalog));
    info.warnings.extend(report.skipped.iter().map(|s| format!("Skipped art for {s}")));
}

fn attach_packs(
    reader: &mut Session,
    load: &container::LoadControl,
    preview: Option<&artwork::PackPreview>,
    progress: impl FnMut(&str),
) -> anyhow::Result<artwork::Report> {
    // A recording opened by a recovery or export job also needs this tab's control.
    reader.container.load = load.clone();
    let (catalog, report) = match preview {
        None => artwork::cache::load(&mut reader.container, &reader.info.path, progress)?,
        Some(approved) => artwork::cache::load_preview(&mut reader.container, &reader.info.path, approved, progress)?,
    };
    load.check()?;
    attach_catalog(&mut reader.info, catalog, &report);
    Ok(report)
}
fn spawn(ctx: egui::Context, load: container::LoadControl) -> (mpsc::SyncSender<Work>, mpsc::Receiver<Reply>) {
    let (tx, rx) = mpsc::sync_channel::<Work>(2);
    let (otx, orx) = mpsc::channel();
    std::thread::Builder::new()
        .name("telemetry-reader".into())
        .spawn(move || {
            let mut session: Option<Session> = None;
            let mut cache = pages::Cache::default();
            while let Ok(work) = rx.recv() {
                if let Work::Ahead(batch) = work {
                    batch.read(&ctx, session.as_mut(), &mut cache, &otx);
                    // The playback clock already wakes for each due tick.
                    // Avoid a forced full draw per speculative frame.
                    ctx.request_repaint();
                    continue;
                }
                let cancellable = work.cancellable();
                let result = (|| -> anyhow::Result<Reply> {
                    use dialogs::Operation;
                    Ok(match work {
                        Work::Open { request, suggest_playback } => {
                            let mut progress = |s: &str| {
                                let _ = otx.send(Reply::Progress(s.to_owned()));
                                ctx.request_repaint();
                            };
                            // Inspect only frame headers on the reader thread. Pass the
                            // same handle to the indexer on the ordinary open path.
                            progress("Checking container and split parts…");
                            let checked = container::Container::open_with_load(&request.path, &load);
                            if suggest_playback && checked.as_ref().is_ok_and(|c| c.suggest_playback_copy()) {
                                return Ok(Reply::OfferPlayback(request));
                            }
                            let OpenRequest { path, use_cache, source } = request;
                            let mut next = match checked.and_then(|c| Session::from_container(&path, c, &mut progress)) {
                                Ok(next) => next,
                                Err(e) if load.cancelled() => return Err(e),
                                Err(e) => {
                                    if let Some(review) = log_browser::Review::unsupported(&path) {
                                        return Ok(Reply::Unsupported(review));
                                    }
                                    if castle_telemetry_studio::demo::is_recording(&path)
                                        && path.is_file()
                                        && !container::Container::open_with_load(&path, &load)
                                            .is_ok_and(|c| c.clean)
                                    {
                                        return Ok(Reply::Interrupted(path, format!("{e:#}")));
                                    }
                                    return Err(e);
                                }
                            };
                            if use_cache && next.info.assets.is_none()
                                && !next.info.incomplete_container && !next.info.ticks.is_empty()
                            {
                                progress("Checking for cached artwork…");
                                if let Some((catalog, report)) = artwork::cache::lookup(
                                    &mut next.container, &next.info.path,
                                ) {
                                    if catalog.pack_preview.is_none()
                                        || !artwork::PackPreview::superseded_by_troll_update(&next.info)
                                    {
                                        attach_catalog(&mut next.info, catalog, &report);
                                    }
                                } else {
                                    load.check()?;
                                    if let Some(offer) = artwork::PackPreview::for_open(&next.info) {
                                        Arc::make_mut(&mut next.info).preview_offer = Some(offer);
                                    }
                                }
                            }
                            load.check()?;
                            progress("Preparing playback…");
                            // An inactive reader must never replace the current tab's font.
                            let font = game_font::prepare(&ctx, &mut next);
                            if !load.finish() { return Ok(Reply::Cancelled(ctx.clone())); }
                            source.remember(&path);
                            let key = log_browser::log_key(&next.info.path, next.info.demo());
                            let loaded = Reply::Loaded(next.info.clone(), font, ctx.clone(), key);
                            cache = pages::Cache::default();
                            session = Some(next);
                            loaded
                        }
                        Work::PauseFrame(index) => Reply::PauseFrame(index,
                            session.as_mut().and_then(|s| s.detail(index).ok())),
                        Work::Ahead(_) => unreachable!("batches publish their own replies"),
                        Work::Seek(index) => {
                            let reader = session
                                .as_mut()
                                .ok_or_else(|| anyhow::anyhow!("Open a session first"))?;
                            let detail = reader.detail(index)?;
                            let textures = cache.for_tick(&ctx, reader, index, &detail)?;
                            Reply::Detail(detail, textures)
                        }
                        Work::Reference(key, run) => {
                            let s = session
                                .as_mut()
                                .ok_or_else(|| anyhow::anyhow!("Open a session first"))?;
                            Reply::Reference(key, run, Arc::new(s.slot_sample(key, run)?))
                        }
                        Work::Global(page) => {
                            let s = session
                                .as_mut()
                                .ok_or_else(|| anyhow::anyhow!("Open a session first"))?;
                            let mut records = if page == 0 {
                                s.info.metadata.clone()
                            } else {
                                vec![]
                            };
                            records.extend(s.unscoped(page * 100)?);
                            for &off in s.info.unscoped_rng.iter().skip(page * 100).take(100) {
                                records.push(
                                    castle_telemetry_studio::rng::Record::parse(
                                        &s.container.read_stream(1, off, 128)?,
                                    )?
                                    .json(),
                                );
                            }
                            Reply::Global(records)
                        }
                        Work::ScriptExport(info, parent) => {
                            let out = scripts::destination(&parent)?;
                            let manifest = info.assets.as_deref().map(|c| &c.manifest);
                            let count = artwork::scripts::export_archives(&info.recorded_scripts, manifest, &out)?;
                            Operation::ScriptExport.folder(&parent);
                            Reply::Done(format!("SWF code · {count} · {}", out.display()))
                        }
                        Work::Selection { context, first, last, out, link_code } => {
                            let reader = session
                                .as_mut()
                                .ok_or_else(|| anyhow::anyhow!("Open a recording first"))?;
                            let progress = |s: &str| {
                                let _ = otx.send(Reply::Progress(s.into()));
                                ctx.request_repaint();
                            };
                            let (bytes, linked) = if let Some(choice) = link_code {
                                let (len, count) = reader.export_linked_selection_report(context, first, last, &out, choice, progress)?;
                                (len, Some(count))
                            } else {
                                (reader.export_selection(context, first, last, &out, progress)?, None)
                            };
                            Operation::Selection.file(&out);
                            let summary = format!("Saved ticks {first}–{last} · {:.2} MB", bytes as f64 / 1_000_000.);
                            Reply::SavedCopy(summary, linked, out)
                        }
                        Work::Recover(path, out) => {
                            castle_telemetry_studio::recovery::recover(&path, &out, |s| {
                                let _ = otx.send(Reply::Progress(s.into()));
                                ctx.request_repaint();
                            })?;
                            let mut next = Session::open(&out, |s| {
                                let _ = otx
                                    .send(Reply::Progress(format!("Opening recovered copy · {s}")));
                                ctx.request_repaint();
                            })?;
                            let info = game_font::on_open(&ctx, &mut next);
                            cache = pages::Cache::default();
                            session = Some(next);
                            Operation::RecoveryInput.file(&path);
                            Operation::RecoveryOutput.file(&out);
                            Reply::Opened(info, None)
                        }
                        Work::PackMod(dir, label) => {
                            let message = castle_telemetry_studio::mod_pack::build(
                                &dir, &label, &castle_telemetry_studio::mod_pack::folder()?, |s| {
                                    let _ = otx.send(Reply::Progress(s.into()));
                                    ctx.request_repaint();
                                })?;
                            Operation::PackData.folder(&dir);
                            Reply::Done(message)
                        }
                        Work::Vanilla(path, out, restore) => {
                            let message = castle_telemetry_studio::vanilla::copy(&path, &out, restore, |msg| {
                                let _ = otx.send(Reply::Progress(msg.into()));
                                ctx.request_repaint();
                            })?;
                            Operation::Vanilla.file(&out);
                            Reply::Done(message)
                        }
                        Work::Demo { out, range, mode } => {
                            let reader = session.as_mut().ok_or_else(|| anyhow::anyhow!("Open a recording first"))?;
                            let progress = |s: &str| {
                                let _ = otx.send(Reply::Progress(s.into()));
                                ctx.request_repaint();
                            };
                            let report = if let Some((context, first, last)) = range {
                                castle_telemetry_studio::demo::selection_with_options(
                                    reader, context, first, last, &out, &[], mode.options(), progress
                                )?
                            } else {
                                castle_telemetry_studio::demo::copy_with_options(
                                    &reader.info.path, &out, &[], mode.options(), progress
                                )?
                            };
                            (if range.is_some() { Operation::SelectionDemo } else { Operation::Demo }).file(&out);
                            Reply::Done(report.message(&out))
                        }
                        Work::PlaybackCopy { input, output, open_after, progress } => {
                            // Read the source directly. Opening a Session first would
                            // index the entire compressed file before extraction.
                            let Some((path, report)) = castle_telemetry_studio::compression::playback_copy_for_load(
                                &input, &output, &load, |s| {
                                    let text = match s.strip_prefix("Extracting recording") {
                                        Some(suffix) => format!("{progress}{suffix}"),
                                        None => s.to_owned(),
                                    };
                                    let _ = otx.send(Reply::Progress(text));
                                    ctx.request_repaint();
                                },
                            )? else { return Ok(Reply::Cancelled(ctx.clone())); };
                            Operation::PlaybackInput.file(&input);
                            Operation::PlaybackOutput.file(&path);
                            Reply::PlaybackReady(path, report.after, ctx.clone(), open_after)
                        }
                        Work::Compress { maximum, link_code, input, output, progress } => {
                            use castle_telemetry_studio::compression;
                            let update = |s: &str| {
                                let text = match s.strip_prefix("Compressing recording") {
                                    Some(suffix) => format!("{progress}{suffix}"),
                                    None => s.to_owned(),
                                };
                                let _ = otx.send(Reply::Progress(text));
                                ctx.request_repaint();
                            };
                            let report = if let Some(choice) = link_code {
                                compression::copy_with_code_choice(&input, &output, maximum, choice, update)?
                            } else {
                                compression::copy_with_level(&input, &output, maximum, update)?
                            };
                            Operation::Compress.file(&output);
                            Reply::Compressed(report, output)
                        }
                        Work::Compact(path, out) => {
                            castle_telemetry_studio::compact::copy(&path, &out, |s| {
                                let _ = otx.send(Reply::Progress(s.into()));
                                ctx.request_repaint();
                            })?;
                            let mut next = Session::open(&out, |s| {
                                let _ = otx
                                    .send(Reply::Progress(format!("Opening compact copy · {s}")));
                                ctx.request_repaint();
                            })?;
                            let info = game_font::on_open(&ctx, &mut next);
                            cache = pages::Cache::default();
                            session = Some(next);
                            Operation::Compact.file(&out);
                            Reply::Opened(info, None)
                        }
                        Work::InspectExport(path) => {
                            Reply::ExportOptions(recording_export::Options::read(path, &load)?)
                        }
                        Work::ExportFile(job) => {
                            let Some(reply) = job.run(&load, |s| {
                                let _ = otx.send(Reply::Progress(s.into()));
                                ctx.request_repaint();
                            })? else { return Ok(Reply::Cancelled(ctx.clone())); };
                            reply
                        }
                        Work::Split(path, out, limit) => {
                            let paths = parts::split_for_load(&path, &out, limit, &load, |message| {
                                let _ = otx.send(Reply::Progress(message.to_owned()));
                                ctx.request_repaint();
                            })?;
                            if paths.is_empty() { return Ok(Reply::Cancelled(ctx.clone())); }
                            Operation::Split.file(&out);
                            Reply::Done(format!(
                                "Saved {} parts to {}. All parts are required to open the session.",
                                paths.len(),
                                out.display()
                            ))
                        }
                        Work::Convert(path, out, source) => {
                            let rng = path.with_extension("rng");
                            container::convert_for_load(
                                &path,
                                rng.is_file().then_some(rng.as_path()),
                                &out,
                                &load,
                            )?;
                            let mut next = Session::open_for_load(&out, &load, |s| {
                                let _ = otx.send(Reply::Progress(s.into()));
                                ctx.request_repaint();
                            })?;
                            let font = game_font::prepare(&ctx, &mut next);
                            if !load.finish() { return Ok(Reply::Cancelled(ctx.clone())); }
                            Operation::Convert.file(&out);
                            source.remember(&path);
                            let key = log_browser::log_key(&next.info.path, next.info.demo());
                            let loaded = Reply::Loaded(next.info.clone(), font, ctx.clone(), key);
                            cache = pages::Cache::default();
                            session = Some(next);
                            loaded
                        }
                        Work::Extract(dir) => {
                            std::fs::create_dir(&dir)?;
                            let s = session
                                .as_mut()
                                .ok_or_else(|| anyhow::anyhow!("Open a session first"))?;
                            s.container.extract(0, &dir.join("session.jsonl"))?;
                            if s.info.rng_bytes > 0 {
                                s.container.extract(1, &dir.join("session.rng"))?;
                            }
                            if s.container.lengths[2] > 0 {
                                s.container.extract(2, &dir.join("session.assets"))?;
                            }
                            Operation::Extract.file(&dir);
                            Reply::Done(format!("Lossless streams exported to {}", dir.display()))
                        }
                        Work::PackArt(path, preview) => {
                            let reader = session.as_mut().ok_or_else(|| anyhow::anyhow!("Open a recording first"))?;
                            anyhow::ensure!(reader.info.path == path, "The selected recording changed.");
                            let original = reader.info.clone();
                            match attach_packs(reader, &load, preview.as_ref(), |progress| {
                                let _ = otx.send(Reply::Progress(progress.to_owned()));
                                ctx.request_repaint();
                            }) {
                                Ok(report) => {
                                    let font = game_font::prepare(&ctx, reader);
                                    if !load.finish() {
                                        reader.info = original;
                                        return Ok(Reply::Cancelled(ctx.clone()));
                                    }
                                    cache = pages::Cache::default();
                                    Reply::ArtAttached(reader.info.clone(), Box::new(report), font, ctx.clone())
                                }
                                Err(e) => Reply::ArtworkNeeded(
                                    format!("{e:#}"), e.downcast_ref::<artwork::PackPreview>().cloned(),
                                ),
                            }
                        }
                        Work::CheckArt(path, data) => {
                            let _ = otx.send(Reply::Progress("Checking recorded PAK hashes…".into()));
                            ctx.request_repaint();
                            Reply::ArtChecked(artwork::check_folder(&path, &data)?)
                        }
                        Work::AutoArt(path, data, out, check) => {
                            let report = artwork::embed_checked(&path, &data, &out, &check, |progress| {
                                let _ = otx.send(Reply::Progress(progress.to_string()));
                                ctx.request_repaint();
                            })?;
                            let mut next = Session::open(&out, |s| {
                                let _ = otx
                                    .send(Reply::Progress(format!("Opening artwork copy · {s}")));
                                ctx.request_repaint();
                            })?;
                            if !report.skipped.is_empty() {
                                Arc::make_mut(&mut next.info).warnings.extend(
                                    report
                                        .skipped
                                        .iter()
                                        .map(|s| format!("Skipped art for {s}")),
                                );
                            }
                            let info = game_font::on_open(&ctx, &mut next);
                            cache = pages::Cache::default();
                            session = Some(next);
                            Operation::ArtData.folder(&data);
                            Operation::ArtOutput.file(&out);
                            Reply::Opened(info, Some(Box::new(report)))
                        }
                        Work::Bundle(path, manifest, out) => {
                            assets::bundle_many(
                                &path,
                                &manifest.iter().map(|p| p.as_path()).collect::<Vec<_>>(),
                                &out,
                            )?;
                            let mut next = Session::open(&out, |_| {})?;
                            let info = game_font::on_open(&ctx, &mut next);
                            cache = pages::Cache::default();
                            session = Some(next);
                            if let Some(first) = manifest.first() { Operation::Manifest.file(first); }
                            Operation::Bundle.file(&out);
                            Reply::Opened(info, None)
                        }
                    })
                })();
                let _ = otx.send(match result {
                    // Failure, recovery and pack-fallback paths also race with Cancel.
                    _ if cancellable && load.active() && !load.finish() => Reply::Cancelled(ctx.clone()),
                    Ok(r) => r,
                    Err(e) => {
                        cache = pages::Cache::default();
                        Reply::Error(format!("{e:#}"))
                    }
                });
                ctx.request_repaint();
            }
        })
        .expect("create telemetry reader thread");
    (tx, orx)
}
#[derive(Clone, Copy)]
struct ArrowHold {
    mods: egui::Modifiers,
    reverse: bool,
    key: egui::Key,
    from: usize,
    start: f64,
}

// Match the actual slider handle positions, including the half-handle inset.
// A scene starts halfway between the previous tick and its first tick.
fn tick_center(rect: Rect, index: usize, count: usize) -> f32 {
    if count <= 1 {
        return rect.center().x;
    }
    let inset = rect.height() / 2.5;
    rect.left() + inset + (rect.width() - 2. * inset) * (index as f32 / (count - 1) as f32)
}
fn scene_edge(rect: Rect, at: usize, count: usize) -> f32 {
    if at == 0 {
        rect.left()
    } else if at >= count {
        rect.right()
    } else {
        (tick_center(rect, at - 1, count) + tick_center(rect, at, count)) * 0.5
    }
}
// The stored span covers the entire panel so a manual pan can leave the
// letterboxed view without changing scale. Only the inner rectangle is drawn.
fn camera_frame(panel: Rect, [left, right, top, bottom]: [f64; 4]) -> Option<(Rect, f64)> {
    let (w, h) = (right - left, bottom - top);
    if !panel.is_finite() || !panel.is_positive() || !(w > 0. && h > 0.) {
        return None;
    }
    let scale = (f64::from(panel.width()) / w).min(f64::from(panel.height()) / h);
    let span = f64::from(panel.width()) / scale;
    let size = Vec2::new((scale * w) as f32, (scale * h) as f32);
    let image = Rect::from_center_size(panel.center(), size).intersect(panel);
    (image.is_positive() && span.is_finite() && span > 0.).then_some((image, span))
}

pub struct App {
    // The updater, game plugin and XAudio2 are Windows-only. Imported
    // preferences must never enable these features on a viewer platform.
    windows_integration: bool,
    fullscreen: fullscreen::Fullscreen,
    mod_choice:castle_telemetry_studio::reference::Select,
    graphs: graphs::Panel,
    analysis: analysis::Window,
    analysis_scope: scope::Choice,
    targets: eligibility::Panel,
    prefs: preferences::Dialog,
    recorder: recorder::Editor,
    guide: Option<file_guide::Guide>,
    artwork_notice: Option<file_guide::Notice>,
    playback_offer: Option<OpenRequest>,
    file_progress: Option<(PathBuf, &'static str)>,
    documents: documents::Tabs,
    log_browser: log_browser::Browser,
    opening: recording_folder::Opening,
    random: random_view::Panel,
    live: live::Live,
    world: world::Browser,
    label_layout: labels::Layout,
    label_wheel: labels::Wheel,
    settings: Settings,
    tx: mpsc::SyncSender<Work>,
    rx: mpsc::Receiver<Reply>,
    load: container::LoadControl,
    busy: bool,
    caching_art: bool,
    skip_artwork_prompt: bool,
    status: String,
    error: bool,
    info: Option<Arc<Info>>,
    detail: Option<Detail>,
    context: u32,
    indices: Vec<usize>,
    scenes: Vec<scenes::SceneSpan>,
    cursor: usize,
    requested: Option<usize>,
    playing: bool,
    playback: playback::Playback,
    audio:sounds::Player,
    held: Option<ArrowHold>,
    speed: f64,
    play_at: Instant,
    play_cursor: usize,
    search: String,
    event_search: [String; 8],
    sides: Option<panels::Pair>,
    tab: usize,
    global: Vec<Value>,
    global_page: usize,
    global_requested: Option<usize>,
    last_view_scene: String,
    follow: bool,
    fit_camera: bool,
    center: [f64; 2],
    span: f64,
    fit: bool,
    changes: changes::Panel,
    selected: Option<Identity>,
    selected_slot: Option<Slot>,
    equal_only: bool,
    reference: Option<(Slot, Occupant, Arc<Detail>)>,
    requested_reference: Option<(Slot, Occupant)>,
    sidebar: Sidebar,
    // Each recording tab owns its own filters. Pins are shared settings,
    // but the snapshot a user is editing belongs to just one list.
    raw_filter: visibility_filter::Filter<String>,
    display_pin_filter: visibility_filter::Filter<Field>,
    inspect_pin_filter: visibility_filter::Filter<Field>,
    attribute_list: Vec<Field>,
    reference_fields: Vec<Field>,
    actor_search: String,
    attribute_search: String,
    show_auxiliary: bool,
    raw_entities: bool,
    all_columns: bool,
    entity_search: String,
    selection: Option<selection::Selection>,
    split: Option<split::Dialog>,
    updates: update_view::Panel,
    pack_form: Option<(PathBuf,String)>,
    show_help: bool,
    capture_open: bool,
    home_icon: logo::StudioIcon,
    textures: BTreeMap<String, egui::TextureHandle>,
}
impl App {
    #[cfg(test)]
    fn from_context(ctx: egui::Context, path: Option<PathBuf>) -> Self {
        // Exercise the full Windows UI in headless tests on any host.
        let mut app = Self::create(ctx, path, true);
        app.windows_integration = true;
        app
    }
    fn create(ctx: egui::Context, path: Option<PathBuf>, primary: bool) -> Self {
        Self::with_settings(ctx, path, primary, Settings::load())
    }
    fn with_settings(ctx: egui::Context, path: Option<PathBuf>, primary: bool, settings: Settings) -> Self {
        if primary {
            i18n::install_fonts(&ctx, settings.ui.language.as_deref());
            ctx.set_visuals(egui::Visuals::dark());
        }
        let load = container::LoadControl::default();
        let (tx, rx) = spawn(ctx.clone(), load.clone());
        let mut app = Self {
            windows_integration: cfg!(windows),
            fullscreen: fullscreen::Fullscreen::default(),
            settings,
            tx,
            rx,
            load,
            busy: false,
            caching_art: false,
            skip_artwork_prompt: false,
            status: "Open a .cctlog, .cctdemo or .cctpart recording".into(),
            error: false,
            info: None,
            detail: None,
            context: 0,
            indices: vec![],
            scenes: vec![],
            cursor: 0,
            requested: None,
            playing: false,
            playback: Default::default(),
            audio:Default::default(),
            held: None,
            speed: 1.,
            play_at: Instant::now(),
            play_cursor: 0,
            search: String::new(),
            event_search: Default::default(),
            sides: None,
            tab: 0,
            global: vec![],
            global_page: 0,
            global_requested: None,
            last_view_scene: String::new(),
            follow: true,
            fit_camera: false,
            center: [0., 0.],
            span: 1500.,
            fit: true,
            changes: Default::default(),
            selected: None,
            selected_slot: None,
            equal_only: false,
            reference: None,
            requested_reference: None,
            sidebar: Sidebar::Display,
            raw_filter: Default::default(),
            display_pin_filter: Default::default(),
            inspect_pin_filter: Default::default(),
            attribute_list: vec![],
            reference_fields: Field::reference(&[]),
            actor_search: String::new(),
            attribute_search: String::new(),
            show_auxiliary: false,
            raw_entities: false,
            all_columns: false,
            entity_search: String::new(),
            graphs: Default::default(),
            analysis: Default::default(),
            analysis_scope: Default::default(),
            mod_choice:Default::default(),
            targets: Default::default(),
            prefs: Default::default(),
            recorder: Default::default(),
            guide: None,
            artwork_notice: None,
            playback_offer: None,
            file_progress: None,
            documents: Default::default(),
            log_browser: Default::default(),
            opening: recording_folder::Opening::load(),
            random: Default::default(),
            live: Default::default(),
            world: Default::default(),
            label_layout: Default::default(),
            label_wheel: Default::default(),
            selection: None,
            split: None,
            updates: if primary { update_view::Panel::new() } else { Default::default() },
            pack_form: None,
            show_help: false,
            capture_open: false,
            // The welcome mark stays resident when recording textures are cleared.
            home_icon: logo::StudioIcon::new(&ctx),
            textures: BTreeMap::new(),
        };
        app.restore_layout();
        if let Some(path) = path {
            app.open_mode(path, false, log_browser::Source::External);
        }
        app
    }
    fn work(&mut self, job: Work) {
        let cancellable = job.cancellable();
        if cancellable && (self.busy || !self.load.begin()) {
            return;
        }
        let stage = match job {
            Work::Open { .. } | Work::InspectExport(_) => "Checking container and split parts…",
            Work::Convert(..) => "Converting legacy recording…",
            Work::Demo { .. } => crate::gui::i18n::tr("Converting to Demo…"),
            Work::Compress { progress, .. } | Work::PlaybackCopy { progress, .. } => progress,
            Work::PackArt(_, Some(_)) => "Rechecking preview resources…",
            Work::PackArt(_, None) => "Checking for cached artwork…",
            _ => "Working…",
        };
        let file_progress = match &job {
            Work::PlaybackCopy { input, .. } => Some((input.clone(), "Extracting recording")),
            Work::InspectExport(input) => Some((input.clone(), "Export")),
            Work::ExportFile(job) => Some((job.input.clone(), "Export")),
            Work::Split(input, ..) => Some((input.clone(), "Split for sharing")),
            _ => None,
        };
        if self.tx.try_send(job).is_ok() {
            self.file_progress = file_progress;
            self.busy = true;
            self.error = false;
            self.status = stage.into();
        } else if cancellable {
            self.load.finish();
            self.documents.loading = None;
            self.error = true;
            self.status = "Could not start loading. Please try again.".into();
        }
    }
    fn open_mode(&mut self, path: PathBuf, original: bool, source: log_browser::Source) {
        self.playback_offer = None;
        self.skip_artwork_prompt = original;
        self.documents.loading = Some(path.clone());
        self.artwork_notice = None;
        self.log_browser.reset();
        self.targets = Default::default();
        self.random = Default::default();
        self.world = Default::default();
        self.restore_layout();
        self.held = None;
        self.playing = false;
        if path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("jsonl"))
        {
            if let Some(out) = dialogs::Operation::Convert.dialog(None)
                .set_title(crate::gui::i18n::tr("Convert legacy capture to a new compressed file"))
                .set_file_name(
                    path.with_extension("cctlog")
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy(),
                )
                .add_filter(crate::gui::i18n::tr("Telemetry"), &["cctlog"])
                .save_file()
            {
                self.work(Work::Convert(path, out, source));
            } else {
                self.documents.loading = None;
            }
        } else {
            self.work(Work::Open {
                request: OpenRequest { path, use_cache: !original && self.opening.artwork, source },
                suggest_playback: self.settings.suggest_playback,
            });
        }
    }
    fn select_context(&mut self, c: u32) {
        self.audio=Default::default();
        self.selection = None;
        self.analysis = Default::default();
        self.analysis_scope = Default::default();
        self.graphs = Default::default();
        self.held = None;
        self.context = c;
        self.playback = Default::default();
        self.changes = Default::default();
        self.selected = None;
        self.selected_slot = None;
        self.equal_only = false;
        self.reference = None;
        self.requested_reference = None;
        self.attribute_search.clear();
        self.actor_search.clear();
        self.entity_search.clear();
        self.attribute_list = self
            .info
            .as_deref()
            .map(Field::discover)
            .unwrap_or_default();
        self.reference_fields = Field::reference(&self.attribute_list);
        if self.sidebar == Sidebar::Inspect {
            self.sidebar = Sidebar::Display;
        }
        self.indices = self
            .info
            .as_ref()
            .map(|s| {
                let start = s.ticks.partition_point(|t| t.context < c);
                let end = s.ticks.partition_point(|t| t.context <= c);
                (start..end).collect()
            })
            .unwrap_or_default();
        self.scenes = self
            .info
            .as_ref()
            .map(|s| scenes::spans(&s.ticks, &self.indices))
            .unwrap_or_default();
        self.cursor = 0;
        self.requested = None;
        self.detail = None;
        self.playing = false;
        self.fit = true;
        self.follow = true;
        self.fit_camera = false;
    }
    fn seek_still_relevant(&self, d: &Detail) -> bool {
        let Some(index) = self.requested else { return false };
        let Some(tick) = self.info.as_ref().and_then(|info| info.ticks.get(index)) else {
            return false;
        };
        if d.context != self.context || d.context != tick.context || d.tick != tick.tick {
            return false;
        }
        let Ok(position) = self.indices.binary_search(&index) else { return false };
        // A slow foreground read can trail the clock or held arrows. Only
        // accept it along the current run, never ahead of a manual seek.
        if self.playing {
            (self.play_cursor..=self.cursor).contains(&position)
        } else if let Some(hold) = self.held {
            (hold.from.min(self.cursor)..=hold.from.max(self.cursor)).contains(&position)
        } else {
            position == self.cursor
        }
    }
    fn saved_copy(&mut self, mut summary: String, linked: Option<usize>, output: &std::path::Path) {
        if self.file_progress.take().is_none() { self.audio = Default::default(); }
        self.busy = false;
        match linked {
            None => {}
            Some(0) => summary.push_str(&format!(" · {}", i18n::tr("No new script links"))),
            Some(n) => summary.push_str(&format!(" · {} {n} · {}",
                i18n::tr("Linked scripts"), i18n::tr("Matching playback packs required to read code"))),
        }
        self.status = format!("{summary} · {}", output.display());
    }
    fn poll(&mut self) {
        while let Some(reply) = self.documents.pending.take().or_else(|| self.rx.try_recv().ok()) {
            match reply {
                Reply::Cancelled(ctx) => {
                    self.finish_cancellation(&ctx);
                    return;
                }
                Reply::Progress(s) => self.status = s,
                Reply::OfferPlayback(request) => {
                    self.busy = false;
                    // A different tab may have turned suggestions off in the meantime.
                    if self.settings.suggest_playback {
                        self.status = i18n::tr("Faster playback").into();
                        self.playback_offer = Some(request);
                    } else {
                        self.work(Work::Open { request, suggest_playback: false });
                    }
                    return;
                }
                Reply::Unsupported(review) => {
                    self.documents.loading = None;
                    self.busy = false;
                    self.playing = false;
                    self.error = true;
                    self.status = review.message().into();
                    self.log_browser.unsupported(review);
                }
                Reply::Interrupted(path, message) => {
                    self.busy = false;
                    self.playing = false;
                    self.error = true;
                    self.status = format!("The file could not be opened. {message}");
                    self.guide = Some(file_guide::Guide::recover(path));
                }
                Reply::ArtworkNeeded(message, preview) => {
                    self.caching_art = false;
                    self.busy = false;
                    self.status = if preview.is_some() {
                        "Choose a pack preview or check your game files".into()
                    } else {
                        "Choose whether to check local game files".into()
                    };
                    self.offer_matching_folder(&message, preview);
                }
                Reply::ArtChecked(check) => {
                    self.busy = false;
                    self.status = check.summary.clone();
                    if let Some(guide) = &mut self.guide {
                        guide.checked(check);
                    }
                }
                Reply::ArtAttached(info, report, font, ctx) => {
                    self.skip_artwork_prompt = false;
                    self.caching_art = false;
                    game_font::restore(&ctx, font);
                    self.busy = false;
                    self.world.clear_tiles();
                    self.label_layout = Default::default();
                    self.info = Some(info);
                    self.textures.clear();
                    self.requested = None;
                    self.detail = None;
                    self.playback = Default::default();
                    self.artwork_notice = None;
                    self.status = report.details.iter()
                        .find(|s| s.starts_with("Artwork loaded but could not be cached."))
                        .cloned().unwrap_or_else(|| match &report.pack_preview {
                            Some(pack) => format!("Artwork preview cached locally. {pack}"),
                            None => "Artwork is cached on this computer. The recording is unchanged.".into(),
                        });
                    if let Some(guide) = &mut self.guide {
                        guide.attached(report);
                    }
                }
                Reply::Loaded(info, font, ctx, key) => {
                    game_font::restore(&ctx, font);
                    self.log_browser.opened(&info.path, key.as_deref(), self.opening.ask_name);
                    self.documents.name_key = key;
                    self.documents.pending = Some(Reply::Opened(info, None));
                }
                Reply::Opened(info, report) => {
                    if self.documents.loading.is_none() && self.info.as_ref().is_none_or(|previous| previous.path != info.path) {
                        self.documents.name_key = None;
                    }
                    self.documents.loading = None;
                    self.after_file_open(&info, report);
                    self.textures.clear();
                    self.show_auxiliary = false;
                    self.busy = false;
                    self.status = format!(
                        "Opened {} • {} indexed ticks",
                        info.path.file_name().unwrap_or_default().to_string_lossy(),
                        info.ticks.len()
                    );
                    if info.assets.as_ref().is_some_and(|art| art.pack_preview.is_some()) {
                        self.status.push_str(" • Cached artwork preview (PAK mismatch)");
                    }
                    let context = info.preferred_context();
                    self.mod_choice = mods::remember::recall(&info);
                    self.capture_open = false;
                    self.settings.hidden_types.clear();
                    self.settings.hidden_placements.clear();
                    self.settings.hidden_label_types.clear();
                    self.raw_filter.clear();
                    self.display_pin_filter.clear();
                    self.inspect_pin_filter.clear();
                    self.world.clear_tiles();
                    self.label_layout = Default::default();
                    self.info = Some(info);
                    self.global_requested = None;
                    self.global.clear();
                    self.global_page = 0;
                    self.select_context(context);
                }
                Reply::PauseFrame(index, frame) => self.playback.accept_pause(index, frame),
                Reply::Ahead(index, frame) => self.accept_ahead(index, frame),
                Reply::Detail(d, textures) => {
                    self.busy = false;
                    if self.seek_still_relevant(&d) {
                        self.textures = textures;
                        self.detail = Some(d);
                    } else {
                        self.requested = None;
                    }
                    self.status = "Ready".into();
                }
                Reply::Reference(slot, run, detail) => {
                    self.busy = false;
                    if slot.context == self.context {
                        self.reference = Some((slot, run, detail));
                    }
                    self.status = "Ready".into();
                }
                Reply::Global(v) => {
                    self.busy = false;
                    self.global = v;
                    self.status = "Ready".into();
                }
                Reply::PlaybackReady(path, bytes, ctx, open_after) => {
                    self.file_progress = None;
                    self.busy = false;
                    self.status = format!("{} · {:.2} MiB · {}", i18n::tr("Playback copy saved"),
                        bytes as f64 / 1048576., path.display());
                    if open_after { self.open_tab(&ctx, path); }
                    return;
                }
                Reply::SavedCopy(summary, linked, output) => self.saved_copy(summary, linked, &output),
                Reply::Compressed(report, output) => {
                    let summary = format!("{} · {:.2} MB → {:.2} MB", i18n::tr("Compressed copy saved"),
                        report.before as f64 / 1_000_000., report.after as f64 / 1_000_000.);
                    self.saved_copy(summary, report.linked_code, &output);
                    self.log_browser.compressed_copy = Some(output);
                }
                Reply::ExportOptions(options) => {
                    self.file_progress = None;
                    self.busy = false;
                    self.status = i18n::tr("Ready").into();
                    self.log_browser.export_options = Some(options);
                }
                Reply::Done(s) => {
                    if self.file_progress.take().is_none() { self.audio = Default::default(); }
                    self.busy = false;
                    self.status = s;
                }
                Reply::Error(e) => {
                    if self.file_progress.take().is_some() && self.log_browser.is_open() {
                        self.log_browser.reset();
                    }
                    self.caching_art = false;
                    if let Some(guide) = &mut self.guide {
                        guide.fail(&e);
                    }
                    self.busy = false;
                    self.status = e;
                    self.error = true;
                    self.playing = false;
                }
            }
        }
        // Unscoped data can be the only thing in a diagnostics file.
        if !self.busy
            && self.info.is_some()
            && self.showing(panels::View::Unscoped)
            && self.global_requested != Some(self.global_page)
        {
            self.global_requested = Some(self.global_page);
            self.work(Work::Global(self.global_page));
        }
    }
    fn toggle_play(&mut self) {
        self.held = None;
        self.audio.stop();
        self.playing = !self.playing;
        if self.playing && self.cursor + 1 >= self.indices.len() {
            self.cursor = 0;
        }
        // Play the selected tick before a slow first paint advances the clock.
        if self.sync_playback_mute()
            && let Some(info) = self.info.as_ref()
            && let Some(t) = self.indices.get(self.cursor).and_then(|&i| info.ticks.get(i))
        {
            self.audio.play(info, self.context, t.tick, &self.settings);
        }
        self.play_at = Instant::now();
        self.play_cursor = self.cursor;
    }
    fn timeline(&mut self, ui: &mut egui::Ui) {
        let Some(info) = self.info.clone() else {
            return;
        };
        if self.indices.is_empty() {
            ui.label(
                info.no_ticks_reason
                    .as_deref()
                    .unwrap_or("No simulation ticks in the selected context."),
            );
            return;
        }
        if let Some(report) = info
            .metadata
            .iter()
            .rev()
            .find(|v| v["event"] == "recovery")
        {
            ui.horizontal_wrapped(|ui|{
                ui.colored_label(egui::Color32::from_rgb(202,126,25),report["summary"].as_str().unwrap_or("Recovered recording"))
                    .on_hover_text(crate::gui::i18n::tr("Last verified boundary on disk. The game may have continued beyond this point. See Session for recovery details."));
                if info.assets.is_none() && ui.add_enabled(!self.busy, egui::Button::new(crate::gui::i18n::tr("Add artwork…")).small()).clicked() {
                    self.start_artwork();
                }
                if ui.small_button(crate::gui::i18n::tr("Go to last verified tick")).clicked()
                   && let (Some(c),Some(t))=(report["last_context"].as_u64(),report["last_tick"].as_u64()){
                    if c!=self.context as u64 {self.select_context(c as u32);}
                    if let Ok(pos)=self.indices.binary_search_by_key(&t,|&i|info.ticks[i].tick){
                        self.playing=false;self.cursor=pos;
                    }
                }
            });
        }
        self.clock(ui.ctx(), &info);
        playback_row(ui, "playback-controls", |ui| {
            let old = self.context;
            let playable=info.gameplay_contexts().count();
            let aux=info.contexts.len()-playable;
            let is_world=|id|info.context_details.get(&id).is_some_and(session::ContextDetail::gameplay);
            let title=if is_world(self.context){"Gameplay"}else{"Auxiliary"};
            egui::ComboBox::from_id_salt("context")
                .selected_text(format!("{title} {}", self.context)).width(123.)
                .show_ui(ui, |ui| {
                    let mut nav = dropdown::Cursor::new(ui);
                    ui.set_min_width(260.);
                    ui.strong(crate::gui::i18n::tr("Gameplay contexts"));
                    if playable==0{ui.weak(crate::gui::i18n::tr("No world snapshots. Showing all contexts."));}
                    for id in info.gameplay_contexts(){
                        let d=&info.context_details[&id];
                        let levels=d.levels.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
                        let text=if d.levels.len()==1 && d.levels.contains("pause") {
                            format!("Pause menu {id} · {} frames", d.snapshots)
                        } else if levels.is_empty(){format!("Context {id} · {} snapshots",d.snapshots)}else{format!("Context {id} · {levels}")};
                        let active = self.context == id;
                        let row = ui.selectable_label(active, text)
                            .on_hover_text(format!("{} snapshots · {} ticks with entities", d.snapshots, d.entity_ticks));
                        if nav.activate(ui, &row, active) {
                            self.context = id;
                            ui.close();
                        }
                    }
                    if aux>0 && playable>0 {
                        ui.separator();
                        if nav.checkbox(ui, &mut self.show_auxiliary,format!("Show {aux} auxiliary contexts")).changed()
                           && !self.show_auxiliary && !is_world(self.context){self.context=info.preferred_context();}
                    }
                    if self.show_auxiliary || playable==0 {
                        for &id in &info.contexts {
                            if !is_world(id){nav.select_value(ui, &mut self.context,id,format!("Auxiliary {id} · no world snapshots"));}
                        }
                    }
                }).response.on_hover_text(crate::gui::i18n::tr("A context is one ActionScript runtime and root lifetime. It can span several scenes. Auxiliary contexts have no world snapshots."));
            if self.context != old {
                self.select_context(self.context);
            }
            if ui
                .button(crate::gui::i18n::tr(if self.playing { "Pause" } else { "Play" }))
                .clicked()
            {
                self.toggle_play();
            }
            if ui.button(crate::gui::i18n::tr("Previous tick")).clicked() {
                self.cursor = self.cursor.saturating_sub(1);
                self.playing = false;
            }
            if ui.button(crate::gui::i18n::tr("Next tick")).clicked() {
                self.cursor = (self.cursor + 1).min(self.indices.len() - 1);
                self.playing = false;
            }
            egui::ComboBox::from_id_salt("speed")
                .selected_text(format!("{}×", self.speed))
                .show_ui(ui, |ui| {
                    let mut nav = dropdown::Cursor::new(ui);
                    for speed in [0.25, 0.5, 1., 2., 4., 8.] {
                        if nav.select_value(ui, &mut self.speed, speed, format!("{speed}×")) {
                            self.play_at = Instant::now();
                            self.play_cursor = self.cursor;
                        }
                    }
                });
            let normal = defaults::settings().ui.speed;
            if defaults::compact(ui, self.speed != normal, crate::gui::i18n::tr("Restore normal playback speed")) {
                self.speed = normal;
                self.play_at = Instant::now();
                self.play_cursor = self.cursor;
            }
            ui.label(crate::gui::i18n::tr("Index"));
            let last = self.indices.len() - 1;
            let size = tick_input_size(ui, last);
            if ui
                .add_sized(size, egui::DragValue::new(&mut self.cursor).range(0..=last))
                .on_hover_text(crate::gui::i18n::tr("Recorded tick index"))
                .changed()
            {
                self.playing = false;
            }
            let t = &info.ticks[self.indices[self.cursor]];
            ui.label(format!(
                "Tick {} • {}",
                t.tick,
                if t.scene().is_empty() {
                    "scene unavailable"
                } else {
                    t.scene()
                }
            ));
        });
        let track = ui
            .scope(|ui| {
                ui.spacing_mut().slider_width = ui.available_width();
                let response = ui.add(
                    egui::Slider::new(&mut self.cursor, 0..=self.indices.len() - 1)
                        .show_value(false)
                        .handle_shape(egui::style::HandleShape::Circle),
                );
                if response.changed() {
                    self.playing = false;
                }
                response.rect
            })
            .inner;
        self.selection_editor(ui, &info, track);
        // Precomputed visits: no full-session scan while playing. Narrow visits still
        // have a divider and can be selected precisely from the scene menu.
        let (bar, painter) =
            ui.allocate_painter(Vec2::new(track.width(), 26.), egui::Sense::click());
        let n = self.indices.len();
        let tracks = self.display_colours().timeline_colours();
        for (i, scene) in self.scenes.iter().enumerate() {
            let (fill, ink) = tracks[i % 2];
            let x = scene_edge(track, scene.start, n);
            let right = scene_edge(track, scene.end, n);
            let r = Rect::from_min_max(
                Pos2::new(x, bar.rect.top()),
                Pos2::new(right, bar.rect.bottom()),
            );
            painter.rect_filled(r, 0, fill);
            painter.line_segment([r.left_top(), r.left_bottom()], Stroke::new(1., ink));
            let name = if scene.name.is_empty() {
                "Unknown scene"
            } else {
                &scene.name
            };
            if r.width() > 55. {
                painter.with_clip_rect(r.shrink(3.)).text(
                    r.left_center() + Vec2::new(5., 0.),
                    Align2::LEFT_CENTER,
                    name,
                    FontId::proportional(12.),
                    ink,
                );
            }
            if bar.hover_pos().is_some_and(|p| r.contains(p)) {
                bar.clone().on_hover_text(format!(
                    "{} · visit {} · ticks {}–{} · click to jump",
                    name,
                    i + 1,
                    info.ticks[self.indices[scene.start]].tick,
                    info.ticks[self.indices[scene.end - 1]].tick
                ));
                if bar.clicked() {
                    self.cursor = scene.start;
                    self.playing = false;
                }
            }
        }
        let x = tick_center(track, self.cursor, n);
        // The playhead crosses both light and dark scenes.
        let marker = [Pos2::new(x, bar.rect.top()), Pos2::new(x, bar.rect.bottom())];
        painter.line_segment(marker, Stroke::new(4., Color32::BLACK));
        painter.line_segment(marker, Stroke::new(2., Color32::WHITE));
        playback_row(ui, "playback-scenes", |ui| {
            let visit = self
                .scenes
                .partition_point(|s| s.start <= self.cursor)
                .saturating_sub(1);
            if ui
                .add_enabled(visit > 0, egui::Button::new(crate::gui::i18n::tr("Previous scene")))
                .clicked()
            {
                self.cursor = self.scenes[visit - 1].start;
                self.playing = false;
            }
            if ui
                .add_enabled(
                    visit + 1 < self.scenes.len(),
                    egui::Button::new(crate::gui::i18n::tr("Next scene")),
                )
                .clicked()
            {
                self.cursor = self.scenes[visit + 1].start;
                self.playing = false;
            }
            let n = self.scenes.len();
            let label = ui.painter().layout_no_wrap(
                format!("Scene visit {n} / {n}"),
                egui::TextStyle::Button.resolve(ui.style()),
                ui.visuals().text_color(),
            );
            egui::ComboBox::from_id_salt("scene_visit")
                .width(label.size().x.ceil() + ui.spacing().icon_width
                    + ui.spacing().icon_spacing + 2. * ui.spacing().button_padding.x)
                .selected_text(format!("Scene visit {} / {}", visit + 1, self.scenes.len()))
                .show_ui(ui, |ui| {
                    let mut nav = dropdown::Cursor::new(ui);
                    for (i, s) in self.scenes.iter().enumerate() {
                        let name = if s.name.is_empty() {
                            "Unknown scene"
                        } else {
                            &s.name
                        };
                        let row = ui.selectable_label(
                            i == visit,
                            format!("{} · {} · tick {}", i + 1, name, info.ticks[self.indices[s.start]].tick),
                        );
                        if nav.activate(ui, &row, i == visit) {
                            ui.close();
                            self.cursor = s.start;
                            self.playing = false;
                        }
                    }
                });
            ui.separator();
            let selected = &info.ticks[self.indices[self.cursor]];
            let label = match selected.insane_mode() {
                Some(true) => egui::RichText::new(crate::gui::i18n::tr("Insane mode")).strong(),
                Some(false) => egui::RichText::new(crate::gui::i18n::tr("Normal mode")),
                None => egui::RichText::new(crate::gui::i18n::tr("Mode unknown")).weak(),
            };
            ui.label(label).on_hover_text(format!(
                "Recorded difficulty at tick {} (_root.insane_mode). Missing values stay unknown.",
                selected.tick
            ));
        });
        self.present(&info);
        let t = &info.ticks[self.indices[self.cursor]];
        let first = &info.ticks[self.indices[0]];
        playback_row(ui, "playback-timing", |ui| {
            self.dropped_readout(ui);
            ui.separator();
            let elapsed = if info.frequency == 0 {
                "Time unavailable".to_owned()
            } else {
                let seconds = t.qpc.saturating_sub(first.qpc) as f64 / info.frequency as f64;
                format!("{seconds} s from first tick")
            };
            let left = ui.cursor().left();
            ui.weak(format!(
                "{elapsed} • QPC {} • {} entities • flags 0x{:x}",
                t.qpc, t.entities, t.flags()
            ));
            let sample = ui.painter().layout_no_wrap(
                "888888.888888888888 s from first tick • QPC 88888888888888888888 • 88888 entities • flags 0xffff".into(),
                egui::TextStyle::Body.resolve(ui.style()),
                ui.visuals().text_color(),
            );
            ui.add_space((left + sample.size().x - ui.cursor().left()).max(0.));
            let map_without_level = t.flags() == 2
                && info.assets.as_ref().is_some_and(|a| {
                    a.manifest.scenes.iter().any(|s| {
                        s.name == t.scene()
                            && s.world.as_ref().and_then(artwork::World::map_id).is_some()
                    })
                });
            self.capture_button(ui, t, map_without_level);
        });
    }
    fn display_controls(&mut self, ui: &mut egui::Ui, nav: &mut inspect::CheckRows) -> bool {
        let mut changed = false;
        changed |= self.settings.guide_options(ui, &self.attribute_search, self.info.as_deref(), nav);
        let s = &mut self.settings;
        let searching=!self.attribute_search.trim().is_empty();
        let info = self.info.as_deref();
        let search = self.attribute_search.trim();
        let d = defaults::settings();
        let mut choices = [
            ("Actors and items",&mut s.players,d.players,"Players",""),
            ("Actors and items",&mut s.enemies,d.enemies,"Enemies",""),
            ("Actors and items",&mut s.bosses,d.bosses,"Bosses","Identified boss actors retain their enemy slot and ID. Unresolved roles stay under Enemies."),
            ("Actors and items",&mut s.allies,d.allies,"NPC allies",""),
            ("Actors and items",&mut s.animals,d.animals,"Animal orbs",""),
            ("Actors and items",&mut s.orb_shadows,d.orb_shadows,"Animal orb shadows","Ground layer from the matching animal pose."),
            ("Actors and items",&mut s.drops,d.drops,"Item drops",""),
            ("Actors and items",&mut s.inactive,d.inactive,"Inactive objects",""),
            ("Animation and height",&mut s.characters,d.characters,"Character sprites","Draw embedded sprites with recorded equipment. Select an actor for a larger preview."),
            ("Animation and height",&mut s.animations,d.animations,"Character animations","Select the embedded pose at this tick. Uncheck to use the standing artwork."),
            ("Animation and height",&mut s.body_height,d.body_height,"Apply body height","Raise the body from the ground point. Uses the recorded body offset, falling back to body_y."),
            ("Animation and height",&mut s.motion,d.motion,"Facing and frames","Show the facing direction and both recorded frame counters."),
            ("Combat and effects",&mut s.projectiles,d.projectiles,"Projectiles","Live shots in the FX pool. Requires a recording with projectile samples."),
            ("Combat and effects",&mut s.boomerang_trails,d.boomerang_trails,"Boomerang trails","Fading copies behind each throw."),
            ("Combat and effects",&mut s.impacts,d.impacts,"Projectile impacts","Impact sprites including ground hits and contact flashes."),
            ("Combat and effects",&mut s.damage_numbers,d.damage_numbers,"Damage numbers","Recorded floating damage, healing and gold amounts. This only changes the display."),
            ("Combat and effects",&mut s.explosions,d.explosions,"Bomb explosions","Detonations and related explosion effects."),
            ("Combat and effects",&mut s.splash,d.splash,"Splash magic","Area attacks, their chained effects and the end of a tornado. The spinning character uses Character animations."),
            ("Combat and effects",&mut s.magic_jump,d.magic_jump,"Magic jumps","Show the takeoff effect from generaljump."),
            ("Combat and effects",&mut s.aura,d.aura,"Magic auras","Show glow effects while magic is held."),
            ("Combat and effects",&mut s.dust,d.dust,"Footstep dust","Show dust effects from steps, slides and landings."),
            ("Combat and effects",&mut s.other_fx,d.other_fx,"Other FX","Additional visual effects in the game’s FX pool, including mod-defined effects."),
            ("Scenery and HUD",&mut s.artwork,d.artwork,"Level artwork",""),
            ("Scenery and HUD",&mut s.sky,d.sky,"Sky","Loaded sky movie. Requires the corresponding PAK when embedding artwork."),
            ("Scenery and HUD",&mut s.background,d.background,"Background layers","Named background placements behind the playfield."),
            ("Scenery and HUD",&mut s.foreground,d.foreground,"Foreground (bg0)","Include the recorded foreground placements."),
            ("Scenery and HUD",&mut s.vignettes,d.vignettes,"Vignettes","Include named vignette layers and matching menu vignette movies."),
            ("Scenery and HUD",&mut s.hud,d.hud,"HUD","Draw the recorded screen display list over the camera."),
            ("Scenery and HUD",&mut s.hud_values,d.hud_values,"HP telemetry overlay","Separate overlay with internal health and notices for unrecorded tally values."),
            ("Scenery and HUD",&mut s.menus,d.menus,"Lobby and menus","Show captured lobby and menu screens in the absence of a gameplay world."),
            ("Readouts",&mut s.view_legend,d.view_legend,"View legend","Show the actor key and view width at the bottom of the scene."),
            ("Readouts",&mut s.health,d.health,"Health bars",""),
            ("Readouts",&mut s.labels,d.labels,"Entity IDs",""),
            ("Readouts",&mut s.player_inputs,d.player_inputs,"Player inputs","Buttons the game read from each player on this tick."),
        ];
        for group in ["Actors and items","Animation and height","Combat and effects","Scenery and HUD","Readouts"] {
            let all = attributes::matches_words(&self.attribute_search,group)
                || attributes::matches_words(&self.attribute_search, crate::gui::i18n::tr(group));
            let mut rows=choices.iter_mut().filter(|(g,_,_,label,_)|*g==group && (all || attributes::matches_words(&self.attribute_search, label)
                || attributes::matches_words(&self.attribute_search, crate::gui::i18n::tr(label))
                || (searching && type_filters::types(info, label)
                    .is_some_and(|(_, kinds)| type_filters::matches(kinds, search)))
                || attributes::matches_words(
                    &self.attribute_search,
                    match *label {
                        "Splash magic" => "Tornado wind",
                        "Projectile impacts" => "floor ground collision projectile hit",
                        "Damage numbers" => "damage popup floating numbers gold healing crits",
                        "Other FX" => "visual effects particles smoke sparks mod",
                        "Bomb explosions" => "detonation explosion",
                        "Boomerang trails" => "trail afterimage",
                        "Player inputs" => "buttons controls keys",
                        "Apply body height" => "body_y elevation",
                        _ => "",
                    },
                ))).peekable();
            if rows.peek().is_none(){continue}
            let mut header=egui::CollapsingHeader::new(egui::RichText::new(crate::gui::i18n::tr(group)).strong())
                .id_salt(("display-group",group)).default_open(group == "Actors and items");
            if searching {header=header.open(Some(true));}
            header.show(ui,|ui|{
                for (_,value,default,label,hint) in rows {
                    if let Some(types) = type_filters::types(info, label) {
                        changed |= type_filters::row(ui, types, &mut s.hidden_types, value, label, hint, search, *default, type_filters::Scope::Artwork, nav);
                    } else {
                        let r=defaults::compact_checkbox(ui, value, *default, i18n::tr(label));changed|=r.changed();
                        nav.add(("display", *label), &r);
                        if !hint.is_empty(){r.on_hover_text(crate::gui::i18n::tr(hint));}
                    }
                }
            });
        }
        changed
    }
    fn raw_fields(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        ui.label(crate::gui::i18n::tr("Fields in raw records"));
        ui.add(egui::TextEdit::singleline(&mut self.search).hint_text(crate::gui::i18n::tr("Search recorded fields")));
        if let Some(info) = &self.info {
            let refreshed = self.raw_filter.show(ui, self.settings.hidden.iter().cloned());
            ui.horizontal(|ui| {
                if ui.small_button(crate::gui::i18n::tr("Enable all")).on_hover_text(crate::gui::i18n::tr("Enable every raw field, including filtered rows.")).clicked() {
                    self.settings.hidden.clear();
                    changed = true;
                }
                if ui.small_button(crate::gui::i18n::tr("Disable all")).on_hover_text(crate::gui::i18n::tr("Disable every raw field, including filtered rows.")).clicked() {
                    self.settings.hidden = info.fields.clone();
                    changed = true;
                }
            });
            let query = self.search.to_lowercase();
            let fields: Vec<&String> = info
                .fields
                .iter()
                .filter(|s| self.raw_filter.includes(s) && (query.is_empty() || s.to_lowercase().contains(&query)))
                .collect();
            if fields.is_empty() {
                ui.weak(crate::gui::i18n::tr("No matching raw fields."));
            }
            const LIST: &str = "fields";
            let (previous, moved) = inspect::row_selection(ui.ctx(), LIST, &fields, |name| egui::Id::unique(name));
            let mut scroll = egui::ScrollArea::vertical();
            if refreshed {
                scroll = scroll.vertical_scroll_offset(0.);
            }
            inspect::arrow_rows(
                ui, LIST, scroll, 21., fields.len(), moved,
                |ui, range| {
                    for i in range {
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                        let name = fields[i];
                        let mut show = !self.settings.hidden.contains(name);
                        let r = defaults::compact_checkbox(ui, &mut show, !defaults::settings().hidden.contains(name), name);
                        if r.clicked() || r.changed() {
                            inspect::pick(ui.ctx(), LIST, egui::Id::unique(name));
                        }
                        if moved.or(previous) == Some(i) {
                            inspect::mark_checkbox(ui, &r, moved.is_some());
                        }
                        if r.changed() {
                            if show {
                                self.settings.hidden.remove(name);
                            } else {
                                self.settings.hidden.insert(name.clone());
                            }
                            changed = true;
                        }
                    }
                },
            );
        }
        if changed {
            self.settings.save();
        }
    }
    fn viewport(&mut self, ui: &mut egui::Ui) {
        let Some(detail) = self.detail.as_ref() else {
            ui.centered_and_justified(|ui| {
                if let Some(info) = &self.info {
                    if info.ticks.is_empty() {
                        if ui.button(crate::gui::i18n::tr("View recording diagnostics in Session")).clicked() {
                            self.reveal(panels::View::Session);
                        }
                    } else {
                        ui.label(crate::gui::i18n::tr("Loading selected tick…"));
                    }
                } else {
                    ui.label(crate::gui::i18n::tr("Open a recording to explore player and enemy positions."));
                }
            });
            return;
        };
        let expanded = self.fullscreen.playback();
        if !expanded {
            let target = self
                .indices
                .get(self.cursor)
                .and_then(|i| self.info.as_ref().map(|s| s.ticks[*i].tick));
            playback_row(ui, "positions-tick", |ui| {
                let game = ui.toggle_value(&mut self.settings.gameplay_only, crate::gui::i18n::tr("Gameplay only"))
                    .on_hover_text(crate::gui::i18n::tr("Hide Studio annotations, guides and markers. Keep recorded game artwork, effects and HUD."));
                let default = defaults::settings().gameplay_only;
                let reset = defaults::compact(ui, self.settings.gameplay_only != default, crate::gui::i18n::tr("Restore gameplay display"));
                if reset { self.settings.gameplay_only = default; }
                if game.changed() || reset {
                    self.settings.save();
                }
                ui.separator();
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(match target {
                            Some(t) if t != detail.tick => {
                                format!("Showing tick {} while loading tick {}…", detail.tick, t)
                            }
                            _ => format!("Showing tick {}", detail.tick),
                        })
                        .weak(),
                    )
                    .extend(),
                );
            });
        }
        let clean = self.settings.gameplay_only;
        let cards = !clean && !self.settings.hide_labels;
        let positions = !clean && self.settings.position_markers;
        let arrows = !clean && self.settings.offscreen_arrows;
        let bounds = detail.records.iter().find_map(session::camera);
        let scene_name = self
            .info
            .as_deref()
            .map_or("", |info| self.world.resolve_scene(info, detail));
        let bundle = self.info.as_ref().and_then(|s| s.assets.as_deref());
        let scene = bundle.and_then(|b| b.manifest.scenes.iter().find(|s| s.name == scene_name));
        let map = scene
            .and_then(|s| s.world.as_ref())
            .and_then(artwork::World::map_id)
            .is_some();
        let visible_area = if self.fit
            || map
            || self.settings.screen_shake
            || self.last_view_scene != scene_name
        {
            None
        } else if self.follow {
            bounds.and_then(|b| {
                let centre = [(b[0] + b[1]) * 0.5, (b[2] + b[3]) * 0.5];
                if self.fit_camera {
                    world::ViewArea::camera(ui, b)
                } else {
                    world::ViewArea::current(ui, centre, self.span)
                }
            })
        } else {
            world::ViewArea::current(ui, self.center, self.span)
        };
        let samples = attributes::styled(detail, self.info.as_deref());
        let hidden = world::HiddenActors::from_samples(&samples, &self.settings);
        let mut rendered = scene.zip(self.info.as_deref()).map_or_else(
            || world::Rendered::with_hidden(&hidden),
            |(s, info)| self.world.view(ui, s, detail, info, &self.settings, visible_area, &hidden),
        );
        if self.settings.characters
            && self.settings.animations
            && let Some(cat) = bundle
        {
            self.world
                .draw_visuals(ui.ctx(), detail, cat, &self.settings, &mut rendered);
        }
        let bounds = if map { rendered.map_bounds } else { bounds };
        let screen = self.world.screen(
            ui.ctx(),
            detail,
            bundle,
            &self.settings,
            bounds,
            scene.is_some(),
        );
        let bounds = bounds.or(screen.bounds);
        let pause = self.playback.pause_detail(detail).map(|menu| {
            (menu, self.world.screen(ui.ctx(), menu, bundle, &self.settings, bounds, false))
        });
        let mut layers = rendered.world_paint().peekable();
        let level_bounds = scene.and_then(|s| {
            if let Some(w) = &s.world {
                return Some(w.rect);
            }
            s.layers.iter().map(|l| l.rect).reduce(|a, b| {
                [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    a[2].max(b[2]),
                    a[3].max(b[3]),
                ]
            })
        });
        if self.last_view_scene != scene_name {
            if map {
                self.fit = true;
            }
            self.last_view_scene = scene_name.to_owned();
            if self.follow {
                self.fit = true;
            }
        }
        let mut fit_level = false;
        if !expanded {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(bounds.is_some(), egui::Button::new(crate::gui::i18n::tr("Centre on camera")))
                    .clicked()
                {
                    self.fit_camera = false;
                    self.follow = true;
                    self.fit = true;
                }
                if ui
                    .add_enabled(
                        bounds.is_some() || self.fit_camera,
                        egui::Button::new(crate::gui::i18n::tr("Fit camera")).selected(self.fit_camera),
                    )
                    .on_hover_text(crate::gui::i18n::tr("Follow the recorded camera and show only what fits inside it. Click again for the wider view."))
                    .on_disabled_hover_text(crate::gui::i18n::tr("No camera bounds were recorded for this tick."))
                    .clicked()
                {
                    self.fit_camera = !self.fit_camera;
                    self.follow = true;
                    self.fit = true;
                }
                if ui.button(crate::gui::i18n::tr("Fit all entities")).clicked() {
                    self.fit_camera = false;
                    self.follow = false;
                    self.fit = true;
                }
                if level_bounds.is_some() && ui.button(crate::gui::i18n::tr("Fit level")).clicked() {
                    self.fit_camera = false;
                    self.follow = false;
                    fit_level = true;
                    self.fit = true;
                }
                if ui.checkbox(&mut self.follow, crate::gui::i18n::tr("Follow camera")).changed() {
                    self.fit_camera = false;
                    self.fit = self.follow;
                }
                if ui.button("−").clicked() {
                    self.fit_camera = false;
                    self.fit = false;
                    self.span = (self.span * 1.25).min(1e9);
                }
                if ui.button("+").clicked() {
                    self.fit_camera = false;
                    self.fit = false;
                    self.span = (self.span / 1.25).max(10.);
                }
                ui.add(
                    egui::Label::new(egui::RichText::new(crate::gui::i18n::tr("Drag to pan • scroll to zoom")).weak())
                        .truncate(),
                );
            });
            // Keep these rows in the layout when hiding annotations. The canvas
            // below drives camera fitting, scaling and pointer coordinates.
            if bounds.is_some() {
                ui.add_visible(!clean, egui::Label::new(egui::RichText::new(crate::gui::i18n::tr("Customise the camera frame and attack hitboxes in Overlays. Enable Screen shake in Display for camera rotation.")).weak()).truncate());
            } else if map {
                ui.add_visible(!clean, egui::Label::new(egui::RichText::new(
                    crate::gui::i18n::tr("Map viewport unavailable on this tick. Fit level shows the full artwork.")
                ).weak()));
            } else {
                ui.add_visible(
                    !clean,
                    egui::Label::new(
                        egui::RichText::new(
                            crate::gui::i18n::tr("Camera not recorded or invalid for this tick. Showing world positions."),
                        )
                        .color(ui.visuals().warn_fg_color),
                    )
                    .truncate(),
                );
            }
        }
        if self.follow && let Some(b) = bounds {
            self.center = [(b[0] + b[1]) * 0.5, (b[2] + b[3]) * 0.5];
        }
        if self.settings.player_inputs && !map && !(expanded && clean) {
            player_inputs::show(ui, detail, !clean);
        }
        let (response, painter) = ui.allocate_painter(
            ui.available_size().max(Vec2::splat(20.)),
            egui::Sense::click_and_drag(),
        );
        let rect = response.rect;
        let selected_actor = self.resolve_actor(&samples);
        let selected = selected_actor.map(|actor| actor.id);
        let mut points: Vec<(Actor<'_>, f64, f64)> = samples
            .into_iter()
            .filter(|actor| self.settings.render_actor(*actor))
            .filter_map(|actor| {
                let (x, y) = rendered.display_position(actor.record)?;
                Some((actor, x, y))
            })
            .collect();
        let exact = bounds
            .filter(|_| self.fit_camera && self.follow)
            .and_then(|b| camera_frame(rect, b));
        if let Some((_, span)) = exact {
            self.span = span;
            self.fit = false;
        } else if self.fit {
            if self.follow
                && let Some(b) = bounds
            {
                self.span = ((b[1] - b[0]) * 1.7)
                    .max((b[3] - b[2]) * 1.7 * rect.width() as f64 / rect.height().max(1.) as f64)
                    .max(10.);
            } else if (fit_level || points.is_empty())
                && let Some([left, top, right, bottom]) = level_bounds
            {
                self.center = [(left + right) * 0.5, (top + bottom) * 0.5];
                self.span = ((right - left)
                    .max((bottom - top) * rect.width() as f64 / rect.height().max(1.) as f64)
                    * 1.06)
                    .max(10.);
            } else if !points.is_empty() {
                let xmin = points.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
                let xmax = points.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
                let mut ymin = f64::INFINITY;
                let mut ymax = f64::NEG_INFINITY;
                for (a, _, y) in &points {
                    let dy = lift(
                        a.record,
                        self.settings.body_height || a.effect() || a.role() == "projectile",
                    )[1];
                    ymin = ymin.min(y + dy.min(0.));
                    ymax = ymax.max(y + dy.max(0.));
                }
                self.center = [(xmin + xmax) * 0.5, (ymin + ymax) * 0.5];
                self.span = ((xmax - xmin)
                    .max((ymax - ymin) * rect.width() as f64 / rect.height().max(1.) as f64)
                    * 1.4)
                    .max(800.);
            }
            self.fit = false;
        }
        if response.dragged() {
            let delta = response.drag_delta();
            self.center[0] -= delta.x as f64 * self.span / rect.width().max(1.) as f64;
            self.center[1] -= delta.y as f64 * self.span / rect.width().max(1.) as f64;
            self.follow = false;
            self.fit_camera = false;
        }
        if response.hovered() {
            let scroll = ui.input(|i| self.label_wheel.route(
                &i.events, i.smooth_scroll_delta.y, &mut self.settings.label_scale,
            ));
            if scroll != 0. {
                self.fit_camera = false;
                self.span = (self.span * (-scroll as f64 * 0.002).exp()).clamp(10., 1e9);
            }
        }
        let scale = rect.width() as f64 / self.span;
        painter.rect_filled(rect, 0, preferences::rgb(self.display_colours().canvas));
        let rect = exact.filter(|_| self.fit_camera).map_or(rect, |(r, _)| r);
        let painter = painter.with_clip_rect(rect);
        let stationary = |x: f64, y: f64| {
            Pos2::new(
                rect.center().x + ((x - self.center[0]) * scale) as f32,
                rect.center().y + ((y - self.center[1]) * scale) as f32,
            )
        };
        let shake = guides::rotation(&detail.records, self.settings.screen_shake);
        let pivot = stationary(shake.1, shake.2);
        let turn = egui::emath::Rot2::from_angle(shake.0);
        let transform = |x: f64, y: f64| {
            let q = stationary(x, y);
            if shake.0 == 0. {
                q
            } else {
                pivot + turn * (q - pivot)
            }
        };
        if !clean && self.settings.world_grid {
            // Keep the grid behind the illustration and all vector overlays.
            // Choose a regular world distance with about 60–120 px between lines.
            let target_step = 55. / scale;
            let base = 10f64.powf(target_step.log10().floor());
            let spacing = [1., 2., 5., 10.]
                .into_iter()
                .map(|step| step * base)
                .find(|&step| step >= target_step)
                .unwrap_or(10. * base);
            let xmin = self.center[0] - rect.width() as f64 / scale * 0.5;
            let ymin = self.center[1] - rect.height() as f64 / scale * 0.5;
            let grid = Stroke::new(1., preferences::rgb(self.display_colours().grid));
            for n in 0..=256 {
                let x = (xmin / spacing).ceil() * spacing + n as f64 * spacing;
                let a = stationary(x, ymin);
                if a.x > rect.right() {
                    break;
                }
                painter.line_segment(
                    [Pos2::new(a.x, rect.top()), Pos2::new(a.x, rect.bottom())],
                    grid,
                );
            }
            for n in 0..=256 {
                let y = (ymin / spacing).ceil() * spacing + n as f64 * spacing;
                let a = stationary(xmin, y);
                if a.y > rect.bottom() {
                    break;
                }
                painter.line_segment(
                    [Pos2::new(rect.left(), a.y), Pos2::new(rect.right(), a.y)],
                    grid,
                );
            }
        }
        let texture = |id: &str| {
            bundle
                .and_then(|b| b.image(id))
                .and_then(|i| self.textures.get(&i.sha256))
        };
        if let Some(paper) = rendered.paper
            && let Some([l, t, r, b]) = level_bounds
        {
            painter.rect_filled(
                Rect::from_two_pos(transform(l, t), transform(r, b)),
                0,
                paper,
            );
        }
        let overlay_pos = response.interact_pointer_pos().filter(|pos| {
            !expanded && self.settings.ui.art_click && response.clicked() && rect.contains(*pos)
                && (response.double_clicked()
                    || (self.world.open && self.world.hud_tab && !self.world.sound_tab))
        });
        let mut player_overlay = None;
        let mut draw_art = |item: &world::Paint<'_>, player| {
            item.draw(&painter, &transform);
            if let Some(pos) = overlay_pos {
                self.world.player_overlay_hit(&mut player_overlay, item, player, &painter, pos, &transform);
            }
        };
        while layers.peek().is_some_and(|l| l.depth() < i32::MIN as i64) {
            draw_art(&layers.next().unwrap(), false);
        }
        if self.settings.artwork
            && let Some(scene) = scene
        {
            for l in &scene.layers {
                let r = Rect::from_two_pos(
                    transform(l.rect[0], l.rect[1]),
                    transform(l.rect[2], l.rect[3]),
                );
                if r.intersects(rect)
                    && let Some(t) = texture(&l.image)
                {
                    painter.image(
                        t.id(),
                        r,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                        Color32::WHITE,
                    );
                }
            }
        }
        // Draw rear actors first. Stable IDs break ties without jitter.
        points.sort_by(|a, b| {
            if let (Some(da), Some(db)) = (
                a.0.record["display_depth"].as_i64(),
                b.0.record["display_depth"].as_i64(),
            ) {
                return da
                    .cmp(&db)
                    .then_with(|| a.0.record["uid"].as_u64().cmp(&b.0.record["uid"].as_u64()));
            }
            if a.0.record["display_depth"].is_number() != b.0.record["display_depth"].is_number() {
                return a.0.record["display_depth"]
                    .is_number()
                    .cmp(&b.0.record["display_depth"].is_number());
            }
            // Magic glows are placed behind the actor in MAIN.
            let depth = |actor: Actor<'_>, y: f64| match actor.role() {
                "aura" => y - 6.,
                "boomerang_trail" => y - 1.,
                "explosion" | "impact" | "fx" => y + 1.,
                "magic_jump" => y + 1.,
                _ => y,
            };
            depth(a.0, a.2)
                .total_cmp(&depth(b.0, b.2))
                .then_with(|| a.0.record["uid"].as_u64().cmp(&b.0.record["uid"].as_u64()))
        });
        let mut markers = Vec::with_capacity(points.len());
        let mut height_guides = Vec::new();
        let mut obstacles: Vec<_> = rendered.layers.iter()
            .filter(|l| cards && l.reserve)
            .map(|l| l.bounds(&transform))
            .filter(|r| r.is_finite() && rect.intersects(*r))
            .collect();
        for (actor, x, y) in points {
            let v = actor.record;
            if let Some(depth) = v["display_depth"].as_i64() {
                while layers.peek().is_some_and(|l| l.depth() <= depth) {
                    draw_art(&layers.next().unwrap(), false);
                }
            }
            if v["display_visible"] == false || rendered.transparent(v) {
                continue;
            }
            let branch = rendered.actor(v);
            // Never use the uncoloured atlas for scripted dust without a
            // matching measured display branch. The row stays inspectable.
            if branch.is_none() && (v["fx_label"] == "dust_custom" || actor.needs_live_bar()
                || actor.missing_teleport_pose())
            {
                continue;
            }
            if castle_telemetry_studio::animation::is_popup(v) {
                if !self.settings.damage_numbers {
                    continue;
                }
                if actor.popup_needs_readout(branch, self.settings.characters) {
                    let Some(n) = v["display_number"].as_i64() else {
                        continue;
                    };
                    let crit = v["display_critical"] == true;
                    painter.text(
                        transform(x, y),
                        Align2::CENTER_BOTTOM,
                        if crit {
                            format!("{} !", n.unsigned_abs())
                        } else {
                            n.unsigned_abs().to_string()
                        },
                        FontId::proportional(if crit { 21. } else { 17. }),
                        if crit || v["fx_label"] == "beefycount" {
                            Color32::GOLD
                        } else {
                            Color32::WHITE
                        },
                    );
                    continue;
                }
            }
            // A local actor is an instance in the recorded level display list.
            // Paint that branch once at actor depth, preserving its playheads
            // and masks. Foreign actors use the actor atlas below.
            let prominent = actor.boss_name().is_some()
                || actor.appearance()["properties"]["instance_name"]["value"]
                    .as_str().is_some_and(world::prominent)
                || actor.sprite.is_some_and(|s| world::prominent(s.source_id()));
            if let Some(parts) = branch {
                for item in rendered.actor_paint(v, parts) {
                    draw_art(&item, actor.role() == "player");
                    let world::Paint::Art(part) = item else { continue };
                    // Keep the click target local, but reserve actual rendered
                    // extents, including limbs beyond the actor's click target.
                    if cards && (prominent || part.reserve || !actor.world_object()) {
                        let area = part.bounds(&transform);
                        if area.is_finite() && rect.intersects(area) {
                            obstacles.push(area);
                        }
                    }
                }
            }
            let ground = transform(x, y);
            let shot = actor.role() == "projectile" || actor.effect();
            let [dx, dy] = lift(v, self.settings.body_height || shot);
            let elevated = transform(x + dx, y + dy);
            let color = inspect::color(actor);
            let on_screen =
                rect.shrink(12.).contains(elevated) || (!shot && rect.shrink(12.).contains(ground));
            if !on_screen && actor.effect() {
                continue;
            }
            let p = if on_screen || !arrows {
                if shot { elevated } else { ground }
            } else {
                let delta = elevated - rect.center();
                let factor = ((rect.width() * 0.5 - 20.).max(0.) / delta.x.abs().max(1.))
                    .min((rect.height() * 0.5 - 20.).max(0.) / delta.y.abs().max(1.));
                rect.center() + delta * factor
            };
            let mut body = Rect::from_center_size(p, Vec2::splat(14.));
            if arrows && !on_screen {
                let dir = (elevated - p).normalized();
                painter.arrow(p - dir * 12., dir * 12., Stroke::new(2., color));
            } else {
                let sprite = elevated;
                if actor.role() == "animal" {
                    if self.settings.characters
                        && self.settings.orb_shadows
                        && let Some(rule) =
                            bundle.and_then(|b| b.manifest.sprites.iter().find(|s| s.orb_shadow(v)))
                        && let Some(t) = texture(&rule.image)
                    {
                        let sx = v["x_scale"].as_f64().unwrap_or(100.) / 100.;
                        let sy = v["y_scale"].as_f64().unwrap_or(100.) / 100.;
                        let size = Vec2::new(
                            (rule.size[0] * scale * sx.abs()) as f32,
                            (rule.size[1] * scale * sy.abs()) as f32,
                        );
                        let pivot = Vec2::new(rule.pivot[0] as f32, rule.pivot[1] as f32);
                        draw_sprite(
                            &painter,
                            t.id(),
                            Rect::from_min_size(ground - size * pivot, size),
                            uv(None, sx < 0.),
                            (shake.0, ground),
                        );
                    }
                } else if !clean && self.settings.entity_circles && !shot {
                    painter.circle_filled(
                        ground,
                        6.,
                        Color32::from_rgba_unmultiplied(0, 0, 0, 116),
                    );
                }
                if !clean && !shot && self.settings.height_guides && (ground.y - sprite.y).abs() > 3. {
                    height_guides.push((ground, sprite, color));
                }
                let frame = if self.settings.animations || actor.effect() {
                    actor.animation
                } else {
                    None
                };
                if let Some(parts) = branch {
                    let limit = Rect::from_center_size(
                        sprite,
                        Vec2::splat((scale as f32 * 520.).clamp(60., 440.)),
                    );
                    body = Rect::from_center_size(sprite, Vec2::splat(20.));
                    for layer in parts {
                        let bounds = layer.bounds(&transform);
                        if bounds.is_finite() && bounds.intersects(limit) {
                            body = body.union(bounds.intersect(limit));
                        }
                    }
                } else if self.settings.characters
                    && let Some(rule) = actor.sprite
                    && let Some(t) =
                        texture(frame.map_or(rule.image.as_str(), |f| f.tile.sheet.as_str()))
                {
                    let layout = layout(v, rule, scale, true, frame);
                    let min = sprite + layout.offset - layout.pivot * layout.size;
                    body = Rect::from_min_size(min, layout.size);
                    let rotation = if shot {
                        Some((shot_angle(v, layout.mirrored), sprite))
                    } else {
                        bound_rotation(v, frame, body, layout.mirrored)
                    };
                    if let Some((angle, pivot)) = rotation {
                        let mut mesh = egui::epaint::Mesh::with_texture(t.id());
                        mesh.add_rect_with_uv(body, uv(frame, layout.mirrored), Color32::WHITE);
                        mesh.rotate(egui::emath::Rot2::from_angle(angle), pivot);
                        if shake.0 != 0. {
                            mesh.rotate(turn, sprite);
                        }
                        body = mesh.calc_bounds();
                        painter.add(egui::Shape::mesh(mesh));
                    } else {
                        if !clean && self.settings.entity_circles && !shot && actor.role() != "animal" {
                            painter.circle_stroke(ground, 6., Stroke::new(1.6, color));
                        }
                        if let Some(rect) = layered_sprite(
                            &painter,
                            frame,
                            v,
                            body,
                            layout.mirrored,
                            (shake.0, sprite),
                            |id| texture(id).map(|t| t.id()),
                        ) {
                            body = rect;
                        } else {
                            body = draw_sprite(
                                &painter,
                                t.id(),
                                body,
                                uv(frame, layout.mirrored),
                                (shake.0, sprite),
                            );
                        }
                    }
                } else if !positions && !clean && !actor.effect() {
                    // A missing sprite must not hide an independently enabled
                    // health bar or label. Keep its pick area without a marker.
                    body = Rect::from_center_size(sprite, Vec2::splat(14.));
                } else if clean || actor.effect() {
                    // Missing art cannot supply a sprite in gameplay-only mode.
                    // Position and identity remain available in Entities.
                    continue;
                } else if shot {
                    body = Rect::from_center_size(sprite, Vec2::splat(22.));
                    let velocity = Vec2::new(
                        session::property(v, "speed_x").unwrap_or(0.) as f32,
                        (session::property(v, "speed_y").unwrap_or(0.)
                            + session::property(v, "speed_z").unwrap_or(0.))
                            as f32,
                    );
                    if velocity.is_finite() && velocity.length_sq() > 0.0001 {
                        let dir = velocity.normalized();
                        for stroke in [Stroke::new(5., Color32::BLACK), Stroke::new(2.5, color)] {
                            painter.arrow(sprite - dir * 10., dir * 20., stroke);
                        }
                    } else {
                        painter.circle_filled(sprite, 6., color);
                        painter.circle_stroke(sprite, 6., Stroke::new(1.5, Color32::BLACK));
                    }
                } else if actor.world_object() {
                    let q = sprite - Vec2::new(0., if actor.role() == "animal" { 0. } else { 10. });
                    body = Rect::from_center_size(q, Vec2::splat(21.));
                    if actor.role() == "animal" {
                        painter.circle_filled(q, 9., color);
                        painter.circle_filled(q - Vec2::splat(3.), 3., Color32::WHITE);
                        painter.circle_stroke(q, 11., Stroke::new(1., color));
                    } else {
                        painter.add(egui::Shape::convex_polygon(
                            vec![
                                q - Vec2::Y * 10.,
                                q + Vec2::X * 8.,
                                q + Vec2::Y * 10.,
                                q - Vec2::X * 8.,
                            ],
                            color,
                            Stroke::new(1., Color32::WHITE),
                        ));
                    }
                } else {
                    body = Rect::from_center_size(sprite - Vec2::new(0., 12.), Vec2::new(14., 24.));
                    painter.rect_filled(
                        Rect::from_center_size(sprite - Vec2::new(0., 7.), Vec2::new(13., 16.)),
                        3,
                        color,
                    );
                    painter.circle_filled(sprite - Vec2::new(0., 19.), 5., color);
                }
            }
            if positions && selected == Some(actor.id) {
                painter.circle_stroke(p, 16., Stroke::new(2., Color32::WHITE));
            }
            if cards && prominent && actor.effect() && body.is_finite() && rect.intersects(body) {
                obstacles.push(body);
            }
            markers.push(labels::Marker {
                actor,
                anchor: p,
                body,
                on_screen,
                label: cards && self.settings.label_enabled(actor),
            });
            if !clean && self.settings.health
                && let (Some(h), Some(max)) = (
                    session::property(v, "health"),
                    session::property(v, "health_max"),
                )
                && max > 0.
            {
                let bar = Rect::from_min_size(p + Vec2::new(-16., 8.), Vec2::new(32., 3.));
                painter.rect_filled(bar, 0, Color32::DARK_GRAY);
                painter.rect_filled(
                    Rect::from_min_size(
                        bar.min,
                        Vec2::new(32. * (h / max).clamp(0., 1.) as f32, 3.),
                    ),
                    0,
                    color,
                );
            }
        }
        for layer in layers {
            draw_art(&layer, false);
        }
        screen.draw(&painter, &stationary, detail, &self.settings, &mut obstacles);
        if let Some((menu, overlay)) = &pause {
            overlay.draw(&painter, &stationary, menu, &self.settings, &mut obstacles);
        }
        if !clean && let Some(scene) = scene {
            self.world
                .guides(&painter, &transform, scene, &self.settings);
        }
        let point = response
            .interact_pointer_pos()
            .filter(|p| response.clicked() && rect.contains(*p));
        let hit_check = if !clean && self.settings.hitboxes
            && let Some(info) = self.info.as_deref()
        {
            if let Some(scene) = scene {
                self.world.draw_hazards(&painter, &transform, scene, detail, info, &self.settings);
            }
            hitboxes::draw(
                &painter,
                &transform,
                detail,
                info,
                scene,
                &self.settings,
                point,
                info.references.resolve(self.mod_choice),
            )
        } else {
            None
        };
        if !clean {
            guides::paint(&painter, rect, &stationary, bounds, &self.settings);
        }
        let pins: Vec<_> = self
            .attribute_list
            .iter()
            .filter(|f| cards && self.settings.attributes.contains(*f))
            .collect();
        let mut bounds = rect.shrink(5.);
        bounds.max.y -= 26.;
        let click = point;
        let (hit, skipped, card) = labels::draw(
            &painter,
            bounds,
            &mut markers,
            obstacles,
            &pins,
            (
                self.settings.labels,
                self.settings.motion,
                self.settings.height_values,
            ),
            selected,
            click,
            self.settings.label_scale,
            self.label_layout.begin(cards && self.settings.steady_labels, detail.context,
                detail.tick, scene_name, self.settings.label_scale),
        );
        if !clean && self.settings.view_legend {
            painter.text(
                rect.left_bottom() + Vec2::new(12., -12.),
                Align2::LEFT_BOTTOM,
                if skipped > 0 {
                    format!("{skipped} overlapping labels · Live values shows selected fields")
                } else {
                    format!("P  Player     E  Enemy     A  Ally     B  Boss     ·     Click to inspect     ·     {} units across", f64::from(rect.width()) / scale)
                },
                FontId::proportional(12.),
                Color32::GRAY,
            );
        }
        // Draw last on the clipped viewport, before a click can change the selection or tab.
        for (ground, sprite, color) in height_guides {
            if self.settings.styles.custom[overlays::HEIGHT - overlays::BSP] {
                let st = &self.settings.styles.items[overlays::HEIGHT];
                st.segment(&painter, ground, sprite);
                st.marker(&painter, ground, 6.);
            } else {
                painter.line_segment(
                    [ground, sprite],
                    Stroke::new(1.4, color.gamma_multiply(0.85)),
                );
                painter.circle_stroke(ground, 6., Stroke::new(1.6, color));
            }
        }
        let hit_check = if !clean && self.settings.hurt_targets {
            hurt_targets::draw(&painter, &transform, &detail.records, point).or(hit_check)
        } else { hit_check };
        if expanded {
            // The inspection windows are hidden. Don't open one behind the canvas.
            if response.double_clicked() {
                self.exit_playback(ui.ctx());
            }
            return;
        }
        if click.is_some() {
            let mut picked_art = false;
            if card.is_none()
                && let Some(id) = hit_check
            {
                self.targets.open = true;
                self.targets.focus = Some((detail.context, detail.tick, id));
                self.playing = false;
                self.held = None;
                ui.ctx().request_repaint();
                return;
            }
            if self.settings.ui.art_click
                && card.is_none()
                && let Some(pos) = click
                && let Some(cat) = bundle
                && (!self.world.open || !self.world.sound_tab || response.double_clicked())
            {
                let leaf = ui.input(|i| i.modifiers.shift);
                let now = ui.input(|i| i.time);
                let hud = self.world.open && !self.world.sound_tab && self.world.hud_tab;
                // The screen is painted last. Only double-click may cross
                // tabs so a full-screen tint cannot steal normal level clicks.
                if hud || response.double_clicked() {
                    let overlay_hit = pause.as_ref().and_then(|(menu, overlay)| {
                        overlay.clicked(&painter, pos, &stationary).map(|index| (*menu, index))
                    }).or_else(|| screen.clicked(&painter, pos, &stationary).map(|index| (detail, index)));
                    let revealed = if let Some((source, node)) = overlay_hit {
                        let picked = self.world.reveal_hud(cat, source, node, leaf, now);
                        if picked {
                            list_focus::claim(ui.ctx(), self.world.art_list());
                        }
                        picked
                    } else if let Some((is_wheel, key)) = player_overlay {
                        if is_wheel {
                            self.world.reveal_wheel(key);
                            list_focus::claim(ui.ctx(), "item-wheels");
                        } else {
                            self.world.reveal_name_tag(key);
                            list_focus::claim(ui.ctx(), "player-name-tags");
                        }
                        true
                    } else {
                        false
                    };
                    if revealed {
                        self.reveal_pick(panels::View::Art);
                        self.playing = false;
                        self.held = None;
                        self.playback.pause();
                        ui.ctx().request_repaint();
                        return;
                    }
                }
                if hud && !response.double_clicked() {
                    return;
                }
                let Some(w) = scene.and_then(|s| s.world.as_ref()) else {
                    self.select_actor(hit);
                    return;
                };
                let own = hit
                    .and_then(|id| markers.iter().find(|m| m.actor.id == id))
                    .and_then(|m| rendered.actor(m.actor.record));
                let pick = own
                    .or_else(|| hit.is_none().then_some(rendered.layers.as_slice()))
                    .and_then(|layers| {
                        layers.iter().rev().find_map(|l| l.clicked(pos, &transform))
                    });
                if let Some(node) = pick
                    && self.world.reveal_placement(w, cat, node, leaf, now)
                {
                    list_focus::claim(ui.ctx(), self.world.art_list());
                    picked_art = true;
                    self.playing = false;
                    self.held = None;
                    self.playback.pause();
                    ui.ctx().request_repaint();
                    if hit.is_none() {
                        self.reveal_pick(panels::View::Art);
                        return;
                    }
                }
            }
            self.changes.click(card);
            if card.is_some() {
                self.playing = false;
                self.held = None;
                self.playback.pause();
                // Freeze the tick the user actually clicked, even if
                // playback was still waiting for its next seek.
                if let Some(info) = &self.info
                    && let Ok(i) = self
                        .indices
                        .binary_search_by_key(&detail.tick, |&j| info.ticks[j].tick)
                {
                    self.cursor = i;
                }
            }
            self.select_actor(hit);
            if picked_art { self.reveal_pick(panels::View::Art); }
            ui.ctx().request_repaint();
        } else if cards {
            let frequency = self.info.as_ref().map_or(0, |s| s.frequency);
            self.changes.draw(
                ui.ctx(),
                detail,
                selected_actor,
                card,
                frequency,
                &mut self.settings,
            );
        }
    }
    fn inspector(&mut self, ui: &mut egui::Ui) {
        if self.info.is_none() || self.caching_art { self.home(ui); return; }
        self.session_tabs(ui);
        self.tab_contents(ui, self.tab);
    }

    fn tab_contents(&mut self, ui: &mut egui::Ui, tab: usize) {
        if tab == 0 {
            self.viewport(ui);
            return;
        }
        if tab == 1 {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.raw_entities, false, crate::gui::i18n::tr("Values"));
                ui.selectable_value(&mut self.raw_entities, true, crate::gui::i18n::tr("Raw records"));
            });
            if !self.raw_entities {
                self.entity_table(ui);
                return;
            }
        }
        if tab == 7 { self.sounds(ui);return; }
        if tab == 4 {
            let mut export = None;
            egui::ScrollArea::both().show(ui, |ui| {
                if let Some(info) = &self.info {
                    recorder::capture_details(ui, info);
                    let count=info.gameplay_contexts().count();
                    ui.strong(format!("Contexts    {count} gameplay · {} auxiliary",info.contexts.len()-count));
                    ui.weak(crate::gui::i18n::tr("A context follows one ActionScript runtime and root movie. It can include several scenes. Auxiliary contexts contain no world snapshots and may retain timing or RNG evidence."));
                    if let Some(header)=info.metadata.iter().find(|m|m["event"]=="session"){
                        if header["paranoid"]==true{
                            ui.colored_label(ui.visuals().warn_fg_color,crate::gui::i18n::tr("Paranoid capture. Check private text and embedded scripts before sharing."));
                        }
                        if let Some(folder) = scripts::show(ui, info, self.busy) {
                            export = Some(Work::ScriptExport(Arc::clone(info), folder));
                        }
                        if let Some(compacted)=header.get("compact_copy"){
                            ui.strong(crate::gui::i18n::tr("Compact copy"));
                            ui.label(format!("{} auxiliary RNG boundaries removed. Capture counters describe the original file.",compacted["removed_rng_markers"].as_u64().unwrap_or_default()));
                        }
                        if !header["splash_magic"].is_null() || !info.effect_samples.is_empty() {
                            for (role,name,flag) in [("boomerang_trail","Boomerang trails","boomerang_trails"),("explosion","Bomb explosions","explosions"),("impact","Projectile impacts","projectile_impacts"),("fx","Other FX","other_fx"),("splash","Splash magic","splash_magic"),("magic_jump","Magic jumps","magic_jump"),("aura","Magic auras","magic_aura"),("dust","Dust","dust")] {
                                let n=info.effect_samples.get(role).copied().unwrap_or_default();
                                let rules=info.assets.as_ref().map_or(0,|bundle|bundle.manifest.sprites.iter().filter(|s|s.role==role).count());
                                if header[flag]==false {ui.weak(format!("{name} capture disabled"));}
                                else{ui.label(format!("{name}   {n} samples · {rules} embedded clips"));}
                            }
                        } else {
                            ui.weak(crate::gui::i18n::tr("This recording predates splash, jump, aura and dust capture. New effects require a fresh recording."));
                        }
                        if info.projectile_samples>0 || header["projectiles"]==true {
                            let rules=info.assets.as_ref().map_or(0,|bundle|bundle.manifest.sprites.iter().filter(|s|s.role=="projectile").count());
                            ui.label(format!("{} projectile samples · {rules} embedded projectile poses",info.projectile_samples));
                        }else if header["projectiles"]==false {
                            ui.weak(crate::gui::i18n::tr("Projectile capture was disabled."));
                        }else{
                            ui.weak(crate::gui::i18n::tr("No projectile data. For shots in flight, record a new session with the updated plugin."));
                        }
                    }
                    if info.attributes.samples>0 {
                        ui.strong(crate::gui::i18n::tr("Actor attributes"));
                        ui.label(format!("{} recorded names · {} snapshots · up to {} fields on one actor",info.attributes.observed.len(),info.attributes.samples,info.attributes.max_per_actor));
                        if info.attributes.partial!=0{
                            ui.colored_label(ui.visuals().warn_fg_color,format!("{} partial snapshots · {}",info.attributes.partial,castle_telemetry_studio::attributes::issue_text(info.attributes.issues)));
                        }else{ui.label(crate::gui::i18n::tr("No partial attribute snapshots reported."));}
                    }else if info.counts.contains_key("entity"){
                        ui.weak(crate::gui::i18n::tr("No dynamic attribute snapshots. Only fields present in this recording have values."));
                    }
                    if let Some(bundle) = &info.assets {
                        ui.collapsing(
                            format!(
                                "{} · {} scenes · {} images · {} character rules",
                                if bundle.pack_preview.is_some() { "Local artwork preview" } else { "Artwork" },
                                bundle.manifest.scenes.len(),
                                bundle.sources.len(),
                                bundle.manifest.sprites.len()
                            ),
                            |ui| {
                                let sets=&bundle.manifest.animations;
                                let count=sets.iter().flat_map(|a|a.poses.values()).map(|p|p.tiles.len()).sum::<usize>();
                                ui.label(format!("{count} animation frames across {} sets",sets.len()));
                                for scene in &bundle.manifest.scenes {
                                    ui.strong(format!(
                                        "{}  ·  {} layers  ·  {} BSP lines  ·  {} waypoints",
                                        scene.name,
                                        scene.layers.len(),
                                        scene.lines.len(),
                                        scene.points.len()
                                    ));
                                    if !scene.source.is_empty() {
                                        ui.label(&scene.source);
                                    }
                                }
                            },
                        );
                    }
                    for warning in &info.warnings {
                        ui.colored_label(ui.visuals().warn_fg_color, warning);
                    }
                    let summary = serde_json::to_string_pretty(&info.summary()).unwrap_or_default();
                    ui.add(egui::Label::new(egui::RichText::new(summary).monospace()).extend().selectable(true));
                    record_list(ui, "session-records", info.metadata.iter().enumerate(), &self.settings.hidden);
                }
            });
            if let Some(job) = export {
                self.playing = false;
                self.work(job);
            }
            return;
        }
        if tab != 6 {
            ui.add(
                egui::TextEdit::singleline(&mut self.event_search[tab])
                    .hint_text(crate::gui::i18n::tr("Filter records by name, UID or call ID")),
            );
        }
        if tab == 5 {
            playback_row(ui, "unscoped-page", |ui| {
                if ui.button(crate::gui::i18n::tr("Previous page")).clicked() {
                    self.global_page = self.global_page.saturating_sub(1);
                }
                let count = self
                    .info
                    .as_ref()
                    .map(|i| i.unscoped_json.len().max(i.unscoped_rng.len()))
                    .unwrap_or(0);
                if ui
                    .add_enabled(
                        (self.global_page + 1) * 100 < count,
                        egui::Button::new(crate::gui::i18n::tr("Next page")),
                    )
                    .clicked()
                {
                    self.global_page += 1;
                }
                ui.label(format!(
                    "Page {} (100 gameplay + 100 RNG records per page)",
                    self.global_page + 1
                ));
            });
            egui::ScrollArea::both().show(ui, |ui| {
                let search = self.event_search[tab].to_lowercase();
                let rows = self.global.iter().enumerate().filter(|(_, v)| {
                    search.is_empty() || v.to_string().to_lowercase().contains(&search)
                });
                record_list(ui, "unscoped-records", rows, &self.settings.hidden);
            });
            return;
        }
        if let Some(d) = &self.detail {
            // A seek can take more than one frame. Keep the side views on the
            // tick still being drawn in Positions until the new detail arrives.
            if d.context != self.context || (!self.showing(panels::View::Positions)
                && self.indices.get(self.cursor)
                    .and_then(|i| self.info.as_ref().map(|s| s.ticks[*i].tick)) != Some(d.tick))
            {
                ui.weak(crate::gui::i18n::tr("Loading selected tick…"));
                return;
            }
            if tab == 3 {
                self.random_inspector(ui);
                return;
            }
            playback_row(ui, "context-tick", |ui| {
                ui.label(format!("Context {} · tick {}", d.context, d.tick));
            });
            egui::ScrollArea::both().show(ui, |ui| {
                if tab==6 {
                    for label in player_inputs::slot_labels(d) {
                        ui.strong(label);
                    }
                    let buttons=session::input_summary(d);
                    if buttons.is_empty(){ui.weak(crate::gui::i18n::tr("No active player on this tick"));}
                    for p in buttons{
                        egui::Frame::group(ui.style()).show(ui,|ui|{
                            ui.set_min_width(ui.available_width());
                            ui.horizontal_wrapped(|ui|{
                            ui.heading(format!("P{}",p.slot));
                            if p.read.is_empty(){ui.label(p.summary());}
                            for key in &p.read{egui::Frame::new().fill(Color32::from_rgb(18,86,103)).inner_margin(7.).corner_radius(5).show(ui,|ui|{
                            ui.label(egui::RichText::new(*key).size(16.).color(Color32::WHITE));});}
                            });
                            if !p.read.is_empty() && !p.held_only.is_empty() && p.queries {ui.weak(format!("Held but unchecked    {}",p.held_only.join(" + ")));}
                            if !p.changed.is_empty(){ui.weak(format!("Changed during tick    {}",p.changed.join(" + ")));}
                            if p.partial && p.available{ui.weak(crate::gui::i18n::tr("Some button states are unknown."));}
                        });
                    }
                    ui.weak(crate::gui::i18n::tr("Highlighted buttons returned true when the game checked them on this tick. A held button can appear on several ticks."));
                    ui.weak(crate::gui::i18n::tr("Held but unchecked means the button was down at the start or end of the tick, with no check recorded for it. No input means no positive check and no unchecked hold among the mapped buttons."));
                    ui.weak(crate::gui::i18n::tr("Shared bindings cannot identify who made a particular check. Remote controls are visible only when the local game exposes them."));
                    ui.collapsing(crate::gui::i18n::tr("Raw button codes, checks and player names"), |ui|{
                        let inputs = session::player_inputs(d);
                        let rows = inputs.iter().chain(d.records.iter().filter(|v| {
                            matches!(v["event"].as_str(), Some("input_mapping"|"key_queries"|"input_state"|"player_name"))
                        }));
                        record_list(ui, "input-records", rows.enumerate(), &self.settings.hidden);
                    });
                    return;
                }
                let search = self.event_search[tab].to_lowercase();
                let rows = d.records.iter().enumerate().filter(|(_, v)| {
                    let event = v["event"].as_str().unwrap_or("");
                    let matches = match tab {
                        1 => {
                            event == "entity"
                                || event == "movement_trace"
                                || event == "clip_trace"
                                || event == "appearance"
                                || event == "camera_state"
                                || event == "tick_end"
                                || event == "scene_state"
                        }
                        2 => matches!(event, "call_enter" | "call_exit" | "identity" | "projectile_contact"),
                        6 => matches!(event,"input_state"|"key_queries"|"input_mapping"),
                        _ => true,
                    };
                    matches && (search.is_empty() || v.to_string().to_lowercase().contains(&search))
                });
                let list = if tab == 1 { "entity-records" } else { "as-call-records" };
                record_list(ui, list, rows, &self.settings.hidden);
            });
        }
    }
}
fn record_list<'a>(
    ui: &mut egui::Ui,
    list: &str,
    records: impl Iterator<Item = (usize, &'a Value)>,
    hidden: &BTreeSet<String>,
) {
    // Use the unfiltered source index as a tie-breaker for events without a sequence.
    let rows: Vec<_> = records.collect();
    let key = |(i, v): &(usize, &Value)| egui::Id::unique((i, v["seq"].as_u64(), v["qpc"].as_u64()));
    let (previous, moved) = inspect::row_selection(ui.ctx(), list, &rows, key);
    for (i, row) in rows.iter().enumerate() {
        let selected = moved.or(previous) == Some(i);
        let open = moved.and_then(|_| (selected || previous == Some(i)).then_some(selected));
        let header = ui.push_id((list, row.0), |ui| {
            record_header(ui, row.1, hidden, selected, open)
        }).inner;
        if header.clicked() {
            inspect::pick(ui.ctx(), list, key(row));
        }
        if moved == Some(i) {
            header.scroll_to_me(Some(egui::Align::TOP));
        }
    }
}

fn render_record(ui: &mut egui::Ui, v: &Value, hidden: &BTreeSet<String>) {
    record_header(ui, v, hidden, false, None);
}

fn record_caption(event: &str, v: &Value) -> String {
    use std::fmt::Write;
    let text = |key: &str| v[key].as_str().map(str::trim).filter(|s| !s.is_empty());
    let mut label = event.to_owned();
    let name = text("name").or_else(|| text("role")).or_else(|| match event {
        "art_source" => text("scene"),
        "actor_source" => text("pak"),
        "identity" => text("source"),
        "disabled" => text("reason"),
        "stopped" | "stopped_callbacks_pending" => text("stop_reason"),
        _ => None,
    });
    if let Some(name) = name {
        let _ = write!(label, " · {name}");
    }
    if let Some(stage) = text("stage") {
        let _ = write!(label, " · {stage}");
        // Most startup checkpoints use zero for an unused detail field.
        if let Some(detail) = v["detail"].as_u64().filter(|&n| n != 0) {
            if stage == "hook_create_begin" {
                let _ = write!(label, " · RVA {detail:#x}");
            } else {
                let _ = write!(label, " · detail {detail}");
            }
        }
    } else if event == "session" {
        if let Some(build) = text("build") {
            let _ = write!(label, " · {build}");
        }
        if let Some(schema) = v["schema"].as_u64() {
            let _ = write!(label, " · schema {schema}");
        }
    }
    if let Some(block) = text("block") {
        let _ = write!(label, " · {block}");
    }
    if event == "projectile_contact" {
        if let Some(id) = v["parent_call_id"].as_u64().filter(|&n| n != 0) {
            let _ = write!(label, " · call #{id}");
        }
        if let Some(order) = v["ordinal"].as_u64().filter(|&n| n != 0) {
            let _ = write!(label, " · {order}");
        }
        let uid = |key: &str| v[key].as_u64().filter(|&n| n != 0)
            .map(|id| format!("UID {id}")).unwrap_or_else(|| "?".into());
        let _ = write!(label, " · {} → {}", uid("projectile_uid"), uid("target_uid"));
        if let Some(result) = text("result") {
            let _ = write!(label, " · {result}");
        }
    }
    if event == "clip_trace" {
        if let Some(coverage) = text("coverage") {
            let _ = write!(label, " · {coverage}");
        }
        if let Some(first) = v["first"].as_u64() {
            let _ = write!(label, " · first {first}");
        }
        if let Some(clips) = v["clips"].as_array() {
            let _ = write!(label, " · {}", clips.len());
            if let Some(total) = v["total"].as_u64() {
                let _ = write!(label, "/{total}");
            }
        }
    }
    if matches!(event, "movement_trace" | "clip_trace" | "projectile_contact") {
        if event == "movement_trace" && let Some(moves) = v["moves"].as_array() {
            let _ = write!(label, " · {}", moves.len());
        }
        if let Some(n) = v["trace_omitted"].as_u64().filter(|&n| n > 0) {
            let _ = write!(label, " · trace_omitted {n}");
        }
    }
    for (key, prefix) in [("uid", "UID "), ("call_id", "call #"), ("rng_call_id", "RNG #"), ("seq", "seq ")] {
        if let Some(id) = v[key].as_u64() {
            let _ = write!(label, " · {prefix}{id}");
        }
    }
    label
}

#[test]
fn record_captions_show_only_recorded_details() {
    use serde_json::json;
    assert_eq!(record_caption("session", &json!({})), "session");
    assert_eq!(record_caption("projectile_contact", &json!({"parent_call_id":12,"ordinal":2,
        "projectile_uid":8,"target_uid":17,"result":"blocked","seq":24})),
        "projectile_contact · call #12 · 2 · UID 8 → UID 17 · blocked · seq 24");
    assert_eq!(record_caption("projectile_contact", &json!({"projectile_uid":8,"target_uid":null,
        "ordinal":0,"result":"unknown","trace_omitted":2})),
        "projectile_contact · UID 8 → ? · unknown · trace_omitted 2");
    assert_eq!(record_caption("movement_trace", &json!({"moves":[{}],"trace_omitted":2})),
        "movement_trace · 1 · trace_omitted 2");
    assert_eq!(record_caption("clip_trace", &json!({"uid":8,"coverage":"partial",
        "first":12,"total":14,"clips":[{},{}],"trace_omitted":3})),
        "clip_trace · partial · first 12 · 2/14 · trace_omitted 3 · UID 8");
    assert_eq!(record_caption("clip_trace", &json!({"coverage":"partial",
        "first":0,"total":0,"clips":[],"trace_omitted":0})),
        "clip_trace · partial · first 0 · 0/0");
    assert_eq!(record_caption("rng_site", &json!({"rng_call_id":11,"uid":3})),
        "rng_site · UID 3 · RNG #11");
    assert_eq!(record_caption("session", &json!({"build":"analysis-1", "schema":1})),
        "session · analysis-1 · schema 1");
    assert_eq!(record_caption("startup", &json!({"stage":"worker_started", "detail":0})),
        "startup · worker_started");
    assert_eq!(record_caption("startup", &json!({"stage":"hook_create_begin", "detail":256})),
        "startup · hook_create_begin · RVA 0x100");
    assert_eq!(record_caption("startup", &json!({"stage":"runtime_profile_waiting", "block":"invalid_PE", "detail":20})),
        "startup · runtime_profile_waiting · detail 20 · invalid_PE");
    assert_eq!(record_caption("entity", &json!({"name":null, "role":"enemy", "uid":7, "seq":0})),
        "entity · enemy · UID 7 · seq 0");
    assert_eq!(record_caption("call_enter", &json!({"name":"f_Move", "uid":null, "call_id":5, "seq":12})),
        "call_enter · f_Move · call #5 · seq 12");
    assert_eq!(record_caption("call_exit", &json!({"name":"", "call_id":5, "seq":null})),
        "call_exit · call #5");
    assert_eq!(record_caption("stats", &json!({"name":null, "role":null, "uid":null, "call_id":null, "seq":12})),
        "stats · seq 12");
    assert_eq!(record_caption("stopped", &json!({"stop_reason":"normal_process_exit", "seq":13})),
        "stopped · normal_process_exit · seq 13");
    assert_eq!(record_caption("stopped", &json!({"stop_reason":null})), "stopped");
    assert_eq!(record_caption("disabled", &json!({"reason":"runtime_profile_timeout_or_stop", "block":"invalid_PE"})),
        "disabled · runtime_profile_timeout_or_stop · invalid_PE");
    assert_eq!(record_caption("art_source", &json!({"scene":"level53"})), "art_source · level53");
    assert_eq!(record_caption("actor_source", &json!({"pak":"main"})), "actor_source · main");
}

fn record_header(
    ui: &mut egui::Ui, v: &Value, hidden: &BTreeSet<String>, selected: bool, open: Option<bool>,
) -> egui::Response {
    let event = v["event"].as_str().unwrap_or("record");
    let mut title = egui::RichText::new(record_caption(event, v));
    if selected {
        title = title.background_color(ui.visuals().selection.bg_fill);
    }
    egui::CollapsingHeader::new(title)
        .id_salt((event, v["seq"].to_string(), v["qpc"].to_string()))
        .open(open)
        .show(ui, |ui| {
            if let Some(filtered) = session::filter(v, event, hidden) {
                let json = serde_json::to_string_pretty(&filtered).unwrap_or_default();
                let raw = |ui: &mut egui::Ui| {
                    ui.add(egui::Label::new(egui::RichText::new(json).monospace()).extend().selectable(true));
                };
                // Show the observed before/after values side by side. Keep
                // the full page available for identities and nested calls.
                let trace: Option<(&str, usize, &[&str])> = match event {
                    "movement_trace" => Some(("moves", 32, &[
                        "ordinal", "uid", "start_x", "start_y", "dx", "dy",
                        "end_x", "end_y", "body_y_before", "body_y_after", "cause",
                    ])),
                    "clip_trace" => Some(("clips", 12, &[
                        "begin", "end", "scope", "source", "method", "depth",
                        "symbol", "frame", "after", "actor_frame", "actor_after", "vm_function",
                    ])),
                    _ => None,
                };
                if let Some((key, limit, columns)) = trace
                    && let Some(rows) = filtered[key].as_array()
                {
                    egui::Grid::new(event).striped(true).show(ui, |ui| {
                        for &column in columns {
                            ui.strong(column);
                        }
                        ui.end_row();
                        for row in rows.iter().take(limit) {
                            for &column in columns {
                                if row[column].is_null() {
                                    ui.weak("—");
                                } else {
                                    ui.monospace(attributes::value_text(&row[column]));
                                }
                            }
                            ui.end_row();
                        }
                    });
                    ui.collapsing(i18n::tr("Raw records"), raw);
                } else {
                    raw(ui);
                }
            } else {
                ui.weak(crate::gui::i18n::tr("All fields hidden by display checklist"));
            }
        })
        .header_response
}
impl App {
    fn render(&mut self, ui: &mut egui::Ui) {
        i18n::activate(self.settings.ui.language.as_deref());
        i18n::install_fonts(ui.ctx(), self.settings.ui.language.as_deref());
        self.start_settings_frame(ui.ctx());
        self.updates.poll();
        if self.updates.working(){ui.disable();}
        self.theme(ui.ctx());
        self.sync_fullscreen(ui.ctx());
        list_focus::begin(ui.ctx(), self);
        if self.split.is_none() && !self.log_browser.is_open() && !self.recorder.open && self.guide.is_none() && self.artwork_notice.is_none() && self.playback_offer.is_none() && self.file_progress.is_none() && !self.updates.working() {
            self.shortcuts(ui.ctx());
        } else {
            self.prefs.call.clear();
        }
        self.poll();
        if self.split.is_none() && !self.log_browser.is_open() && !self.busy && self.guide.is_none() && self.artwork_notice.is_none() && self.playback_offer.is_none() {
            let drop = ui.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
            if let Some(p) = drop {
                self.open_tab(ui.ctx(), p);
            }
        }
        if self.fullscreen.playback() {
            if self.can_expand_playback() && let Some(info) = self.info.clone() {
                self.background_progress();
                self.clock(ui.ctx(), &info);
                self.present(&info);
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| self.viewport(ui));
                self.sync_playback_mute();
                self.finish_colour_preview(ui.ctx());
                self.finish_settings_frame(ui.ctx());
                return;
            }
            self.exit_playback(ui.ctx());
        }
        egui::Panel::top("toolbar").show(ui, |ui| self.toolbar(ui));
        self.document_bar(ui);
        if self.settings.ui.status && (self.info.is_some() || self.error || self.busy || !self.status.starts_with("Open a .cctlog")) {
            egui::Panel::bottom("status")
                .exact_size(28.)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.allocate_ui(Vec2::splat(18.), |ui| {
                            if self.busy {
                                ui.spinner();
                            }
                        });
                        ui.add(
                            egui::Label::new(egui::RichText::new(crate::gui::i18n::tr(&self.status)).color(
                                if self.error {
                                    ui.visuals().error_fg_color
                                } else {
                                    ui.visuals().text_color()
                                },
                            ))
                            .truncate(),
                        );
                    });
                });
        }
        if self.info.is_some() && (self.settings.ui.timeline || self.selection.is_some()) {
            egui::Panel::bottom("timeline")
                .exact_size(if self.selection.is_some() {
                    if ui.available_width() < 1000. {
                        232.
                    } else {
                        208.
                    }
                } else {
                    150.
                })
                .show(ui, |ui| self.timeline(ui));
        } else if let Some(i) = self.info.clone()
            && !self.indices.is_empty()
        {
            self.clock(ui.ctx(), &i);
            self.present(&i);
        }
        self.workspace(ui);
        self.analysis_window(ui);
        self.graph_window(ui.ctx());
        self.target_panel(ui.ctx());
        #[cfg(windows)]
        if self.split.is_none() && !self.updates.reviewing_update() && !self.log_browser.is_open()
            && !self.recorder.open && self.guide.is_none() && self.artwork_notice.is_none()
            && self.playback_offer.is_none() && self.file_progress.is_none()
        {
            self.prefs.shortcut.prompt(ui.ctx());
        }
        self.preferences(ui.ctx());
        self.finish_colour_preview(ui.ctx());
        self.recorder.show(ui.ctx(), self.info.as_deref());
        self.sync_playback_mute();
        self.file_guide(ui.ctx());
        self.playback_prompt(ui.ctx());
        self.artwork_prompt(ui.ctx());
        // Give artwork and recovery dialogs priority over the optional name.
        if (!self.log_browser.has_name_editor() || (self.guide.is_none() && self.artwork_notice.is_none()
            && self.playback_offer.is_none() && self.file_progress.is_none() && !self.updates.visible()))
            && self.file_progress.is_none()
            && let Some(action) = self.log_browser.show(ui.ctx(), !self.busy)
        {
            match action {
                log_browser::Action::Open { path, original, source } => {
                    self.open_tab_mode(ui.ctx(), path, original, source);
                }
                log_browser::Action::InspectExport(path) => self.work(Work::InspectExport(path)),
                log_browser::Action::Export(job) => {
                    self.log_browser.reset();
                    self.work(Work::ExportFile(job));
                }
                log_browser::Action::Split(path) => {
                    self.log_browser.reset();
                    self.start_split(path);
                }
                log_browser::Action::Extract(path) => {
                    if self.save_for_playback(path, None, false) {
                        self.log_browser.reset();
                    }
                }
            }
        }
        self.split_dialog(ui.ctx());
        self.pack_editor(ui.ctx());
        self.updates.show(ui.ctx(),self.busy||self.split.is_some()||self.background_loading()||self.playing||self.guide.is_some()||self.playback_offer.is_some()||self.artwork_notice.is_some()||self.log_browser.is_open(), self.info.as_ref().map(|i| i.path.as_path()));
        self.capture_details(ui.ctx());
        if self.show_help {
            egui::Window::new(crate::gui::i18n::tr("Using Telemetry Studio"))
                .open(&mut self.show_help)
                .vscroll(true)
                .default_width(455.)
                .show(ui.ctx(), |ui| {
                    if self.windows_integration
                        && ui.button(crate::gui::i18n::tr("Check for updates")).clicked()
                    {
                        self.updates.check(ui.ctx(), true)
                    }
                    ui.label(crate::gui::i18n::tr("File opens and repairs recordings or adds artwork. Export saves selections and splits files. Resource packs manages shared art and sound."));
                    ui.strong(crate::gui::i18n::tr("Recover and add artwork"));
                    ui.label(crate::gui::i18n::tr("After the game exits, choose Recover log… and pick the interrupted .cctlog / .cctdemo. Check the new filename and select Recover copy. Studio opens the verified copy and offers to add missing artwork."));
                    ui.label(crate::gui::i18n::tr("Auto artwork… first checks installed packs. A match loads the artwork directly into this tab and leaves the recording unchanged. Otherwise choose a game data folder, check the PAK hashes and review the results before creating a separate copy."));
                    ui.separator();
                    ui.strong(crate::gui::i18n::tr("Open and navigate"));
                    ui.label(crate::gui::i18n::tr("Drop a recording here or use Manage recordings. Keep all split parts together."));
                    ui.label(crate::gui::i18n::tr("Space plays or pauses. Tap ← or → for one tick. Hold an arrow to shuttle at the selected speed and release to pause."));
                    ui.label(crate::gui::i18n::tr("Expand Targeting to see recorded priority and the inferred AI role. Current prey shows the matching actor in this tick, including player slot and name when recorded. Inspect shows the raw reference."));
                    ui.label(crate::gui::i18n::tr("Export selection opens two timeline handles for the current scene. Drag them, type ticks or use Set here, then Save selection. The file keeps both endpoints and the original tick numbers."));
                    ui.label(crate::gui::i18n::tr("Click an actor label to inspect ordered property changes in a new recording. Select a list row and use ↑ and ↓ to move through the visible results."));
                    ui.label(crate::gui::i18n::tr("Playback uses recorded timestamps. Click a scene division to seek. Each context has its own timeline."));
                    if self.windows_integration {
                        ui.label(crate::gui::i18n::tr("Sounds lists the current tick’s audio requests. By default, music starts only at recorded cues. Enable Restart music mid-level to replay the last active loop from the beginning after a seek or pause. Enable Match speed and pitch to speed up or slow down music and effects with playback. Otherwise sound mutes above 1×. Previews always play at 1×. Inputs shows player names where the game exposed them."));
                    }
                    ui.label(crate::gui::i18n::tr("Search Display to filter options and tracked values. Player inputs above Positions shows the positive checks on each tick. Inputs separates held buttons and raw readings."));
                    ui.label(crate::gui::i18n::tr("The context menu groups world snapshots under Gameplay. Enable auxiliary contexts there to review diagnostic timing and RNG records."));
                    ui.label(crate::gui::i18n::tr("Apply body height moves the sprite. Height guides draw the ground line. Height numbers show the height without requiring a pinned body_y value. Select an actor to compare the signed field, visual position and pose. Character animations follow the selected tick even when stepping backwards. Moving children require recorded playheads."));
                    ui.label(crate::gui::i18n::tr("Drag to pan and scroll to zoom. Centre on camera leaves room around the action. Fit camera follows the recorded frame exactly, with bars where needed. Click again, drag or zoom to leave it. Fit all entities shows the full spread. Fit level frames the embedded artwork."));
                    ui.label(crate::gui::i18n::tr("The game saves gameplay recordings only. In Settings → Recordings, choose whether Studio loads artwork on open. Studio caches generated artwork locally so it can reopen the recording faster. Clearing the artwork cache keeps your recordings and packs."));
                    ui.label(crate::gui::i18n::tr("Put matching playback packs in resource_packs/playback beside Studio. Share the original gameplay log with people who have the same packs. If some PAKs were missing, share the copy Studio built from your verified data folder. Use Resource packs → Save self-contained copy to share the artwork without those packs."));
                    ui.separator();
                    ui.strong(crate::gui::i18n::tr("Art library"));
                    if !self.windows_integration {
                        ui.weak(crate::gui::i18n::tr("Sound output requires Windows"));
                    }
                    ui.label(crate::gui::i18n::tr("In Positions, open Art library on the right. Choose Sounds to filter requests, jump between uses or preview audio. In Art, choose Level for scenery and sky or HUD for the game interface, pause menu, filters and pointing hand. Click to select artwork in that tab. Shift-click selects a shape. Double-click picks the topmost artwork across both tabs. Play, step or scrub the preview independently of the recording. Symbols controls every use of the art. Placements controls one recorded instance and its children. Right-click a sprite or shape and tick Disable all of this type to hide every copy in this scene. Untick it to restore the copies you had visible. Checking it never forces a hidden object to appear."));
                    ui.label(crate::gui::i18n::tr("Gameplay only hides Studio annotations while keeping the game’s HUD. Turn it off to restore your display choices."));
                    ui.label(crate::gui::i18n::tr("In Display → Guides → Entity labels, expand a category to choose recorded types. Search by name or add “labels” to find only label options. Label choices leave sprites and health bars unchanged."));
                    ui.label(crate::gui::i18n::tr("In Display, expand a group such as Splash magic to choose recorded types. The parent tickbox switches every type off or on."));
                    ui.separator();
                    ui.strong(crate::gui::i18n::tr("Inspect an enemy or a slot"));
                    ui.label(crate::gui::i18n::tr("Display lists fields seen anywhere in this recording. The vanilla reference also lists absent script names for lookup. Search for wander or magic_timer and pin values from Inspect. A dash means there is no observed value."));
                    ui.label(crate::gui::i18n::tr("Click a marker, label or Entities row. E1 means enemy slot 1. #40 means recorded ID 40. Follow enemy stays with the ID. Follow slot stays with E1 when that ID changes."));
                    ui.label(crate::gui::i18n::tr("Next ID jumps to the next occupant’s first sample. Previous ID goes to the preceding occupant’s last sample. First tick returns to the start of the current occupant."));
                    ui.label(crate::gui::i18n::tr("Compare with shows the previous occupant’s final observed values next to current ones. Equal readings start with =. A dash means a value was absent."));
                    ui.label(crate::gui::i18n::tr("Check attributes under Display or Inspect to show them on the map and in Entities. Raw fields filters the expanded records. These settings affect the viewer only."));
                    ui.separator();
                    ui.label(crate::gui::i18n::tr("Recordings stay local. The default sharing limit of 20 MiB includes each part’s header."));
                });
        }
        self.finish_settings_frame(ui.ctx());
    }
}
#[cfg(not(windows))]
pub(crate) mod desktop_check;

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        #[cfg(windows)]
        external::dispatch(self, ui.ctx());
        self.render(ui);
        #[cfg(windows)]
        self.home_icon.apply_taskbar(ui.ctx(), _frame);
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        #[cfg(windows)]
        self.home_icon.close_taskbar();
        // The installer owns the settings from this point onward.
        if self.updates.setup_started() {
            return;
        }
        self.sync_layout();
        self.settings.save();
    }
}
#[cfg(any(windows, test))]
mod graphics;

fn native_options(settings: &Settings) -> eframe::NativeOptions {
    eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_title(crate::APP_TITLE)
            .with_icon(logo::startup_icon(settings))
            .with_inner_size([1360., 860.])
            .with_min_inner_size([900., 600.]),
        ..Default::default()
    }
}

pub fn run(
    path: Option<PathBuf>, no_reopen: bool, update_game_plugins: Option<PathBuf>,
    #[cfg(windows)] direct3d: bool,
) -> anyhow::Result<()> {
    let no_reopen = no_reopen || update_game_plugins.is_some();
    #[cfg(windows)]
    if update_game_plugins.is_none() && external::forwarded(path.as_deref()) {
        external::close();
        return Ok(());
    }
    let path = path.or_else(|| (!no_reopen).then(recording_folder::resume).flatten());
    // Explorer can select the taskbar icon before Studio paints its first frame.
    let settings = Settings::load();
    let options = native_options(&settings);
    #[cfg(windows)]
    let options = graphics::configure(options, direct3d);
    // A later error after App creation must never cause a second launch.
    #[cfg(windows)]
    let started = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    #[cfg(windows)]
    let flag = started.clone();
    let result = eframe::run_native(
        "Castle Telemetry Studio", options,
        Box::new(move |cc| {
            #[cfg(windows)]
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
            #[cfg(windows)]
            external::attach(&cc.egui_ctx);
            let mut app = App::with_settings(cc.egui_ctx.clone(), path, true, settings);
            #[cfg(windows)]
            if update_game_plugins.is_none() {
                app.prefs.shortcut.on_launch();
            }
            app.updates.on_launch(&cc.egui_ctx, update_game_plugins);
            Ok(Box::new(app))
        }),
    );
    #[cfg(windows)]
    external::close();
    #[cfg(windows)]
    if let Err(error) = &result
        && !started.load(std::sync::atomic::Ordering::Relaxed)
    {
        return graphics::failed(error, direct3d);
    }
    result.map_err(|e| anyhow::anyhow!("{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton};

    #[test]
    fn airborne_guides_draw_above_the_viewport_legend_and_keep_its_clip() {
        let (ctx, mut app) = fixture();
        app.follow = true;
        app.fit_camera = true;
        app.settings = Settings {
            height_guides: true,
            view_legend: true,
            ..Settings::default()
        };
        app.detail.as_mut().unwrap().records[1]["body_offset_y"] = (-100.).into();
        let actor_colour = inspect::color(actors(app.detail.as_ref().unwrap())[0]);
        let ring = |out: &egui::FullOutput, ink| {
            out.shapes.iter().position(|s| matches!(&s.shape,
                egui::Shape::Circle(c) if c.radius == 6. && c.stroke.color == ink))
        };
        for custom in [false, true] {
            app.settings.styles.custom[overlays::HEIGHT - overlays::BSP] = custom;
            let ink = if custom {
                app.settings.styles.items[overlays::HEIGHT].ink()
            } else {
                actor_colour
            };
            let line = if custom { ink } else { ink.gamma_multiply(0.85) };
            let out = frame(&ctx, &mut app, vec![]);
            let legend = out.shapes.iter().position(|s| matches!(&s.shape,
                egui::Shape::Text(t) if t.galley.text().contains("units across"))).unwrap();
            let guide = out.shapes.iter().position(|s| matches!(&s.shape,
                egui::Shape::LineSegment { stroke, points }
                    if stroke.color == line && points[0].y > points[1].y)).unwrap();
            let circle = ring(&out, ink).unwrap();
            assert!(legend < guide && guide < circle);
            assert_eq!(out.shapes[guide].clip_rect, out.shapes[legend].clip_rect);
            assert_eq!(out.shapes[circle].clip_rect, out.shapes[legend].clip_rect);
        }
        let ink = app.settings.styles.items[overlays::HEIGHT].ink();
        app.settings.gameplay_only = true;
        assert!(ring(&frame(&ctx, &mut app, vec![]), ink).is_none());
        app.settings.gameplay_only = false;
        app.settings.height_guides = false;
        assert!(ring(&frame(&ctx, &mut app, vec![]), ink).is_none());
    }

    #[test]
    fn offscreen_arrows_are_opt_in_and_independent_of_position_markers() {
        let (ctx, mut app) = fixture();
        app.follow = true;
        app.fit_camera = true; // Enemy 3 is outside the recorded camera.
        let ink = inspect::color(actors(app.detail.as_ref().unwrap())[2]);
        let arrow = |app: &mut App| frame(&ctx, app, vec![]).shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::LineSegment { points, stroke }
                if stroke.color == ink && stroke.width == 2.
                    && (points[0].distance(points[1]) - 12.).abs() < 0.01)
        });
        assert!(!Settings::default().offscreen_arrows);
        app.settings = serde_json::from_str(r#"{"position_markers":true}"#).unwrap();
        assert!(app.settings.position_markers && !app.settings.offscreen_arrows);
        assert!(!arrow(&mut app));
        app.settings.position_markers = false;
        app.settings.offscreen_arrows = true;
        app.settings = serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
        assert!(arrow(&mut app));
        app.settings.gameplay_only = true;
        assert!(!arrow(&mut app));
    }

    #[test]
    #[ignore = "Set CT_UI_SESSION to the 213044 recording with revision 2 artwork"]
    fn original_level6_guides() {
        let mut session = Session::open(
            std::path::Path::new(&std::env::var_os("CT_UI_SESSION").unwrap()),
            |_| {},
        )
        .unwrap();
        let info = session.info.clone();
        let manifest = &info.assets.as_ref().unwrap().manifest;
        let w = &manifest
            .scenes
            .iter()
            .find(|s| s.name == "level6")
            .unwrap()
            .world
            .as_ref()
            .unwrap();
        let guides = w.guides();
        assert_eq!(
            guides
                .iter()
                .filter(|g| g.kind == artwork::GuideKind::Bsp)
                .count(),
            24
        );
        assert_eq!(
            guides
                .iter()
                .filter(|g| g.kind == artwork::GuideKind::Waypoint)
                .count(),
            5
        );
        let map = manifest
            .scenes
            .iter()
            .find(|s| s.name == "map")
            .unwrap()
            .world
            .as_ref()
            .unwrap();
        assert_eq!(map.map_paper(), Some([153, 153, 102, 255]));
        let (ctx, mut app) = fixture();
        app.info = Some(info.clone());
        app.select_context(10);
        let mut cache = pages::Cache::default();
        app.cursor = app
            .indices
            .iter()
            .position(|&i| info.ticks[i].tick == 990)
            .unwrap();
        let idx = app.indices[app.cursor];
        app.requested = Some(idx);
        let d = session.detail(idx).unwrap();
        let orb = d.records.iter().find(|v| v["role"] == "animal").unwrap();
        let shadow = manifest.sprites.iter().find(|s| s.orb_shadow(orb)).unwrap();
        app.textures = cache.for_tick(&ctx, &mut session, idx, &d).unwrap();
        let sid = app.textures[&info
            .assets
            .as_ref()
            .unwrap()
            .image(&shadow.image)
            .unwrap()
            .sha256]
            .id();
        app.detail = Some(d);
        app.fit = true;
        app.follow = true;
        for (bsp, wp, orb) in [
            (true, true, true),
            (true, false, false),
            (false, true, false),
            (false, false, true),
        ] {
            app.settings.geometry = bsp;
            app.settings.waypoints = wp;
            app.settings.orb_shadows = orb;
            let _ = frame(&ctx, &mut app, vec![]);
            let out = frame(&ctx, &mut app, vec![]);
            let ids = out
                .shapes
                .iter()
                .filter_map(|s| {
                    if let egui::Shape::Mesh(m) = &s.shape {
                        Some(m.texture_id)
                    } else {
                        None
                    }
                })
                .collect::<BTreeSet<_>>();
            assert_eq!(orb, ids.contains(&sid));
            for (kind, on) in [
                (artwork::GuideKind::Bsp, bsp),
                (artwork::GuideKind::Waypoint, wp),
            ] {
                let live = app.world.overlay_ids(kind);
                assert!(!live.is_empty());
                assert_eq!(on, !ids.is_disjoint(&live));
            }
        }
    }
    #[test]
    fn projectile_filter_and_body_registration_survive_late_seeks() {
        use castle_telemetry_studio::slots::Slot;
        let (ctx, mut app) = fixture();
        let mut shot = serde_json::json!({"event":"entity","role":"projectile","uid":90,"slot":3,"frame":45,"frames":227,
            "body_frame":3,"body_frames":15,"body_rotation":-18.0,"x_scale":-100.,"body_x_scale":50.,
            "body_offset_x":5.,"body_offset_y":-70.,"properties":{"x":{"status":"ok","value":35},"y":{"status":"ok","value":-160},
            "item_type":{"status":"ok","value":"arrow"},"active":{"status":"ok","value":false},"speed_x":{"status":"ok","value":-12}}});
        let slot = Slot::from_record(10, &shot);
        assert_eq!(slot.unwrap().label(), "FX3");
        assert_eq!(lift(&shot, true), [-5., -70.]);
        assert!((shot_angle(&shot, true).to_degrees() - 18.).abs() < 0.01);
        assert!((shot_angle(&shot, false).to_degrees() + 18.).abs() < 0.01);
        let rule = assets::Sprite {
            role: "projectile".into(),
            image: "fx".into(),
            properties: BTreeMap::new(),
            size: [60., 8.],
            pivot: [0.25, 0.5],
            animation: None,
            scene: String::new(),
        };
        let layout = actor_layout(&shot, &rule, 1., true);
        assert_eq!(layout.offset, Vec2::ZERO);
        assert_eq!(layout.size, Vec2::new(30., 8.));
        app.detail.as_mut().unwrap().records.push(shot.clone());
        let list = actors(app.detail.as_ref().unwrap());
        let projectile = *list.last().unwrap();
        assert!(projectile.name().contains("arrow"));
        assert_eq!(projectile.height(), Some(70.));
        assert!(app.settings.visible(projectile));
        app.settings.projectiles = false;
        assert!(!app.settings.visible(projectile));
        assert!(app.settings.visible(list[0]));
        shot["role"] = "drop".into();
        assert_eq!(slot, Slot::from_record(10, &shot));
        app.settings.projectiles = true;
        let out = frame(&ctx, &mut app, vec![]);
        assert!(!out.shapes.is_empty());
    }
    #[test]
    fn replaced_body_does_not_carry_air_height_into_a_root_fall() {
        let mut v = serde_json::json!({"role":"enemy","frame":6,"child_frames":53,"child_frame":1,
            "properties":{"body_y":{"status":"ok","value":-196.5}}});
        assert_eq!(lift(&v, true), [0., 0.]);
        v["body_offset_y"] = (-210.5).into();
        assert_eq!(lift(&v, true), [0., -210.5]);
        v.as_object_mut().unwrap().remove("body_offset_y");
        v.as_object_mut().unwrap().remove("child_frames");
        assert_eq!(lift(&v, true), [0., -196.5]);
    }
    #[test]
    fn height_uses_one_local_displacement_and_keeps_the_ground() {
        let mut a = serde_json::json!({"role":"player","x_scale":-100.,"y_scale":100.,
            "body_offset_x":4., "body_offset_y":-140.,"properties":{"body_y":{"status":"ok","value":-140.}}});
        assert_eq!(lift(&a, true), [-4., -140.]);
        assert_eq!(lift(&a, false), [0., 0.]);
        a["body_offset_y"] = (-142.5).into();
        assert_eq!(lift(&a, true), [-4., -142.5]);
        a["body_offset_y"] = Value::Null;
        a["y_scale"] = 125.into();
        assert_eq!(lift(&a, true), [-4., -175.]);
        a["role"] = "animal".into();
        assert_eq!(lift(&a, true), [0., 0.]);
    }
    #[test]
    fn animated_pose_uses_the_real_pivot_and_never_samples_the_whole_sheet() {
        use castle_telemetry_studio::animation::{Pose, Selected, Tile};
        let pose = Pose {
            body_total: 13,
            ..Default::default()
        };
        let tile = Tile {
            sheet: "a".into(),
            blank: false,
            uv: [0.125, 0.25, 0.5, 0.75],
            bounds: [16., -115., 96., -15.],
        };
        let rule = assets::Sprite {
            animation: Some(1),
            image: "actor-player-test".into(),
            role: "enemy".into(),
            scene: String::new(),
            properties: BTreeMap::new(),
            size: [20., 10.],
            pivot: [0., 0.],
        };
        let f = Some(Selected {
            pose: &pose,
            index: 4,
            tile: &tile,
            estimated: false,
            cycle: 0,
        });
        let v = serde_json::json!({"facing":"left","x_scale":-100.,"body_x_scale":50.});
        let visual = layout(&v, &rule, 2., true, f);
        assert_eq!(visual.size, Vec2::new(80., 200.));
        assert_eq!(visual.pivot, Vec2::new(1.2, 1.15));
        let mirrored = uv(f, true);
        assert_eq!(mirrored.min, Pos2::new(0.5, 0.25));
        assert_eq!(mirrored.max, Pos2::new(0.125, 0.75));
    }
    #[test]
    fn world_dimensions_and_pivot_survive_zoom_and_mirroring() {
        let mut rule = assets::Sprite {
            animation: None,
            image: "actor-player-test".into(),
            role: "player".into(),
            scene: String::new(),
            properties: BTreeMap::from([("helmet".into(), 1.into())]),
            size: [80., 120.],
            pivot: [0.25, 1.],
        };
        let sample = serde_json::json!({"facing":"left","x_scale":-125.,"y_scale":80.,"body_x_scale":50.,"body_y_scale":100.});
        let a = actor_layout(&sample, &rule, 0.125, true);
        assert_eq!(a.size, Vec2::new(6.25, 12.));
        assert!(a.mirrored);
        assert_eq!(a.pivot.x, 0.75);
        let b = actor_layout(&sample, &rule, 8., false);
        assert!(!b.mirrored);
        assert_eq!(b.size, Vec2::new(400., 768.));
        rule.properties.clear();
        rule.role = "enemy".into();
        assert_eq!(actor_layout(&sample, &rule, 1., false).size.x, 100.);
        rule.role = "animal".into();
        let orb = serde_json::json!({"body_y_scale":50.,"selector_y_scale":50.,"body_offset_y":-60.,"selector_offset_y":10.});
        let c = actor_layout(&orb, &rule, 2., true);
        assert_eq!(c.size.y, 60.);
        assert_eq!(c.offset.y, -110.);
    }
    #[test]
    fn reference_and_custom_fields_follow_the_file() {
        let open = |name: &str| {
            Session::open(
                &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("examples")
                    .join(name),
                |_| {},
            )
            .unwrap()
        };
        let s = open("synthetic-attributes.cctlog");
        let current = Field::discover(&s.info);
        assert!(current.iter().any(|v| v.name() == "mod_wave"));
        assert!(
            current
                .iter()
                .any(|v| v.name() == "weapon_critical" && v.matches_search("crit chance"))
        );
        assert!(
            current
                .iter()
                .any(|v| v.name() == "defense" && v.matches_search("defence"))
        );
        let old = Field::discover(&open("synthetic-slot-demo.cctlog").info);
        let absent = Field::reference(&old);
        assert!(absent.iter().any(|v| v.name() == "magic_timer"));
        assert!(!old.iter().chain(&absent).any(|v| v.name() == "mod_wave"));
    }

    #[test]
    fn prepared_tick_is_never_shown_early() {
        let (_, mut app) = fixture();
        let info = app.info.clone().unwrap();
        app.toggle_play();
        app.present(&info);
        assert_eq!(app.detail.as_ref().unwrap().tick, 1);
        let next = Detail {
            context: 10,
            tick: 2,
            records: vec![],
            rng: vec![],
            state: None,
            state_phase: String::new(),
        };
        app.accept_ahead(1, Some((next, Default::default())));
        app.present(&info);
        assert_eq!(app.detail.as_ref().unwrap().tick, 1);
        app.cursor = 1;
        app.present(&info);
        assert_eq!(app.detail.as_ref().unwrap().tick, 2);
        assert!(!app.playing && !app.busy);
    }
    #[test]
    fn click_tag_shows_global_order_and_actor_filter() {
        let (ctx, mut app) = fixture();
        let d = app.detail.as_mut().unwrap();
        d.records.push(serde_json::json!({"event":"attribute_writes","changes":[[1,101,2,"mod_mode",[2,0],[2,1]],[2,102,1,"health",[4,60],[4,42]],[3,103,2,"mod_mode",[2,1],[2,0]]]}));
        d.records
            .push(serde_json::json!({"event":"tick_end","writes":3,"begin_qpc":100}));
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "Dropped frames  0");
        click(&ctx, &mut app, label_pos(&out, "E2  #2"));
        for _ in 0..2 {
            frame(&ctx, &mut app, vec![]);
        }
        let out = frame(&ctx, &mut app, vec![]);
        assert!(app.changes.open);
        label_pos(&out, "#001  mod_mode   false → true");
        label_pos(&out, "#003  mod_mode   true → false");
        click(&ctx, &mut app, label_pos(&out, "All actors"));
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "#002  P1  #1  health   60 → 42");
    }
    #[test]
    #[ignore = "Set CT_UI_SESSION to the level6 and level58 regression recording"]
    fn terrain_and_real_combat() {
        let mut session = Session::open(
            std::path::Path::new(&std::env::var_os("CT_UI_SESSION").unwrap()),
            |_| {},
        )
        .unwrap();
        let info = session.info.clone();
        let p = &info.analysis.report(10, 1723, 7110).players[0];
        assert_eq!(
            (p.dealt, p.effective, p.zero, p.unmeasured_hits),
            (Some(20001.), Some(7067.), Some(11483.), 1)
        );
        let event = info
            .analysis
            .matches(10, 2491, 2491)
            .find(|e| e.uid == 747)
            .unwrap();
        assert_eq!(
            (event.slot, event.start, event.end, event.stop),
            (4, 2230, 2491, Some(2492))
        );
        let (ctx, mut app) = fixture();
        app.info = Some(info.clone());
        app.select_context(10);
        let mut cache = pages::Cache::default();
        for tick in [1550, 3461] {
            app.cursor = app
                .indices
                .iter()
                .position(|&i| info.ticks[i].tick == tick)
                .unwrap();
            let idx = app.indices[app.cursor];
            app.requested = Some(idx);
            let d = session.detail(idx).unwrap();
            app.textures = cache.for_tick(&ctx, &mut session, idx, &d).unwrap();
            app.detail = Some(d);
            app.fit = true;
            app.follow = true;
            for (camera, geometry) in [(true, true), (false, true), (true, false)] {
                app.settings.geometry = geometry;
                app.settings.camera = camera;
                let _ = frame(&ctx, &mut app, vec![]);
                let out = frame(&ctx, &mut app, vec![]);
                let last=out.shapes.iter().rposition(|s|matches!(&s.shape,egui::Shape::Mesh(m) if m.texture_id!=egui::TextureId::Managed(0))).unwrap();
                let over = &out.shapes[last + 1..];
                let dots=over.iter().filter(|s|matches!(&s.shape,egui::Shape::Circle(c) if c.fill==Color32::from_rgb(154,208,255))).count();
                let ids = app.world.overlay_ids(artwork::GuideKind::Bsp);
                let bsp = out
                    .shapes
                    .iter()
                    .filter(
                        |s| matches!(&s.shape,egui::Shape::Mesh(m) if ids.contains(&m.texture_id)),
                    )
                    .count();
                println!("tick {tick}   {dots} camera dots and {bsp} visible BSP symbols");
                assert_eq!(dots > 10, camera);
                assert_eq!(bsp > 0, geometry);
            }
        }
    }
    #[test]
    #[ignore = "Set CT_UI_SESSION to the 201231 session with rebuilt artwork"]
    fn verified_art_and_crit() {
        let mut session = Session::open(
            std::path::Path::new(&std::env::var_os("CT_UI_SESSION").unwrap()),
            |_| {},
        )
        .unwrap();
        let info = session.info.clone();
        let p = &info.analysis.report(10, 1723, 7110).players[0].critical;
        assert_eq!((p.rolls, p.crits, p.shown, p.on_zero), (487, 7, 7, 5));
        assert!((p.p_value.unwrap() - 0.514524919129811).abs() < 1e-10);
        let mut popups = 0;
        let mut smoke = 0;
        let mut fires = 0;
        let mut crits = 0;
        for tick in [1638, 1640, 1646, 1883, 1884, 2490, 2573, 5200] {
            let idx = info
                .ticks
                .iter()
                .position(|t| t.context == 10 && t.tick == tick)
                .unwrap();
            let d = session.detail(idx).unwrap();
            for actor in attributes::styled(&d, Some(&info)) {
                let v = actor.record;
                if tick == 5200 {
                    match v["fx_label"].as_str() {
                        Some("smokefade") => smoke += 1,
                        Some("fire" | "fire_fx2") => fires += 1,
                        _ => continue,
                    }
                } else if v["display_number"].as_i64().is_some() {
                    popups += 1;
                    crits += usize::from(v["display_critical"] == true);
                } else {
                    continue;
                }
                assert!(
                    actor.animation.is_some(),
                    "unmatched record at tick {tick} {v:?}"
                );
            }
        }
        println!(
            "{popups} popup placements including {crits} marked critical, {smoke} smoke and {fires} fire clips matched"
        );
        assert!(popups >= 3 && crits > 0);
        assert_eq!((smoke, fires), (15, 5));
    }
    #[test]
    #[ignore = "Set CT_BENCH_LOG to a local recording for a read-only CPU playback benchmark"]
    fn session_benchmark() {
        let path = std::path::PathBuf::from(std::env::var_os("CT_BENCH_LOG").unwrap());
        let context = std::env::var("CT_BENCH_CONTEXT")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(24);
        let start = Instant::now();
        let mut session =
            Session::open(&path, |message| println!("{:?} {message}", start.elapsed())).unwrap();
        println!(
            "Open {:?}  {} ticks  {} types",
            start.elapsed(),
            session.info.ticks.len(),
            session.info.counts.len()
        );
        let (ctx, mut app) = fixture();
        app.info = Some(session.info.clone());
        app.select_context(context);
        let mut cache = pages::Cache::default();
        for first in [24950, 25100, 25100] {
            let mut times = [Duration::ZERO; 4];
            let mut count = 0;
            for tick in first..first + 150 {
                let Ok(cursor) = app
                    .indices
                    .binary_search_by_key(&tick, |&i| session.info.ticks[i].tick)
                else {
                    continue;
                };
                let idx = app.indices[cursor];
                app.cursor = cursor;
                app.requested = Some(idx);
                let at = Instant::now();
                let d = session.detail(idx).unwrap();
                times[0] += at.elapsed();
                let at = Instant::now();
                app.textures = cache.for_tick(&ctx, &mut session, idx, &d).unwrap();
                times[1] += at.elapsed();
                app.detail = Some(d);
                let at = Instant::now();
                let f = frame(&ctx, &mut app, vec![]);
                times[2] += at.elapsed();
                let at = Instant::now();
                let _ = ctx.tessellate(f.shapes, f.pixels_per_point);
                times[3] += at.elapsed();
                count += 1;
            }
            println!(
                "{first}  {count} ticks  details/pages/frame/mesh {times:?}  total {:?}",
                times.iter().sum::<Duration>()
            );
        }
    }
    fn fixture() -> (egui::Context, App) {
        let ctx = egui::Context::default();
        let mut app = App::from_context(ctx.clone(), None);
        app.settings = Settings::profile_defaults();
        let p = |v: f64| serde_json::json!({"status":"ok","value":v});
        let camera = serde_json::json!({"event":"camera_state","frame_valid":true,"properties":{"left":p(-424.),"right":p(424.),"top":p(-480.),"bottom":p(0.)}});
        let mut records = vec![camera];
        for (i, x, y) in [(1, -130., -180.), (2, 200., -160.), (3, 650., -140.)] {
            records.push(serde_json::json!({"event":"entity","role":if i==1{"player"}else{"enemy"},"slot":i,"uid":i,"properties":{"x":p(x),"y":p(y),"health":p(60.),"health_max":p(100.),"active":p(1.)}}));
        }
        let ticks = vec![
            session::Tick {
                context: 10,
                tick: 1,
                qpc: 10_000,
                snapshot: Some(
                    session::Snapshot {
                        scene: "synthetic-camera-demo".into(),
                        ..Default::default()
                    }
                    .into(),
                ),
                entities: 3,
                ..Default::default()
            },
            session::Tick {
                context: 10,
                tick: 2,
                qpc: 20_000,
                ..Default::default()
            },
        ];
        app.info = Some(Arc::new(Info {
            contexts: vec![10],
            ticks,
            fields: [
                "entity.properties.x.value",
                "entity.properties.y.value",
                "entity.properties.active.value",
                "entity.properties.health.value",
                "entity.properties.health_max.value",
                "entity.uid",
                "entity.role",
                "entity.slot",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            frequency: 1_000_000,
            ..Default::default()
        }));
        app.select_context(10);
        app.requested = Some(0);
        app.detail = Some(Detail {
            context: 10,
            tick: 1,
            records,
            rng: vec![],
            state: None,
            state_phase: String::new(),
        });
        (ctx, app)
    }
    fn frame(ctx: &egui::Context, app: &mut App, events: Vec<Event>) -> egui::FullOutput {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1360., 860.))),
                events,
                ..Default::default()
            },
            |ui| app.render(ui),
        );
        output.textures_delta.clear();
        output
    }
    #[test]
    fn demo_exports_keep_timing_reduction_explicit() {
        let (_, mut app) = fixture();
        let info = Arc::make_mut(app.info.as_mut().unwrap());
        info.closed = true;
        info.metadata.insert(0, serde_json::json!({"event":"session","demo":false}));
        assert!(DemoExport::Standard.available(info));
        assert!(DemoExport::Reduced.available(info));
        assert!(!DemoExport::Standard.options().compact_timing);
        assert!(DemoExport::Reduced.options().compact_timing);
        info.metadata[0]["demo"] = true.into();
        assert!(!DemoExport::Standard.available(info));
        assert!(DemoExport::Reduced.available(info));
        info.metadata[0]["demo_conversion"] = serde_json::json!({"event_timing_omitted":["call_enter"]});
        assert!(info.reduced_demo());
        assert!(!DemoExport::Standard.available(info));
        assert!(!DemoExport::Reduced.available(info));
        info.metadata[0] = serde_json::json!({"event":"session"});
        info.closed = false;
        assert!(!DemoExport::Standard.available(info));
        assert!(!DemoExport::Reduced.available(info));
    }
    #[test]
    fn recording_status_opens_session_and_explains_the_result() {
        for (badge, description) in [
            ("Demo", "Demos are a work in progress. Some visuals may be missing or look wrong."),
            ("Reduced Demo", "Some event timestamps were omitted. Tick timing is preserved."),
            ("Log", "You can export a smaller Demo and keep the original log."),
        ] {
            let (ctx, mut app) = fixture();
            let mut header = serde_json::json!({"event":"session", "demo":badge != "Log"});
            if badge == "Reduced Demo" {
                header["demo_conversion"] = serde_json::json!({"event_timing_omitted":["call_enter"]});
            }
            Arc::make_mut(app.info.as_mut().unwrap()).metadata.insert(0, header);
            for _ in 0..3 { frame(&ctx, &mut app, vec![]); }
            let pos = label_pos(&frame(&ctx, &mut app, vec![]), badge);
            click(&ctx, &mut app, pos);
            assert_eq!(app.tab, 4, "{badge}");
            label_pos(&frame(&ctx, &mut app, vec![]), description);
        }
    }

    #[test]
    fn inspector_rows_stay_put_as_scaled_heights_and_coordinates_change() {
        let (ctx, mut app) = fixture();
        app.settings.ui.sidebar = true;
        app.settings.by_slot = false;
        app.world.open = false;
        app.sidebar = Sidebar::Inspect;
        app.selected = Some(Identity::Tracked { context: 10, uid: 2 });
        app.attribute_list = ["target_x", "target_y"].map(|name| Field::Property(name.into())).into();
        let mut position = None;
        for (y, offset, x, child) in [
            (-307., -307., 3., 1),
            (-309., -309., 5., 1),
            (-313., -313., 3135.073486328125, 100),
            (-0.1234567, -127.1234567, -12345.0987654321, 2),
            (0., 0., 0., 1),
        ] {
            let e = &mut app.detail.as_mut().unwrap().records[2];
            let number = |v: f64| serde_json::json!({"status":"ok","value":v});
            e["properties"]["target_x"] = number(x);
            e["properties"]["target_y"] = number(-113.);
            e["properties"]["body_y"] = number(y);
            e["body_offset_y"] = offset.into();
            e["y_scale"] = 104.into();
            e["frame"] = 142.into();
            e["frames"] = 257.into();
            e["body_frame"] = child.into();
            e["body_frames"] = 100.into();
            for _ in 0..3 { frame(&ctx, &mut app, vec![]); }
            let out = frame(&ctx, &mut app, vec![]);
            label_pos(&out, &super::attributes::value_text(&number(x)));
            let expected = if offset == 0. { 0. } else { -(1.04 * offset) };
            label_pos(&out, &format!("Visual height {expected}\nbody_y {y}"));
            let current = [label_pos(&out, "target_x").y, label_pos(&out, "target_y").y];
            assert_eq!(current, *position.get_or_insert(current));
            let graphs = out.shapes.iter().filter(|s| matches!(&s.shape,
                egui::Shape::Text(t) if t.galley.text() == "Graph")).count();
            assert_eq!(graphs, 2);
        }
    }

    #[test]
    fn raw_field_filter_preserves_toggled_rows_and_the_search_until_refreshed() {
        let (ctx, mut app) = fixture();
        app.sidebar = Sidebar::Raw;
        app.settings.ui.sidebar = true;
        app.settings.hidden.clear();
        app.world.open = false;
        app.search = "entity.r".into();
        frame(&ctx, &mut app, vec![]);
        let press = |app: &mut App, label| {
            let out = frame(&ctx, app, vec![]);
            click(&ctx, app, label_pos(&out, label));
        };
        press(&mut app, "Enabled only");
        press(&mut app, "entity.role");
        assert!(app.settings.hidden.contains("entity.role"));
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "entity.role");
        press(&mut app, "Enabled only");
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "No matching raw fields.");
        press(&mut app, "Show all");
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "entity.role");
        assert_eq!(app.search, "entity.r");
        assert!(app.settings.hidden.contains("entity.role"));
    }

    #[test]
    fn panel_layout_views_menus_swap_in_both_directions() {
        use panels::View::*;
        let (ctx, mut app) = fixture();
        app.set_sides([Some(Display), Some(Inspect)]);
        let labels = |out: &egui::FullOutput, name: &str| {
            out.shapes.iter().filter_map(|s| {
                let egui::Shape::Text(t) = &s.shape else { return None };
                (t.galley.text() == name).then(|| t.visual_bounding_rect().center())
            }).collect::<Vec<_>>()
        };
        for (index, expected) in [(0, [Some(Inspect), Some(Display)]),
                                  (1, [Some(Display), Some(Inspect)])] {
            frame(&ctx, &mut app, vec![]);
            let mut menus = labels(&frame(&ctx, &mut app, vec![]), "Views");
            menus.sort_by(|a, b| a.x.total_cmp(&b.x));
            assert_eq!(menus.len(), 2);
            let menu = menus[index];
            click(&ctx, &mut app, menu);
            frame(&ctx, &mut app, vec![]);
            let popup = frame(&ctx, &mut app, vec![]);
            let row = labels(&popup, "Inspect").into_iter()
                .find(|p| p.y > menu.y + 8. && (p.x - menu.x).abs() < 150.)
                .expect("Inspect in the open Views menu");
            click(&ctx, &mut app, row);
            assert_eq!(app.sides, Some(expected));
            assert_eq!((app.tab, app.cursor), (0, 0));
        }
    }

    #[test]
    fn panel_layout_rng_on_left_tracks_playback_and_routes_parent_call() {
        use panels::{Side::*, View::*};
        let (ctx, mut app) = fixture();
        let d = app.detail.as_mut().unwrap();
        d.records.push(serde_json::json!({"event":"call_enter","call_id":42,"name":"sample"}));
        d.rng.push(serde_json::json!({"event":"rng_random_n","seq":7,
            "decoded":{"parent_as_call":42,"draws":1,"argument":{"value":5},"result":{"value":3}}}));
        app.assign(Left, Rng);
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        let roll = label_pos(&out, "Previous roll");
        assert!(roll.x < label_pos(&out, "Positions").x);
        let link = label_pos(&out, "View sample   ·   ActionScript call #42");
        click(&ctx, &mut app, link);
        assert_eq!(app.sides, Some([Some(Rng), Some(Calls)]));
        assert_eq!(app.tab, 0);
        assert_eq!(app.event_search[2], "\"call_id\":42,");
        assert!(app.event_search[3].is_empty());
        app.cursor = 1;
        app.requested = Some(1);
        let pending = frame(&ctx, &mut app, vec![]);
        label_pos(&pending, "Showing tick 1 while loading tick 2…");
        label_pos(&pending, "Tick 1   ·   1 random(n) calls   ·   0 native draws   ·   0 reseeds");
        app.detail.as_mut().unwrap().tick = 2;
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "Tick 2   ·   1 random(n) calls   ·   0 native draws   ·   0 reseeds");
        assert!(app.showing(Positions) && app.showing(Rng) && app.showing(Calls));
    }

    #[test]
    fn panel_layout_shared_selection_and_link_routes() {
        use panels::{Side::*, View::*};
        let (ctx, mut app) = fixture();
        app.settings.ui.sidebar = true;
        app.settings.by_slot = false;
        app.settings.enemies = true;
        app.detail.as_mut().unwrap().records[2]["properties"]["health"]["value"] = 37.625.into();
        app.assign(Right, Entities);
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        let entity = label_pos(&out, "E3  #3");
        let actor = label_pos(&out, "HP 37.625 / 100");
        assert!(entity.x > actor.x);
        click(&ctx, &mut app, entity);
        assert_eq!(app.selected, Some(Identity::Tracked { context: 10, uid: 3 }));
        assert_eq!(app.sides, Some([Some(Inspect), Some(Entities)]));
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label_pos(&out, "HP 37.625 / 100"));
        assert_eq!(app.selected, Some(Identity::Tracked { context: 10, uid: 2 }));
        app.reveal_pick(Art);
        assert!(app.showing(Positions) && app.showing(Entities));
        app.settings.ui.panel_routes.insert(Calls, Left);
        app.reveal(Calls);
        assert_eq!(app.sides, Some([Some(Calls), Some(Entities)]));
        app.reveal(Entities);
        assert_eq!(app.sides, Some([Some(Calls), Some(Entities)]));
        app.assign(Left, Entities);
        assert_eq!(app.sides, Some([Some(Entities), Some(Calls)]));
        app.centre_tab(1);
        assert_eq!((app.tab, app.sides), (1, Some([None, Some(Calls)])));
        app.assign(Right, Calls);
        assert_eq!(app.sides, Some([None, None]));
        assert_eq!((app.context, app.cursor, app.detail.as_ref().unwrap().tick), (10, 0, 1));
    }

    #[test]
    fn panel_layout_unique_views_and_profile_roundtrip() {
        use panels::{Side::*, View::*};
        let (_, mut app) = fixture();
        app.settings.ui.panel_routes.insert(Rng, Left);
        app.assign(Left, Positions);
        app.assign(Right, Unscoped);
        assert!(app.showing(Positions) && !app.unscoped_only());
        app.sync_layout();
        let saved = serde_json::to_vec(&app.settings).unwrap();
        app.reset_layout();
        assert!(app.sides.is_none() && app.settings.ui.panel_routes.is_empty());
        app.settings = serde_json::from_slice(&saved).unwrap();
        app.restore_layout();
        assert_eq!(app.sides, Some([Some(Positions), Some(Unscoped)]));
        assert_eq!(app.settings.ui.panel_routes.get(&Rng), Some(&Left));
        app.set_sides([Some(Entities), Some(Entities)]);
        assert_eq!(app.sides, Some([Some(Entities), None]));
        for view in panels::TABS.into_iter().chain([Display, Inspect, Raw, Art, Live]) {
            for side in [Right, Left] {
                app.assign(side, view);
                let [a, b] = app.sides.unwrap();
                assert!(a.is_none() || a != b);
                assert!(![a, b].contains(&Some(panels::TABS[app.tab])));
            }
        }
    }

    #[test]
    fn entity_arrows_follow_filtered_rows_until_a_checkbox_is_clicked() {
        let (ctx, mut app) = fixture();
        app.tab = 1;
        app.entity_search = "enemy".into();
        app.settings.ui.sidebar = true;
        app.settings.by_slot = false;
        app.settings.enemies = true;
        app.settings.hidden.clear();
        app.world.open = false;
        let down = || Event::Key {
            key: egui::Key::ArrowDown,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let actor = |uid| Some(Identity::Tracked { context: 10, uid });
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label_pos(&out, "E2  #2"));
        assert_eq!(app.selected, actor(2));
        frame(&ctx, &mut app, vec![down(), down()]);
        assert_eq!(app.selected, actor(3)); // The player was filtered out.

        app.sidebar = Sidebar::Raw;
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label_pos(&out, "entity.role"));
        assert!(app.settings.hidden.contains("entity.role"));
        frame(&ctx, &mut app, vec![down()]);
        let cursor = |list: &str| ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::unique(("row-cursor", list))));
        assert_eq!(cursor("fields"), Some(egui::Id::unique("entity.slot")));
        assert!(!app.settings.hidden.contains("entity.slot"));
        assert_eq!(app.selected, actor(3));

        app.sidebar = Sidebar::Display;
        app.settings.camera = true;
        let guides = app.settings.height_guides;
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label_pos(&out, "Camera bounds"));
        assert!(!app.settings.camera);
        frame(&ctx, &mut app, vec![down()]);
        assert_eq!(cursor("display-checklist"), Some(egui::Id::unique(("guide", "Height guides"))));
        assert_eq!(app.settings.height_guides, guides);
        assert_eq!(app.cursor, 0);
    }

    #[test]
    fn settings_colour_dropdown_and_manual_resize_keep_the_selection() {
        let ctx = egui::Context::default();
        let mut app = App::from_context(ctx.clone(), None);
        app.prefs.open=true;
        let draw=|app:&mut App|{
            for _ in 0..2 {frame(&ctx,app,vec![]);}
            frame(&ctx,app,vec![])
        };
        let out=draw(&mut app);
        let dropdown=label_pos(&out,"Presets")-Vec2::new(72.,0.);
        click(&ctx,&mut app,dropdown);
        let out=draw(&mut app);
        click(&ctx,&mut app,label_pos(&out,"Abyss"));
        let out=draw(&mut app);
        assert_eq!(app.settings.ui.accent,[0x34,0xfa,0xcb]);
        click(&ctx,&mut app,label_pos(&out,"Shortcuts"));
        let out=draw(&mut app);
        let footer=label_pos(&out,"Recording settings (INI)…");
        let id = egui::Id::unique("studio_preferences");
        let bounds = || ctx.memory(|m| m.area_rect(id)).expect("settings window");
        let before = bounds();
        let start = before.center_bottom() - Vec2::Y;
        let end = start - Vec2::Y * 72.;
        let pointer = |pos, pressed| Event::PointerButton {
            pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
        };
        frame(&ctx, &mut app, vec![Event::PointerMoved(start)]);
        frame(&ctx, &mut app, vec![pointer(start, true)]);
        frame(&ctx, &mut app, vec![Event::PointerMoved(end)]);
        frame(&ctx, &mut app, vec![pointer(end, false)]);
        let out = draw(&mut app);
        assert!(bounds().height() < before.height() - 40.);
        assert!(label_pos(&out, "Recording settings (INI)…").y < footer.y - 40.);
        assert!(!out.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if matches!(t.galley.text(), "Defaults" | "Save and close" | "Close settings")
        )));
        let cross = Pos2::new(bounds().right() - 15., label_pos(&out, "Studio settings").y);
        click(&ctx, &mut app, cross);
        assert!(!app.prefs.open);
        assert_eq!(app.settings.ui.accent,[0x34,0xfa,0xcb]);
    }
    #[test]
    fn preset_arrows_reveal_offscreen_choices_and_enter_applies_only_the_highlight() {
        use egui::Key::{ArrowDown, ArrowUp, Enter, Escape};
        let ctx = egui::Context::default();
        let mut app = App::from_context(ctx.clone(), None);
        app.prefs.open = true;
        let draw = |app: &mut App| {
            for _ in 0..20 { frame(&ctx, app, vec![]); }
            frame(&ctx, app, vec![])
        };
        let reopen = |app: &mut App| {
            assert!(app.prefs.open && !egui::Popup::is_any_open(&ctx));
            let out = draw(app);
            click(&ctx, app, label_pos(&out, "Presets") - Vec2::new(72., 0.));
            let _ = draw(app);
            assert!(egui::Popup::is_any_open(&ctx));
        };
        let press = |app: &mut App, key, count| {
            let events = (0..count).map(|i| Event::Key {
                key, physical_key: None, pressed: true, repeat: i > 0, modifiers: Modifiers::NONE,
            }).chain(std::iter::once(Event::Key {
                key, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE,
            })).collect();
            frame(&ctx, app, events);
            assert_eq!(egui::Popup::is_any_open(&ctx), key != Enter);
            assert!(app.prefs.open);
        };
        let visible = |out: &egui::FullOutput, label: &str| out.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == label
                && s.clip_rect.contains_rect(t.visual_bounding_rect()))
        });
        let out = draw(&mut app);
        click(&ctx, &mut app, label_pos(&out, "Presets") - Vec2::new(72., 0.));
        let out = draw(&mut app);
        assert!(visible(&out, "Light"));
        let choices = preferences::preset_choices(None);
        let (last, last_palette) = choices[choices.len() - 1];
        let (previous, previous_palette) = choices[choices.len() - 2];
        assert!(!visible(&out, last));
        click(&ctx, &mut app, label_pos(&out, "Abyss"));
        let _ = draw(&mut app);
        let original = app.settings.ui.clone();
        reopen(&mut app);
        press(&mut app, Enter, 1);
        assert_eq!(app.settings.ui, original);
        reopen(&mut app);
        press(&mut app, ArrowDown, choices.len());
        let out = draw(&mut app);
        assert!(visible(&out, last));
        assert!(!visible(&out, "Light"));
        assert_eq!(app.settings.ui, original);
        assert_eq!(app.display_colours().accent, last_palette[3]);
        press(&mut app, ArrowUp, 1);
        assert_eq!(app.display_colours().accent, previous_palette[3]);
        assert_eq!(app.settings.ui, original);
        press(&mut app, Enter, 1);
        assert_eq!(app.settings.ui.accent, previous_palette[3]);
        assert_eq!(app.display_colours(), &app.settings.ui);
        reopen(&mut app);
        press(&mut app, ArrowDown, 1);
        press(&mut app, Enter, 1);
        assert_eq!(app.settings.ui.accent, last_palette[3]);
        let confirmed = app.settings.ui.clone();
        reopen(&mut app);
        press(&mut app, ArrowUp, choices.len());
        let out = draw(&mut app);
        assert!(visible(&out, "Light"));
        assert!(visible(&out, "Dark"));
        assert_eq!(app.display_colours().accent, choices[0].1[3]);
        assert_eq!(app.settings.ui, confirmed);
        frame(&ctx, &mut app, vec![Event::Key {
            key: Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE,
        }]);
        assert!(app.prefs.open && !egui::Popup::is_any_open(&ctx));
        let out = draw(&mut app);
        assert_eq!(app.display_colours(), &confirmed);
        assert_eq!(app.settings.ui, confirmed);
        click(&ctx, &mut app, label_pos(&out, "Presets") - Vec2::new(72., 0.));
        let out = draw(&mut app);
        assert!(visible(&out, previous));
        press(&mut app, ArrowUp, 1);
        press(&mut app, Enter, 1);
        assert_eq!(app.settings.ui.accent, previous_palette[3]);

        for (name, panel, text) in [
            ("Green Knight", [0x19, 0x67, 0x3b], [0xf6, 0xff, 0xf7]),
            ("Open Face Gray Knight", [0xd9, 0xdb, 0xe2], [0; 3]),
        ] {
            reopen(&mut app);
            let index = choices.iter().position(|c| c.0 == name).unwrap();
            press(&mut app, ArrowUp, choices.len());
            press(&mut app, ArrowDown, index);
            let out = draw(&mut app);
            assert!(visible(&out, name), "{name}");
            click(&ctx, &mut app, label_pos(&out, name));
            assert_eq!(app.settings.ui.panel, panel);
            assert_eq!(app.settings.ui.text, text);
            assert_eq!(app.display_colours(), &app.settings.ui);
            assert!(app.prefs.open && !egui::Popup::is_any_open(&ctx));
        }
    }

    #[test]
    fn rapid_preset_arrows_keep_focus_on_preview_and_outside_click_restores_edits() {
        let ctx = egui::Context::default();
        let mut app = App::from_context(ctx.clone(), None);
        app.prefs.open = true;
        app.settings.ui.custom = true;
        app.settings.ui.accent = [123, 211, 178];
        app.settings.ui.grid = [14, 33, 41];
        let swatches = |u: &preferences::Layout| {
            [u.panel, u.window, u.text, u.accent, u.canvas, u.grid, u.plot, u.inactive]
        };
        let settle = |app: &mut App| {
            for _ in 0..20 { frame(&ctx, app, vec![]); }
            frame(&ctx, app, vec![])
        };
        let out = settle(&mut app);
        let edited = app.settings.ui.clone();
        let choices = preferences::preset_choices(Some(swatches(&edited)));
        let index = |name: &str| choices.iter().position(|c| c.0 == name).unwrap();
        click(&ctx, &mut app, label_pos(&out, "Presets") - Vec2::new(72., 0.));
        settle(&mut app);

        // Key repeat arrives on consecutive frames, with no idle pass for a
        // newly focused row to acquire egui's arrow-key lock.
        let down = |pressed, repeat| Event::Key {
            key: egui::Key::ArrowDown, physical_key: None, pressed, repeat, modifiers: Modifiers::NONE,
        };
        let first = index("Custom") + 1;
        let target = index("Graphite");
        assert!(target > first);
        for (i, &(name, palette)) in choices[first..=target].iter().enumerate() {
            frame(&ctx, &mut app, vec![down(true, i > 0)]);
            assert_eq!(swatches(app.display_colours()), palette, "{name}");
            assert_eq!(app.settings.ui, edited);
        }
        frame(&ctx, &mut app, vec![down(false, false)]);
        let out = settle(&mut app);
        let focused = ctx.memory(|m| m.focused()).and_then(|id| ctx.read_response(id))
            .expect("preset row has keyboard focus");
        assert!(out.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.text() == "Graphite"
                && s.clip_rect.contains_rect(t.visual_bounding_rect())
                && focused.rect.contains(t.visual_bounding_rect().center())
        )));
        assert_eq!(swatches(app.display_colours()), choices[target].1);
        click(&ctx, &mut app, label_pos(&out, "Studio settings"));
        settle(&mut app);
        assert!(app.prefs.open && !egui::Popup::is_any_open(&ctx));
        assert_eq!(app.settings.ui, edited);
        assert_eq!(app.display_colours(), &edited);
    }

    #[test]
    fn playback_speed_dropdown_owns_arrows_until_enter_or_escape() {
        use egui::Key::{ArrowDown, ArrowUp, Enter, Escape};
        let (ctx, mut app) = fixture();
        app.settings.ui.timeline = true;
        app.world.open = false;
        app.tab = 1;
        app.speed = 1.;
        app.play_cursor = 1;
        let click_label = |app: &mut App, label: &str| {
            frame(&ctx, app, vec![]);
            let out = frame(&ctx, app, vec![]);
            click(&ctx, app, label_pos(&out, label));
            frame(&ctx, app, vec![]);
        };
        let press = |app: &mut App, key| {
            let events = [true, false].map(|pressed| Event::Key {
                key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE,
            });
            frame(&ctx, app, events.into());
            frame(&ctx, app, vec![]);
        };
        click_label(&mut app, "E2  #2");
        let actor = Some(Identity::Tracked { context: 10, uid: 2 });
        assert_eq!(app.selected, actor);
        click_label(&mut app, "1×");
        assert!(egui::Popup::is_any_open(&ctx));
        press(&mut app, ArrowDown);
        assert_eq!(app.selected, actor);
        assert_eq!((app.speed, app.play_cursor), (1., 1));
        press(&mut app, Enter);
        assert!(!egui::Popup::is_any_open(&ctx));
        assert_eq!((app.speed, app.play_cursor), (2., app.cursor));

        click_label(&mut app, "2×");
        assert!(egui::Popup::is_any_open(&ctx));
        press(&mut app, ArrowUp);
        press(&mut app, Escape);
        assert!(!egui::Popup::is_any_open(&ctx));
        assert_eq!(app.speed, 2.);
        assert_eq!(app.selected, actor);
    }

    #[test]
    fn toolbar_arrows_move_without_toggling_and_enter_activates_the_focused_control() {
        use egui::Key::{ArrowDown, Enter, Escape};
        let (ctx, mut app) = fixture();
        let draw = |app: &mut App| frame(&ctx, app, vec![]);
        let press = |app: &mut App, key| {
            let events = [true, false].map(|pressed| Event::Key {
                key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE,
            });
            frame(&ctx, app, events.into());
            draw(app)
        };
        let open = |app: &mut App, name| {
            draw(app);
            let out = draw(app);
            click(&ctx, app, label_pos(&out, name));
            draw(app);
            draw(app);
            assert!(egui::Popup::is_any_open(&ctx));
        };
        app.settings.ui.sidebar = true;
        app.settings.ui.timeline = true;
        open(&mut app, "View");
        press(&mut app, ArrowDown);
        assert!(app.settings.ui.sidebar && app.settings.ui.timeline);
        press(&mut app, Enter);
        assert!(app.settings.ui.sidebar && !app.settings.ui.timeline);
        if egui::Popup::is_any_open(&ctx) {
            press(&mut app, Escape);
        }
        open(&mut app, "Overlays");
        frame(&ctx, &mut app, vec![Event::PointerMoved(Pos2::new(1250., 730.))]);
        press(&mut app, ArrowDown);
        for _ in 0..20 { draw(&mut app); }
        assert!(egui::Popup::is_any_open(&ctx));
        let out = press(&mut app, Enter);
        label_pos(&out, "Include this attack type");
        press(&mut app, Escape);
        assert!(!egui::Popup::is_any_open(&ctx));
    }

    #[test]
    fn plum_to_base_presets_restore_all_eight_appearance_swatches() {
        for light in [false, true] {
            let ctx = egui::Context::default();
            let mut app = App::from_context(ctx.clone(), None);
            app.prefs.open = true;
            let u = &mut app.settings.ui;
            u.custom = true;
            [u.panel, u.window, u.text, u.accent, u.canvas, u.grid, u.plot, u.inactive] =
                [0x261d36u32, 0x35294a, 0xf4eaff, 0xffadcb, 0x171323, 0x302341, 0x5c3f77, 0x372943]
                    .map(|n| [(n >> 16) as u8, (n >> 8) as u8, n as u8]);
            for _ in 0..3 { frame(&ctx, &mut app, vec![]); }
            let out = frame(&ctx, &mut app, vec![]);
            label_pos(&out, "Plum");
            click(&ctx, &mut app, label_pos(&out, "Presets") - Vec2::new(72., 0.));
            // Opening the list now reveals Plum. Navigate back to the top,
            // then use the mouse to select the base colour as before.
            for _ in 0..20 { frame(&ctx, &mut app, vec![]); }
            let up = |pressed, repeat| Event::Key {
                key: egui::Key::ArrowUp, physical_key: None, pressed, repeat, modifiers: Modifiers::NONE,
            };
            let mut keys = vec![up(true, false)];
            keys.extend(vec![up(true, true); preferences::preset_choices(None).len()]);
            keys.push(up(false, false));
            frame(&ctx, &mut app, keys);
            for _ in 0..20 { frame(&ctx, &mut app, vec![]); }
            assert_eq!(app.settings.ui.accent, [0xff, 0xad, 0xcb]);
            let out = frame(&ctx, &mut app, vec![]);
            click(&ctx, &mut app, label_pos(&out, if light { "Light" } else { "Dark" }));
            frame(&ctx, &mut app, vec![]);
            let u = &app.settings.ui;
            assert!(!u.custom && u.light == light);
            let expected = if light { egui::Visuals::light() } else { egui::Visuals::dark() };
            let rgb = |c: Color32| [c.r(), c.g(), c.b()];
            assert_eq!([u.panel, u.window, u.text, u.accent], [
                rgb(expected.panel_fill), rgb(expected.window_fill),
                rgb(expected.text_color()), rgb(expected.hyperlink_color),
            ]);
            let scene = if light {
                [[239, 244, 250], [204, 215, 226], [37, 92, 135], [75, 89, 106]]
            } else {
                [[14, 21, 31], [30, 42, 55], [34, 77, 100], [50, 60, 72]]
            };
            assert_eq!([u.canvas, u.grid, u.plot, u.inactive], scene);
        }
    }
    #[test]
    fn space_tap_hold_reverse_release_and_text_focus() {
        use egui::Key::{ArrowLeft, ArrowRight, Space};
        let (ctx, mut app) = fixture();
        app.indices = (0..90).collect();
        app.cursor = 30;
        let key = |key, pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let step = |app: &mut App, time: f64, events: Vec<Event>, focused: bool| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    events,
                    focused,
                    ..Default::default()
                },
                |ui| {
                    app.shortcuts(ui.ctx());
                },
            );
            output.textures_delta.clear();
        };
        step(&mut app, 0., vec![key(Space, true)], true);
        assert!(app.playing);
        step(&mut app, 0.03, vec![key(Space, false)], true);
        step(
            &mut app,
            0.04,
            vec![key(Space, true), key(Space, false)],
            true,
        );
        assert!(!app.playing);
        step(
            &mut app,
            0.1,
            vec![key(ArrowRight, true), key(ArrowRight, false)],
            true,
        );
        assert_eq!(app.cursor, 31);
        assert!(app.held.is_none());
        step(&mut app, 0.2, vec![key(ArrowLeft, true)], true);
        assert_eq!(app.cursor, 30);
        step(&mut app, 0.29, vec![], true);
        assert_eq!(app.cursor, 30);
        step(&mut app, 0.5, vec![key(ArrowLeft, true)], true);
        assert_eq!(app.cursor, 26);
        step(&mut app, 0.52, vec![key(ArrowLeft, false)], true);
        step(&mut app, 1.52, vec![], true);
        assert_eq!(app.cursor, 26);
        step(&mut app, 1.53, vec![key(ArrowRight, true)], true);
        step(&mut app, 1.94, vec![], true);
        assert!(app.cursor > 30);
        step(&mut app, 2., vec![], false);
        assert!(app.held.is_none() && !app.playing);
        let where_now = app.cursor;
        let mut output = ctx.run_ui(
            egui::RawInput {
                time: Some(2.1),
                ..Default::default()
            },
            |ui| {
                ui.text_edit_singleline(&mut app.actor_search)
                    .request_focus();
            },
        );
        output.textures_delta.clear();
        step(
            &mut app,
            2.2,
            vec![key(ArrowLeft, true), key(Space, true), key(egui::Key::F, true)],
            true,
        );
        assert_eq!(app.cursor, where_now);
        assert!(!app.playing);
        assert!(!app.fullscreen.active());
    }
    #[test]
    fn timeline_edges_align_with_the_slider_at_any_length() {
        let rect = Rect::from_min_size(Pos2::new(8., 3.), Vec2::new(760., 20.));
        for n in [1, 2, 5, 73] {
            assert_eq!(scene_edge(rect, 0, n), rect.left());
            assert_eq!(scene_edge(rect, n, n), rect.right());
            for tick in 0..n {
                let center = tick_center(rect, tick, n);
                assert!(
                    center >= scene_edge(rect, tick, n) && center <= scene_edge(rect, tick + 1, n)
                );
            }
        }
        assert_eq!(tick_center(rect, 0, 5), 16.);
        assert_eq!(tick_center(rect, 4, 5), 760.);
    }
    #[test]
    fn slow_recording_prompt_precedes_decoding_and_remembers_the_opt_out() {
        let ctx = egui::Context::default();
        let mut app = App::create(ctx.clone(), None, false);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("slow.cctlog");
        let mut file = container::Writer::new(Vec::new()).unwrap();
        file.frame(1, b"{\"event\":\"session\"}\n").unwrap();
        let mut bytes = file.finish().unwrap();
        // The header advertises dense data. Any premature attempt to decode
        // this ordinary frame as a dense window would fail before the prompt.
        bytes[20..24].copy_from_slice(&8u32.to_le_bytes());
        std::fs::write(&path, &bytes).unwrap();
        app.open_mode(path.clone(), true, log_browser::Source::File);
        loop {
            let reply = app.rx.recv_timeout(Duration::from_secs(10)).unwrap();
            if matches!(reply, Reply::Progress(_)) { continue; }
            assert!(matches!(reply, Reply::OfferPlayback(_)));
            app.documents.pending = Some(reply);
            break;
        }
        let (tx, jobs) = mpsc::sync_channel(2);
        app.tx = tx;
        for _ in 0..3 { frame(&ctx, &mut app, vec![]); }
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "Faster playback");
        label_pos(&out, "Extract for playback…");
        click(&ctx, &mut app, label_pos(&out, "Do not ask again"));
        assert!(jobs.try_recv().is_err());
        assert!(!app.settings.suggest_playback && app.settings.show_artwork_notice);
        let saved = serde_json::to_vec(&app.settings).unwrap();
        assert!(!serde_json::from_slice::<Settings>(&saved).unwrap().suggest_playback);
        assert!(serde_json::from_str::<Settings>("{}").unwrap().suggest_playback);
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label_pos(&out, "Open as is"));
        assert!(app.playback_offer.is_none() && app.busy);
        assert!(matches!(jobs.try_recv(), Ok(Work::Open {
            request: OpenRequest { path: p, use_cache: false, source: log_browser::Source::File },
            suggest_playback: false,
        }) if p == path));
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }

    #[test]
    fn playback_extraction_is_available_before_and_after_opening_a_recording() {
        for menu in ["File", "Export"] {
            let (ctx, mut app) = fixture();
            if menu == "File" {
                app.info = None;
                app.detail = None;
            } else {
                Arc::make_mut(app.info.as_mut().unwrap()).closed = true;
            }
            for _ in 0..3 { frame(&ctx, &mut app, vec![]); }
            let out = frame(&ctx, &mut app, vec![]);
            click(&ctx, &mut app, label_pos(&out, menu));
            for _ in 0..3 { frame(&ctx, &mut app, vec![]); }
            label_pos(&frame(&ctx, &mut app, vec![]), "Extract for playback…");
        }
    }

    #[test]
    fn recorder_ini_is_available_before_loading_a_session() {
        let (ctx,mut app) = fixture();
        app.info = None;
        app.detail = None;
        let action = |app: &mut App, label: &str| {
            for _ in 0..3 {frame(&ctx,app,vec![]);}
            let out=frame(&ctx,app,vec![]);
            click(&ctx,app,label_pos(&out,label));
        };
        action(&mut app,"File");
        action(&mut app,"Recording settings (INI)…");
        assert!(app.recorder.open);
        action(&mut app,"Demo");
        action(&mut app,"Keep editing");
        action(&mut app,"Demo");
        action(&mut app,"Apply to draft");
        action(&mut app,"Reduced Demo");
        action(&mut app,"Apply to draft");
        action(&mut app,"Log");
        action(&mut app,"Apply to draft");
        for _ in 0..3 { frame(&ctx, &mut app, vec![]); }
        label_pos(&frame(&ctx, &mut app, vec![]), "Enable recording");
        action(&mut app,"Enable recording");
        label_pos(&frame(&ctx,&mut app,vec![]),"Recording off");
        action(&mut app,"Default INI");
        action(&mut app,"Copy default INI");
        action(&mut app,"Custom rules");
        action(&mut app,"wander_timer");
        action(&mut app,"INI preview");
        action(&mut app,"Copy INI");
        label_pos(&frame(&ctx,&mut app,vec![]),"Recording off");
        action(&mut app,"New INI");
        action(&mut app,"Discard changes");
        for _ in 0..3 { frame(&ctx, &mut app, vec![]); }
        label_pos(&frame(&ctx,&mut app,vec![]),"Recording on");
    }
    #[test]
    fn graphs_and_palette_panels_open() {
        let (ctx, mut app) = fixture();
        app.open_graph(true);
        for _ in 0..3 {
            frame(&ctx, &mut app, vec![]);
        }
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "Copy code");
        label_pos(&out, "Run");
        app.graphs = Default::default();
        app.prefs.open = true;
        for _ in 0..3 {
            frame(&ctx, &mut app, vec![]);
        }
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "Presets");
    }
    fn handoff_fixture() -> (egui::Context, App) {
        use castle_telemetry_studio::analysis::Instance;
        let (ctx, mut app) = fixture();
        let info = Arc::make_mut(app.info.as_mut().unwrap());
        info.analysis.instances.push(Instance {
            context: 10,
            scene: "test".into(),
            visit: 1,
            origin_slot: 2,
            origin_uid: 2,
            source_slot: 2,
            source_uid: 2,
            slot: 2,
            uid: 3,
            role: 1,
            generation: 1,
            moved: 1,
            death: 2,
            start: 2,
            end: 2,
            stop: None,
            reason: "End of recording",
            direction: [1., 0.],
            verified: false,
        });
        (ctx, app)
    }
    #[test]
    fn demo_without_rng_keeps_combat_and_omits_coherence() {
        let (ctx, mut app) = handoff_fixture();
        let info = Arc::make_mut(app.info.as_mut().unwrap());
        info.rng_bytes = 0;
        info.metadata.insert(0, serde_json::json!({"event":"session", "demo":true}));
        app.open_analysis("damage");
        app.open_analysis("rng-coherence");
        for _ in 0..3 { frame(&ctx, &mut app, vec![]); }
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "Damage, DPS and healing");
    }

    #[test]
    fn analysis_modes_share_the_rng_choices_and_remember_manual_endpoints() {
        let (ctx, mut app) = handoff_fixture();
        let draw = |app: &mut App| {
            for _ in 0..3 { frame(&ctx,app,vec![]); }
            frame(&ctx,app,vec![])
        };
        app.open_analysis("rng-coherence");
        let out = draw(&mut app);
        assert!(app.analysis_scope.all);
        let p = label_pos(&out,"Tick range");
        click(&ctx, &mut app, p);
        // The fixture has a one-tick scene followed by a loading tick.
        assert_eq!(app.analysis_scope.ranges(app.info.as_ref().unwrap(),app.context), [(10,1,1)]);
        let p = label_pos(&draw(&mut app), "Whole context");
        click(&ctx, &mut app, p);
        app.cursor = 1;
        let p = label_pos(&draw(&mut app), "Start here");
        click(&ctx, &mut app, p);
        let expected = app.analysis_scope;
        assert_eq!(expected.ranges(app.info.as_ref().unwrap(),app.context), [(10,2,2)]);
        for key in ["damage","zero","crits","gear","items","carry","rng-coherence"] {
            app.open_analysis(key);
            let out = draw(&mut app);
            for label in ["Entire recording","Tick range","Current scene","Whole context"] {
                label_pos(&out,label);
            }
            assert_eq!(app.analysis_scope, expected, "{key}");
        }
        let p = label_pos(&draw(&mut app), "Entire recording");
        click(&ctx,&mut app,p);
        assert!(app.analysis_scope.all);
        app.open_analysis("items");
        assert!(app.analysis_scope.all);
    }
    #[test]
    fn range_search_includes_prior_spawn_and_jumps_to_selection() {
        use castle_telemetry_studio::analysis::NAME;
        let (ctx, mut app) = handoff_fixture();
        let info = Arc::make_mut(app.info.as_mut().unwrap());
        let event = &mut info.analysis.instances[0];
        event.start = 1;
        event.death = 1;
        let press = |app: &mut App, name: &str| {
            frame(&ctx, app, vec![]);
            let out = frame(&ctx, app, vec![]);
            click(&ctx, app, label_pos(&out, name));
        };
        press(&mut app, "Analysis");
        press(&mut app, NAME);
        press(&mut app, "Tick range");
        press(&mut app, "Whole context");
        app.cursor = 1;
        press(&mut app, "Start here");
        app.cursor = 0;
        press(&mut app, "In range 2");
        assert_eq!(app.cursor, 1);
        assert_eq!(
            app.selected,
            Some(Identity::Tracked {
                context: 10,
                uid: 3
            })
        );
        press(&mut app, "Spawned in range");
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "0 observed   ·   0 candidates");
        press(&mut app, "Active in range");
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "0 observed   ·   1 candidates");
        press(&mut app, "Entire recording");
        press(&mut app, "Spawn 1");
        assert_eq!(app.cursor, 0);
    }
    #[test]
    fn analysis_jumps_keep_live_values_visible() {
        use castle_telemetry_studio::analysis::NAME;
        let (ctx, mut app) = handoff_fixture();
        app.settings.attributes.extend(
            [
                "x",
                "y",
                "wander",
                "priority",
                "temp_speed_x",
                "temp_speed_y",
            ]
            .map(|s| Field::Property(s.into())),
        );
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "Live values");
        label_pos(&out, "Positions");
        click(&ctx, &mut app, label_pos(&out, "Analysis"));
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label_pos(&out, NAME));
        for _ in 0..4 {
            frame(&ctx, &mut app, vec![]);
        }
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "Entire recording");
        click(&ctx, &mut app, label_pos(&out, "Spawn 2"));
        assert_eq!(app.cursor, 1);
        assert_eq!(app.tab, 0);
        assert_eq!(
            app.selected,
            Some(Identity::Tracked {
                context: 10,
                uid: 3
            })
        );
        assert!(!app.playing);
    }
    #[test]
    fn playback_timing_keeps_sub_millisecond_digits_and_controls_in_place() {
        let (ctx, mut app) = fixture();
        let info = Arc::make_mut(app.info.as_mut().unwrap());
        info.frequency = 10_000_000;
        info.ticks[1].qpc = 12_355_678;
        info.ticks[1].entities = 1234;
        info.ticks[1].tick = 100_000;
        for t in &mut info.ticks {
            t.snapshot = Some(Arc::new(session::Snapshot {
                scene: "test".into(), flags: 1, ..Default::default()
            }));
        }
        app.scenes = scenes::spans(&info.ticks, &app.indices);
        let mut buttons = None;
        for i in [0, 1, 0] {
            app.cursor = i;
            frame(&ctx, &mut app, vec![]);
            let out = frame(&ctx, &mut app, vec![]);
            let positions = [label_pos(&out, "Reset counter"), label_pos(&out, "Inspect details")];
            assert_eq!(positions, *buttons.get_or_insert(positions));
            if i == 1 {
                label_pos(&out, "1.2345678 s from first tick • QPC 12355678 • 1234 entities • flags 0x1");
            }
        }
    }

    #[test]
    fn difficulty_follows_timeline_instead_of_pending_detail() {
        let (ctx, mut app) = fixture();
        let info = Arc::make_mut(app.info.as_mut().unwrap());
        Arc::make_mut(info.ticks[0].snapshot.as_mut().unwrap()).insane_mode = Some(true);
        info.ticks[1].snapshot = Some(Arc::new(session::Snapshot {
            scene: "synthetic-camera-demo".into(),
            insane_mode: Some(false),
            ..Default::default()
        }));
        app.scenes = scenes::spans(&info.ticks, &app.indices);
        let out = frame(&ctx, &mut app, vec![]);
        let scene_y = label_pos(&out, "Next scene").y;
        let label = label_pos(&out, "Insane mode");
        assert!((label.y - scene_y).abs() < 5.);
        assert!(label.x > label_pos(&out, "Next scene").x);
        app.cursor = 1;
        let out = frame(&ctx, &mut app, vec![]);
        assert!((label_pos(&out, "Normal mode").y - scene_y).abs() < 5.);
        Arc::make_mut(app.info.as_mut().unwrap()).ticks[1].snapshot = None;
        let out = frame(&ctx, &mut app, vec![]);
        assert!((label_pos(&out, "Mode unknown").y - scene_y).abs() < 5.);
    }
    #[test]
    fn recorded_label_filters_are_independent_of_art_and_damage_numbers() {
        let (ctx, mut app) = fixture();
        let detail = app.detail.as_mut().unwrap();
        let info = Arc::make_mut(app.info.as_mut().unwrap());
        for (i, name) in [(1, "penguintrail"), (2, "grass1"), (3, "damage_val")] {
            let v = &mut detail.records[i];
            v["role"] = "fx".into();
            v["fx_label"] = name.into();
            let group = session::visual_group(v, &Value::Null);
            info.visual_types.entry(group.into()).or_default()
                .insert(session::visual_type(v, &Value::Null), format!("{name} (3)"));
        }
        let visibility = |app: &App| {
            actors(app.detail.as_ref().unwrap()).into_iter()
                .map(|a| app.settings.label_enabled(a)).collect::<Vec<_>>()
        };
        app.attribute_search = "labels penguintrail".into();
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label_pos(&out, "Penguin trail (3)"));
        assert_eq!(visibility(&app), [false, true, true]);
        assert!(app.settings.hidden_types.is_empty());
        assert!(!serde_json::to_string(&app.settings).unwrap().contains("hidden_label_types"));
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label_pos(&out, "Other FX labels"));
        assert_eq!(visibility(&app), [false, false, true]);
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label_pos(&out, "Penguin trail (3)"));
        assert_eq!(visibility(&app), [true, false, true]);
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label_pos(&out, "Enable all"));
        assert_eq!(visibility(&app), [true, true, true]);
        assert!(app.settings.hidden_label_types.is_empty());
    }

    #[test]
    fn splash_filters_affect_only_selected_visuals_and_the_parent_resets_them() {
        let (ctx, mut app) = fixture();
        let detail = app.detail.as_mut().unwrap();
        let mut kinds = BTreeMap::new();
        for (i, name) in [(2, "area_fire1"), (3, "area_crimson")] {
            let v = &mut detail.records[i];
            v["role"] = "splash".into();
            v["fx_label"] = name.into();
            kinds.insert(session::visual_type(v, &Value::Null), name.to_owned());
        }
        Arc::make_mut(app.info.as_mut().unwrap()).visual_types.insert("splash".into(), kinds);
        app.attribute_search = "area fire".into();
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label_pos(&out, "area_fire1"));
        let visibility = |app: &App| {
            actors(app.detail.as_ref().unwrap()).into_iter()
                .filter(|a| a.role() == "splash")
                .map(|a| app.settings.render_actor(a))
                .collect::<Vec<_>>()
        };
        assert_eq!(visibility(&app), [false, true]);
        assert!(app.settings.splash);
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label_pos(&out, "Splash magic"));
        assert_eq!(visibility(&app), [false, false]);
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label_pos(&out, "Splash magic"));
        assert_eq!(visibility(&app), [true, true]);
        assert!(app.settings.hidden_types.is_empty());
    }

    #[test]
    fn clicking_an_orb_label_can_hide_and_restore_the_whole_type() {
        let (ctx, mut app) = fixture();
        let d = app.detail.as_mut().unwrap();
        for idx in [2, 3] {
            d.records[idx]["role"] = "animal".into();
            d.records[idx]["properties"]["animal_type"] =
                serde_json::json!({"status":"ok", "value":idx});
        }
        d.records[3]["properties"]["x"]["value"] = (-300.).into();
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "Orb 3  #3");
        click(&ctx, &mut app, label_pos(&out, "Orb 2  #2"));
        assert!(app.changes.open);
        frame(&ctx, &mut app, vec![]);
        let control = "Show labels for all animal orbs";
        let out = frame(&ctx, &mut app, vec![]);
        let positions: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|shape| {
                let egui::Shape::Text(t) = &shape.shape else {
                    return None;
                };
                (t.galley.text() == control).then_some(t.visual_bounding_rect().center())
            })
            .collect();
        assert_eq!(positions.len(), 2, "Inspect and the label popup");
        let popup = *positions.iter().find(|p| p.x > 260.).unwrap();
        click(&ctx, &mut app, popup);
        let out = frame(&ctx, &mut app, vec![]);
        assert!(app.settings.animals && app.settings.hidden_labels.contains("animal"));
        assert!(!app.settings.hidden_labels.contains("player"));
        assert!(!out.shapes.iter().any(|v| matches!(&v.shape,
            egui::Shape::Text(t) if t.galley.text().starts_with("Orb 3  #"))));
        label_pos(&out, "P1  #1");
        let sidebar = label_pos(&out, control);
        click(&ctx, &mut app, sidebar);
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "Orb 3  #3");
        assert!(app.settings.hidden_labels.is_empty());
    }

    #[test]
    fn hidden_orb_text_does_not_hide_or_disable_the_orb() {
        let (ctx, mut app) = fixture();
        let d = app.detail.as_mut().unwrap();
        d.records[2]["role"] = "animal".into();
        let orb = actors(d)
            .into_iter()
            .find(|a| a.role() == "animal")
            .unwrap();
        assert!(app.settings.visible(orb));
        assert!(app.settings.label_enabled(orb));
        app.settings.hidden_labels.insert("animal".into());
        assert!(!app.settings.label_enabled(orb));
        assert!(app.settings.visible(orb));
        let mut m = [labels::Marker {
            actor: orb,
            anchor: Pos2::new(180., 180.),
            body: Rect::from_center_size(Pos2::new(180., 180.), Vec2::splat(24.)),
            on_screen: true,
            label: app.settings.label_enabled(orb),
        }];
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let (hit, skipped, _) = labels::draw(
                ui.painter(),
                Rect::from_min_size(Pos2::ZERO, Vec2::splat(480.)),
                &mut m,
                vec![],
                &[],
                (true, true, true),
                Some(orb.id),
                Some(Pos2::new(180., 180.)),
                100,
                None,
            );
            assert_eq!(hit, Some(orb.id));
            assert_eq!(skipped, 0);
        });
        out.textures_delta.clear();
        assert!(
            !out.shapes
                .iter()
                .any(|v| matches!(&v.shape, egui::Shape::Text(_)))
        );
    }

    fn label_pos(out: &egui::FullOutput, label: &str) -> Pos2 {
        out.shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape {
                    (t.galley.text() == label).then_some(t.visual_bounding_rect().center())
                } else {
                    None
                }
            })
            .unwrap_or_else(|| panic!("Missing UI text: {label}"))
    }
    fn click(ctx: &egui::Context, app: &mut App, p: Pos2) {
        frame(
            ctx,
            app,
            vec![
                Event::PointerMoved(p),
                Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::default(),
                },
            ],
        );
        frame(
            ctx,
            app,
            vec![Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::default(),
            }],
        );
    }
    #[test]
    fn mod_menu_closes_on_pointer_exit_but_allows_travel_and_reentry() {
        let (ctx, mut app) = fixture();
        let draw = |app: &mut App| frame(&ctx, app, vec![]);
        draw(&mut app);
        let toolbar = draw(&mut app);
        click(&ctx, &mut app, label_pos(&toolbar, "Mod"));
        draw(&mut app);
        let menu = draw(&mut app);
        let inside = label_pos(&menu, "Auto-detect mod");
        let outside = Pos2::new(1250., 730.);
        let hover = |app: &mut App, p| { frame(&ctx, app, vec![Event::PointerMoved(p)]); };
        hover(&mut app, inside);
        for _ in 0..16 { draw(&mut app); }
        assert!(egui::Popup::is_any_open(&ctx));
        hover(&mut app, outside);
        hover(&mut app, inside);
        for _ in 0..16 { draw(&mut app); }
        assert!(egui::Popup::is_any_open(&ctx));
        hover(&mut app, outside);
        for _ in 0..16 { draw(&mut app); }
        assert!(!egui::Popup::is_any_open(&ctx));
    }

    #[test]
    fn first_run_shows_player_inputs_camera_and_health_bars_without_annotation_boxes() {
        let (ctx, mut app) = fixture();
        app.settings = Settings::default();
        let s = &app.settings;
        assert!(s.health && s.camera && s.hide_labels && !s.gameplay_only);
        assert!(s.player_inputs && defaults::settings().player_inputs);
        assert!(!(s.origin || s.world_grid || s.position_markers || s.view_legend ||
              s.height_guides || s.geometry || s.waypoints || s.hitboxes || s.frame2_other || s.hud_values));
        let saved: Settings = serde_json::from_value(serde_json::to_value(s).unwrap()).unwrap();
        assert!(saved.player_inputs && saved.hide_labels && !saved.position_markers && !saved.view_legend);
        let disabled: Settings = serde_json::from_str(r#"{"player_inputs":false}"#).unwrap();
        let reopened: Settings = serde_json::from_slice(&serde_json::to_vec(&disabled).unwrap()).unwrap();
        assert!(!reopened.player_inputs);
        let old: Settings = serde_json::from_str(r#"{"camera":false,"hide_labels":false}"#).unwrap();
        assert!(old.player_inputs && !old.camera && !old.hide_labels && old.world_grid && old.view_legend && old.position_markers);
        frame(&ctx,&mut app,vec![]);
        let out=frame(&ctx,&mut app,vec![]);
        assert!(!out.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if
            ["HP 60 / 100", "(0, 0)"].contains(&t.galley.text()) || t.galley.text().contains("units across"))));
        assert!(out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
            if r.fill==Color32::DARK_GRAY && r.rect.size()==Vec2::new(32.,3.))));
    }

    #[test]
    fn inspect_details_explains_loading_and_follows_the_selected_tick() {
        let (ctx,mut app) = fixture();
        let info=Arc::make_mut(app.info.as_mut().unwrap());
        Arc::make_mut(info.ticks[0].snapshot.as_mut().unwrap()).flags=2;
        app.detail.as_mut().unwrap().records.push(serde_json::json!({"event":"tick_end","scene_status":"loading","location":"loading","players":0}));
        frame(&ctx,&mut app,vec![]);
        let out=frame(&ctx,&mut app,vec![]);
        label_pos(&out,"Loading");
        click(&ctx,&mut app,label_pos(&out,"Inspect details"));
        assert!(app.capture_open && !app.playing);
        let out=frame(&ctx,&mut app,vec![]);
        label_pos(&out,"Capture details");
        label_pos(&out,"Raw tick record");
        app.cursor=1;
        let out=frame(&ctx,&mut app,vec![]);
        label_pos(&out,"No capture flags on this tick.");
    }

    #[test]
    fn guide_search_keeps_black_circles_separate_from_selection_and_hitboxes() {
        let (ctx, mut app) = fixture();
        app.settings = Settings::default();
        app.settings.position_markers = true;
        app.attribute_search = "black circles".into();
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "Guides");
        click(&ctx, &mut app, label_pos(&out, "Entity circles"));
        assert!(app.settings.entity_circles && app.settings.position_markers);
        app.attribute_search = "hurt boxes".into();
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label_pos(&out, "Hurtbox targets"));
        assert!(app.settings.hurt_targets && !app.settings.hitboxes);
        assert!(app.settings.hide_labels && app.settings.entity_circles);
    }

    #[test]
    fn hitbox_labels_are_an_independent_display_choice() {
        let (ctx, mut app) = fixture();
        app.settings = serde_json::from_str(r#"{"hitboxes":true}"#).unwrap();
        assert!(app.settings.hitbox_labels && Settings::default().hitbox_labels);
        app.attribute_search = "hitbox labels".into();
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label_pos(&out, "Hitbox labels"));
        let saved = serde_json::to_vec(&app.settings).unwrap();
        let reopened: Settings = serde_json::from_slice(&saved).unwrap();
        assert!(!reopened.hitbox_labels && reopened.hitboxes);
        assert!(reopened.styles.items[overlays::MELEE].label);
    }

    #[test]
    fn entity_label_controls_work_from_a_hidden_default() {
        let (ctx, mut app) = fixture();
        app.settings = Settings::default();
        app.attribute_search = "labels".into();
        app.settings.ui.bindings.insert("label.enemy".into(), "F8".into());
        let visible = |out: &egui::FullOutput, label: &str| {
            out.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Text(t) if t.galley.text() == label))
        };
        frame(&ctx, &mut app, vec![]);
        let mut out = frame(&ctx, &mut app, vec![]);
        assert!(!visible(&out, "Hide labels"));
        assert!(!visible(&out, "P1  #1") && !visible(&out, "E2  #2"));
        for (control, player, enemy) in [
            ("Players", true, false),
            ("Enable all", true, true),
            ("Disable all", false, false),
            ("Enemies", false, true),
            ("Enemies", false, false),
            ("Enable all", true, true),
            ("Disable all", false, false),
        ] {
            click(&ctx, &mut app, label_pos(&out, control));
            out = frame(&ctx, &mut app, vec![]);
            assert_eq!(visible(&out, "P1  #1"), player, "{control}");
            assert_eq!(visible(&out, "E2  #2"), enemy, "{control}");
            assert!(app.settings.health && app.settings.players && app.settings.enemies);
        }
        let key = Event::Key {
            key: egui::Key::F8,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        frame(&ctx, &mut app, vec![key]);
        let out = frame(&ctx, &mut app, vec![]);
        assert!(!visible(&out, "P1  #1") && visible(&out, "E2  #2"));
    }

    #[test]
    fn gameplay_only_and_label_shortcut_preserve_individual_display_choices() {
        let (ctx, mut app) = fixture();
        app.settings.hidden_labels.insert("animal".into());
        app.settings.ui.bindings.insert("toggle.hide_labels".into(), "F8".into());
        app.settings.height_values = false;
        app.settings.waypoints = false;
        app.settings.hitboxes = true;
        let visible = |out: &egui::FullOutput, label: &str| {
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == label))
        };
        frame(&ctx, &mut app, vec![]);
        let mut out = frame(&ctx, &mut app, vec![]);
        let hp = "HP 60 / 100";
        let bar = |out: &egui::FullOutput| {
            out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
                if r.fill == Color32::DARK_GRAY && r.rect.size() == Vec2::new(32., 3.)))
        };
        let origin = "(0, 0)";
        assert!(visible(&out, hp) && visible(&out, origin));
        let mut expected = serde_json::to_value(&app.settings).unwrap();
        for (game, hide) in [
            (false, true), (true, true), (false, true),
            (false, false), (true, false), (false, false),
        ] {
            if game != app.settings.gameplay_only {
                click(&ctx, &mut app, label_pos(&out, "Gameplay only"));
            } else {
                let key = |pressed| Event::Key {
                    key: egui::Key::F8,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                };
                frame(&ctx, &mut app, vec![key(true), key(false)]);
            }
            out = frame(&ctx, &mut app, vec![]);
            assert_eq!(visible(&out, hp), !game && !hide);
            assert_eq!(visible(&out, origin), !game);
            assert_eq!(bar(&out), !game);
            expected["gameplay_only"] = game.into();
            expected["hide_labels"] = hide.into();
            assert_eq!(serde_json::to_value(&app.settings).unwrap(), expected);
        }
    }

    #[test]
    fn legacy_profiles_keep_gameplay_and_label_visibility_independent() {
        let mut settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(!settings.gameplay_only && !settings.hide_labels);
        for (game, hide) in [(true, false), (false, true), (true, true), (false, false)] {
            settings.gameplay_only = game;
            settings.hide_labels = hide;
            let saved = serde_json::to_vec(&settings).unwrap();
            let restored: Settings = serde_json::from_slice(&saved).unwrap();
            assert_eq!((restored.gameplay_only, restored.hide_labels), (game, hide));
        }
    }

    #[test]
    fn overlays_stay_open_for_multiple_toggles_and_close_outside() {
        let (ctx, mut app) = fixture();
        let before = (app.settings.camera, app.settings.hitboxes);
        app.settings.styles = serde_json::from_str(r#"{"selected":1}"#).unwrap();
        assert!(serde_json::to_value(&app.settings.styles).unwrap().get("selected").is_none());
        let camera = app.settings.styles.items[overlays::CAMERA];
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label_pos(&out, "Overlays"));
        let melee = app.settings.styles.items[overlays::MELEE];
        let magic = app.settings.styles.items[overlays::MAGIC];
        for item in ["Dashed", "Melee", "Dashed", "Magic", "Dotted"] {
            frame(&ctx, &mut app, vec![]);
            let out = frame(&ctx, &mut app, vec![]);
            assert!(!out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
                if matches!(t.galley.text(), "Show camera bounds" | "Show attack hitboxes"))));
            click(&ctx, &mut app, label_pos(&out, item));
        }
        assert_eq!((app.settings.camera,app.settings.hitboxes), before);
        assert!(app.settings.styles.items[overlays::CAMERA] != camera);
        assert!(app.settings.styles.items[overlays::MELEE] != melee);
        assert!(app.settings.styles.items[overlays::MAGIC] != magic);
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "Choose a style");
        click(&ctx, &mut app, Pos2::new(1100., 687.));
        let out = frame(&ctx, &mut app, vec![]);
        assert!(!out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text()=="Choose a style")));
        let saved = app.settings.styles.clone();
        click(&ctx, &mut app, label_pos(&out, "Overlays"));
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        assert!(app.settings.styles == saved);
        assert!(!out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
            if t.galley.text() == "Include this attack type")));
        click(&ctx, &mut app, label_pos(&out, "Dotted"));
        assert!(app.settings.styles.items[overlays::CAMERA] == camera);
        assert!(app.settings.styles.items[overlays::MELEE] == saved.items[overlays::MELEE]);
    }
    #[test]
    fn loading_screen_identifies_the_file_and_clicking_cancel_stops_only_this_tab() {
        let ctx = egui::Context::default();
        let mut app = App::create(ctx.clone(), None, false);
        let (events, rx) = mpsc::channel();
        app.rx = rx;
        app.documents.loading = Some("recordings/test-run.cctlog".into());
        app.settings.ui.status = false;
        app.busy = true;
        assert!(app.load.begin());
        app.status = "Indexed 100000 gameplay records…".into();
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "test-run.cctlog");
        label_pos(&out, &app.status);
        label_pos(&out, "Studio finds where each tick starts so you can jump straight to it during playback.");
        click(&ctx, &mut app, label_pos(&out, "Cancel"));
        assert!(app.load.cancelled());
        assert!(!app.load.finish());
        events.send(Reply::Cancelled(ctx.clone())).unwrap();
        app.poll();
        assert!(!app.busy && !app.error && app.documents.loading.is_none());
        assert!(app.info.is_none() && app.guide.is_none() && app.artwork_notice.is_none());
    }

    #[test]
    fn opening_with_a_known_main_mismatch_offers_preview_before_any_build() {
        let (ctx, mut app) = fixture();
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("recording.cctlog");
        let (tx, jobs) = mpsc::sync_channel(4);
        app.tx = tx;
        let offer = artwork::PackPreview {
            label: "Example pack".into(), matched: 10, differing: vec!["main".into()], identity: [1; 32],
        };
        let mut info = app.info.clone().unwrap();
        Arc::make_mut(&mut info).preview_offer = Some(offer.clone());
        Arc::make_mut(&mut info).path = path.clone();
        app.info = Some(info.clone());
        app.after_file_open(&info, None);
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "Different PAK files");
        label_pos(&out, "Check game files…");
        assert!(jobs.try_recv().is_err());
        click(&ctx, &mut app, label_pos(&out, "Use pack artwork anyway"));
        assert!(matches!(jobs.try_recv(), Ok(Work::PackArt(p, Some(x))) if p == path && x == offer));
        assert!(app.artwork_notice.is_none() && app.caching_art && app.busy);
        assert!(jobs.try_recv().is_err());
    }

    #[test]
    fn multiple_mismatches_need_a_click_but_no_game_folder_to_preview() {
        let (ctx, mut app) = fixture();
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("shared.cctlog");
        std::fs::write(&path, b"original").unwrap();
        Arc::make_mut(app.info.as_mut().unwrap()).path = path.clone();
        let (tx, jobs) = mpsc::sync_channel(4);
        app.tx = tx;
        let offer = artwork::PackPreview {
            label: "Example pack".into(), matched: 9, differing: vec!["main".into(), "map".into()], identity: [8; 32],
        };
        app.documents.pending = Some(Reply::ArtworkNeeded(offer.to_string(), Some(offer.clone())));
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "Different PAK files");
        label_pos(&out, "Check PAK hashes");
        assert!(jobs.try_recv().is_err());
        click(&ctx, &mut app, label_pos(&out, "Use pack artwork anyway"));
        assert!(matches!(jobs.try_recv(), Ok(Work::PackArt(p, Some(x))) if p == path && x == offer));
        assert!(app.guide.is_none() && app.caching_art && app.busy);
        assert_eq!(std::fs::read(path).unwrap(), b"original");
    }

    #[test]
    fn cache_prompt_starts_a_single_job_only_after_confirmation() {
        let (ctx, mut app) = fixture();
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("gameplay.cctlog");
        let (tx, jobs) = mpsc::sync_channel(4);
        app.tx = tx;
        let mut info = app.info.clone().unwrap();
        Arc::make_mut(&mut info).path = path.clone();
        app.info = Some(info.clone());
        app.after_file_open(&info, None);
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        assert!(jobs.try_recv().is_err());
        click(&ctx, &mut app, label_pos(&out, "Cache artwork now"));
        assert!(app.artwork_notice.is_none() && app.guide.is_none());
        assert!(app.caching_art && app.busy);
        assert!(matches!(jobs.try_recv(), Ok(Work::PackArt(p, None)) if p == path));
        frame(&ctx, &mut app, vec![]);
        assert!(jobs.try_recv().is_err());
        assert_eq!(app.info.as_ref().unwrap().path, path);
        assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
        Arc::make_mut(&mut info).assets = Some(Arc::new(assets::Catalog::default()));
        app.after_file_open(&info, None);
        assert!(app.artwork_notice.is_none());
    }
    #[test]
    fn raw_reminder_can_be_suppressed_without_disabling_recovery() {
        let (ctx, mut app) = fixture();
        let tmp = tempfile::tempdir().unwrap();
        let mut info = app.info.clone().unwrap();
        Arc::make_mut(&mut info).path = tmp.path().join("demo.cctlog");
        app.info = Some(info.clone());
        app.after_file_open(&info,None);
        assert!(app.artwork_notice.is_some());
        frame(&ctx,&mut app,vec![]);
        let out=frame(&ctx,&mut app,vec![]);
        label_pos(&out, "Cache artwork now?");
        label_pos(&out, "Cache artwork now");
        assert!(!app.caching_art);
        click(&ctx,&mut app,label_pos(&out,"Do not ask again"));
        assert!(!app.settings.show_artwork_notice);
        let out=frame(&ctx,&mut app,vec![]);
        click(&ctx,&mut app,label_pos(&out,"Continue without artwork"));
        assert!(app.artwork_notice.is_none());
        let saved=serde_json::to_vec(&app.settings).unwrap();
        app.settings=serde_json::from_slice(&saved).unwrap();
        app.after_file_open(&info,None);
        assert!(app.artwork_notice.is_none());
        assert!(serde_json::from_str::<Settings>("{}").unwrap().show_artwork_notice);
        Arc::make_mut(&mut info).incomplete_container=true;
        app.after_file_open(&info,None);
        assert!(app.guide.is_some() && app.artwork_notice.is_none());
    }
    #[test]
    fn both_file_tools_explain_the_next_step_before_the_picker() {
        let (ctx, mut app) = fixture();
        let tmp = tempfile::tempdir().unwrap();
        let input = tmp.path().join("demo.cctlog");
        std::fs::write(&input, b"ui-only").unwrap();
        Arc::make_mut(app.info.as_mut().unwrap()).path = input.clone();
        frame(&ctx, &mut app, vec![]);
        let before = frame(&ctx, &mut app, vec![]);
        click(&ctx,&mut app,label_pos(&before,"File"));
        frame(&ctx,&mut app,vec![]);
        let menu=frame(&ctx,&mut app,vec![]);
        click(&ctx,&mut app,label_pos(&menu,"Recover log…"));
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        assert!(label_pos(&out, "Choose recording…").y < label_pos(&out, "Recover copy").y);
        click(&ctx, &mut app, label_pos(&out, "Cancel"));
        assert!(app.guide.is_none());
        frame(&ctx, &mut app, vec![]);
        let before = frame(&ctx, &mut app, vec![]);
        click(&ctx,&mut app,label_pos(&before,"File"));
        frame(&ctx,&mut app,vec![]);
        let menu=frame(&ctx,&mut app,vec![]);
        click(&ctx,&mut app,label_pos(&menu,"Auto artwork…"));
        frame(&ctx, &mut app, vec![]);
        let view = frame(&ctx, &mut app, vec![]);
        assert!(
            label_pos(&view, "Installed resource packs").y < label_pos(&view, "Load artwork from packs").y
        );
        assert!(!view.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Choose data folder…")));
        click(&ctx, &mut app, label_pos(&view, "Cancel"));
        assert!(app.guide.is_none());
        assert_eq!(app.info.as_ref().unwrap().path, input);
        assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 1);
    }
    #[test]
    fn recovered_art_prompt_is_optional_even_on_a_small_window() {
        let (ctx, mut app) = fixture();
        let tmp = tempfile::tempdir().unwrap();
        let info = Arc::make_mut(app.info.as_mut().unwrap());
        info.path = tmp.path().join("test-recovered.cctlog");
        std::fs::write(&info.path, b"ui-only").unwrap();
        info.metadata.push(serde_json::json!({"event":"recovery","summary":"Recovered through level18 · context 10 · tick 22485 · interrupted at context 10, tick 22486"}));
        app.start_artwork();
        for _ in 0..3 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800., 500.))),
                    ..Default::default()
                },
                |ui| app.render(ui),
            );
            out.textures_delta.clear();
        }
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800., 500.))),
                ..Default::default()
            },
            |ui| app.render(ui),
        );
        out.textures_delta.clear();
        assert!(label_pos(&out, "Recording recovered").y > 0.);
        let close = label_pos(&out, "Continue without artwork");
        assert!(
            close.x < 800. && close.y < 500. && close.y > 0.,
            "{close:?}"
        );
        app.guide = None;
        let out = frame(&ctx, &mut app, vec![]);
        let trigger = label_pos(&out, "Add artwork…");
        click(&ctx, &mut app, trigger);
        assert!(app.guide.is_some());
    }
    #[test]
    fn distinct_labels_for_overlapping_enemies_and_exact_values_in_table() {
        let (ctx, mut app) = fixture();
        let records = &mut app.detail.as_mut().unwrap().records;
        records[3]["properties"] = records[2]["properties"].clone();
        records[2]["properties"]["health"]["value"] = serde_json::json!(37.625);
        records[3]["properties"]["health"]["value"] = serde_json::json!(0);
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        let a = label_pos(&out, "HP 37.625 / 100");
        let b = label_pos(&out, "HP 0 / 100");
        assert!(a.distance(b) > 30.);
        click(&ctx, &mut app, a);
        assert_eq!(
            app.selected,
            Some(Identity::Tracked {
                context: 10,
                uid: 2
            })
        );
        assert!(app.sidebar == Sidebar::Inspect);
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "37.625");
        click(&ctx, &mut app, label_pos(&out, "x"));
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "x  200");
        app.tab = 1;
        let out = frame(&ctx, &mut app, vec![]);
        let first = label_pos(&out, "E3  #3");
        assert!(first.y < label_pos(&out, "P1  #1").y);
        click(&ctx, &mut app, first);
        assert_eq!(
            app.selected,
            Some(Identity::Tracked {
                context: 10,
                uid: 3
            })
        );
        app.select_context(15);
        assert!(app.selected.is_none() && app.selected_slot.is_none());
    }

    #[test]
    fn following_id_and_slot_are_independent_even_after_a_gap() {
        let (ctx, mut app) = fixture();
        app.select_actor(Some(Identity::Tracked {
            context: 10,
            uid: 2,
        }));
        let detail = app.detail.as_mut().unwrap();
        detail.tick = 2;
        detail.records[2]["uid"] = serde_json::json!(71);
        detail.records[2]["slot"] = serde_json::json!(1);
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "No sample for #2 at tick 2.");
        click(&ctx, &mut app, label_pos(&out, "Follow slot"));
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "No sample for E2 at tick 2.");
        let records = &mut app.detail.as_mut().unwrap().records;
        records[1]["slot"] = serde_json::json!(2); // P2 is a different slot.
        records[2]["slot"] = serde_json::json!(2);
        let out = frame(&ctx, &mut app, vec![]);
        assert_eq!(
            app.selected,
            Some(Identity::Tracked {
                context: 10,
                uid: 71
            })
        );
        click(&ctx, &mut app, label_pos(&out, "Follow enemy"));
        assert!(!app.settings.by_slot);
        app.detail.as_mut().unwrap().records[2]["uid"] = serde_json::json!(83);
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "No sample for #71 at tick 2.");
    }

    #[test]
    #[ignore = "Open a large local recording in the UI worker, set CT_LARGE_SESSION"]
    fn large_recording_timeline_and_worker() {
        let ctx = egui::Context::default();
        let path = PathBuf::from(std::env::var_os("CT_LARGE_SESSION").expect("CT_LARGE_SESSION"));
        let mut app = App::from_context(ctx.clone(), Some(path));
        app.settings = Settings::default();
        let ready = |app: &mut App| {
            let deadline = Instant::now() + Duration::from_secs(600);
            loop {
                let out = frame(&ctx, app, vec![]);
                assert!(!app.error && Instant::now() < deadline, "{}", app.status);
                if !app.busy
                    && let Some(d) = &app.detail
                {
                    let info = app.info.as_ref().unwrap();
                    let t = &info.ticks[app.indices[app.cursor]];
                    if (d.context, d.tick) == (app.context, t.tick) {
                        assert!(!out.shapes.is_empty());
                        return;
                    }
                }
                std::thread::sleep(Duration::from_millis(15));
            }
        };
        ready(&mut app);
        let info = app.info.clone().unwrap();
        assert!(info.ticks.len() > 2_000_000);
        let preferred = info.preferred_context();
        assert_eq!(app.context, preferred);
        let mut animated = 0;
        let mut seen = std::collections::BTreeSet::new();
        for &context in info.contexts.iter().chain(std::iter::once(&preferred)) {
            app.select_context(context);
            let n = app.indices.len();
            assert!(n > 0);
            assert_eq!(app.scenes.first().unwrap().start, 0);
            assert_eq!(app.scenes.last().unwrap().end, n);
            let mut seeks = vec![0, n - 1, n / 2, 2_000_000.min(n - 1), 0];
            if context == preferred && info.assets.is_some() {
                seeks.extend(app.scenes.iter().map(|s| (s.start + s.end - 1) / 2));
                seeks.extend([n / 2, n - 1, 0]);
            }
            for cursor in seeks {
                app.cursor = cursor;
                ready(&mut app);
                if let Some(bundle) = &info.assets {
                    let current = info.ticks[app.indices[cursor]].scene();
                    let mut check = |id: &str| {
                        let hash = &bundle.image(id).unwrap().sha256;
                        assert!(app.textures.contains_key(hash), "{current} lacks {id}");
                        seen.insert(hash.clone());
                    };
                    if let Some(scene) = bundle.manifest.scenes.iter().find(|s| s.name == current) {
                        for layer in &scene.layers {
                            check(&layer.image);
                        }
                    }
                    for actor in attributes::styled(app.detail.as_ref().unwrap(), Some(&info)) {
                        if let Some(sprite) = actor.sprite {
                            check(&sprite.image);
                        }
                        if let Some(frame) = actor.animation {
                            check(&frame.tile.sheet);
                            animated += 1;
                        }
                    }
                }
            }
            eprintln!(
                "Context {context}  {n} ticks across {} visits",
                app.scenes.len()
            );
        }
        if let Some(bundle) = &info.assets {
            eprintln!(
                "Loaded {} different textures and selected {animated} animated frames",
                seen.len()
            );
            if !bundle.manifest.animations.is_empty() {
                assert!(animated > 0);
            }
        }
    }

    #[test]
    fn slot_navigation_uses_the_preceding_occupant_in_both_directions() {
        let ctx = egui::Context::default();
        let demo =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/synthetic-slot-demo.cctlog");
        let mut app = App::from_context(ctx.clone(), Some(demo));
        app.settings = Settings::default();
        app.opening.ask_name = false; // Go straight to the scene for this navigation test.
        app.settings.hide_labels = false; // This test clicks an HP label.
        let ready = |app: &mut App, tick| {
            let deadline = Instant::now() + Duration::from_secs(15);
            loop {
                let out = frame(&ctx, app, vec![]);
                if !app.busy && app.detail.as_ref().is_some_and(|d| d.tick == tick) {
                    return out;
                }
                assert!(!app.error && Instant::now() < deadline, "{}", app.status);
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        let out = ready(&mut app, 1);
        click(&ctx, &mut app, label_pos(&out, "HP 89 / 90"));
        let out = ready(&mut app, 1);
        click(&ctx, &mut app, label_pos(&out, "Follow slot"));
        let out = ready(&mut app, 1);
        click(&ctx, &mut app, label_pos(&out, "Next ID"));
        let out = ready(&mut app, 100);
        label_pos(&out, "Compare with #17 at tick 90");
        label_pos(&out, "0 → 125");
        label_pos(&out, "= 7");
        click(&ctx, &mut app, label_pos(&out, "Only matching values"));
        let out = ready(&mut app, 100);
        label_pos(&out, "= 7");
        assert!(
            !out.shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text()=="0 → 125"))
        );
        click(&ctx, &mut app, label_pos(&out, "Only matching values"));
        app.cursor = 108;
        let out = ready(&mut app, 109);
        label_pos(&out, "0 → 113.75");
        click(&ctx, &mut app, label_pos(&out, "First tick"));
        let out = ready(&mut app, 100);
        click(&ctx, &mut app, label_pos(&out, "Next ID"));
        let out = ready(&mut app, 201);
        label_pos(&out, "7 → 0");
        click(&ctx, &mut app, label_pos(&out, "Previous ID"));
        let out = ready(&mut app, 200);
        label_pos(&out, "Compare with #17 at tick 90");
        label_pos(&out, "= 7");
        click(&ctx, &mut app, label_pos(&out, "Previous ID"));
        let out = ready(&mut app, 90);
        label_pos(&out, "HP 0 / 90");
    }

    #[test]
    fn camera_frame_contains_the_full_image_after_resizing() {
        for (w, h, expected) in [
            (1600., 900., [1600., 900.]),
            (1400., 450., [800., 450.]),
            (800., 1200., [800., 450.]),
        ] {
            let panel = Rect::from_min_size(Pos2::new(330., 175.), Vec2::new(w, h));
            let (image, span) = camera_frame(panel, [-700., 900., -800., 100.]).unwrap();
            assert_eq!(image.center(), panel.center());
            assert_eq!(image.size(), Vec2::from(expected));
            assert_eq!(f64::from(w) / span, f64::from(expected[0]) / 1600.);
        }
        assert!(camera_frame(Rect::EVERYTHING, [0., 0., 0., 0.]).is_none());
    }

    #[test]
    fn fit_camera_tracks_changes_and_releases_on_manual_zoom() {
        let (ctx, mut app) = fixture();
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label_pos(&out, "Centre on camera"));
        let out = frame(&ctx, &mut app, vec![]);
        let padded = app.span;
        click(&ctx, &mut app, label_pos(&out, "Fit camera"));
        assert!(app.fit_camera && app.follow);
        let exact = app.span;
        assert!(
            (padded / exact - 1.7).abs() < 1e-5,
            "padded {padded}, exact {exact}"
        );
        let record = &mut app.detail.as_mut().unwrap().records[0];
        record["properties"]["left"]["value"] = serde_json::json!(100.);
        record["properties"]["right"]["value"] = serde_json::json!(1796.);
        record["properties"]["bottom"]["value"] = serde_json::json!(480.);
        let out = frame(&ctx, &mut app, vec![]);
        assert_eq!(app.center, [948., 0.]);
        assert!((app.span - exact * 2.).abs() < 0.01);
        click(&ctx, &mut app, label_pos(&out, "−"));
        assert!(!app.fit_camera && app.follow);
        let zoom = app.span;
        frame(&ctx, &mut app, vec![]);
        assert_eq!(zoom, app.span);
    }

    #[test]
    fn camera_pan_and_recentre_controls() {
        let (ctx, mut app) = fixture();
        let out = frame(&ctx, &mut app, vec![]);
        assert_eq!(app.center, [0., -240.]);
        assert!(out.shapes.len() > 30);
        click(&ctx, &mut app, label_pos(&out, "Fit camera"));
        assert!(app.fit_camera);
        let p = Pos2::new(850., 400.);
        frame(
            &ctx,
            &mut app,
            vec![
                Event::PointerMoved(p),
                Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::default(),
                },
            ],
        );
        frame(
            &ctx,
            &mut app,
            vec![Event::PointerMoved(p + Vec2::new(100., 40.))],
        );
        frame(
            &ctx,
            &mut app,
            vec![Event::PointerButton {
                pos: p + Vec2::new(100., 40.),
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::default(),
            }],
        );
        assert!(!app.follow && !app.fit_camera);
        assert!(app.center[0] < 0.);
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label_pos(&out, "Centre on camera"));
        assert!(app.follow);
        assert_eq!(app.center, [0., -240.]);
    }
    #[test]
    fn camera_missing_message_and_all_inspectors_render() {
        let (ctx, mut app) = fixture();
        app.detail.as_mut().unwrap().records.remove(0);
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(
            &out,
            "Camera not recorded or invalid for this tick. Showing world positions.",
        );
        for tab in 1..=5 {
            app.tab = tab;
            app.global_requested = Some(0);
            let out = frame(&ctx, &mut app, vec![]);
            let meshes = ctx.tessellate(out.shapes, out.pixels_per_point);
            assert!(!meshes.is_empty());
        }
    }
    #[test]
    fn tick_step_button_selects_next_recorded_tick() {
        let (ctx, mut app) = fixture();
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label_pos(&out, "Next tick"));
        assert_eq!(app.cursor, 1);
        assert!(!app.playing);
    }
    fn canvas(out: &egui::FullOutput) -> Rect {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.fill == Color32::from_rgb(14, 21, 31) => Some(r.rect),
                _ => None,
            })
            .expect("world canvas")
    }
    #[test]
    fn fullscreen_toggles_keep_the_workspace_and_playback_separate() {
        use egui::Key::{Escape, F, F11, G};
        let (ctx, mut app) = fixture();
        let key = |key, repeat, pressed| Event::Key {
            key, physical_key: None, pressed, repeat, modifiers: Modifiers::NONE,
        };
        let press = |app: &mut App, k| {
            frame(&ctx, app, vec![key(k, false, true), key(k, false, false)])
        };
        let requests = |out: &egui::FullOutput| {
            out.viewport_output[&egui::ViewportId::ROOT].commands.iter().filter_map(|cmd| {
                match cmd {
                    egui::ViewportCommand::Fullscreen(value) => Some(*value),
                    _ => None,
                }
            }).collect::<Vec<_>>()
        };
        frame(&ctx, &mut app, vec![]);
        let normal = canvas(&frame(&ctx, &mut app, vec![]));
        let before = app.settings.clone();
        assert!(requests(&press(&mut app, F11)).is_empty());
        let full = press(&mut app, G);
        assert_eq!(requests(&full), vec![true]);
        label_pos(&full, "Gameplay only");
        let expanded = press(&mut app, F);
        assert!(requests(&expanded).is_empty());
        assert!(canvas(&expanded).width() > normal.width());
        assert!(canvas(&expanded).height() > normal.height());
        assert!(!expanded.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if ["Gameplay only", "File", "Next tick"].contains(&t.galley.text()))));
        assert!(requests(&press(&mut app, F)).is_empty());
        assert!(!app.fullscreen.playback() && app.fullscreen.application);
        assert_eq!(requests(&press(&mut app, G)), vec![false]);
        assert_eq!(canvas(&frame(&ctx, &mut app, vec![])), normal);
        assert!(app.settings == before);

        app.tab = 1;
        assert_eq!(requests(&frame(&ctx, &mut app, vec![key(F, false, true)])), vec![true]);
        assert_eq!(app.tab, 0);
        frame(&ctx, &mut app, vec![key(F, true, true), key(F, false, false)]);
        assert!(app.fullscreen.playback());
        assert_eq!(requests(&press(&mut app, Escape)), vec![false]);
        assert_eq!(app.tab, 1);
        assert!(!app.fullscreen.active());
        app.indices.clear();
        assert!(requests(&press(&mut app, F)).is_empty());
    }

    #[test]
    fn gameplay_only_keeps_the_canvas_and_camera_fixed() {
        let (ctx, mut app) = fixture();
        app.settings.player_inputs = true;
        app.fit_camera = true;
        app.follow = true;
        Arc::make_mut(app.info.as_mut().unwrap()).assets = Some(Arc::new(assets::Catalog::new(
            assets::Manifest {
                scenes: vec![assets::Scene {
                    name: "synthetic-camera-demo".into(),
                    world: Some(artwork::World {
                        rect: [-424., -480., 424., 0.],
                        ..Default::default()
                    }),
                    ..Default::default()
                }],
                ..Default::default()
            },
        )));
        frame(&ctx, &mut app, vec![]);
        let mut out = frame(&ctx, &mut app, vec![]);
        let original = (canvas(&out), app.center, app.span);
        label_pos(&out, "0 placements");
        for clean in [true, false] {
            click(&ctx, &mut app, label_pos(&out, "Gameplay only"));
            out = frame(&ctx, &mut app, vec![]);
            assert_eq!(app.settings.gameplay_only, clean);
            assert_eq!((canvas(&out), app.center, app.span), original);
            assert_eq!(out.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Text(t) if t.galley.text() == "0 placements")), !clean);
        }
    }
    #[test]
    fn loading_status_does_not_move_the_world_canvas() {
        let (ctx, mut app) = fixture();
        frame(&ctx, &mut app, vec![]);
        let ready = canvas(&frame(&ctx, &mut app, vec![]));
        app.busy = true;
        app.cursor = 1;
        app.status = "Working…".into();
        let pending = canvas(&frame(&ctx, &mut app, vec![]));
        assert_eq!(ready, pending);
        app.busy = false;
        app.requested = Some(1);
        app.detail.as_mut().unwrap().tick = 2;
        assert_eq!(pending, canvas(&frame(&ctx, &mut app, vec![])));
    }
    #[test]
    fn next_scene_jumps_to_visit_boundary() {
        let (ctx, mut app) = fixture();
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label_pos(&out, "Next scene"));
        assert_eq!(app.cursor, 1);
        assert!(!app.playing);
    }
    #[test]
    fn level_fit_centres_art_without_a_camera_and_never_overrides_manual_pan() {
        let (ctx, mut app) = fixture();
        let mut info = (**app.info.as_ref().unwrap()).clone();
        info.assets = Some(Arc::new(assets::Catalog::new(assets::Manifest {
            scenes: vec![assets::Scene {
                name: "synthetic-camera-demo".into(),
                layers: vec![assets::Layer {
                    rect: [100., -1000., 4100., 500.],
                    image: "test".into(),
                }],
                ..Default::default()
            }],
            ..Default::default()
        })));
        app.info = Some(Arc::new(info));
        app.detail.as_mut().unwrap().records.clear();
        frame(&ctx, &mut app, vec![]);
        assert_eq!(app.center, [2100., -250.]);
        assert!(app.span >= 4000.);
        app.follow = false;
        app.center = [381., -100.];
        let out = frame(&ctx, &mut app, vec![]);
        assert_eq!(app.center, [381., -100.]);
        click(&ctx, &mut app, label_pos(&out, "Fit level"));
        assert_eq!(app.center, [2100., -250.]);
    }
    fn browse_art(w: artwork::World) -> (egui::Context, App, egui::FullOutput) {
        let (ctx, mut app) = fixture();
        let mut info = (**app.info.as_ref().unwrap()).clone();
        info.assets = Some(Arc::new(assets::Catalog::new(assets::Manifest {
            scenes: vec![assets::Scene {
                name: "synthetic-camera-demo".into(),
                world: Some(w),
                ..Default::default()
            }],
            ..Default::default()
        })));
        app.info = Some(Arc::new(info));
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label_pos(&out, "Art library"));
        let out = frame(&ctx, &mut app, vec![]);
        assert!(label_pos(&out, "Symbols").x > 930.);
        label_pos(&out, "Placements");
        (ctx, app, out)
    }
    #[test]
    fn art_panel_keeps_the_dragged_width_after_release_and_selection() {
        let mut w = artwork::World {
            rect: [0., 0., 2., 2.],
            ..Default::default()
        };
        w.clips.insert(17, vec![vec![], vec![]]);
        let (ctx, mut app, _) = browse_art(w);
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label_pos(&out, "Sprite #17  ·  2 frames"));
        let out = frame(&ctx, &mut app, vec![]);
        let art = label_pos(&out, "Art");
        // Drag the actual library separator from its default width to 198 points.
        let start = Pos2::new(1360. - 344., 335.);
        let end = Pos2::new(1360. - 198., start.y);
        let pointer = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(&ctx, &mut app, vec![Event::PointerMoved(start)]);
        frame(&ctx, &mut app, vec![pointer(start, true)]);
        frame(&ctx, &mut app, vec![Event::PointerMoved(end)]);
        frame(&ctx, &mut app, vec![pointer(end, false)]);
        for _ in 0..4 {
            let out = frame(&ctx, &mut app, vec![]);
            let moved = label_pos(&out, "Art").x - art.x;
            assert!((moved - (end.x - start.x)).abs() < 2., "moved {moved}");
            for text in ["Symbols", "Placements", "Loop", "Reset visibility", "Hide matches", "Clear"] {
                let x = out.shapes.iter().filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == text => Some(t.visual_bounding_rect().center().x),
                    _ => None,
                }).max_by(f32::total_cmp).unwrap_or_default();
                assert!(x > end.x && x < 1360., "{text} at {x} escaped the panel");
            }
        }
        assert!((app.settings.ui.art_width - 198.).abs() < 2., "saved {}", app.settings.ui.art_width);
        app.world.sound_tab = true;
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "Sound playback");
        app.world.sound_tab = false;
        let out = frame(&ctx, &mut app, vec![]);
        assert!((label_pos(&out, "Art").x - art.x - 146.).abs() < 2.);
    }

    #[test]
    fn side_library_switches_to_sounds_and_back() {
        let (ctx,mut app,out)=browse_art(artwork::World{rect:[0.,0.,2.,2.],..Default::default()});
        let pos=out.shapes.iter().filter_map(|s|match &s.shape{
            egui::Shape::Text(t) if t.galley.text()=="Sounds"=>Some(t.visual_bounding_rect().center()),
            _=>None
        }).max_by(|a,b|a.x.total_cmp(&b.x)).unwrap();
        click(&ctx,&mut app,pos);
        let out=frame(&ctx,&mut app,vec![]);
        assert!(app.world.sound_tab);
        label_pos(&out,"Sound playback");
        click(&ctx,&mut app,label_pos(&out,"Art"));
        let out=frame(&ctx,&mut app,vec![]);
        label_pos(&out,"Symbols");
        assert_eq!(app.tab,0);
    }
    #[test]
    fn selecting_live_values_moves_the_arrow_keys_away_from_art() {
        let mut w = artwork::World { rect: [0., 0., 2., 2.], ..Default::default() };
        for id in 17..=20 {
            w.clips.insert(id, vec![vec![], vec![]]);
        }
        let (ctx, mut app, out) = browse_art(w);
        click(&ctx, &mut app, label_pos(&out, "Sprite #17  ·  2 frames"));
        app.live.mode = Some(true);
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label_pos(&out, "Compare"));
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        let header = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "E2  #2" =>
                Some(t.visual_bounding_rect().center()),
            _ => None,
        }).max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
        click(&ctx, &mut app, header);
        assert_eq!(app.selected, Some(Identity::Tracked { context: 10, uid: 2 }));
        let down = Event::Key {
            key: egui::Key::ArrowDown, physical_key: None,
            pressed: true, repeat: false, modifiers: Modifiers::NONE,
        };
        frame(&ctx, &mut app, vec![down.clone()]);
        let out = frame(&ctx, &mut app, vec![]);
        assert_eq!(app.selected, Some(Identity::Tracked { context: 10, uid: 3 }));
        label_pos(&out, "Preview #17");
        click(&ctx, &mut app, label_pos(&out, "Sprite #17  ·  2 frames"));
        frame(&ctx, &mut app, vec![down]);
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "Preview #18");
        assert_eq!(app.selected, Some(Identity::Tracked { context: 10, uid: 3 }));
    }
    #[test]
    fn arrow_navigation_is_local_to_the_selected_art_list() {
        let mut w = artwork::World {
            rect: [0., 0., 2., 2.],
            ..Default::default()
        };
        for id in 17..85 {
            w.clips.insert(id, vec![vec![], vec![]]);
        }
        let (ctx, mut app, out) = browse_art(w);
        let key = |key| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        click(&ctx, &mut app, label_pos(&out, "Sprite #17  ·  2 frames"));
        for (arrow, expect) in [
            (egui::Key::ArrowDown, 18),
            (egui::Key::ArrowUp, 17),
            (egui::Key::ArrowUp, 17),
        ] {
            frame(&ctx, &mut app, vec![key(arrow)]);
            let out = frame(&ctx, &mut app, vec![]);
            label_pos(&out, &format!("Preview #{expect}"));
        }
        frame(&ctx, &mut app, vec![key(egui::Key::ArrowDown); 40]);
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "Preview #57");
        label_pos(&out, "Sprite #57  ·  2 frames");
        assert!(!app.playing);
        assert_eq!(app.cursor, 0);
    }
    #[test]
    fn right_library_selection_never_seeks_the_recording() {
        let mut w = artwork::World {
            rect: [0., 0., 2., 2.],
            ..Default::default()
        };
        w.clips.insert(17, vec![vec![], vec![]]);
        let (ctx, mut app, out) = browse_art(w);
        let tick = app.detail.as_ref().unwrap().tick;
        click(&ctx, &mut app, label_pos(&out, "Sprite #17  ·  2 frames"));
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "Preview #17");
        click(&ctx, &mut app, label_pos(&out, "First"));
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label_pos(&out, "Next"));
        let out = frame(&ctx, &mut app, vec![]);
        label_pos(&out, "2 / 2");
        click(&ctx, &mut app, label_pos(&out, "Placements"));
        assert!(!app.playing);
        assert_eq!(app.detail.as_ref().unwrap().tick, tick);
    }
    #[test]
    #[ignore = "CT_WORLD_JSON and CT_SYMBOL_SEARCH from a local artwork recording"]
    fn inspect_local_art_preview() {
        let w: artwork::World = serde_json::from_slice(
            &std::fs::read(std::env::var_os("CT_WORLD_JSON").unwrap()).unwrap(),
        )
        .unwrap();
        let query = std::env::var("CT_SYMBOL_SEARCH").unwrap();
        let (ctx, mut app, out) = browse_art(w);
        click(&ctx, &mut app, label_pos(&out, "Search sprites and shapes"));
        let out = frame(&ctx, &mut app, vec![Event::Text(query.clone())]);
        let hit = out
            .shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape {
                    let text = t.galley.text();
                    ((text.starts_with("Sprite #") || text.starts_with("Shape #"))
                        && text.to_lowercase().contains(&query))
                    .then(|| t.visual_bounding_rect().center())
                } else {
                    None
                }
            })
            .expect("matching symbol");
        click(&ctx, &mut app, hit);
        let out = frame(&ctx, &mut app, vec![]);
        assert!(out.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Mesh(m) if m.calc_bounds().center().x>950. && m.calc_bounds().height()>1.)),"no preview texture");
    }
    #[test]
    fn large_art_fits_the_renderer_and_keeps_original_bytes() {
        let bytes = include_bytes!("../examples/art/world.png");
        let original = bytes.to_vec();
        let data = pages::decode(bytes, 8).unwrap();
        let size = data.resolution();
        assert_eq!(size[0].max(size[1]), 8);
        assert_eq!(&original, bytes);
    }
    #[test]
    fn embedded_png_decodes_and_draws_as_a_static_texture() {
        use castle_telemetry_studio::assets;
        use sha2::{Digest, Sha256};
        let (ctx, mut app) = fixture();
        let png = include_bytes!("../examples/art/player.png").to_vec();
        let hash = container::hex(&Sha256::digest(&png));
        let mut info = (**app.info.as_ref().unwrap()).clone();
        info.assets = Some(Arc::new(assets::Catalog::new(assets::Manifest {
            version: 1,
            images: vec![assets::Image {
                id: "player".into(),
                sha256: hash.clone(),
                ..Default::default()
            }],
            sprites: vec![assets::Sprite {
                animation: None,
                image: "player".into(),
                role: "player".into(),
                scene: String::new(),
                properties: BTreeMap::new(),
                size: [40., 60.],
                pivot: [0.5, 1.],
            }],
            ..Default::default()
        })));
        let image = pages::decode(&png, ctx.input(|i| i.max_texture_side)).unwrap();
        app.textures.insert(
            hash.clone(),
            ctx.load_texture(hash, image, egui::TextureOptions::LINEAR),
        );
        app.info = Some(Arc::new(info));
        let out = frame(&ctx, &mut app, vec![]);
        assert!(out.shapes.iter().any(
            |s| matches!(&s.shape,egui::Shape::Mesh(m) if m.texture_id!=egui::TextureId::Managed(0))
        ));
    }
    #[test]
    #[ignore = "Set CT_UI_SESSION for a real recording. Times CPU work, with no window or GPU."]
    fn playback_cpu_profile() {
        let path = std::env::var_os("CT_UI_SESSION").unwrap();
        let mut session = Session::open(std::path::Path::new(&path), |_| {}).unwrap();
        let (ctx, mut app) = fixture();
        app.info = Some(session.info.clone());
        app.select_context(session.preferred_context());
        let mut cache = pages::Cache::default();
        let mut samples = vec![];
        let start = std::env::var("CT_FIRST")
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(3370u64);
        let count = std::env::var("CT_COUNT")
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(240usize);
        let begin = app
            .indices
            .iter()
            .position(|&idx| session.info.ticks[idx].tick == start)
            .unwrap();
        if std::env::var_os("CT_FIT_LEVEL").is_some() {
            app.follow = false;
            app.fit = false;
            let info = &session.info;
            let scene = info.ticks[app.indices[begin]].scene();
            let [x1, y1, x2, y2] = info
                .assets
                .as_ref()
                .unwrap()
                .manifest
                .scenes
                .iter()
                .find(|s| s.name == scene)
                .unwrap()
                .world
                .as_ref()
                .unwrap()
                .rect;
            app.center = [(x1 + x2) * 0.5, (y1 + y2) * 0.5];
            // Leave enough vertical room for the complete level in a 1360 x 860 test window.
            app.span = (x2 - x1).max((y2 - y1) * 2.5) * 1.06;
            println!("Full level · {scene} · span {}", app.span);
        }
        app.fit_camera = std::env::var_os("CT_FIT_CAMERA").is_some();
        for cursor in begin..(begin + count).min(app.indices.len()) {
            let idx = app.indices[cursor];
            let clock = Instant::now();
            let d = session.detail(idx).unwrap();
            let at = clock.elapsed();
            app.textures = cache.for_tick(&ctx, &mut session, idx, &d).unwrap();
            let decoded = clock.elapsed();
            app.requested = Some(idx);
            app.cursor = cursor;
            app.detail = Some(d);
            let mut output = frame(&ctx, &mut app, vec![]);
            let drawn = clock.elapsed();
            let _ = ctx.tessellate(std::mem::take(&mut output.shapes), output.pixels_per_point);
            let end = clock.elapsed();
            let task = [at, decoded - at, drawn - decoded, end - drawn, end]
                .map(|d| d.as_secs_f64() * 1000.);
            samples.push(task);
            if end > Duration::from_secs_f64(1. / 30.) {
                println!("slow tick {}  {:.2?}", session.info.ticks[idx].tick, task);
            }
        }
        let n = samples.len();
        println!(
            "{n} samples, {} over 33.33 ms, including cold start",
            samples.iter().filter(|s| s[4] > 1000. / 30.).count()
        );
        for (i, name) in ["detail", "textures", "draw", "tessellate", "total"]
            .iter()
            .enumerate()
        {
            let mut v = samples.iter().map(|s| s[i]).collect::<Vec<_>>();
            v.sort_by(f64::total_cmp);
            println!(
                "{name} ms    mean {:.2}    p50 {:.2}    p95 {:.2}    max {:.2}",
                v.iter().sum::<f64>() / n as f64,
                v[n / 2],
                v[n * 95 / 100],
                v[n - 1]
            );
        }
    }

    #[test]
    #[ignore = "Exports native UI meshes for local software rendering; set CT_UI_DUMP_DIR"]
    fn export_ui_meshes() {
        let dir = PathBuf::from(std::env::var("CT_UI_DUMP_DIR").expect("CT_UI_DUMP_DIR"));
        std::fs::create_dir_all(&dir).unwrap();
        let (ctx, mut app) = fixture();
        if let Ok(path) = std::env::var("CT_UI_SESSION") {
            app.settings=Settings::default();
            let mut session = Session::open(std::path::Path::new(&path), |_| {}).unwrap();
            let context = std::env::var("CT_UI_CONTEXT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or_else(|| session.preferred_context());
            app.info = Some(game_font::on_open(&ctx, &mut session));
            app.select_context(context);
            if let Ok(tick) = std::env::var("CT_UI_TICK") {
                let tick = tick.parse::<u64>().unwrap();
                app.cursor = app
                    .indices
                    .iter()
                    .position(|i| session.info.ticks[*i].tick == tick)
                    .unwrap();
            }
            app.fit_camera = std::env::var_os("CT_UI_FIT_CAMERA").is_some();
            app.world.map_preview = std::env::var_os("CT_UI_MAP_ART").is_some();
            app.settings.screen_shake = std::env::var_os("CT_UI_SHAKE").is_some();
            if std::env::var_os("CT_UI_NO_GUIDES").is_some() {
                app.settings.waypoints = false;
                app.settings.geometry = false;
            }
            if std::env::var_os("CT_UI_SELECTION").is_some() {
                app.selection = Some(app.current_scene_range());
            }
            if let Some(&index) = app.indices.get(app.cursor) {
                app.requested = Some(index);
                let d = session.detail(index).unwrap();
                app.textures = pages::Cache::default()
                    .for_tick(&ctx, &mut session, index, &d)
                    .unwrap();
                app.detail = Some(d);
                if let Ok(text) = std::env::var("CT_UI_SEARCH") {
                    app.attribute_search = text;
                }
                if std::env::var_os("CT_UI_INPUTS").is_some() {
                    app.tab = 6;
                }
                if std::env::var_os("CT_UI_AI").is_some() {
                    app.settings.attributes.extend([
                        Field::Property("priority".into()),
                        Field::Record("ai_role".into()),
                        Field::Record("prey_target".into()),
                    ]);
                }
                if std::env::var_os("CT_UI_TABLE").is_some() {
                    app.tab = 1;
                    app.all_columns = true;
                }
                if let Ok(target) = std::env::var("CT_UI_ACTOR") {
                    let id = actors(app.detail.as_ref().unwrap())
                        .into_iter()
                        .find(|a| {
                            a.role()
                                == if target.starts_with('p') {
                                    "player"
                                } else {
                                    "enemy"
                                }
                                && a.record["slot"]
                                    == target.trim_start_matches('p').parse::<u64>().unwrap()
                        })
                        .unwrap()
                        .id;
                    app.select_actor(Some(id));
                    if std::env::var_os("CT_UI_SLOT").is_some() {
                        app.settings.by_slot = true;
                        let slot = app.selected_slot.unwrap();
                        let tick = app.detail.as_ref().unwrap().tick;
                        if let Identity::Tracked { uid, .. } = id
                            && let Some(prior) =
                                session.info.slots.neighbors(slot, tick, Some(uid)).previous
                        {
                            let reference = session.slot_sample(slot, prior).unwrap();
                            app.reference = Some((slot, prior, Arc::new(reference)));
                        }
                    }
                }
            }
            if let Ok(key)=std::env::var("CT_UI_ANALYSIS"){app.open_analysis(&key);}
            app.status = format!("{} indexed ticks", session.info.ticks.len());
        }
        if std::env::var_os("CT_UI_HOME").is_some(){
            app=App::from_context(ctx.clone(),None);
        }
        if std::env::var_os("CT_UI_UPDATES").is_some(){app.updates.preview()}
        app.capture_open=std::env::var_os("CT_UI_CAPTURE").is_some();
        if std::env::var_os("CT_UI_RECORDER").is_some(){app.recorder.launch(None);}
        let width=std::env::var("CT_UI_WIDTH").ok().and_then(|v|v.parse::<usize>().ok()).unwrap_or(1360);
        let height=std::env::var("CT_UI_HEIGHT").ok().and_then(|v|v.parse::<usize>().ok()).unwrap_or(860);
        let menu=std::env::var("CT_UI_MENU").ok();
        let mut target=None;
        let mut textures = vec![];
        let passes=if menu.is_some()||std::env::var_os("CT_UI_ANALYSIS").is_some(){8}else{4};
        for pass in 0..passes {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width as f32, height as f32))),
                    events:if let Some(pos)=target{
                        if matches!(pass,2|3){vec![Event::PointerMoved(pos),Event::PointerButton{pos,button:PointerButton::Primary,pressed:pass==2,modifiers:Modifiers::NONE}]}else{vec![]}
                    }else{vec![]},
                    time: if passes>3{Some(pass as f64*0.12)}else{None},
                    ..Default::default()
                },
                |ui| app.render(ui),
            );
            if pass==1 && let Some(m)=&menu {target=Some(label_pos(&out,m))}
            for (id, deltas) in &out.textures_delta.set {
                for (n, delta) in deltas.iter().enumerate() {
                    let egui::epaint::ImageData::Color(image) = &delta.image;
                    let name = format!("texture-{pass}-{id:?}-{n}.rgba");
                    std::fs::write(
                        dir.join(&name),
                        image
                            .pixels()
                            .iter()
                            .flat_map(|p| p.to_array())
                            .collect::<Vec<_>>(),
                    )
                    .unwrap();
                    textures.push(serde_json::json!({"id":format!("{id:?}"),"size":image.resolution(),"pos":delta.pos,"file":name}));
                }
            }
            out.textures_delta.clear();
            if pass + 1 == passes {
                let primitives = ctx.tessellate(out.shapes, out.pixels_per_point);
                let meshes=primitives.into_iter().filter_map(|p|if let egui::epaint::Primitive::Mesh(m)=p.primitive {Some(serde_json::json!({"clip":[p.clip_rect.min.x,p.clip_rect.min.y,p.clip_rect.max.x,p.clip_rect.max.y],"texture":format!("{:?}",m.texture_id),"indices":m.indices,"vertices":m.vertices.iter().map(|v|serde_json::json!([v.pos.x,v.pos.y,v.uv.x,v.uv.y,v.color.to_array()])).collect::<Vec<_>>()}))}else{None}).collect::<Vec<_>>();
                std::fs::write(dir.join("meshes.json"),serde_json::to_vec(&serde_json::json!({"width":width,"height":height,"textures":textures,"meshes":meshes})).unwrap()).unwrap();
            }
        }
    }
}
