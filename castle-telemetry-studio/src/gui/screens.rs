//! MovieClip IDs are local to a PAK. Only switch dictionaries when the
//! observed frame count and direct stage placements give one clear match.
use super::*;
#[path = "hud.rs"]
mod hud;

#[derive(Default)]
pub(in crate::gui) struct Screen {
    pub(in crate::gui) bounds: Option<[f64; 4]>,
    pub(super) layers: Vec<Layer>,
    size: [f64; 2],
    gameplay: bool,
    hud_text_bottom: f64,
    missing_tally: bool,
    pub(super) captions: Vec<Caption>,
}

// Compare only placements recorded directly beneath this loader. A
// dynamic depth contributes no evidence. A conflicting authored one vetoes it.
fn stage_score(tree: &Tree, base: usize, stage: &[artwork::Placement]) -> usize {
    let node = &tree.nodes[base];
    let mut score = 0;
    for n in tree.nodes[base + 1..]
        .iter()
        .take_while(|n| n.level > node.level)
        .filter(|n| n.parent == Some(base))
    {
        let Ok(depth) = u16::try_from(n.depth.saturating_add(16384)) else {
            continue;
        };
        if let Ok(j) = stage.binary_search_by_key(&depth, |p| p.depth) {
            if stage[j].id != n.symbol {
                score = 0;
                break;
            }
            score += 1;
        }
    }
    score
}

// When a level is being unloaded it can live exclusively in MAIN's screen
// tree. Require a unique, exact multi-placement stage, never the next name.
fn screen_stage<'a>(
    movies: &'a BTreeMap<String, World>,
    scenes: &'a [assets::Scene],
    tree: &Tree,
    base: usize,
) -> Option<(usize, &'a str, &'a World)> {
    let root = &tree.nodes[base];
    if !root.clip || root.frame == 0 || root.total == 0 {
        return None;
    }
    let mut found = None;
    let mut offer = |key, stem, w: &'a World, minimum| {
        if w.stage.len() == usize::from(root.total)
            && let Some(page) = w.stage.get(usize::from(root.frame - 1))
            && stage_score(tree, base, page) >= minimum
        {
            if found.is_some() {
                return false;
            }
            found = Some((key, stem, w));
        }
        true
    };
    for (j, (name, w)) in movies.iter().enumerate() {
        if matches!(name.as_str(), "@player" | "@player_new") && !offer(j + 1, name.as_str(), w, 1)
        {
            return None;
        }
    }
    for (i, s) in scenes.iter().enumerate() {
        if let Some(w) = &s.world
            && !offer(movies.len() + 1 + i, s.name.as_str(), w, 2)
        {
            return None;
        }
    }
    found
}
fn dictionary<'a>(
    movies: &'a BTreeMap<String, World>,
    tree: &Tree,
    base: usize,
    sky: bool,
    source: Option<&str>,
) -> Option<(usize, &'a str, &'a World)> {
    let node = tree.nodes.get(base)?;
    if !node.clip || node.total == 0 || node.frame == 0 {
        return None;
    }
    let mut best = None;
    let mut high = 0;
    let mut ambiguous = false;
    for (slot, (stem, w)) in movies.iter().enumerate() {
        if source.map_or_else(|| stem.starts_with('@'), |s| s != stem)
            || stem.starts_with("sky") != sky
            || w.stage.len() != usize::from(node.total)
        {
            continue;
        }
        let stage = w.stage.get(usize::from(node.frame) - 1)?;
        let score = stage_score(tree, base, stage);
        if score > high {
            high = score;
            ambiguous = false;
            best = Some((slot + 1, stem.as_str(), w))
        } else if score == high {
            ambiguous = true
        }
    }
    if ambiguous { None } else { best }
}

// MAIN sets both colour and opacity on fader.block. Without that clip's
// live transform, drawing its white source rectangle hides the whole scene.
fn unrecorded_fade(stem: &str, w: &World, tree: &Tree, n: &Node, label: &str) -> bool {
    n.clip
        && n.live_colour.is_none()
        && stem == "main"
        && label.eq_ignore_ascii_case("block")
        && n.parent
            .and_then(|p| tree.nodes.get(p))
            .is_some_and(|parent| {
                parent.parent == Some(0) && name(w, tree, parent).eq_ignore_ascii_case("fader")
            })
}

