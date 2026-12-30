use super::tree::{Node, Tree};
use super::*;
use artwork::World;
#[path = "actor_matrices.rs"]
mod actor_matrices;
#[path = "render_audit.rs"]
pub(crate) mod audit;
#[path = "library.rs"]
mod library;
#[path = "ownership.rs"]
mod ownership;
#[path = "world_hazards.rs"]
mod world_hazards;
#[path = "screens.rs"]
mod screens;
#[path = "item_wheel.rs"]
mod item_wheel;
#[path = "name_tags.rs"]
mod name_tags;
pub(super) use ownership::prominent;
use ownership::{ActorKey, Plan, name};
type Key = (u16, u16, usize);
// Movie slots are stable within one recording. Scene-local art uses
// slot zero, so qualify those tiles with a separate per-scene index.
type CachedKey = (Key, Vec<artwork::MaskGroup>, [u64; 6], (usize, usize));

// Only a recorded allocation and depth together identify a display branch.
// Keep every entity in the ownership plan so hiding a type cannot turn its
// display list into scenery. A second owner makes the match ambiguous.
#[derive(Clone, Default)]
pub(super) struct HiddenActors(Option<Arc<[ActorKey]>>);
impl HiddenActors {
    pub(super) fn from_samples(samples: &[Actor<'_>], settings: &Settings) -> Self {
        // In the common case all actors are enabled. Avoid building any
        // collection or resolving display keys until there is an exclusion.
        let mut hidden = BTreeMap::new();
        for (i, actor) in samples.iter().enumerate() {
            if !settings.render_actor(*actor)
                && let Some(key) = ownership::actor_key(actor.record)
            {
                hidden.insert(key, i);
            }
        }
        if hidden.is_empty() {
            return Self::default();
        }
        for (i, actor) in samples.iter().enumerate() {
            if let Some(key) = ownership::actor_key(actor.record)
                && hidden.get(&key).is_some_and(|&other| i != other)
            {
                hidden.remove(&key);
            }
        }
        Self(Some(hidden.into_keys().collect()))
    }

    fn contains(&self, key: ActorKey) -> bool {
        self.0
            .as_ref()
            .is_some_and(|keys| keys.binary_search(&key).is_ok())
    }
}

#[derive(Default)]
pub(super) struct Rendered {
    pub layers: Vec<Layer>,
    pub map_bounds: Option<[f64; 4]>,
    pub paper: Option<Color32>,
    actors: BTreeMap<ActorKey, Vec<Layer>>,
    fallback_positions: BTreeMap<ActorKey, (f64, f64)>,
    transparent: BTreeSet<ActorKey>,
    hidden_actors: HiddenActors,
    pub captions: Vec<screens::Caption>,
}

// Descendants of one game object share its world depth. Their original
// preorder indices determine which child covers which, including text.
pub(super) enum Paint<'a> {
    Art(&'a Layer),
    Text(&'a screens::Caption),
}
impl<'a> Paint<'a> {
    pub(super) fn depth(&self) -> i64 {
        match self {
            Self::Art(layer) => layer.depth,
            Self::Text(line) => line.order,
        }
    }

    pub(super) fn draw(&self, p: &egui::Painter, view: &impl Fn(f64, f64) -> Pos2) {
        match self {
            Self::Art(layer) => layer.draw(p, view),
            Self::Text(line) => line.draw(p, view),
        }
    }
}

fn interleave<'a>(
    layers: &'a [Layer],
    captions: &'a [screens::Caption],
) -> impl Iterator<Item = Paint<'a>> {
    let mut art = layers.iter().peekable();
    let mut text = captions.iter().peekable();
    std::iter::from_fn(move || {
        if let Some(line) = text.peek()
            && art.peek().is_none_or(|layer| {
                (line.order, line.placement) < (layer.depth, layer.placement)
            })
        {
            return text.next().map(Paint::Text);
        }
        art.next().map(Paint::Art)
    })
}

impl Rendered {
    pub(super) fn with_hidden(hidden: &HiddenActors) -> Self {
        Self {
            hidden_actors: hidden.clone(),
            ..Default::default()
        }
    }

    pub fn transparent(&self, v: &Value) -> bool {
        !self.transparent.is_empty()
            && ownership::actor_key(v).is_some_and(|k| self.transparent.contains(&k))
    }
    pub(super) fn display_position(&self, v: &Value) -> Option<(f64, f64)> {
        session::display_position(v)
            .or_else(|| self.fallback_positions.get(&ownership::actor_key(v)?).copied())
    }
    pub fn actor(&self, v: &Value) -> Option<&[Layer]> {
        self.actors
            .get(&ownership::actor_key(v)?)
            .map(Vec::as_slice)
    }

    pub(super) fn world_paint(&self) -> impl Iterator<Item = Paint<'_>> {
        let n = self.captions.partition_point(|line| line.owner.is_none());
        interleave(&self.layers, &self.captions[..n])
    }

    pub(super) fn actor_paint<'a>(
        &'a self,
        record: &Value,
        parts: &'a [Layer],
    ) -> impl Iterator<Item = Paint<'a>> {
        let mut lines = &self.captions[..0];
        if self.captions.last().is_some_and(|line| line.owner.is_some())
            && let Some(owner) = ownership::actor_key(record)
        {
            let start = self.captions.partition_point(|line| line.owner < Some(owner));
            let end = self.captions.partition_point(|line| line.owner <= Some(owner));
            lines = &self.captions[start..end];
        }
        interleave(parts, lines)
    }
}
struct Sample {
    at: (u32, u64),
    tree: Tree,
    legacy: bool,
    plan: Plan,
    status: &'static str,
}
#[derive(Clone)]
struct Tile {
    alpha: Arc<[u8]>,
    image: egui::TextureHandle,
    rect: [f64; 4],
    cost: usize,
}
// A fully clipped leaf is evidence of a blank frame, even on a cache hit.
// Only a failed draw should make an actor movie incomplete.
#[derive(Clone)]
enum TilePaint {
    Visible(Tile),
    Clipped,
    Failed,
}
// An animation can introduce a new masked texture every tick. A second
// chance keeps frequently used scenery resident at the same memory budget.
struct Resident {
    tile: TilePaint,
    reused: bool,
}

// MAIN and a loaded sky can reuse the same numeric IDs as the level.
// Keep their controls independent while sharing the renderer's tile budget.
#[derive(Default)]
struct MovieLibrary {
    stem: String,
    slot: usize,
    base: usize,
    sample: Option<Arc<Sample>>,
    library: library::Library,
    hidden: BTreeSet<u64>,
    blocked: BTreeSet<u16>,
}

