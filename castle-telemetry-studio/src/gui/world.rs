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
#[path = "screens.rs"]
mod screens;
pub(super) use ownership::prominent;
use ownership::{ActorKey, Plan, name};
type Key = (u16, u16, usize);
type CachedKey = (Key, Vec<artwork::MaskGroup>, [u64; 6], usize);
#[derive(Default)]
pub(super) struct Rendered {
    pub layers: Vec<Layer>,
    pub map_bounds: Option<[f64; 4]>,
    pub paper: Option<Color32>,
    actors: BTreeMap<ActorKey, Vec<Layer>>,
    transparent: BTreeSet<ActorKey>,
    pub captions: Vec<screens::Caption>,
}
impl Rendered {
    pub fn transparent(&self, v: &Value) -> bool {
        !self.transparent.is_empty()
            && ownership::actor_key(v).is_some_and(|k| self.transparent.contains(&k))
    }
    pub fn actor(&self, v: &Value) -> Option<&[Layer]> {
        self.actors
            .get(&ownership::actor_key(v)?)
            .map(Vec::as_slice)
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
#[derive(Default)]
pub(super) struct Browser {
    legacy_player_matrices: bool,
    audit: Option<audit::Trace>,
    pending: Option<((u32, u64), Result<Option<Tree>, &'static str>)>,
    dictionary: usize,
    scene: String,
    overlays: Option<Overlays>,
    pub(super) map_preview: bool,
    pub(super) open: bool,
    pub(super) sound_tab: bool,
    library: library::Library,
    sample: Option<Arc<Sample>>,
    hidden: BTreeSet<u64>,
    blocked: BTreeSet<u16>,
    used: usize,
    cache: BTreeMap<CachedKey, Option<Tile>>,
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
        let [o, x, _, y] = self.corners(transform);
        let (a, b, q) = (x - o, y - o, pos - o);
        let cross = |u: Vec2, v: Vec2| u.x * v.y - u.y * v.x;
        let d = cross(a, b);
        if d.abs() < 0.0001 {
            return None;
        }
        let (u, v) = (cross(q, b) / d, cross(a, q) / d);
        if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
            return None;
        }
        let [w, h] = self.tile.image.resolution();
        let i = (v * h as f32) as usize * w + (u * w as f32) as usize;
        (f32::from(*self.tile.alpha.get(i)?) * self.opacity > 8.).then_some(id)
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
    drawn: Vec<(artwork::GuideKind, Layer)>,
    lines: BTreeSet<String>,
    points: BTreeSet<String>,
}
impl Overlays {
    fn build(ctx: &egui::Context, w: &World, blocked: &BTreeSet<u16>) -> Self {
        let mut cache = BTreeMap::new();
        let mut result = Self {
            blocked: blocked.clone(),
            ..Self::default()
        };
        for guide in w.guides() {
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
                        result.lines.insert(guide.label);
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
                    Layer {
                        rgb: Color32::WHITE,
                        pick: None,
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
        if self.scene != scene.name {
            *self = Self {
                scene: scene.name.clone(),
                audit: self.audit.take(),
                open: self.open,
                map_preview: self.map_preview,
                ..Self::default()
            };
        }
        if let Some(w) = &scene.world
            && self
                .overlays
                .as_ref()
                .is_none_or(|o| o.blocked != self.blocked)
        {
            self.overlays = Some(Overlays::build(p.ctx(), w, &self.blocked));
        }
        if let Some(overlays) = &self.overlays {
            for (k, l) in &overlays.drawn {
                let enabled = match k {
                    artwork::GuideKind::Bsp => s.geometry && !s.styles.custom[0],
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
            for l in &scene.lines {
                if s.styles.custom[0] {
                    let [a, b] = [l.a, l.b].map(|[x, y]| transform(x, y));
                    s.styles.items[overlays::BSP].segment(p, a, b);
                    continue;
                }
                if self
                    .overlays
                    .as_ref()
                    .is_some_and(|o| o.lines.contains(&l.label))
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
            .filter(|(k, _)| *k == kind)
            .map(|(_, l)| l.tile.image.id())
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
    let [a, b, c, d, x, y] = tree.nodes.first()?.matrix;
    if b.abs() > 1e-5 || c.abs() > 1e-5 || a <= 0. || d <= 0. {
        return None;
    }
    let record = records.iter().find(|v| v["event"] == "camera_state")?;
    let width = session::property(record, "GAME_WIDTH")?;
    let height = session::property(record, "GAME_HEIGHT")?;
    let bounds = [x, x + a * width, y, y + d * height];
    (width > 0. && height > 0. && bounds.iter().all(|v| v.is_finite() && v.abs() <= 1e9))
        .then_some(bounds)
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
impl Browser {
    fn tile(&mut self, ctx: &egui::Context, w: &World, key: Key) -> Option<Tile> {
        self.paint_tile(ctx, w, key, Vec::new(), Default::default())
    }
    fn paint_tile(
        &mut self,
        ctx: &egui::Context,
        w: &World,
        key: Key,
        groups: Vec<artwork::MaskGroup>,
        colour: artwork::Colour,
    ) -> Option<Tile> {
        let stamp = (key, groups, colour.key(), self.dictionary);
        if let Some(t) = self.cache.get(&stamp) {
            return t.clone();
        }
        let tile = if stamp.1.is_empty() && stamp.2 == artwork::Colour::default().key() {
            w.preview(key.0, key.1, None, key.2, &BTreeSet::new())
        } else {
            w.coloured_leaf(key.0, &stamp.1, colour)
        }
        .ok()
        .map(|pic| {
            let pixels = egui::ColorImage::from_rgba_premultiplied(pic.size, &pic.rgba);
            self.used += pic.rgba.len() + pic.rgba.len() / 4;
            Tile {
                image: ctx.load_texture(
                    format!("scenery-{}-{}-{}-{}", self.scene, key.0, key.1, key.2),
                    pixels,
                    egui::TextureOptions::LINEAR,
                ),
                alpha: pic.rgba.as_chunks::<4>().0.iter().map(|p| p[3]).collect(),
                cost: pic.rgba.len() + pic.rgba.len() / 4,
                rect: pic.rect,
            }
        });
        while self.cache.len() > 4096 || self.used > 192 * 1024 * 1024 {
            let Some(k) = self.queue.pop_front() else {
                break;
            };
            if let Some(Some(t)) = self.cache.remove(&k) {
                self.used -= t.cost;
            }
        }
        self.cache.insert(stamp.clone(), tile.clone());
        self.queue.push_back(stamp);
        tile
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
        if self.scene != scene.name {
            *self = Self {
                scene: scene.name.clone(),
                audit: self.audit.take(),
                open: self.open,
                map_preview: self.map_preview,
                ..Default::default()
            };
        }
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
    ) -> Rendered {
        let mut rendered = Rendered::default();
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
                ui.weak("No recorded map placements");
                ui.checkbox(&mut self.map_preview,"Preview map artwork").on_hover_text("Art library preview only. This shows the first authored frame without any recorded positions or route.");
            });
            if self.map_preview {
                if let Some(tile) = self.tile(ui.ctx(), w, (id, id, 0)) {
                    rendered.paper = w.map_paper().map(|[r, g, b, _]| Color32::from_rgb(r, g, b));
                    rendered.layers.push(Layer {
                        rgb: Color32::WHITE,
                        pick: None,
                        reserve: false,
                        depth: i64::MIN,
                        tile,
                        matrix: [1., 0., 0., 1., 0., 0.],
                        opacity: 1.,
                    });
                } else {
                    ui.label("Preview unavailable for this map.");
                }
            }
            return rendered;
        }
        let old = sample.legacy;
        let plan = &sample.plan;
        if actor_art {
            for &key in &plan.actors {
                rendered.actors.insert(key, Vec::new());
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
        if art && !old {
            for (i, line) in screens::captions(
                &d.records,
                tree,
                "display_tree",
                info.assets.as_deref().map(|a| &a.manifest.field_strings),
            ) {
                let ink = &plan.info[i];
                if !enabled[i] || ink.external {
                    continue;
                }
                enabled[i] = false;
                // Never allow a masked, cleared or unreadable EditText
                // to fall through to the artwork's default glyphs.
                if ink.stencil.is_none() && ink.masks.is_empty() && ink.opacity > 0. {
                    let node = &tree.nodes[i];
                    rendered.captions.push(match w.captions.get(&node.symbol) {
                        Some(field) => line.with_layout(field, node, ink.opacity),
                        None => line,
                    });
                }
            }
        }
        let mut missing = 0;
        for (i, n) in tree.nodes.iter().enumerate() {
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
                    if let Some(tile) =
                        self.paint_tile(ui.ctx(), w, (p.id, p.id, 0), Vec::new(), p.colour())
                    {
                        layers.push(Layer {
                            rgb: Color32::WHITE,
                            pick: None,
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
            if ink.actor.is_some() && !actor_art || ink.actor.is_none() && !art {
                continue;
            }
            if ink.masks.is_empty()
                && let Some(field) = w.captions.get(&n.symbol)
            {
                rendered
                    .captions
                    .push(screens::Caption::literal(field, n, ink.opacity));
                continue;
            }
            if !w.shapes.contains_key(&n.symbol) {
                missing += 1;
                continue;
            }
            let Some(masks) = plan.masks(tree, &enabled, i) else {
                continue;
            };
            let clipped = !masks.is_empty();
            if let Some(tile) =
                self.paint_tile(ui.ctx(), w, (n.symbol, n.symbol, 0), masks, ink.colour)
            {
                let layer = Layer {
                    rgb: modulation(n),
                    pick: Some(i),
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
        if !settings.gameplay_only {
            ui.horizontal(|ui| {
                ui.weak(format!("{} placements", tree.nodes.len()-plan.external)).on_hover_text(
                format!("{} nodes belong to other movies or have an incompatible timeline. Their IDs cannot select level artwork.",plan.external));
                if !sample.status.is_empty() {
                    ui.colored_label(Color32::from_rgb(245, 193, 108), sample.status);
                }
                if missing > 0 {
                    ui.weak(format!("{missing} unavailable"))
                        .on_hover_text("Missing shape artwork or unrecorded nested frames.");
                }
            });
        }
        layers.sort_by_key(|l| l.depth);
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