impl Browser {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn movie_layers(
        &mut self,
        ctx: &egui::Context,
        source: &Tree,
        base: usize,
        movies: &BTreeMap<String, World>,
        settings: &Settings,
        layers: &mut Vec<Layer>,
        depth: u8,
        sky: bool,
        movie: Option<&str>,
        screen_scenes: Option<&[assets::Scene]>,
    ) -> bool {
        if depth >= 8 {
            return false;
        }
        let Some((slot, stem, w)) = dictionary(movies, source, base, sky, movie).or_else(|| {
            let scenes = screen_scenes?;
            if movie.is_some() || sky {
                return None;
            }
            screen_stage(movies, scenes, source, base)
        }) else {
            if let Some(a) = &mut self.audit {
                let n = &source.nodes[base];
                if n.visible {
                    let has_leaves = source.nodes[base + 1..]
                        .iter()
                        .take_while(|c| c.level > n.level)
                        .any(|c| c.visible && !c.clip);
                    a.unresolved
                        .push((sky, n.symbol, n.frame, n.total, has_leaves));
                }
            }
            return false;
        };
        if let Some(a) = &mut self.audit {
            a.matches.insert(stem.to_owned());
        }
        if !settings.vignettes && stem.contains("vignette") {
            return false;
        }
        let root = &source.nodes[base];
        if !root.visible {
            return false;
        }
        let mut nodes = vec![root.clone()];
        nodes[0].parent = None;
        nodes[0].game = false;
        nodes[0].level = 0;
        nodes[0].symbol = 0;
        for old in source.nodes[base + 1..]
            .iter()
            .take_while(|n| n.level > root.level)
        {
            let mut n = old.clone();
            n.parent = n.parent.map(|p| p - base);
            n.level -= root.level;
            n.game = false;
            nodes.push(n);
        }
        if stem == "@player" && self.legacy_player_matrices && !root.colour_sampled {
            actor_matrices::normalise(w, &mut nodes);
        }
        let tree = Tree {
            nodes,
            world_only: false,
        };
        let plan = Plan::build(w, &tree, &[]);
        let mut shown = vec![true; tree.nodes.len()];
        let mut complete = true;
        let old = self.dictionary;
        self.dictionary = slot;
        for (i, n) in tree.nodes.iter().enumerate().skip(1) {
            let Some(p) = n.parent else { continue };
            let label = name(w, &tree, n);
            // The authored HUD name and its shadow contain width gauges
            // (e.g. fifteen Ms). A real display_text row is rendered by
            // captions() above the movie. Never draw a stand-in identity.
            if !n.clip
                && (label.eq_ignore_ascii_case("gamertag")
                    || label.eq_ignore_ascii_case("gamertagbg")
                    || w.captions.get(&n.symbol).is_some_and(|f| f.text.is_empty()))
            {
                shown[i] = false;
                continue;
            }
            shown[i] = shown[p]
                && n.visible
                && !unrecorded_fade(stem, w, &tree, n, label)
                && (settings.vignettes || !label.to_ascii_lowercase().contains("vignette"));
            if !shown[i] {
                continue;
            }
            let ink = &plan.info[i];
            if ink.external {
                if n.clip && !plan.info[p].external {
                    complete &= self.movie_layers(
                        ctx,
                        &tree,
                        i,
                        movies,
                        settings,
                        layers,
                        depth + 1,
                        false,
                        None,
                        screen_scenes,
                    );
                }
                continue;
            }
            if n.clip || ink.stencil.is_some() || ink.opacity <= 0. {
                continue;
            }
            if !w.shapes.contains_key(&n.symbol) {
                complete = false;
                continue;
            }
            let Some(groups) = plan.masks(&tree, &shown, i) else {
                complete = false;
                continue;
            };
            if let Some(tile) = self.paint_tile(ctx, w, (n.symbol, n.symbol, 0), groups, ink.colour)
            {
                layers.push(Layer {
                    rgb: modulation(n),
                    pick: None,
                    reserve: ink.reserve,
                    depth: n.order,
                    tile,
                    matrix: n.matrix,
                    opacity: ink.opacity,
                });
            } else {
                complete = false;
            }
        }
        self.dictionary = old;
        complete
    }
    pub(in crate::gui) fn screen(
        &mut self,
        ctx: &egui::Context,
        d: &Detail,
        bundle: Option<&assets::Catalog>,
        s: &Settings,
        bounds: Option<[f64; 4]>,
        has_level: bool,
    ) -> Screen {
        let mut screen = Screen {
            bounds,
            gameplay: has_level
                || d.records
                    .iter()
                    .any(|v| v["event"] == "entity" && v["role"] == "player"),
            ..Default::default()
        };
        if !(if screen.gameplay { s.hud } else { s.menus }) {
            return screen;
        }
        let Some(bundle) = bundle.filter(|c| !c.manifest.movies.is_empty()) else {
            return screen;
        };
        let Ok(Some(mut tree)) = Tree::read_stream(&d.records, "screen_tree") else {
            return screen;
        };
        let movies = &bundle.manifest.movies;
        let root_movie = dictionary(movies, &tree, 0, false, None);
        let mut lines = captions(
            &d.records,
            &tree,
            "screen_tree",
            Some(&bundle.manifest.field_strings),
        );
        let layout = if lines.is_empty() {
            None
        } else {
            root_movie.map(|(_, _, w)| Plan::build(w, &tree, &[]))
        };
        if screen.gameplay
            && let Some((_, "main", w)) = root_movie
        {
            (screen.hud_text_bottom, screen.missing_tally) = hud::populate(&tree, w, &mut lines);
        }
        for (idx, mut line) in lines {
            if (line.style.is_none() || tree.nodes[idx].colour_sampled)
                && let Some((_, _, w)) = root_movie
                && let Some(field) = w.captions.get(&tree.nodes[idx].symbol)
                && let Some(ink) = layout.as_ref().map(|plan| &plan.info[idx])
                && !ink.external
            {
                line = line.with_layout(field, &tree.nodes[idx], ink.opacity);
            }
            tree.nodes[idx].visible = false;
            screen.captions.push(line);
        }
        let get = |key| {
            d.records
                .iter()
                .find(|v| v["event"] == "camera_state")
                .and_then(|v| session::property(v, key))
                .filter(|&n| n > 0.)
        };
        if let Some((w, h)) = get("GAME_WIDTH").zip(get("GAME_HEIGHT")) {
            screen.size = [w, h];
            if !screen.gameplay {
                screen.bounds = Some([0., w, 0., h]);
            }
        } else if let Some([l, r, t, b]) = bounds {
            screen.size = [r - l, b - t]
        }
        // If the level was already sampled, keep it exclusively in world space.
        let scenes = if d.records.iter().any(|v| v["event"] == "display_tree") {
            &[][..]
        } else {
            bundle.manifest.scenes.as_slice()
        };
        if root_movie.is_some() {
            self.movie_layers(
                ctx,
                &tree,
                0,
                movies,
                s,
                &mut screen.layers,
                0,
                false,
                None,
                Some(scenes),
            );
        } else {
            // A loader may be attached to an outer shell with no available symbols.
            for (i, _) in tree
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, n)| n.parent == Some(0) && n.clip)
            {
                self.movie_layers(
                    ctx,
                    &tree,
                    i,
                    movies,
                    s,
                    &mut screen.layers,
                    0,
                    false,
                    None,
                    Some(scenes),
                );
            }
        }
        if screen.bounds.is_none() && !screen.layers.is_empty() {
            let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
            for layer in &screen.layers {
                let [a, b, c, d, x, y] = layer.matrix;
                let [l, t, r, bt] = layer.tile.rect;
                for (u, v) in [(l, t), (l, bt), (r, t), (r, bt)] {
                    for (i, k) in [a * u + c * v + x, b * u + d * v + y]
                        .into_iter()
                        .enumerate()
                    {
                        lo[i] = lo[i].min(k);
                        hi[i] = hi[i].max(k)
                    }
                }
            }
            if hi[0] > lo[0] && hi[1] > lo[1] {
                screen.bounds = Some([lo[0], hi[0], lo[1], hi[1]]);
            }
        }
        screen
    }
}
impl Screen {
    pub(in crate::gui) fn draw(
        &self,
        p: &egui::Painter,
        view: &impl Fn(f64, f64) -> Pos2,
        d: &Detail,
        s: &Settings,
        obstacles: &mut Vec<Rect>,
    ) {
        let Some([l, r, t, b]) = self.bounds else {
            return;
        };
        let rect = Rect::from_two_pos(view(l, t), view(r, b));
        if !rect.is_finite() || !p.clip_rect().intersects(rect) {
            return;
        }
        let clip = p.with_clip_rect(rect);
        let project = |x, y| {
            if self.size[0] > 0. && self.size[1] > 0. {
                view(
                    l + x * (r - l) / self.size[0],
                    t + y * (b - t) / self.size[1],
                )
            } else {
                view(x, y)
            }
        };
        let first_hud = obstacles.len();
        for layer in &self.layers {
            layer.draw(&clip, &project);
            // The tally is screen-space. Protect its actual visible
            // parchment and icons from world-space entity labels.
            if self.gameplay && layer.reserve {
                let area = layer.bounds(&project).intersect(clip.clip_rect());
                if area.is_finite() && area.is_positive() {
                    obstacles.push(area);
                }
            }
        }
        for line in &self.captions {
            line.draw(&clip, &project)
        }
        if s.gameplay_only || !self.gameplay || !s.hud_values || !s.hud || rect.width() < 150. {
            return;
        }
        if self.missing_tally {
            let note = if rect.width() < 260. {
                "Tally unavailable"
            } else {
                "Tally values missing from this recording"
            };
            let label = clip.layout_no_wrap(note.into(), FontId::proportional(11.), Color32::WHITE);
            let at = rect.right_bottom() - label.size() - Vec2::new(12., 9.);
            let area = Rect::from_min_size(at, label.size()).expand2(Vec2::new(6., 3.));
            obstacles.push(area);
            clip.rect_filled(area, 4., Color32::from_rgba_unmultiplied(9, 20, 30, 229));
            clip.galley(at, label, Color32::WHITE);
        }
        // A separate telemetry readout is also available on legacy recordings.
        let actors: Vec<_> = d
            .records
            .iter()
            .filter(|v| {
                v["event"] == "entity"
                    && v["role"] == "player"
                    && v["properties"]["active"]["value"] != false
                    && v["properties"]["active"]["value"] != 0
                    && session::property(v, "health").is_some()
            })
            .collect();
        let step = ((rect.width() - 12.) / (actors.len().max(1) as f32)).min(164.);
        if actors.is_empty() || step < 64. {
            return;
        }
        // Keep the optional telemetry readout clear of the recorded HUD.
        let mut readout_y = if self.layers.is_empty() {
            6.
        } else {
            (rect.height() * 0.14).max(32.)
        };
        if self.hud_text_bottom > 0. {
            readout_y = readout_y.max(project(0., self.hud_text_bottom).y - rect.top() + 4.);
        }
        // When a tally is open, move the optional HP strip into a free
        // horizontal gap if the normal position would cover the board.
        let strip = Rect::from_min_size(
            rect.left_top() + Vec2::new(6., readout_y),
            Vec2::new(step * actors.len() as f32 - 5., 34.),
        );
        let hud = &obstacles[first_hud..];
        let mut x = strip.left();
        if hud.iter().any(|area| area.intersects(strip)) {
            let right = hud
                .iter()
                .filter(|a| a.bottom() >= strip.top() && a.top() <= strip.bottom())
                .map(|a| a.right() + 4.)
                .fold(x, f32::max);
            if right + strip.width() <= rect.right() {
                x = right;
            }
        }
        for (i, v) in actors.into_iter().enumerate() {
            let val = |key| session::property(v, key);
            let (Some(hp), Some(max)) = (val("health"), val("health_max")) else {
                continue;
            };
            if max <= 0. {
                continue;
            }
            let mana = val("magic_current")
                .zip(val("magic_max"))
                .filter(|(_, m)| *m > 0.);
            let p0 = Pos2::new(x + step * i as f32, strip.top());
            let width = step - 5.;
            let text = format!("P{}   {hp} / {max}", v["slot"]);
            let bar =
                Rect::from_min_size(p0, Vec2::new(width, if mana.is_some() { 34. } else { 28. }));
            obstacles.push(bar);
            clip.rect_filled(bar, 4., Color32::from_rgba_unmultiplied(9, 20, 30, 229));
            clip.text(
                p0 + Vec2::new(6., 4.),
                Align2::LEFT_TOP,
                text,
                FontId::monospace((width / 13.).clamp(8., 12.)),
                Color32::WHITE,
            );
            for (j, (a, m, color)) in std::iter::once((hp, max, Color32::from_rgb(241, 93, 84)))
                .chain(mana.map(|(a, m)| (a, m, Color32::from_rgb(75, 177, 252))))
                .enumerate()
            {
                let line = Rect::from_min_size(
                    p0 + Vec2::new(5., 19. + j as f32 * 6.),
                    Vec2::new(width - 10., 4.),
                );
                clip.rect_filled(line, 2., Color32::from_gray(61));
                let mut fill = line;
                fill.set_width(line.width() * (a / m).clamp(0., 1.) as f32);
                clip.rect_filled(fill, 2., color);
            }
        }
    }
}