#[derive(Default)]
pub(super) struct Browser {
    legacy_player_matrices: bool,
    audit: Option<audit::Trace>,
    pending: Option<((u32, u64), Result<Option<Tree>, &'static str>)>,
    dictionary: usize,
    scene_ids: BTreeMap<String, usize>,
    scene_id: usize,
    scene: String,
    overlays: Option<Overlays>,
    pub(super) map_preview: bool,
    pub(super) open: bool,
    pub(super) sound_tab: bool,
    pub(super) hud_tab: bool,
    sky_selected: bool,
    hud: MovieLibrary,
    wheels: item_wheel::Wheels,
    name_tags: name_tags::NameTags,
    pause: MovieLibrary,
    pause_selected: bool,
    screen_sample: Option<((u32, u64), Option<Arc<Tree>>)>,
    // A paused game keeps drawing its frozen HUD underneath the menu.
    pause_screen_sample: Option<((u32, u64), Option<Arc<Tree>>)>,
    sky: MovieLibrary,
    library: library::Library,
    sample: Option<Arc<Sample>>,
    hidden: BTreeSet<u64>,
    blocked: BTreeSet<u16>,
    used: usize,
    cache: BTreeMap<CachedKey, Resident>,
    queue: std::collections::VecDeque<CachedKey>,
}
// Pass measured RGB through the four mesh vertices. This lets two actors
// share the same raster and avoids producing new textures on every fade.
fn modulation(node: &Node) -> Color32 {
    let [r, g, b, _] = node.live_colour.unwrap_or([255.; 4]);
    Color32::from_rgb(r.round() as u8, g.round() as u8, b.round() as u8)
}
pub(super) struct Layer {
    rgb: Color32,
    pick: Option<usize>,
    placement: usize,
    pub(super) reserve: bool,
    pub depth: i64,
    tile: Tile,
    matrix: [f64; 6],
    opacity: f32,
}
impl Layer {
    pub(super) fn clicked(
        &self,
        pos: Pos2,
        transform: &impl Fn(f64, f64) -> Pos2,
    ) -> Option<usize> {
        let id = self.pick?;
        self.hit(pos, transform).then_some(id)
    }
    fn hit(&self, pos: Pos2, transform: &impl Fn(f64, f64) -> Pos2) -> bool {
        let [o, x, _, y] = self.corners(transform);
        let (a, b, q) = (x - o, y - o, pos - o);
        let cross = |u: Vec2, v: Vec2| u.x * v.y - u.y * v.x;
        let d = cross(a, b);
        if d.abs() < 0.0001 {
            return false;
        }
        let (u, v) = (cross(q, b) / d, cross(a, q) / d);
        if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
            return false;
        }
        let [w, h] = self.tile.image.resolution();
        let i = (v * h as f32) as usize * w + (u * w as f32) as usize;
        self.tile.alpha.get(i).is_some_and(|&a| f32::from(a) * self.opacity > 8.)
    }
    fn corners(&self, transform: &impl Fn(f64, f64) -> Pos2) -> [Pos2; 4] {
        let [l, t, r, b] = self.tile.rect;
        let [a, k, c, d, x, y] = self.matrix;
        [(l, t), (r, t), (r, b), (l, b)]
            .map(|(u, v)| transform(x + a * u + c * v, y + k * u + d * v))
    }
    pub(super) fn bounds(&self, transform: &impl Fn(f64, f64) -> Pos2) -> Rect {
        Rect::from_points(&self.corners(transform))
    }
    pub(super) fn draw(&self, p: &egui::Painter, transform: &impl Fn(f64, f64) -> Pos2) {
        let points = self.corners(transform);
        if points.iter().any(|v| !v.is_finite())
            || !Rect::from_points(&points).intersects(p.clip_rect())
        {
            return;
        }
        let mut mesh = egui::Mesh::with_texture(self.tile.image.id());
        for (pos, (s, t)) in points
            .into_iter()
            .zip([(0., 0.), (1., 0.), (1., 1.), (0., 1.)])
        {
            mesh.vertices.push(egui::epaint::Vertex {
                pos,
                uv: Pos2::new(s, t),
                color: self.rgb.linear_multiply(self.opacity),
            });
        }
        mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
        p.add(mesh);
    }
}

// Editor artwork belongs to the level's second game frame. Cache a symbol
// once per colour, then place each copy at its authored depth and transform.
#[derive(Default)]
struct Overlays {
    blocked: BTreeSet<u16>,
    drawn: Vec<(artwork::GuideKind, Option<i32>, Layer)>,
    lines: BTreeSet<usize>,
    points: BTreeSet<String>,
}
impl Overlays {
    fn build(ctx: &egui::Context, w: &World, lines: &[assets::Line], blocked: &BTreeSet<u16>) -> Self {
        let mut cache = BTreeMap::new();
        // Geometry and authored guide sprites both use frame-2 traversal
        // order and paths. A repeated instance name need not mean the same
        // n_type. Match each occurrence once, not by a shared texture ID.
        let mut by_path = BTreeMap::<&str, Vec<usize>>::new();
        for (index, line) in lines.iter().enumerate().rev() {
            by_path.entry(line.label.as_str()).or_default().push(index);
        }
        let mut result = Self {
            blocked: blocked.clone(),
            ..Self::default()
        };
        for guide in w.guides() {
            let line = if guide.kind == artwork::GuideKind::Bsp {
                by_path.get_mut(guide.label.as_str()).and_then(Vec::pop)
            } else {
                None
            };
            let key = guide.key();
            let tile = cache.entry(key).or_insert_with(|| {
                let pic = w.guide_art(&guide, blocked).ok()?;
                let pixels = egui::ColorImage::from_rgba_premultiplied(pic.size, &pic.rgba);
                Some(Tile {
                    alpha: pic.rgba.as_chunks::<4>().0.iter().map(|p| p[3]).collect(),
                    cost: pic.rgba.len() + pic.rgba.len() / 4,
                    image: ctx.load_texture(
                        format!("frame2-{}", guide.id),
                        pixels,
                        egui::TextureOptions::LINEAR,
                    ),
                    rect: pic.rect,
                })
            });
            if tile.is_some() || blocked.contains(&guide.id) || !blocked.is_empty() {
                match guide.kind {
                    artwork::GuideKind::Bsp => {
                        if let Some(index) = line {
                            result.lines.insert(index);
                        }
                    }
                    artwork::GuideKind::Waypoint => {
                        result.points.insert(guide.label);
                    }
                    _ => {}
                }
            }
            if let Some(tile) = tile {
                result.drawn.push((
                    guide.kind,
                    line.map(|index| lines[index].kind),
                    Layer {
                        rgb: Color32::WHITE,
                        pick: None,
                        placement: 0,
                        reserve: false,
                        depth: 0,
                        opacity: 1.,
                        matrix: guide.matrix,
                        tile: tile.clone(),
                    },
                ));
            }
        }
        result
    }
}

impl Browser {
    pub(super) fn clear_tiles(&mut self) {
        self.cache.clear();
        self.queue.clear();
        self.used = 0;
        self.scene_ids.clear();
        self.scene_id = 0;
        self.sample = None;
        self.pending = None;
    }

    fn movie_key(&self) -> (usize, usize) {
        if self.dictionary == 0 { (0, self.scene_id) } else { (self.dictionary, 0) }
    }

    // A new movie invalidates the scene-local symbol and placement IDs.
    // Keep the user's choice of side panel and tab across that transition.
    fn enter_scene(&mut self, name: &str) {
        if self.scene != name {
            // Keep the bounded texture cache warm across loading screens.
            // Preserve both eviction order and cost, without reusing the
            // previous scene's placements, selections or visibility rules.
            let next = self.scene_ids.len() + 1;
            let scene_id = *self.scene_ids.entry(name.to_owned()).or_insert(next);
            *self = Self {
                scene: name.to_owned(),
                scene_id,
                scene_ids: std::mem::take(&mut self.scene_ids),
                used: self.used,
                cache: std::mem::take(&mut self.cache),
                queue: std::mem::take(&mut self.queue),
                audit: self.audit.take(),
                open: self.open,
                sound_tab: self.sound_tab,
                hud_tab: self.hud_tab,
                hud: std::mem::take(&mut self.hud),
                wheels: std::mem::take(&mut self.wheels),
                name_tags: std::mem::take(&mut self.name_tags),
                pause: std::mem::take(&mut self.pause),
                pause_selected: self.pause_selected,
                map_preview: self.map_preview,
                ..Self::default()
            };
        }
    }