impl Browser {
    pub(super) fn draw_external(
        &mut self,
        ctx: &egui::Context,
        d: &Detail,
        cat: &assets::Catalog,
        tree: &Tree,
        s: &Settings,
        result: &mut Rendered,
    ) {
        if !cat
            .manifest
            .movies
            .keys()
            .any(|k| k.starts_with("@actor-") || k.starts_with("@player"))
        {
            return;
        }
        let mut roots = BTreeMap::new();
        for (i, n) in tree
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.clip && n.life != 0 && n.visible)
        {
            roots
                .entry((n.life, n.depth))
                .and_modify(|idx| *idx = None)
                .or_insert(Some(i));
        }
        for v in d.records.iter().filter(|v| {
            v["event"] == "entity"
                && matches!(v["role"].as_str(), Some("enemy" | "player" | "ally"))
        }) {
            let Some(key) = ownership::actor_key(v) else {
                continue;
            };
            let Some(&Some(i)) = roots.get(&key) else {
                continue;
            };
            let n = &tree.nodes[i];
            if result.actors.contains_key(&key) || v["frame"] != n.frame || v["frames"] != n.total {
                continue;
            }
            if result.transparent(v) {
                result.actors.insert(key, Vec::new());
                continue;
            }
            let movies = &cat.manifest.movies;
            let movie = if let Some(rule) = cat
                .sprite_with_record(v["role"].as_str().unwrap_or_default(), "", v, v)
                .filter(|r| r.properties.contains_key("@uid"))
            {
                format!("@{}", rule.source_id())
            } else {
                // A verified native subtree has its own recorded selectors,
                // transforms, visibility and playheads. Use a player library
                // only if its stage placements identify it unambiguously.
                let mut matches = ["@player", "@player_new"].into_iter().filter(|&k| {
                    movies
                        .get(k)
                        .is_some_and(|w| w.stage.len() == n.total as usize)
                        && dictionary(movies, tree, i, false, Some(k)).is_some()
                });
                let Some(one) = matches.next() else { continue };
                if matches.next().is_some() {
                    continue;
                }
                one.to_owned()
            };
            if !movies.contains_key(&movie) {
                continue;
            }
            let mut layers = Vec::new();
            let complete = self.movie_layers(
                ctx,
                tree,
                i,
                &cat.manifest.movies,
                s,
                &mut layers,
                0,
                false,
                Some(&movie),
                None,
            );
            // A verified branch can contain just transparent zones during a
            // death flash. Preserve the blank rather than drawing a marker.
            if complete || !layers.is_empty() {
                if s.players
                    && v["role"] == "player"
                    && v["display_visible"] != false
                    && v["properties"]["active"]["value"] != false
                    && v["properties"]["active"]["value"] != 0
                    && let Some(line) = hud::item_count(&d.records, tree, i, &movies[&movie])
                {
                    result.captions.push(line);
                }
                result.actors.insert(key, layers);
            }
        }
    }
    pub(in crate::gui) fn draw_visuals(
        &mut self,
        ctx: &egui::Context,
        d: &Detail,
        cat: &assets::Catalog,
        s: &Settings,
        result: &mut Rendered,
    ) {
        let animals = cat.manifest.movies.get("@animals");
        if animals.is_none() && !cat.manifest.movies.contains_key("@pooled") {
            return;
        }
        let mut picks = BTreeMap::new();
        for v in &d.records {
            if v["event"] == "entity"
                && ((s.drops && v["role"] == "drop")
                    || (s.animals && v["role"] == "animal")
                    || (s.projectiles && v["role"] == "projectile")
                    || v["role"].as_str().is_some_and(session::is_effect))
                && let Some(uid) = v["uid"].as_u64()
                && uid > 0
            {
                if v["role"] == "animal"
                    && let Some(w) = animals
                    && let Some(key) = ownership::actor_key(v)
                    && v["frames"].as_u64() == Some(w.stage.len() as u64)
                    && let Some(frame) = v["frame"].as_u64().and_then(|f| u16::try_from(f).ok())
                    && w.empty_stage.contains(&frame)
                {
                    result.actors.entry(key).or_default();
                }
                picks.insert(uid, v);
            }
        }
        for (i, v) in d.records.iter().enumerate() {
            if v["event"] != "visual_tree" || v["first"] != 0 {
                continue;
            }
            let Some(uid) = v["uid"].as_u64() else {
                continue;
            };
            let Some(entity) = picks.remove(&uid) else {
                continue;
            };
            let Some(key) = ownership::actor_key(entity) else {
                continue;
            };
            let count = d.records[i..]
                .iter()
                .take_while(|z| z["event"] == "visual_tree" && z["uid"] == uid)
                .count();
            let Ok(Some(mut tree)) = Tree::read_stream(&d.records[i..i + count], "visual_tree")
            else {
                continue;
            };
            let root = &tree.nodes[0];
            if (root.life, root.depth) != key
                || entity["frame"] != root.frame
                || entity["frames"] != root.total
            {
                continue;
            }
            if actor_matrices::transparent_branch(&tree, 0) {
                result.transparent.insert(key);
                result.actors.insert(key, Vec::new());
                continue;
            }
            let mut layers = Vec::new();
            // Old captures of recoloured dust contain only a white source
            // shape. Its colour cannot be recovered from the FX label.
            if entity["fx_label"] == "dust_custom" && !root.colour_sampled {
                continue;
            }
            let library = if entity["role"] == "animal" {
                "@animals"
            } else {
                "@pooled"
            };
            if dictionary(&cat.manifest.movies, &tree, 0, false, Some(library)).is_some() {
                // Render the origin shadow once via its independent checkbox.
                if library == "@animals"
                    && cat.manifest.sprites.iter().any(|sp| sp.orb_shadow(entity))
                    && let Some(first) = animals
                        .and_then(|w| w.stage.get(usize::from(root.frame - 1)))
                        .and_then(|page| page.first())
                    && let Some(n) = tree.nodes.iter_mut().find(|n| {
                        n.parent == Some(0)
                            && n.symbol == first.id
                            && n.depth.checked_add(16384) == Some(i32::from(first.depth))
                    })
                {
                    n.visible = false;
                }
                self.movie_layers(
                    ctx,
                    &tree,
                    0,
                    &cat.manifest.movies,
                    s,
                    &mut layers,
                    0,
                    false,
                    Some(library),
                    None,
                );
                result.actors.insert(key, layers);
            }
        }
    }
}

// Screen and level text share the same placement numbering as their tree.
// Missing, truncated or unreadable cells must not erase an authored glyph.
pub(in crate::gui) struct Caption {
    direct: bool,
    at: [f64; 2],
    text: String,
    size: f64,
    style: Option<(Align2, Color32)>,
}
impl Caption {
    pub(super) fn with_layout(self, field: &artwork::FieldLabel, n: &Node, opacity: f32) -> Self {
        let mut layout = Self::literal(field, n, opacity);
        layout.text = self.text;
        layout.direct = self.direct;
        layout
    }
    pub(super) fn literal(field: &artwork::FieldLabel, n: &Node, opacity: f32) -> Self {
        let [a, b, c, d, x, y] = n.matrix;
        let [u, v] = field.origin;
        let [r, g, blue, alpha] = if n.colour_sampled {
            let rgb = n.live_colour.unwrap_or([0.; 4]);
            std::array::from_fn(|i| (f32::from(field.colour[i]) * rgb[i] / 255.).round() as u8)
        } else {
            field.colour
        };
        let opacity = if n.colour_sampled { 1. } else { opacity };
        let anchor = match field.align {
            1 => Align2::RIGHT_TOP,
            2 => Align2::CENTER_TOP,
            _ => Align2::LEFT_TOP,
        };
        let colour = Color32::from_rgba_unmultiplied(
            r,
            g,
            blue,
            (alpha as f32 * opacity.clamp(0., 1.)) as u8,
        );
        Self {
            at: [a * u + c * v + x, b * u + d * v + y],
            direct: false,
            text: field.text.clone(),
            size: field.height * c.hypot(d),
            style: Some((anchor, colour)),
        }
    }
    pub(in crate::gui) fn draw(&self, p: &egui::Painter, view: &impl Fn(f64, f64) -> Pos2) {
        if self.text.is_empty() {
            return;
        }
        let [x, y] = self.at;
        let start = view(x, y);
        let height = start.distance(view(x, y + self.size));
        if !start.is_finite() || !height.is_finite() || height < 1.0 {
            return;
        }
        if let Some((align, colour)) = self.style {
            let centred = Align2([align.x(), egui::Align::Center]);
            if game_font::draw(
                p,
                start + Vec2::new(0., height * 0.5),
                centred,
                &self.text,
                height,
                colour,
            ) {
                return;
            }
        } else if game_font::draw(
            p,
            start + Vec2::splat(1.),
            Align2::LEFT_TOP,
            &self.text,
            height,
            Color32::BLACK,
        ) {
            game_font::draw(
                p,
                start,
                Align2::LEFT_TOP,
                &self.text,
                height,
                Color32::WHITE,
            );
            return;
        }
        let font = FontId::proportional(height.clamp(5., 72.));
        if let Some((align, colour)) = self.style {
            p.text(start, align, &self.text, font, colour);
            return;
        }
        p.text(
            start + Vec2::splat(1.),
            Align2::LEFT_TOP,
            &self.text,
            font.clone(),
            Color32::BLACK,
        );
        p.text(start, Align2::LEFT_TOP, &self.text, font, Color32::WHITE);
    }
}
pub(super) fn captions(
    rows: &[Value],
    tree: &Tree,
    tag: &str,
    dictionary: Option<&BTreeMap<u16, String>>,
) -> BTreeMap<usize, Caption> {
    let mut lines = BTreeMap::new();
    for row in rows
        .iter()
        .filter(|v| v["event"] == "display_text" && v["tree"] == tag)
    {
        let Some(index) = row["node"].as_u64().and_then(|n| usize::try_from(n).ok()) else {
            continue;
        };
        let Some(node) = tree.nodes.get(index).filter(|n| n.visible && !n.clip) else {
            continue;
        };
        let cell = &row["text"];
        // The live numeric buffer is authoritative. The script property
        // can still contain an earlier value after SetTextNumeric.
        // Null explicitly records an unreadable field. A cleared field
        // and a failed read both suppress the underlying template.
        let direct = row
            .get("native_text")
            .map_or_else(|| row["numeric_text"].is_i64(), Value::is_string);
        let text = if let Some(raw) = row.get("native_text") {
            raw.as_str()
                .unwrap_or_default()
                .replace("\r\n", "\n")
                .replace('\r', "\n")
        } else if let Some(n) = row["numeric_text"].as_i64() {
            n.to_string()
        } else if cell["status"] == "ok" {
            match &cell["value"] {
                Value::String(txt) if cell["string_status"] == 1 => {
                    castle_telemetry_studio::names::decoded(txt).replace('\r', "\n")
                }
                Value::Number(value) => value.to_string(),
                _ => continue,
            }
        } else if let Some(id) = assets::field_id(row)
            && let Some(label) = dictionary.and_then(|d| d.get(&id))
        {
            label.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            continue;
        };
        let [_, _, c, d, x, y] = node.matrix;
        let size = 16. * c.hypot(d);
        if size > 0. && size.is_finite() {
            lines.insert(
                index,
                Caption {
                    direct,
                    at: [x, y],
                    text,
                    size,
                    style: node.colour_sampled.then(|| {
                        let [r, g, b, a] = node.live_colour.unwrap_or([0.; 4]);
                        (
                            Align2::LEFT_TOP,
                            Color32::from_rgba_unmultiplied(
                                r.round() as u8,
                                g.round() as u8,
                                b.round() as u8,
                                a.round() as u8,
                            ),
                        )
                    }),
                },
            );
        }
    }
    lines
}