    pub(super) fn guides(
        &mut self,
        p: &egui::Painter,
        transform: &impl Fn(f64, f64) -> Pos2,
        scene: &assets::Scene,
        s: &Settings,
    ) {
        if !s.geometry && !s.waypoints && !s.frame2_other {
            return;
        }
        self.enter_scene(&scene.name);
        if let Some(w) = &scene.world
            && self
                .overlays
                .as_ref()
                .is_none_or(|o| o.blocked != self.blocked)
        {
            self.overlays = Some(Overlays::build(p.ctx(), w, &scene.lines, &self.blocked));
        }
        if let Some(overlays) = &self.overlays {
            for (k, kind, l) in &overlays.drawn {
                let enabled = match k {
                    artwork::GuideKind::Bsp => s.geometry &&
                        kind.is_none_or(|kind| s.styles.bsp_style(kind).is_none()),
                    artwork::GuideKind::Waypoint => s.waypoints && !s.styles.custom[1],
                    artwork::GuideKind::Other => s.frame2_other,
                };
                if enabled {
                    l.draw(p, transform);
                }
            }
        }
        // Line-only imports and old logs without the Castle bitmap table.
        if s.geometry {
            for (index, l) in scene.lines.iter().enumerate() {
                if let Some(style) = s.styles.bsp_style(l.kind) {
                    let [a, b] = [l.a, l.b].map(|[x, y]| transform(x, y));
                    style.segment(p, a, b);
                    continue;
                }
                if self
                    .overlays
                    .as_ref()
                    .is_some_and(|o| o.lines.contains(&index))
                {
                    continue;
                }
                let ends = [l.a, l.b].map(|[x, y]| transform(x, y));
                if Rect::from_points(&ends)
                    .expand(2.)
                    .intersects(p.clip_rect())
                {
                    p.line_segment(ends, Stroke::new(3., Color32::from_rgb(227, 36, 36)));
                    p.line_segment(ends, Stroke::new(1., Color32::BLACK));
                }
            }
        }
        if s.waypoints {
            for wp in &scene.points {
                if s.styles.custom[1] {
                    let pt = transform(wp.xy[0], wp.xy[1]);
                    if p.clip_rect().contains(pt) {
                        s.styles.items[overlays::WAYPOINT].marker(p, pt, 5.);
                    }
                    continue;
                }
                if self
                    .overlays
                    .as_ref()
                    .is_some_and(|o| o.points.contains(&wp.label))
                {
                    continue;
                }
                let at = transform(wp.xy[0], wp.xy[1]);
                if p.clip_rect().contains(at) {
                    p.circle_stroke(at, 4., Stroke::new(1.5, Color32::LIGHT_GREEN));
                }
            }
        }
    }
    #[cfg(test)]
    pub(super) fn overlay_ids(&self, kind: artwork::GuideKind) -> BTreeSet<egui::TextureId> {
        self.overlays
            .iter()
            .flat_map(|o| o.drawn.iter())
            .filter(|(k, _, _)| *k == kind)
            .map(|(_, _, l)| l.tile.image.id())
            .collect()
    }
}

// Tree::read has already converted the loader matrix to map space.
// Use the measured stage rectangle only when the loader and matching
// map anchor were both recorded and the transform preserves its axes.
fn map_viewport(tree: &Tree, id: u16, records: &[Value]) -> Option<[f64; 4]> {
    if tree.world_only
        || !tree
            .nodes
            .iter()
            .any(|n| n.game && n.symbol == id && n.parent == Some(0))
    {
        return None;
    }
    let camera = records.iter().find(|v| v["event"] == "camera_state")?;
    stage_viewport(tree, camera)
}

fn stage_viewport(tree: &Tree, record: &Value) -> Option<[f64; 4]> {
    let [a, b, c, d, x, y] = tree.nodes.first()?.matrix;
    if b.abs() > 1e-5 || c.abs() > 1e-5 || a <= 0. || d <= 0. {
        return None;
    }
    let width = session::property(record, "GAME_WIDTH")?;
    let height = session::property(record, "GAME_HEIGHT")?;
    let bounds = [x, x + a * width, y, y + d * height];
    (width > 0. && height > 0. && bounds.iter().all(|v| v.is_finite() && v.abs() <= 1e9))
        .then_some(bounds)
}

// Loading can begin while the outgoing level and its effects are still on
// stage. Flag 4 alone means the scene is no longer marked loaded. Recover a
// viewport only when this tick's visible game transform confirms every edge.
// Raw camera validity and the timing of the next scene remain unchanged.
fn transition_viewport(tree: &Tree, world: Option<&World>, records: &[Value]) -> Option<[f64; 4]> {
    let camera = records.iter().find(|r| r["event"] == "camera_state")?;
    if tree.world_only || camera["flags"] != 4 || camera["frame_valid"] != false
        || !records.iter().any(|r| r["event"] == "tick_end" && capture_details::loading(r))
    {
        return None;
    }
    let anchor = tree.nodes.iter().position(|n| n.game && n.visible)?;
    // Map anchors are direct children of the loader and have their own viewport.
    if tree.nodes[anchor].level < 2
        || world.is_some_and(|w| w.map_id().is_some() || !anchor_matches(w, tree, anchor))
    {
        return None;
    }
    let bounds = stage_viewport(tree, camera)?;
    for (edge, projected) in ["left", "right", "top", "bottom"].into_iter().zip(bounds) {
        if (session::property(camera, edge)? - projected).abs() > 0.05 {
            return None;
        }
    }
    Some(bounds)
}

fn allowed(tree: &Tree, hidden: &BTreeSet<u64>, blocked: &BTreeSet<u16>) -> Vec<bool> {
    let mut state = Vec::with_capacity(tree.nodes.len());
    for n in &tree.nodes {
        state.push(
            n.visible
                && !hidden.contains(&n.key)
                && !blocked.contains(&n.symbol)
                && n.parent.is_none_or(|p| state[p]),
        );
    }
    state
}
// Legacy direct slots are bound only to a unique reported instance. Reject
// missing inner counters. A symbol preview is never a fallback playhead.
fn legacy(w: &World, d: &Detail) -> Tree {
    let mut by_name = BTreeMap::<&str, Vec<usize>>::new();
    for (i, p) in w.items.iter().enumerate() {
        if !p.name.is_empty() {
            by_name.entry(&p.name).or_default().push(i);
        }
    }
    let mut rows = BTreeMap::new();
    let mut duplicate = BTreeSet::new();
    for v in d
        .records
        .iter()
        .filter(|v| v["event"] == "scenery")
        .filter_map(|v| v["items"].as_array())
        .flatten()
    {
        let (Some(name), Some(depth), Some(x), Some(y), Some(frame), Some(total), Some(vis)) = (
            v[0].as_str(),
            v[1].as_i64().and_then(|n| i32::try_from(n).ok()),
            v[2].as_f64(),
            v[3].as_f64(),
            v[4].as_u64().and_then(|n| u16::try_from(n).ok()),
            v[5].as_u64().and_then(|n| u16::try_from(n).ok()),
            v[6].as_u64(),
        ) else {
            continue;
        };
        let Some(indices) = by_name.get(name) else {
            continue;
        };
        let mut valid = indices.iter().copied().filter(|i| {
            let p = &w.items[*i];
            w.frames(p.id) == total as usize
                && (indices.len() == 1 || i32::from(p.depth) - 16384 == depth)
        });
        let Some(i) = valid.next() else { continue };
        if valid.next().is_some()
            || x.abs() > 1e8
            || y.abs() > 1e8
            || frame == 0
            || frame > total
            || vis > 1
        {
            continue;
        }
        let item = &w.items[i];
        let id = item.id;
        if !w.clips.contains_key(&id) {
            continue;
        }
        let mut matrix = item.coefficients();
        matrix[4] = x;
        matrix[5] = y;
        if rows
            .insert(
                i,
                Node {
                    live_colour: None,
                    colour_sampled: false,
                    parent: None,
                    symbol: id,
                    life: 0,
                    depth,
                    frame,
                    total,
                    clip: true,
                    own_visible: vis == 1,
                    visible: vis == 1,
                    game: false,
                    matrix,
                    order: i64::from(depth),
                    key: i as u64,
                    level: 0,
                },
            )
            .is_some()
        {
            duplicate.insert(i);
        }
    }
    for i in duplicate {
        rows.remove(&i);
    }
    Tree {
        nodes: rows.into_values().collect(),
        world_only: true,
    }
}
// Tile preparation precedes the toolbar and camera controls. Reserve the
// entire remaining panel height and a border for nearby objects. On a view
// change fall back to normal drawing, so no previous camera is ever used.
#[derive(Clone, Copy)]
pub(super) struct ViewArea([f64; 4]);
impl ViewArea {
    pub(super) fn current(ui: &egui::Ui, centre: [f64; 2], span: f64) -> Option<Self> {
        if !centre.iter().all(|v| v.is_finite()) || !(span > 0. && span.is_finite()) {
            return None;
        }
        let changing = ui.input(|i| {
            i.pointer.any_down()
                || i.pointer.any_released()
                || i.smooth_scroll_delta != Vec2::ZERO
                || i.key_pressed(egui::Key::Space)
                || i.key_pressed(egui::Key::Enter)
        });
        if changing {
            return None;
        }
        let area = ui.available_size().max(Vec2::splat(20.));
        let unit = span / f64::from(area.x);
        let dx = span * 0.5 + 96. * unit;
        let dy = (f64::from(area.y) * 0.5 + 96.) * unit;
        Some(Self([
            centre[0] - dx,
            centre[1] - dy,
            centre[0] + dx,
            centre[1] + dy,
        ]))
    }