#[cfg(test)]
mod capture_tests {
    use super::*;
    fn sample_node() -> Node {
        Node {
            parent: None,
            symbol: 77,
            life: 0,
            depth: 0,
            frame: 0,
            total: 0,
            clip: false,
            own_visible: true,
            visible: true,
            game: false,
            matrix: [1., 0., 0., 1., 9., 70.],
            live_colour: None,
            colour_sampled: false,
            order: 0,
            key: 0,
            level: 0,
        }
    }

    #[test]
    fn only_main_stage_fader_block_needs_its_own_recorded_colour() {
        let placement = |id, depth, label: &str| {
            serde_json::from_value(serde_json::json!({
                "id": id, "depth": depth, "name": label, "mask": 0,
                "transform": [1, 0, 0, 1, 0, 0],
                "tint": {"multiplier": [1, 1, 1, 1], "offset": [0, 0, 0, 0]}
            }))
            .unwrap()
        };
        let mut w = World::default();
        w.stage.push(vec![placement(42, 450, "fader")]);
        w.clips.insert(42, vec![vec![placement(41, 1, "block")]]);
        let mut tree = Tree::default();
        for (parent, symbol, depth) in [(None, 0, 0), (Some(0), 42, 450), (Some(1), 41, 1)] {
            tree.nodes.push(Node {
                parent,
                symbol,
                depth: depth - 16384,
                frame: 1,
                total: 1,
                clip: true,
                ..sample_node()
            });
        }
        let skip = |stem: &str, world: &World, tree: &Tree| {
            let block = &tree.nodes[2];
            unrecorded_fade(stem, world, tree, block, name(world, tree, block))
        };
        assert!(skip("main", &w, &tree));
        assert!(!skip("level77", &w, &tree));
        tree.nodes[1].live_colour = Some(Default::default());
        assert!(skip("main", &w, &tree));
        tree.nodes[2].live_colour = Some(Default::default());
        assert!(!skip("main", &w, &tree));
        tree.nodes[2].live_colour = None;
        w.stage[0][0].name = "other".into();
        assert!(!skip("main", &w, &tree));
        w.stage[0][0].name = "fader".into();
        w.clips.get_mut(&42).unwrap()[0][0].name = "other".into();
        assert!(!skip("main", &w, &tree));
    }