    pub(super) fn camera(ui: &egui::Ui, [l, r, t, b]: [f64; 4]) -> Option<Self> {
        // Unlike an ordinary zoom, this view clips to the camera even if the
        // panel is wider. Re-evaluate against this tick's bounds on every draw.
        if !(l < r && t < b) {
            return None;
        }
        let area = Self::current(ui, [(l + r) * 0.5, (t + b) * 0.5], r - l)?;
        let guard = (l - area.0[0]).max((b - t) * 0.25);
        Some(Self([l - guard, t - guard, r + guard, b + guard]))
    }

    fn excludes(self, bounds: [f64; 4], matrix: [f64; 6]) -> bool {
        let [l, t, r, b] = self.0;
        let [x0, y0, x1, y1] = bounds;
        if !(x0 < x1 && y0 < y1) || !bounds.iter().chain(&matrix).all(|v| v.is_finite()) {
            return false;
        }
        // Transform the full local rectangle, including reflected or rotated edges.
        let [a, k, c, d, x, y] = matrix;
        let x0 = x0 - 3.;
        let x1 = x1 + 3.;
        let y0 = y0 - 3.;
        let y1 = y1 + 3.;
        x + (a * x0).max(a * x1) + (c * y0).max(c * y1) < l
            || x + (a * x0).min(a * x1) + (c * y0).min(c * y1) > r
            || y + (k * x0).max(k * x1) + (d * y0).max(d * y1) < t
            || y + (k * x0).min(k * x1) + (d * y0).min(d * y1) > b
    }
}
// Each stencil is a union of parts. Nested stencils intersect. Matrices
// are already in the leaf's coordinate system (game units, not twips).
// Treat invalid or unknown geometry as potentially visible. A small guard
// band retains the renderer's normal edge coverage at mask boundaries.
fn outside_masks(w: &World, leaf: u16, groups: &[artwork::MaskGroup]) -> bool {
    let Some([l, t, r, b]) = w.bounds_for_leaf(leaf) else {
        return false;
    };
    if !(l < r && t < b && [l, t, r, b].iter().all(|v| v.is_finite())) {
        return false;
    }
    groups.iter().any(|parts| {
        !parts.is_empty()
            && parts.iter().all(|&(symbol, bits)| {
                let Some([x0, y0, x1, y1]) = w.bounds_for_leaf(symbol) else {
                    return false;
                };
                if !(x0 < x1 && y0 < y1) {
                    return false;
                }
                let [a, k, c, d, x, y] = bits.map(f64::from_bits);
                let xx = [a * x0, a * x1];
                let xy = [c * y0, c * y1];
                let yx = [k * x0, k * x1];
                let yy = [d * y0, d * y1];
                if ![x, y, xx[0], xx[1], xy[0], xy[1], yx[0], yx[1], yy[0], yy[1]]
                    .iter()
                    .all(|v| v.is_finite() && v.abs() < 1e9)
                {
                    return false;
                }
                const PAD: f64 = 3.;
                x + xx[0].max(xx[1]) + xy[0].max(xy[1]) < l - PAD
                    || x + xx[0].min(xx[1]) + xy[0].min(xy[1]) > r + PAD
                    || y + yx[0].max(yx[1]) + yy[0].max(yy[1]) < t - PAD
                    || y + yx[0].min(yx[1]) + yy[0].min(yy[1]) > b + PAD
            })
    })
}
impl Browser {
    fn tile(&mut self, ctx: &egui::Context, w: &World, key: Key) -> Option<Tile> {
        match self.paint_tile(ctx, w, key, Vec::new(), Default::default()) {
            TilePaint::Visible(tile) => Some(tile),
            _ => None,
        }
    }
    fn paint_tile(
        &mut self,
        ctx: &egui::Context,
        w: &World,
        key: Key,
        groups: Vec<artwork::MaskGroup>,
        colour: artwork::Colour,
    ) -> TilePaint {
        // A scrolling stencil changes its exact transform on every tick.
        // Do not fill the tile cache with pictures that have no visible area.
        if !groups.is_empty() && outside_masks(w, key.0, &groups) {
            return TilePaint::Clipped;
        }
        let stamp = (key, groups, colour.key(), self.movie_key());
        if let Some(t) = self.cache.get_mut(&stamp) {
            t.reused = true;
            return t.tile.clone();
        }
        let tile = if stamp.1.is_empty() && stamp.2 == artwork::Colour::default().key() {
            w.preview(key.0, key.1, None, key.2, &BTreeSet::new())
        } else {
            w.coloured_leaf(key.0, &stamp.1, colour)
        }
        .map_or(TilePaint::Failed, |pic| {
            if !stamp.1.is_empty() && pic.rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
                return TilePaint::Clipped;
            }
            let pixels = egui::ColorImage::from_rgba_premultiplied(pic.size, &pic.rgba);
            self.used += pic.rgba.len() + pic.rgba.len() / 4;
            TilePaint::Visible(Tile {
                image: ctx.load_texture(
                    format!("scenery-{}-{}-{}-{}", self.scene, key.0, key.1, key.2),
                    pixels,
                    egui::TextureOptions::LINEAR,
                ),
                alpha: pic.rgba.as_chunks::<4>().0.iter().map(|p| p[3]).collect(),
                cost: pic.rgba.len() + pic.rgba.len() / 4,
                rect: pic.rect,
            })
        });
        self.cache.insert(
            stamp.clone(),
            Resident {
                tile: tile.clone(),
                reused: false,
            },
        );
        self.queue.push_back(stamp);
        self.trim_tiles(4096, 192 * 1024 * 1024);
        tile
    }
    fn trim_tiles(&mut self, entries: usize, budget: usize) {
        while self.cache.len() > entries || self.used > budget {
            let Some(key) = self.queue.pop_front() else {
                break;
            };
            let Some(row) = self.cache.get_mut(&key) else {
                continue;
            };
            if std::mem::take(&mut row.reused) {
                self.queue.push_back(key);
            } else if let Some(row) = self.cache.remove(&key)
                && let TilePaint::Visible(tile) = row.tile
            {
                self.used -= tile.cost;
            }
        }
    }
    pub(super) fn camera_bounds(&self, d: &Detail, scene: Option<&assets::Scene>) -> Option<[f64; 4]> {
        if let Some(bounds) = d.records.iter().find_map(session::camera) {
            return Some(bounds);
        }
        if !d.records.iter().any(|r| r["event"] == "camera_state" && r["flags"] == 4) {
            return None;
        }
        let at = (d.context, d.tick);
        let world = scene.and_then(|s| s.world.as_ref());
        if let Some(sample) = self.sample.as_ref().filter(|s| s.at == at) {
            return transition_viewport(&sample.tree, world, &d.records);
        }
        if let Some((_, tree)) = self.pending.as_ref().filter(|(key, _)| *key == at) {
            return transition_viewport(tree.as_ref().ok()?.as_ref()?, world, &d.records);
        }
        // The placement sample is useful even without installed artwork.
        transition_viewport(&Tree::read(&d.records).ok()??, world, &d.records)
    }

    // A scene-load event can precede removal of the previous stage.
    // Resolve from this tick only. Never infer missing placements from time.
    pub(super) fn resolve_scene<'a>(&mut self, info: &'a Info, d: &Detail) -> &'a str {
        let label = scene_at(info, d);
        let Some(bundle) = info.assets.as_deref() else {
            return label;
        };
        let at = (d.context, d.tick);
        let scenes = &bundle.manifest.scenes;
        if self.sample.as_ref().is_some_and(|x| x.at == at) {
            return scenes
                .iter()
                .find(|s| s.name == self.scene)
                .map_or(label, |s| &s.name);
        }
        if self.pending.as_ref().is_none_or(|(key, _)| *key != at) {
            self.pending = Some((at, Tree::read(&d.records)));
        }
        let Some((_, Ok(Some(tree)))) = &self.pending else {
            return label;
        };
        if tree.world_only {
            return label;
        }
        let Some(anchor) = tree.nodes.iter().position(|n| n.game) else {
            return label;
        };
        let compatible = |s: &assets::Scene| {
            s.world
                .as_ref()
                .is_some_and(|w| anchor_matches(w, tree, anchor))
        };
        if scenes.iter().any(|s| s.name == label && compatible(s)) {
            return label;
        }
        let mut matches = scenes.iter().filter(|s| compatible(s));
        let Some(only) = matches.next() else {
            return label;
        };
        if matches.next().is_some() {
            return label;
        }
        &only.name
    }
    fn prepare(
        &mut self,
        scene: &assets::Scene,
        w: &World,
        d: &Detail,
        info: &Info,
    ) -> Arc<Sample> {
        let pending = self
            .pending
            .take()
            .filter(|(at, _)| *at == (d.context, d.tick));
        self.enter_scene(&scene.name);
        if self.sample.is_none() {
            self.legacy_player_matrices = actor_matrices::verified_source(&info.metadata);
        }
        let at = (d.context, d.tick);
        if let Some(s) = &self.sample
            && s.at == at
        {
            return s.clone();
        }
        let tree_expected = info.counts.contains_key("display_tree")
            || info.metadata.iter().any(|m| m["display_tree_v1"] == true);
        let (tree, legacy, status) =
            match pending.map_or_else(|| Tree::read(&d.records), |(_, tree)| tree) {
                Ok(Some(t)) => {
                    let msg = if t.world_only {
                        "Outer stage unavailable"
                    } else {
                        ""
                    };
                    (t, false, msg)
                }
                Ok(None) if tree_expected && d.records.iter().any(|v|
                    v["event"] == "tick_end" && super::capture_details::loading(v)) => {
                    (Tree::default(), false, "Scene loading")
                }
                Ok(None) if tree_expected => {
                    (Tree::default(), false, "No placement sample for this tick")
                }
                Ok(None) => (legacy(w, d), true, "Older sample · direct clips only"),
                Err(msg) => (Tree::default(), false, msg),
            };
        let plan = if legacy {
            Plan::default()
        } else {
            Plan::build(w, &tree, &d.records)
        };
        let sample = Arc::new(Sample {
            at,
            plan,
            tree,
            legacy,
            status,
        });
        self.sample = Some(sample.clone());
        sample
    }
    pub(super) fn view(
        &mut self,
        ui: &mut egui::Ui,
        scene: &assets::Scene,
        d: &Detail,
        info: &Info,
        settings: &Settings,
        visible_area: Option<ViewArea>,
        hidden: &HiddenActors,
    ) -> Rendered {
        self.wheels.begin(d);
        self.name_tags.begin(d);
        let mut rendered = Rendered::with_hidden(hidden);
        let Some(w) = &scene.world else {
            return rendered;
        };
        let art = settings.artwork;
        let actor_art = settings.characters && settings.animations && settings.body_height;
        if !art && !actor_art {
            return rendered;
        }
        let sample = self.prepare(scene, w, d, info);
        let tree = &sample.tree;
        rendered.fallback_positions.clone_from(&sample.plan.fallback_positions);
        for (i, n) in tree.nodes.iter().enumerate() {
            if n.life != 0 && n.clip && actor_matrices::transparent_branch(tree, i) {
                rendered.transparent.insert((n.life, n.depth));
            }
        }
        if let Some(id) = w.map_id() {
            rendered.map_bounds = map_viewport(tree, id, &d.records);
        }
        if let Some(id) = w.map_id()
            && !tree.nodes.iter().any(|n| n.game && n.symbol == id)
            && art
        {
            ui.horizontal(|ui|{
                ui.weak(crate::gui::i18n::tr("No recorded map placements"));
                ui.checkbox(&mut self.map_preview,crate::gui::i18n::tr("Preview map artwork")).on_hover_text(crate::gui::i18n::tr("Art library preview only. This shows the first authored frame without any recorded positions or route."));
            });
            if self.map_preview {
                if let Some(tile) = self.tile(ui.ctx(), w, (id, id, 0)) {
                    rendered.paper = w.map_paper().map(|[r, g, b, _]| Color32::from_rgb(r, g, b));
                    rendered.layers.push(Layer {
                        rgb: Color32::WHITE,
                        pick: None,
                        placement: 0,
                        reserve: false,
                        depth: i64::MIN,
                        tile,
                        matrix: [1., 0., 0., 1., 0., 0.],
                        opacity: 1.,
                    });
                } else {
                    ui.label(crate::gui::i18n::tr("Preview unavailable for this map."));
                }
            }
            return rendered;
        }
        let old = sample.legacy;
        let plan = &sample.plan;
        if actor_art {
            for &key in &plan.actors {
                if !hidden.contains(key) {
                    rendered.actors.insert(key, Vec::new());
                }
            }
        }
        if actor_art
            && !old
            && let Some(cat) = info.assets.as_deref()
        {
            self.draw_external(ui.ctx(), d, cat, tree, settings, &mut rendered);
        }
        let layers = &mut rendered.layers;
        let mut enabled = allowed(tree, &self.hidden, &self.blocked);
        let mut strata = vec![0u8; tree.nodes.len()];
        for (i, node) in tree.nodes.iter().enumerate() {
            if let Some(pi) = node.parent {
                let mut layer = strata[pi];
                if node.clip && !node.game && node.level <= 3 && layer == 0 {
                    let label = name(w, tree, node);
                    layer = if label.eq_ignore_ascii_case("sky") {
                        1
                    } else if matches!(label, "bg0" | "bg0_c") {
                        2
                    } else if label.starts_with("bg") {
                        3
                    } else if label.to_ascii_lowercase().contains("vignette") {
                        4
                    } else {
                        0
                    };
                }
                strata[i] = layer;
                // The loader's symbol number belongs to the outer movie.
                // Apply the sky movie's own filters inside movie_layers.
                if layer == 1 && strata[pi] != 1 && plan.info.get(i).is_some_and(|p| p.external) {
                    enabled[i] = node.visible;
                }
                enabled[i] &= enabled[pi]
                    && match layer {
                        1 => settings.sky,
                        2 => settings.foreground,
                        3 => settings.background,
                        4 => settings.vignettes,
                        _ => true,
                    };
            }
        }
        let mut caption_masks = screens::CaptionMasks::default();
        if art && !old {
            for (i, mut line) in screens::captions(
                &d.records,
                tree,
                "display_tree",
                info.assets.as_deref().map(|a| &a.manifest.field_strings),
            ) {
                let ink = &plan.info[i];
                if !enabled[i]
                    || ink.external
                    || ink.actor.is_some_and(|key| hidden.contains(key))
                {
                    continue;
                }
                enabled[i] = false;
                // Never allow a masked, cleared or unreadable EditText
                // to fall through to the artwork's default glyphs.
                if ink.stencil.is_none()
                    && ink.opacity > 0.
                    && caption_masks.apply(&mut line, w, tree, plan, &enabled, i)
                {
                    let node = &tree.nodes[i];
                    line.owner = ink.actor;
                    rendered.captions.push(match w.captions.get(&node.symbol) {
                        Some(field) => line.with_layout(field, node, ink.opacity),
                        None => line,
                    });
                }
            }
        }
        let mut missing = 0;
        for (i, n) in tree.nodes.iter().enumerate() {
            // External loaders have their own symbol IDs, independent of
            // hidden level shapes. Keep their recorded matrices and depth.
            if actor_art && !old && n.clip && plan.info[i].external
                && n.parent.is_some_and(|p| tree.nodes[p].game && enabled[p])
                && let Some(cat) = info.assets.as_deref()
                && let Some(movie) = screens::independent_movie(
                    &cat.manifest.movies, tree, i, plan, settings.other_fx,
                )
            {
                self.movie_layers(
                    ui.ctx(), tree, i, &cat.manifest.movies, settings, layers,
                    0, false, Some(movie), None,
                );
                continue;
            }
            if !enabled[i] {
                continue;
            }
            if art
                && strata[i] == 1
                && n.parent.is_some_and(|j| strata[j] != 1)
                && plan.info[i].external
                && let Some(cat) = info.assets.as_deref()
            {
                self.movie_layers(
                    ui.ctx(),
                    tree,
                    i,
                    &cat.manifest.movies,
                    settings,
                    layers,
                    0,
                    true,
                    None,
                    None,
                );
                continue;
            }
            if old {
                if !art {
                    continue;
                }
                let phase = n.frame as usize - 1;
                let Some(frame) = w.clips.get(&n.symbol).and_then(|f| f.get(phase)) else {
                    continue;
                };
                // Only direct shapes on a measured parent are known in legacy samples.
                // A hidden definition must not remove other shapes in the same clip.
                for p in frame {
                    if self.blocked.contains(&p.id) {
                        continue;
                    }
                    if !w.shapes.contains_key(&p.id) {
                        missing += 1;
                        continue;
                    }
                    let mut local = p.coefficients();
                    local[4] /= 20.;
                    local[5] /= 20.;
                    if let TilePaint::Visible(tile) =
                        self.paint_tile(ui.ctx(), w, (p.id, p.id, 0), Vec::new(), p.colour())
                    {
                        layers.push(Layer {
                            rgb: Color32::WHITE,
                            pick: None,
                            placement: i,
                            reserve: false,
                            opacity: 1.,
                            depth: n.order,
                            tile,
                            matrix: super::tree::mul(n.matrix, local),
                        });
                    } else {
                        missing += 1;
                    }
                }
                continue;
            }
            let ink = &plan.info[i];
            if n.clip || ink.external || ink.stencil.is_some() || ink.opacity <= 0.0 {
                continue;
            }
            // The same test applies to literal captions, actor art and FX.
            // Leave stencil geometry available for neighbouring visible art.
            if ink.actor.is_some_and(|key| hidden.contains(key)) {
                continue;
            }
            if ink.actor.is_some() && !actor_art || ink.actor.is_none() && !art {
                continue;
            }
            if let Some(field) = w.captions.get(&n.symbol) {
                let mut line = screens::Caption::literal(field, n, ink.opacity);
                line.owner = ink.actor;
                line.placement = i;
                if caption_masks.apply(&mut line, w, tree, plan, &enabled, i) {
                    rendered.captions.push(line);
                    continue;
                }
                // A non-rectangular stencil can still clip authored vector
                // glyphs below. A live field has already consumed its node.
            }
            if !w.shapes.contains_key(&n.symbol) {
                missing += 1;
                continue;
            }
            // Keep the full display hierarchy, labels, masks and actor branches
            // available for picking and inspection. Only skip preparing imagery.
            if ink.actor.is_none()
                && let Some(area) = visible_area
                && let Some(bounds) = w.bounds_for_leaf(n.symbol)
                && area.excludes(bounds, n.matrix)
            {
                continue;
            }
            let Some(masks) = plan.masks(tree, &enabled, i) else {
                continue;
            };
            let clipped = !masks.is_empty();
            if let TilePaint::Visible(tile) =
                self.paint_tile(ui.ctx(), w, (n.symbol, n.symbol, 0), masks, ink.colour)
            {
                let layer = Layer {
                    rgb: modulation(n),
                    pick: Some(i),
                    placement: i,
                    reserve: ink.reserve,
                    depth: n.order,
                    tile,
                    matrix: n.matrix,
                    opacity: ink.opacity,
                };
                if let Some(key) = ink.actor {
                    rendered.actors.entry(key).or_default().push(layer);
                } else {
                    layers.push(layer);
                }
            } else if !clipped {
                if let Some(a) = &mut self.audit {
                    a.raster_errors.push(n.symbol);
                }
                missing += 1;
            }
        }
        ui.horizontal(|ui| {
            if settings.gameplay_only {
                // Reserve the status row so toggling overlays never moves the camera.
                ui.set_invisible();
            }
            ui.weak(format!("{} placements", tree.nodes.len()-plan.external)).on_hover_text(
                format!("{} nodes belong to other movies or have an incompatible timeline. Their IDs cannot select level artwork.",plan.external));
            if !sample.status.is_empty() {
                ui.colored_label(Color32::from_rgb(245, 193, 108), sample.status);
            }
            if missing > 0 {
                ui.weak(format!("{missing} unavailable"))
                    .on_hover_text(crate::gui::i18n::tr("Missing shapes or unrecorded nested frames. Raster errors are counted only for artwork prepared for this view."));
            }
        });
        layers.sort_by_key(|l| l.depth);
        rendered.captions.sort_by_key(|c| (c.owner, c.order, c.placement));
        rendered
    }
}
fn anchor_matches(w: &World, t: &Tree, mut i: usize) -> bool {
    if i == 0 || t.nodes[0].total as usize != w.stage.len() {
        return false;
    }
    // Match the entire container ancestry, including frame counts and
    // depth-specific placements in each parent's recorded frame.
    while i != 0 {
        let n = &t.nodes[i];
        let Some(p) = n.parent else { return false };
        let parent = &t.nodes[p];
        if n.total == 0
            || w.clips.get(&n.symbol).map(Vec::len) != Some(usize::from(n.total))
            || w.paint_info(
                (p != 0).then_some(parent.symbol),
                parent.frame,
                n.depth,
                n.symbol,
            )
            .is_none()
        {
            return false;
        }
        i = p;
    }
    // Dynamic additions may lack authored depths, but a conflicting
    // authored sibling is evidence against choosing this dictionary.
    let root = &t.nodes[0];
    let Some(page) = w.stage.get(usize::from(root.frame.saturating_sub(1))) else {
        return false;
    };
    t.nodes.iter().filter(|n| n.parent == Some(0)).all(|n| {
        let Some(dep) = n
            .depth
            .checked_add(16384)
            .and_then(|x| u16::try_from(x).ok())
        else {
            return true;
        };
        page.binary_search_by_key(&dep, |p| p.depth)
            .map_or(true, |j| page[j].id == n.symbol)
    })
}
pub(super) fn scene_at<'a>(info: &'a Info, d: &Detail) -> &'a str {
    info.ticks
        .binary_search_by_key(&(d.context, d.tick), |t| (t.context, t.tick))
        .ok()
        .map_or("", |i| info.ticks[i].scene())
}
#[cfg(test)]
mod filter_tests {
    use super::*;
    #[test]
    fn actor_filters_require_unambiguous_recorded_display_keys() {
        let record = |uid: u64, role: &str, cookie: u32, depth: i32| {
            serde_json::json!({
                "event": "entity", "role": role, "uid": uid,
                "allocation_cookie": cookie, "display_depth": depth
            })
        };
        let d = Detail {
            context: 1,
            tick: 2,
            records: vec![
                record(1, "splash", 20, -80),
                record(2, "projectile", 20, -81),
                record(3, "splash", 22, 4),
                record(4, "projectile", 22, 4),
                record(5, "splash", 0, 6),
            ],
            rng: vec![],
            state: None,
            state_phase: String::new(),
        };
        let actors = attributes::actors(&d);
        let mut s = Settings::default();
        s.splash = false;
        let hidden = HiddenActors::from_samples(&actors, &s);
        assert!(hidden.contains((20, -80)));
        assert!(!hidden.contains((20, -81)));
        assert!(!hidden.contains((22, 4)));
        assert!(!hidden.contains((0, 6)));
        s.splash = true;
        assert!(!HiddenActors::from_samples(&actors, &s).contains((20, -80)));
    }

    #[test]
    fn missing_coordinate_uses_only_the_current_unique_visible_actor_root() {
        use serde_json::json;
        fn clip(parent: u16, flags: u8, life: u32, x: f32, y: f32) -> String {
            let mut raw = [0u8; 44];
            raw[..2].copy_from_slice(&parent.to_le_bytes());
            raw[4] = 19;
            raw[8] = 2;
            raw[10] = 8;
            raw[14] = flags;
            raw[40..].copy_from_slice(&life.to_le_bytes());
            for (i, v) in [100., 100., 0., 0., x, y].into_iter().enumerate() {
                raw[16 + 4 * i..20 + 4 * i].copy_from_slice(&v.to_le_bytes());
            }
            container::hex(&raw)
        }
        let actor = json!({"event":"entity","role":"enemy","uid":1,"allocation_cookie":42,
            "display_depth":19,"display_visible":true,"frame":2,"frames":8,
            "properties":{"x":{"status":"ok","value":15.25},"y":{"status":"ok","value":null}}});
        let game = clip(0, 15, 0, 50., -40.);
        let root = clip(1, 3, 42, 15.25, -20.);
        let scene = assets::Scene { world: Some(World::default()), ..Default::default() };
        let mut browser = Browser::default();
        let mut output = egui::Context::default().run_ui(egui::RawInput::default(), |ui| {
            let mut position = |tick, v: &Value, nodes: &str, duplicate: bool| {
                let mut records = vec![v.clone()];
                if duplicate {
                    records.push(v.clone());
                }
                records.push(json!({"event":"display_tree","flags":1,"first":0,
                    "nodes":format!("{game}{nodes}")}));
                let d = Detail {
                    context: 1, tick, records, rng: vec![], state: None, state_phase: String::new(),
                };
                browser.view(ui, &scene, &d, &Info::default(), &Settings::default(),
                    None, &HiddenActors::default()).display_position(v)
            };
            for (tick, y) in [(1, -20.), (2, 80.), (1, -20.)] {
                let visible = clip(1, 3, 42, 15.25, y);
                assert_eq!(position(tick, &actor, &visible, false), Some((15.25, f64::from(y))));
            }
            let mut other = actor.clone();
            other["properties"]["y"]["value"] = (-31).into();
            assert_eq!(position(3, &other, &root, false), Some((15.25, -31.)));
            other["properties"]["x"]["value"] = Value::Null;
            assert_eq!(position(4, &other, &root, false), None);
            other["properties"]["y"]["value"] = (-20).into();
            assert_eq!(position(5, &other, &root, false), Some((15.25, -20.)));
            assert_eq!(position(6, &actor, &root, true), None);
            assert_eq!(position(7, &actor, &format!("{root}{root}"), false), None);
            assert_eq!(position(8, &actor, &clip(1, 1, 42, 15.25, -20.), false), None);
            let nested = clip(1, 3, 4, 0., 0.) + &clip(2, 3, 42, 15.25, -20.);
            assert_eq!(position(9, &actor, &nested, false), None);
            for (tick, field) in [(10, "frame"), (11, "frames"), (12, "allocation_cookie"),
                (13, "display_depth"), (14, "display_visible"), (15, "role")]
            {
                let mut invalid = actor.clone();
                invalid[field] = Value::Null;
                assert_eq!(position(tick, &invalid, &root, false), None);
            }
            other["properties"]["y"]["value"] = Value::Null;
            assert_eq!(position(16, &other, &root, false), None);
            assert_eq!(position(17, &actor, "", false), None);
            assert_eq!(position(18, &actor, &clip(1, 3, 42, 15.5, -20.), false), None);
        });
        output.textures_delta.clear();
        assert_eq!(session::display_position(&actor), None);
    }