    #[test]
    fn text_uses_only_the_visible_field_in_its_own_tree() {
        let mut sample = Tree::default();
        sample.nodes.push(sample_node());
        let mut rows = [
            serde_json::json!({"event":"display_text","tree":"screen_tree","node":0,"text":{"status":"ok","string_status":1,"value":"demo"}}),
        ];
        assert!(captions(&rows, &sample, "display_tree", None).is_empty());
        let result = captions(&rows, &sample, "screen_tree", None);
        assert_eq!(result[&0].at, [9., 70.]);
        assert_eq!(result[&0].text, "demo");
        sample.nodes[0].visible = false;
        assert!(captions(&rows, &sample, "screen_tree", None).is_empty());
        sample.nodes[0].visible = true;
        let labels = BTreeMap::from([(155u16, "recorded label".to_string())]);
        rows[0]["ntext"] = serde_json::json!({"status":"ok","value":155.0});
        assert_eq!(
            captions(&rows, &sample, "screen_tree", Some(&labels))[&0].text,
            "demo"
        );
        rows[0]["text"]["status"] = "missing".into();
        assert_eq!(
            captions(&rows, &sample, "screen_tree", Some(&labels))[&0].text,
            "recorded label"
        );
        for key in [0., -1., 155.5, 65536., 700.] {
            rows[0]["ntext"]["value"] = key.into();
            assert!(captions(&rows, &sample, "screen_tree", Some(&labels)).is_empty());
        }
        rows[0]["text"]["status"] = "ok".into();
        rows[0]["text"]["string_status"] = 2.into();
        assert!(captions(&rows, &sample, "screen_tree", None).is_empty());
        rows[0]["text"]["string_status"] = 1.into();
        for n in [0, -3, 28] {
            rows[0]["numeric_text"] = n.into();
            let observed = captions(&rows, &sample, "screen_tree", Some(&labels));
            assert_eq!(observed[&0].text, n.to_string());
            assert!(captions(&rows, &sample, "display_tree", Some(&labels)).is_empty());
        }
        for (raw, expected) in [
            (Value::Null, ""),
            ("".into(), ""),
            ("007".into(), "007"),
            ("莓 騎".into(), "莓 騎"),
        ] {
            rows[0]["native_text"] = raw;
            assert_eq!(
                captions(&rows, &sample, "screen_tree", Some(&labels))[&0].text,
                expected
            );
        }
    }
}