    #[test]
    fn changing_scene_keeps_the_sound_tab_but_resets_scene_visibility() {
        let mut browser = Browser { open: true, sound_tab: true, ..Default::default() };
        browser.enter_scene("level30");
        assert!(browser.open && browser.sound_tab);
        browser.blocked.insert(29);
        browser.hidden.insert(101);
        browser.enter_scene("level30");
        assert!(browser.blocked.contains(&29) && browser.hidden.contains(&101));
        browser.enter_scene("map");
        assert!(browser.open && browser.sound_tab);
        assert!(browser.blocked.is_empty() && browser.hidden.is_empty());
    }

    #[test]
    fn the_view_keeps_partial_rotated_and_reflected_sprites() {
        let area = ViewArea([-100., -50., 100., 50.]);
        let local = [0., 0., 40., 60.];
        assert!(area.excludes(local, [1., 0., 0., 1., 120., 0.]));
        assert!(!area.excludes(local, [1., 0., 0., 1., 100., 0.]));
        assert!(!area.excludes(local, [0., 1., -1., 0., 155., 0.]));
        assert!(!area.excludes(local, [-1., 0., 0., 1., 138., 0.]));
        assert!(!area.excludes(local, [f64::NAN, 0., 0., 1., 500., 0.]));
        assert!(!area.excludes([0.; 4], [1., 0., 0., 1., 500., 0.]));
    }
    #[test]
    fn shared_art_survives_loading_but_level_symbols_cannot_leak_between_movies() {
        let mut b = Browser::default();
        b.enter_scene("level4");
        let first = b.movie_key();
        b.dictionary = 1;
        let player = b.movie_key();
        for id in [first, player] {
            let key = ((3,1,0), vec![], [0; 6], id);
            b.cache.insert(key.clone(), Resident { tile: TilePaint::Failed, reused: false });
            b.queue.push_back(key);
        }
        b.enter_scene("");
        b.enter_scene("level5");
        assert_ne!(b.movie_key(), first);
        b.dictionary = 1;
        assert_eq!(b.movie_key(), player);
        b.enter_scene("level4");
        assert_eq!(b.movie_key(), first);
        assert_eq!((b.queue.len(), b.cache.len()), (2, 2));
        b.trim_tiles(1, usize::MAX);
        assert_eq!(b.cache.len(), 1);
        b.clear_tiles();
        assert!(b.cache.is_empty() && b.queue.is_empty() && b.scene_ids.is_empty());
    }

    #[test]
    fn scrolling_effects_do_not_flush_frequently_used_scenery() {
        let mut b = Browser::default();
        let key = |symbol| ((symbol, symbol, 0), vec![], [0; 6], (0, 0));
        for i in 0..5 {
            b.cache.insert(
                key(i),
                Resident {
                    tile: TilePaint::Failed,
                    reused: i < 2,
                },
            );
            b.queue.push_back(key(i));
        }
        b.trim_tiles(3, usize::MAX);
        assert_eq!(b.queue.len(), 3);
        assert!(b.cache.contains_key(&key(0)) && b.cache.contains_key(&key(1)));
        assert!(b.cache.contains_key(&key(4)));
        for row in b.cache.values_mut() {
            row.reused = true;
        }
        b.trim_tiles(0, usize::MAX);
        assert!(b.cache.is_empty() && b.queue.is_empty());
    }
    #[test]
    fn clip_rejection_requires_every_part_of_one_group_to_miss() {
        let shape = serde_json::json!({"tag":2,"bounds":[0,0,200,200],"data":"r00"});
        let w: World = serde_json::from_value(serde_json::json!({
            "items":[],"clips":{},"shapes":{"1":shape,"2":shape},"omitted":0,"rect":[0,0,10,10]
        }))
        .unwrap();
        let part = |id, tx: [f64; 6]| (id, tx.map(f64::to_bits));
        let far = part(2, [1., 0., 0., 1., 15., 0.]);
        let near = part(2, [1., 0., 0., 1., 12., 0.]);
        let overlap = part(2, [0., -1., -1., 0., 16., 16.]);
        let skew = part(2, [1., 0., -1.5, 1., 20., 0.]);
        let outside = |g: &[artwork::MaskGroup]| outside_masks(&w, 1, g);
        assert!(outside(&[vec![far]]));
        assert!(outside(&[vec![near, overlap], vec![far]]));
        for keep in [
            near,
            overlap,
            skew,
            (3, far.1),
            part(2, [f64::NAN, 0., 0., 1., 20., 0.]),
        ] {
            assert!(!outside(&[vec![far, keep]]));
        }
        assert!(!outside(&[vec![]]));
        assert!(!outside_masks(&w, 3, &[vec![far]]));
    }
    #[test]
    fn masked_literal_without_vector_glyphs_respects_stencil_visibility() {
        let mut world = World::default();
        world.shapes.insert(
            77,
            serde_json::from_value(serde_json::json!({
                "tag":2, "bounds":[0,0,400,200],
                "data":"r0100000000001015400001e064384c8e09c3873800"
            }))
            .unwrap(),
        );
        world.captions.insert(
            78,
            artwork::FieldLabel {
                origin: [0., 0.],
                text: "20".into(),
                height: 8.,
                align: 0,
                colour: [255; 4],
            },
        );
        let scene = assets::Scene {
            world: Some(world),
            ..Default::default()
        };
        let detail = Detail {
            context: 1,
            tick: 2,
            records: vec![],
            rng: vec![],
            state: None,
            state_phase: String::new(),
        };
        let mut tree = Tree::default();
        for symbol in [77, 78] {
            tree.nodes.push(Node {
                symbol,
                parent: None,
                life: 0,
                depth: 0,
                frame: 1,
                total: 1,
                clip: false,
                own_visible: true,
                visible: true,
                game: false,
                matrix: [1., 0., 0., 1., 0., 0.],
                colour_sampled: false,
                live_colour: None,
                order: i64::from(symbol),
                key: u64::from(symbol),
                level: 0,
            });
        }
        let mut plan = Plan::default();
        plan.info.resize_with(2, Default::default);
        plan.info[0].stencil = Some(0);
        plan.info[1].masks = vec![0];
        plan.info[1].opacity = 1.;
        plan.stencils.insert(0, vec![0]);
        let mut browser = Browser::default();
        browser.sample = Some(Arc::new(Sample {
            at: (1, 2),
            tree,
            plan,
            legacy: false,
            status: "",
        }));
        let mut output = egui::Context::default().run_ui(egui::RawInput::default(), |ui| {
            let mut count = |browser: &mut Browser, d: &Detail| {
                browser
                    .view(
                        ui,
                        &scene,
                        d,
                        &Info::default(),
                        &Settings::default(),
                        None,
                        &HiddenActors::default(),
                    )
                    .captions
                    .len()
            };
            assert_eq!(count(&mut browser, &detail), 1);
            browser.blocked.insert(77);
            assert_eq!(count(&mut browser, &detail), 0);
        });
        output.textures_delta.clear();
    }

    #[test]
    fn map_bounds_use_stage_clip_and_recorded_resolution() {
        let mut data = Vec::new();
        for (parent, id, flags, x, y) in [(0u16, 0u16, 11u16, 0f32, 0f32), (1, 77, 7, -60., -150.)]
        {
            data.extend_from_slice(&parent.to_le_bytes());
            data.extend_from_slice(&id.to_le_bytes());
            data.extend_from_slice(&(-16382i32).to_le_bytes());
            for v in [1, 1, 0, flags] {
                data.extend_from_slice(&v.to_le_bytes());
            }
            for v in [100., 100., 0., 0., x, y] {
                data.extend_from_slice(&v.to_le_bytes());
            }
            data.extend_from_slice(&0u32.to_le_bytes());
        }
        let events = [
            serde_json::json!({"event":"display_tree","flags":1,"first":0,"nodes":container::hex(&data)}),
            serde_json::json!({"event":"camera_state","frame_valid":false,"properties":{
              "GAME_WIDTH":{"status":"ok","value":848},"GAME_HEIGHT":{"status":"ok","value":480}}}),
        ];
        let mut tree = Tree::read(&events).unwrap().unwrap();
        assert_eq!(
            map_viewport(&tree, 77, &events),
            Some([60., 908., 150., 630.])
        );
        assert!(map_viewport(&tree, 88, &events).is_none());
        assert!(map_viewport(&tree, 77, &[]).is_none());
        tree.world_only = true;
        assert!(map_viewport(&tree, 77, &events).is_none());
    }

    #[test]
    fn loading_exit_keeps_the_measured_level_in_view_only_while_it_is_visible() {
        let mut data = Vec::new();
        // Loader, stage pivot, outgoing game. All three are still visible.
        for (parent, id, bits, x, y) in [
            (0u16, 0u16, 11u16, 0f32, 0f32),
            (1, 33, 3, 400., 450.),
            (2, 31, 7, -2700., 150.),
        ] {
            data.extend(parent.to_le_bytes());
            data.extend(id.to_le_bytes());
            data.extend((-16382i32).to_le_bytes());
            for v in [1, 1, 0, bits] { data.extend(v.to_le_bytes()); }
            for v in [100., 100., 0., 0., x, y] { data.extend(v.to_le_bytes()); }
            data.extend(0u32.to_le_bytes());
        }
        let mut camera = serde_json::json!({"event":"camera_state","flags":4,"frame_valid":false});
        for (name, value) in [
            ("GAME_WIDTH", 800), ("GAME_HEIGHT", 450),
            ("left", 2300), ("right", 3100), ("top", -600), ("bottom", -150),
        ] {
            camera["properties"][name] = serde_json::json!({"status":"ok","value":value});
        }
        let mut rows = vec![
            camera,
            serde_json::json!({"event":"display_tree","flags":1,"first":0,"nodes":container::hex(&data)}),
            serde_json::json!({"event":"tick_end","scene":"map","scene_status":"loading"}),
        ];
        let mut tree = Tree::read(&rows).unwrap().unwrap();
        assert!(session::camera(&rows[0]).is_none());
        let measured = transition_viewport(&tree, None, &rows).unwrap();
        assert_eq!(measured, [2300., 3100., -600., -150.]);
        assert!(transition_viewport(&tree, Some(&World::default()), &rows).is_none());
        for flags in [0, 5, 6, 12, 20] {
            rows[0]["flags"] = flags.into();
            assert!(transition_viewport(&tree, None, &rows).is_none());
        }
        rows[0]["flags"] = 4.into();
        rows[2]["scene_status"] = "loaded".into();
        assert!(transition_viewport(&tree, None, &rows).is_none());
        rows[2]["scene_status"] = "loading".into();
        rows[0]["properties"]["left"]["value"] = 0.into();
        assert!(transition_viewport(&tree, None, &rows).is_none());
        rows[0]["properties"]["left"]["value"] = 2300.into();
        tree.world_only = true;
        assert!(transition_viewport(&tree, None, &rows).is_none());
        tree.world_only = false;
        tree.nodes[2].visible = false;
        assert!(transition_viewport(&tree, None, &rows).is_none());
    }

    #[test]
    fn shake_requires_real_rotation_and_pivot() {
        let mut v = serde_json::json!({"event":"camera_state","frame_valid":true,"properties":{}});
        for (name, x) in [
            ("left", 0.),
            ("right", 848.),
            ("top", -480.),
            ("bottom", 0.),
            ("rot", -0.6),
            ("camera_x", -424.),
            ("compensated_camera_y", 10.),
        ] {
            v["properties"][name] = serde_json::json!({"status":"ok","value":x});
        }
        let (deg, x, y) = guides::rotation(std::slice::from_ref(&v), true);
        assert!((deg.to_degrees() + 0.6).abs() < 0.0001);
        assert_eq!((x, y), (424., -10.));
        assert_eq!(guides::rotation(std::slice::from_ref(&v), false).0, 0.);
        v["properties"]["ride_rotation"] = serde_json::json!({"status":"ok","value":3.});
        assert_eq!(guides::rotation(std::slice::from_ref(&v), true).0, 0.);
        v["properties"]["ride_rotation"] = Value::Null;
        v["properties"]["rot"] = Value::Null;
        assert_eq!(guides::rotation(&[v], true).0, 0.);
    }

    #[test]
    fn repeated_symbol_can_be_hidden_individually_or_globally() {
        let rows = vec![
            serde_json::json!({"event":"display_tree","flags":1,"first":0,"nodes":include_str!("nodes.txt").lines().next().unwrap()}),
        ];
        let tree = Tree::read(&rows).unwrap().unwrap();
        let state = allowed(
            &tree,
            &BTreeSet::from([tree.nodes[4].key]),
            &BTreeSet::new(),
        );
        assert!(!state[4] && !state[5] && !state[7] && state[8]);
        let state = allowed(&tree, &BTreeSet::new(), &BTreeSet::from([69]));
        assert!(!state[4] && !state[5] && !state[8]);
    }
}
