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
    missing_pause_art: bool,
    hud_text_bottom: f64,
    missing_tally: bool,
    pub(super) captions: Vec<Caption>,
}

pub(super) fn recorded_pause(d: &Detail) -> bool {
    d.records.iter().rev().find(|r| r["event"] == "tick_end")
        .is_some_and(|r| r["scene"] == "pause")
}

// MAIN can contain the whole active level, including its EditText leaves.
// The two trees have different indices and coordinate spaces. Only the
// recorded parent allocation and depth plus the field's slot identify it.
fn field_key(tree: &Tree, index: usize) -> Option<(ActorKey, i32, u16)> {
    let field = tree.nodes.get(index)?;
    let parent = tree.nodes.get(field.parent?)?;
    (parent.life != 0 && !field.clip)
        .then_some(((parent.life, parent.depth), field.depth, field.symbol))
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

// 011, 013–022. A loaded movie can retain the outer placeholder ID and
// even the same root length through a phase change. For an unbound library
// require the complete authored subtree at the *recorded* playheads, down
// to a drawable leaf. A shared body symbol or an empty frame is insufficient.
fn exact_branch(w: &World, tree: &Tree, base: usize) -> bool {
    let Some(root) = tree.nodes.get(base) else { return false };
    if !root.clip || !root.visible || root.frame == 0 || root.total as usize != w.stage.len() {
        return false;
    }
    let Some(stage) = w.stage.get(usize::from(root.frame - 1)) else {
        return false;
    };
    let mut expected = stage.len();
    let mut seen = 0;
    let mut drawable = false;
    for n in tree.nodes[base + 1..].iter().take_while(|n| n.level > root.level) {
        let Some(parent) = n.parent.filter(|&i| i >= base) else { return false };
        let page = if parent == base {
            stage
        } else {
            let p = &tree.nodes[parent];
            let Some(page) = w.clips.get(&p.symbol)
                .and_then(|c| c.get(usize::from(p.frame.checked_sub(1)?))) else { return false };
            page
        };
        let Ok(depth) = u16::try_from(n.depth.saturating_add(16384)) else { return false };
        if page.binary_search_by_key(&depth, |p| p.depth).ok().map(|j| page[j].id) != Some(n.symbol) {
            return false;
        }
        if n.clip {
            let Some(frames) = w.clips.get(&n.symbol) else { return false };
            if frames.len() != usize::from(n.total) || n.frame == 0 || n.frame > n.total {
                return false;
            }
            expected += frames[usize::from(n.frame - 1)].len();
        } else if w.shapes.contains_key(&n.symbol) {
            drawable |= n.visible;
        } else if !w.captions.contains_key(&n.symbol) {
            return false;
        }
        seen += 1;
    }
    drawable && seen >= 2 && seen == expected
}

fn unique_actor_movie<'a>(
    movies: &'a BTreeMap<String, World>,
    tree: &Tree,
    base: usize,
) -> Option<&'a str> {
    let mut candidates = movies.iter()
        .filter(|(name, w)| name.starts_with("@actor-") && exact_branch(w, tree, base));
    let (name, _) = candidates.next()?;
    candidates.next().is_none().then_some(name.as_str())
}

// A dismounted animal or a detached character part can have its own
// display branch without an entity. The loader ID belongs to the level.
// Match the recorded stage, including each direct clip's timeline length.
pub(super) fn independent_movie<'a>(
    movies: &'a BTreeMap<String, World>,
    tree: &Tree,
    base: usize,
    plan: &Plan,
    other_fx: bool,
) -> Option<&'a str> {
    let root = tree.nodes.get(base)?;
    if !root.clip || !root.visible || root.life == 0 || root.depth < 0
        || root.frame == 0 || !tree.nodes.get(root.parent?)?.game
    {
        return None;
    }
    let allow_effect = other_fx && !plan.claimed.contains(&(root.life, root.depth));
    let mut matched = None;
    for (key, world) in movies {
        let character = matches!(key.as_str(), "@player" | "@player_new");
        if world.stage.len() != usize::from(root.total)
            || !(key.starts_with("@mount-") || character && allow_effect)
        {
            continue;
        }
        let stage = world.stage.get(usize::from(root.frame - 1))?;
        // Inactive player slots can contain a single persistent waterbox.
        if character && stage.len() < 2 {
            continue;
        }
        let recorded = tree.nodes[base + 1..].iter()
            .take_while(|n| n.level > root.level)
            .filter(|n| n.parent == Some(base))
            .map(|n| (n.depth, n.symbol, n.clip.then_some(usize::from(n.total))));
        let authored = stage.iter().map(|p| (
            i32::from(p.depth) - 16384, p.id, world.clips.get(&p.id).map(Vec::len),
        ));
        if !stage.is_empty() && recorded.eq(authored) {
            if matched.is_some() {
                return None;
            }
            matched = Some(key.as_str());
        }
    }
    matched
}

// When a level is being unloaded it can live exclusively in MAIN's screen
// tree. Require a unique stage match, independent of the next scene name.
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
        let Some(w) = &s.world else { continue };
        // Some endings leave a single clip on the final stage while MAIN
        // unloads the outgoing scene. Require the full nested display list,
        // including frame counts, depths and a visible shape, in that case.
        let single = !s.substitute
            && root.total > 1
            && root.frame == root.total
            && w.stage.last().is_some_and(|page| page.len() == 1)
            && exact_branch(w, tree, base);
        let minimum = if single { 1 } else { 2 };
        if !offer(movies.len() + 1 + i, s.name.as_str(), w, minimum) {
            return None;
        }
    }
    found
}
pub(super) fn dictionary<'a>(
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
        // MAIN and PAUSE can share a timeline length. A partial match in an
        // ordinary HUD widget is not enough to identify a pause menu.
        if stem == "pause" && score != stage.len() {
            continue;
        }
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

// Locate a recorded pause movie in its own context or below a loaded
// screen. There is no relationship to the Studio playback controls.
pub(super) fn pause_stage<'a>(
    movies: &'a BTreeMap<String, World>,
    tree: &Tree,
    recorded: bool,
) -> Option<(usize, (usize, &'a str, &'a World))> {
    if recorded {
        return tree.nodes.first()?.visible
            .then(|| dictionary(movies, tree, 0, false, Some("pause")))
            .flatten().map(|movie| (0, movie));
    }
    let total = movies.get("pause")?.stage.len();
    let mut stages = tree.nodes.iter().enumerate().filter_map(|(base, n)| {
        if !n.clip || !n.visible || usize::from(n.total) != total {
            return None;
        }
        let movie = dictionary(movies, tree, base, false, None)?;
        (movie.1 == "pause").then_some((base, movie))
    });
    let one = stages.next()?;
    stages.next().is_none().then_some(one)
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

// The game moves this helper to the bottom of the actor's display list.
// It can contain an opaque rectangle with no authored clip depth. Match
// the stage placement, not the shape shared with other parts of the movie.
fn actor_waterbox(stem: &str, n: &Node, label: &str) -> bool {
    n.clip
        && n.parent == Some(0)
        && label.eq_ignore_ascii_case("waterbox")
        && (matches!(stem, "@player" | "@player_new") || stem.starts_with("@actor-"))
}

// Match the recorded placement in this pose. Some animal poses begin with
// a bubble or the body instead of a shadow, and symbols can be reused.
fn filter_orb_shadow(
    tree: &mut Tree,
    page: &[artwork::Placement],
    separate: bool,
    enabled: bool,
) -> bool {
    let mut named = false;
    for (i, p) in page.iter().enumerate() {
        let shadow = p.name.eq_ignore_ascii_case("fake_shadow");
        // The separate atlas is built only for an unnamed first marker.
        if !shadow && !(separate && i == 0 && p.name.is_empty()) {
            continue;
        }
        if let Some(n) = tree.nodes.iter_mut().find(|n| {
            n.parent == Some(0) && n.symbol == p.id && n.depth == i32::from(p.depth) - 16384
        }) {
            named |= shadow;
            // A separate texture, when present, is drawn at ground level.
            // Never force the recorded clip on if the game hid it.
            n.visible &= enabled && !separate;
        }
    }
    named
}

// Display text references the original index in its own tree. Screen
// nodes retain that ordinal through nested movie loaders. Actor nodes
// keep their world depth, so resolve them from the original subtree base.
pub(super) enum MovieText<'a> {
    Screen {
        scenes: &'a [assets::Scene],
        lines: &'a mut BTreeMap<usize, Caption>,
    },
    Player {
        slot: u64,
        lines: &'a mut BTreeMap<usize, Caption>,
        output: &'a mut Vec<Caption>,
    },
}

// Both rendering and the Art list must use the same local parent indices.
pub(super) fn movie_tree(source: &Tree, base: usize) -> Tree {
    let root = &source.nodes[base];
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
    Tree {
        nodes,
        world_only: false,
    }
}

impl Browser {
    pub(super) fn screen_tree(&mut self, d: &Detail) -> Option<Arc<Tree>> {
        let at = (d.context, d.tick);
        for (last, tree) in [&self.screen_sample, &self.pause_screen_sample].into_iter().flatten() {
            if *last == at {
                return tree.clone();
            }
        }
        let tree = Tree::read_stream(&d.records, "screen_tree").ok().flatten().map(|mut tree| {
            // Screen preorder interleaves text and fades, independent of actor depth.
            for (i, node) in tree.nodes.iter_mut().enumerate() {
                node.order = i as i64;
            }
            Arc::new(tree)
        });
        // 010/023. Updating a menu frame must not evict the frozen game
        // tree, or the HUD and the menu both get decoded on every repaint.
        let cache = if recorded_pause(d) {
            &mut self.pause_screen_sample
        } else {
            &mut self.screen_sample
        };
        *cache = Some((at, tree.clone()));
        tree
    }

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
        mut text: Option<&mut MovieText<'_>>,
    ) -> bool {
        if depth >= 8 {
            return false;
        }
        let Some((slot, stem, w)) = dictionary(movies, source, base, sky, movie).or_else(|| {
            // 015. A pickup can load an animal under a text panel or FX
            // without a separate active orb entity. Keep its own matrix.
            if depth > 0 && movie.is_none() && !sky && settings.animals
                && movies.get("@animals").is_some_and(|w| exact_branch(w, source, base))
            {
                return dictionary(movies, source, base, false, Some("@animals"));
            }
            let MovieText::Screen { scenes, .. } = text.as_deref()? else {
                return None;
            };
            let scenes = *scenes;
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
        let mut tree = movie_tree(source, base);
        if stem == "@player" && self.legacy_player_matrices && !root.colour_sampled {
            actor_matrices::normalise(w, &mut tree.nodes);
        }
        let plan = Plan::build(w, &tree, &[]);
        let screen = matches!(text.as_deref(), Some(MovieText::Screen { .. }));
        let main = screen && depth == 0 && base == 0 && stem == "main";
        let pause = screen && stem == "pause";
        if depth == 0 && let Some(MovieText::Player { slot, .. }) = text.as_deref() {
            self.name_tags.observe(*slot);
        }
        let mut shown = vec![true; tree.nodes.len()];
        let mut caption_masks = CaptionMasks::default();
        let mut complete = true;
        let old = self.dictionary;
        self.dictionary = slot;
        for (i, n) in tree.nodes.iter().enumerate().skip(1) {
            let Some(p) = n.parent else { continue };
            let label = name(w, &tree, n);
            let ink = &plan.info[i];
            let overlay_visible = if depth == 0 && n.clip && n.visible && !ink.external
                && n.level == 2
                && let Some(MovieText::Player { slot, .. }) = text.as_deref()
            {
                if label == "itemselect" && item_wheel::verified(w, &tree, n) {
                    self.wheels.register(*slot, &tree, base, i) && settings.hud
                } else if name_tags::verified(w, &tree, n) {
                    self.name_tags.register(*slot, &tree, base, i)
                } else {
                    true
                }
            } else {
                true
            };
            let filters = if main {
                Some(&self.hud)
            } else if pause {
                Some(&self.pause)
            } else if sky && self.sky.stem == stem {
                Some(&self.sky)
            } else {
                None
            };
            shown[i] = shown[p] && overlay_visible
                && n.visible
                && (ink.external || filters.is_none_or(|f| {
                    !f.hidden.contains(&n.key) && !f.blocked.contains(&n.symbol)
                }))
                && !unrecorded_fade(stem, w, &tree, n, label)
                && (ink.stencil.is_some() || !actor_waterbox(stem, n, label))
                && (settings.vignettes || !label.to_ascii_lowercase().contains("vignette"));
            // Resolve native text only in its owning movie. A nested PAK
            // can reuse the very same symbol number for unrelated content.
            if !n.clip
                && let Some(fields) = text.as_deref_mut()
            {
                let visible =
                    shown[i] && ink.stencil.is_none() && ink.opacity > 0.;
                match fields {
                    MovieText::Screen { lines, .. } => {
                        let key = n.order as usize;
                        if let Some(line) = lines.get_mut(&key) {
                            if !visible
                                || (!ink.masks.is_empty() && ink.external)
                                || !caption_masks.apply(line, w, &tree, &plan, &shown, i)
                            {
                                lines.remove(&key);
                            } else if !ink.external
                                && (line.style.is_none() || n.colour_sampled)
                                && let Some(field) = w.captions.get(&n.symbol)
                            {
                                line.apply_layout(field, n, ink.opacity);
                            }
                            shown[i] = false;
                            continue;
                        }
                    }
                    MovieText::Player { lines, output, .. } if depth == 0 => {
                        if let Some(line) = lines.remove(&(base + i)) {
                            if visible
                                && !ink.external
                                && let Some(mut caption) =
                                    hud::player_field(w, &tree, n, line, ink.opacity)
                                && caption_masks.apply(&mut caption, w, &tree, &plan, &shown, i)
                            {
                                output.push(caption);
                            }
                            shown[i] = false;
                            continue;
                        }
                    }
                    _ => {}
                }
            }
            // The authored HUD name and its shadow contain width gauges
            // (e.g. fifteen Ms). Never draw a stand-in identity.
            if !n.clip
                && (label.eq_ignore_ascii_case("gamertag")
                    || label.eq_ignore_ascii_case("gamertagbg")
                    || w.captions.get(&n.symbol).is_some_and(|f| f.text.is_empty()))
            {
                shown[i] = false;
                continue;
            }
            if !shown[i] {
                continue;
            }
            if ink.external {
                if n.clip && !plan.info[p].external {
                    let start = layers.len();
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
                        text.as_deref_mut(),
                    );
                    // The nested movie indexed its nodes relative to this
                    // subtree. Restore the original display-list indices.
                    if base != 0 {
                        for part in &mut layers[start..] {
                            part.placement += base;
                        }
                    }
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
            match self.paint_tile(ctx, w, (n.symbol, n.symbol, 0), groups, ink.colour) {
                TilePaint::Clipped => continue,
                TilePaint::Failed => complete = false,
                TilePaint::Visible(tile) => layers.push(Layer {
                    rgb: modulation(n),
                    // Screen preorder stays global through any number of
                    // nested loaders. The level's sky uses its subtree base.
                    pick: if main || pause {
                        usize::try_from(n.order).ok()
                    } else {
                        sky.then_some(base + i)
                    },
                    placement: base + i,
                    reserve: ink.reserve,
                    depth: n.order,
                    tile,
                    matrix: n.matrix,
                    opacity: ink.opacity,
                }),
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
        // A map can be present entirely under MAIN's screen loader. Having
        // level artwork is not evidence of a world-space camera in this case.
        // Backdrops may extend well past the recorded screen dimensions.
        let screen_map = has_level
            && bounds.is_none()
            && !d.records.iter().any(|v| v["event"] == "display_tree")
            && d.records.iter().find(|v| v["event"] == "tick_end")
                .and_then(|v| v["scene"].as_str())
                .and_then(|scene| bundle?.manifest.scenes.iter().find(|s| s.name == scene))
                .and_then(|s| s.world.as_ref()?.map_id())
                .is_some();
        let mut screen = Screen {
            bounds,
            gameplay: (has_level && !screen_map)
                || d.records
                    .iter()
                    .any(|v| v["event"] == "entity" && v["role"] == "player"),
            ..Default::default()
        };
        let recorded = recorded_pause(d);
        if !s.hud && (recorded || screen.gameplay || !s.menus) {
            return screen;
        }
        let bundle = bundle.filter(|c| !c.manifest.movies.is_empty());
        if !recorded && bundle.is_none() {
            return screen;
        }
        let Some(tree) = self.screen_tree(d) else {
            return screen;
        };
        // 010. A separate PAUSE VM already identifies its movie. Require
        // its complete stage match even when another HUD has the same IDs.
        let source = recorded.then_some("pause");
        let root_movie = bundle.and_then(|c| dictionary(&c.manifest.movies, &tree, 0, false, source));
        let pause = matches!(root_movie, Some((_, "pause", _)));
        if !(if screen.gameplay || pause || recorded { s.hud } else { s.menus }) {
            return screen;
        }
        let get = |key| {
            d.records
                .iter()
                .find(|v| v["event"] == "camera_state")
                .and_then(|v| session::property(v, key))
                .filter(|&n| n > 0.)
        };
        let dimensions = get("GAME_WIDTH").zip(get("GAME_HEIGHT"));
        if pause || recorded {
            // The separate pause context may not publish the game's camera.
            // Its oversized backdrop extends beyond the logical 848×480
            // stage. Keep the caller's world-space camera when compositing.
            let (w, h) = dimensions.unwrap_or((848., 480.));
            screen.size = [w, h];
            screen.bounds.get_or_insert([0., w, 0., h]);
        } else if let Some((w, h)) = dimensions {
            screen.size = [w, h];
            // A loading fade may be much larger than the viewport.
            if !screen.gameplay
                || (screen.bounds.is_none()
                    && d.records.iter().any(|v| {
                        v["event"] == "tick_end" && crate::gui::capture_details::loading(v)
                    }))
            {
                screen.bounds = Some([0., w, 0., h]);
            }
        } else if let Some([l, r, t, b]) = bounds {
            screen.size = [r - l, b - t]
        }
        if recorded && !pause {
            // No matching artwork. Only show measured, visible fields.
            // Hidden templates and script strings are not menu selections.
            screen.missing_pause_art = true;
            screen.captions = captions(&d.records, &tree, "screen_tree", None)
                .into_values().filter(|line| line.direct && !line.text.is_empty()).collect();
            return screen;
        }
        let Some(bundle) = bundle else { return screen };
        let movies = &bundle.manifest.movies;
        let mut lines = captions(
            &d.records,
            &tree,
            "screen_tree",
            Some(&bundle.manifest.field_strings),
        );
        if screen.gameplay
            && let Some((_, "main", w)) = root_movie
        {
            (screen.hud_text_bottom, screen.missing_tally) = hud::populate(&tree, w, &mut lines);
        }
        // If the level was already sampled, keep it exclusively in world space.
        let scenes = if d.records.iter().any(|v| v["event"] == "display_tree") {
            &[][..]
        } else {
            bundle.manifest.scenes.as_slice()
        };
        let mut text = MovieText::Screen {
            scenes,
            lines: &mut lines,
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
                source,
                Some(&mut text),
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
                    Some(&mut text),
                );
            }
        }
        // A nested level is excluded from screen artwork above, but its raw
        // screen captions can survive an unresolved loader. Leave those
        // fields to the level pass, with its own layout, visibility and masks.
        // Keep screen-only observations, including older menu recordings.
        if has_level && !lines.is_empty()
            && let Some(level) = self.sample.as_deref()
            && level.at == (d.context, d.tick) && !level.legacy
        {
            let owned: BTreeSet<_> = d.records.iter()
                .filter(|v| v["event"] == "display_text" && v["tree"] == "display_tree")
                .filter_map(|v| {
                    let i = usize::try_from(v["node"].as_u64()?).ok()?;
                    if level.plan.info.get(i)?.external {
                        return None;
                    }
                    field_key(&level.tree, i)
                })
                .collect();
            lines.retain(|&i, _| field_key(&tree, i).is_none_or(|key| !owned.contains(&key)));
        }
        screen.captions = lines.into_values().collect();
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
    fn project(
        &self,
        [l, r, t, b]: [f64; 4],
        view: &impl Fn(f64, f64) -> Pos2,
        x: f64,
        y: f64,
    ) -> Pos2 {
        if self.size[0] > 0. && self.size[1] > 0. {
            view(l + x * (r - l) / self.size[0], t + y * (b - t) / self.size[1])
        } else {
            view(x, y)
        }
    }

    // Exactly the stationary, clipped camera projection used for drawing,
    // not the shaken level transform. Later screen art covers earlier text.
    pub(in crate::gui) fn clicked(
        &self,
        painter: &egui::Painter,
        pos: Pos2,
        view: &impl Fn(f64, f64) -> Pos2,
    ) -> Option<usize> {
        let [l, r, t, b] = self.bounds?;
        let rect = Rect::from_two_pos(view(l, t), view(r, b));
        let visible = rect.intersect(painter.clip_rect());
        if !rect.is_finite() || !visible.is_positive() || !visible.contains(pos) {
            return None;
        }
        let project = |x, y| self.project([l, r, t, b], view, x, y);
        let layer = self.layers.iter().rev()
            .find_map(|l| l.clicked(pos, &project).map(|i| (l.depth, i)));
        for line in self.captions.iter().rev() {
            if layer.is_some_and(|(depth, _)| depth > line.order) {
                break;
            }
            if line.hit(painter, pos, &project) {
                return Some(line.placement);
            }
        }
        layer.map(|(_, i)| i)
    }

    pub(in crate::gui) fn draw(
        &self,
        p: &egui::Painter,
        view: &impl Fn(f64, f64) -> Pos2,
        d: &Detail,
        s: &Settings,
        obstacles: &mut Vec<Rect>,
    ) {
        if self.missing_pause_art && !s.gameplay_only && s.hud {
            let label = format!("{} · {}\n{}", crate::gui::i18n::tr("Pause menu"), d.tick,
                crate::gui::i18n::tr("No matching screen artwork at this tick."));
            let width = (p.clip_rect().width() - 32.).clamp(60., 400.);
            let galley = p.layout(label, FontId::proportional(13.), Color32::WHITE, width);
            let area = Align2::CENTER_TOP.anchor_size(
                p.clip_rect().center_top() + Vec2::new(0., 12.), galley.size());
            let panel = area.expand(6.);
            p.rect_filled(panel, 4., Color32::from_rgba_unmultiplied(9, 20, 30, 230));
            p.galley(area.min, galley, Color32::WHITE);
            obstacles.push(panel);
        }
        let Some([l, r, t, b]) = self.bounds else {
            return;
        };
        let rect = Rect::from_two_pos(view(l, t), view(r, b));
        if !rect.is_finite() || !p.clip_rect().intersects(rect) {
            return;
        }
        let clip = p.with_clip_rect(rect);
        let project = |x, y| self.project([l, r, t, b], view, x, y);
        let first_hud = obstacles.len();
        // Interleave text and art. Later layers, including translucent
        // fades, must composite over the earlier text and its shadow.
        let mut captions = self.captions.as_slice();
        for layer in &self.layers {
            for line in before_layer(&mut captions, layer.depth) {
                line.draw(&clip, &project);
            }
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
        for line in captions {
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
        let mut player_fields = None;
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
            // Player names are emitted independently of the actor's layers.
            // Skip the whole branch before either artwork or captions are built.
            if result.hidden_actors.contains(key) {
                continue;
            }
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
            let bound = cat
                .sprite_with_record(v["role"].as_str().unwrap_or_default(), "", v, v)
                .filter(|r| r.properties.contains_key("@uid"))
                .map(|rule| format!("@{}", rule.source_id()));
            let movie = if let Some(name) = bound.as_deref() {
                // Prefer the identity's own exact dictionary. If a different
                // phase has been loaded into this same object, use that only
                // on an unambiguous full match. Older partial trees still go
                // through the original dictionary checks below.
                if movies.get(name).is_some_and(|w| exact_branch(w, tree, i)) {
                    name
                } else {
                    unique_actor_movie(movies, tree, i).unwrap_or(name)
                }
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
                let one = matches.next();
                if matches.next().is_some() {
                    continue;
                }
                if let Some(one) = one {
                    one
                } else if v["role"] == "enemy" && let Some(name) = unique_actor_movie(movies, tree, i) {
                    name
                } else {
                    continue;
                }
            };
            if !movies.contains_key(movie) {
                continue;
            }
            let mut layers = Vec::new();
            let mut overlay = Vec::new();
            let mut text = (s.players
                && v["role"] == "player"
                && v["display_visible"] != false
                && v["properties"]["active"]["value"] != false
                && v["properties"]["active"]["value"] != 0)
                .then(|| MovieText::Player {
                    slot: v["slot"].as_u64().unwrap_or_default(),
                    lines: player_fields
                        .get_or_insert_with(|| captions(&d.records, tree, "display_tree", None)),
                    output: &mut overlay,
                });
            let complete = self.movie_layers(
                ctx,
                tree,
                i,
                &cat.manifest.movies,
                s,
                &mut layers,
                0,
                false,
                Some(movie),
                text.as_mut(),
            );
            // A verified branch can contain just transparent zones during a
            // death flash. Preserve the blank rather than drawing a marker.
            if complete || !layers.is_empty() {
                for line in &mut overlay {
                    line.owner = Some(key);
                }
                result.captions.extend(overlay);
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
                && let Some(key) = ownership::actor_key(v)
                && !result.hidden_actors.contains(key)
            {
                if v["role"] == "animal"
                    && let Some(w) = animals
                    && v["frames"].as_u64() == Some(w.stage.len() as u64)
                    && let Some(frame) = v["frame"].as_u64().and_then(|f| u16::try_from(f).ok())
                    && w.empty_stage.contains(&frame)
                {
                    result.actors.entry(key).or_default();
                }
                picks.insert(uid, (v, key));
            }
        }
        for (i, v) in d.records.iter().enumerate() {
            if v["event"] != "visual_tree" || v["first"] != 0 {
                continue;
            }
            let Some(uid) = v["uid"].as_u64() else {
                continue;
            };
            let Some((entity, key)) = picks.remove(&uid) else {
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
            if let Some((_, _, w)) =
                dictionary(&cat.manifest.movies, &tree, 0, false, Some(library))
            {
                if library == "@animals"
                    && let Some(page) = w.stage.get(usize::from(root.frame - 1))
                {
                    let separate = cat.manifest.sprites.iter().any(|sp| sp.orb_shadow(entity));
                    let named = filter_orb_shadow(&mut tree, page, separate, s.orb_shadows);
                    if named && let Some(trace) = &mut self.audit {
                        trace.named_orb_shadows.insert(uid);
                    }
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

// A clip is local to this one recorded display tree. Reuse its decoded
// path across all the fields on the same scrolling panel for this tick.
#[derive(Default)]
pub(super) struct CaptionMasks(BTreeMap<usize, Option<[f64; 4]>>);

impl CaptionMasks {
    fn rectangle(w: &World, tree: &Tree, idx: usize) -> Option<[f64; 4]> {
        let n = tree.nodes.get(idx)?;
        let [a, b, c, d, x, y] = n.matrix;
        if !n.visible || n.clip || !((b == 0. && c == 0.) || (a == 0. && d == 0.)) {
            return None;
        }
        let [l, t, r, bottom] = w.rectangular_mask(n.symbol)?;
        let (x0, x1) = (x + a * l + c * t, x + a * r + c * bottom);
        let (y0, y1) = (y + b * l + d * t, y + b * r + d * bottom);
        let rect = [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)];
        (rect.iter().all(|v| v.is_finite()) && rect[0] < rect[2] && rect[1] < rect[3])
            .then_some(rect)
    }

    pub(super) fn apply(
        &mut self,
        line: &mut Caption,
        w: &World,
        tree: &Tree,
        plan: &Plan,
        enabled: &[bool],
        leaf: usize,
    ) -> bool {
        for key in &plan.info[leaf].masks {
            // Never replace a union of distinct paths with a bounding box.
            let Some([part]) = plan.stencils.get(key).map(Vec::as_slice) else {
                return false;
            };
            if !enabled[*part] || plan.info[*part].external {
                return false;
            }
            let Some(mut rect) = *self
                .0
                .entry(*part)
                .or_insert_with(|| Self::rectangle(w, tree, *part))
            else {
                return false;
            };
            if let Some([x0, y0, x1, y1]) = line.clip {
                rect = [
                    x0.max(rect[0]),
                    y0.max(rect[1]),
                    x1.min(rect[2]),
                    y1.min(rect[3]),
                ];
                if rect[0] >= rect[2] || rect[1] >= rect[3] {
                    return false;
                }
            }
            line.clip = Some(rect);
        }
        true
    }
}

// Screen and level text share the same placement numbering as their tree.
// Missing, truncated or unreadable cells must not erase an authored glyph.
pub(in crate::gui) struct Caption {
    pub(super) order: i64,
    pub(super) placement: usize,
    pub(super) owner: Option<ActorKey>,
    direct: bool,
    at: [f64; 2],
    text: String,
    size: f64,
    size_x: f64,
    style: Option<(Align2, Color32)>,
    clip: Option<[f64; 4]>,
}
fn before_layer<'a>(rest: &mut &'a [Caption], depth: i64) -> &'a [Caption] {
    let mut count = 0;
    while rest.get(count).is_some_and(|line| line.order < depth) {
        count += 1;
    }
    let (before, after) = rest.split_at(count);
    *rest = after;
    before
}
impl Caption {
    fn apply_layout(&mut self, field: &artwork::FieldLabel, n: &Node, opacity: f32) {
        let layout = Self::literal(field, n, opacity);
        self.at = layout.at;
        self.size = layout.size;
        self.size_x = layout.size_x;
        self.style = layout.style;
    }
    pub(super) fn with_layout(
        mut self,
        field: &artwork::FieldLabel,
        n: &Node,
        opacity: f32,
    ) -> Self {
        self.apply_layout(field, n, opacity);
        self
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
            order: n.order,
            placement: 0,
            owner: None,
            at: [a * u + c * v + x, b * u + d * v + y],
            direct: false,
            clip: None,
            text: field.text.clone(),
            size: field.height * c.hypot(d),
            size_x: field.height * a.hypot(b),
            style: Some((anchor, colour)),
        }
    }
    fn clip_bounds(
        p: &egui::Painter,
        [l, t, r, b]: [f64; 4],
        view: &impl Fn(f64, f64) -> Pos2,
    ) -> Option<Rect> {
        let a = view(l, t);
        let next = view(r, t);
        let c = view(r, b);
        // Unsupported rotated stencils must suppress both drawing and picking.
        if !((a.y == next.y && next.x == c.x) || (a.x == next.x && next.y == c.y)) {
            return None;
        }
        let bounds = Rect::from_two_pos(a, c).intersect(p.clip_rect());
        (bounds.is_finite() && bounds.is_positive()).then_some(bounds)
    }
    pub(super) fn hit(&self, p: &egui::Painter, pos: Pos2, view: &impl Fn(f64, f64) -> Pos2) -> bool {
        let opacity = self.style.map_or(255, |(_, colour)| colour.a());
        if self.text.is_empty()
            || opacity <= 8
            || self.clip.is_some_and(|clip| {
                Self::clip_bounds(p, clip, view).is_none_or(|bounds| !bounds.contains(pos))
            })
        {
            return false;
        }
        let [x, y] = self.at;
        let start = view(x, y);
        let height = start.distance(view(x, y + self.size));
        let width = start.distance(view(x + self.size_x, y));
        let em = Vec2::new(width, height);
        if !start.is_finite() || !em.is_finite() || height < 1. || width <= 0. {
            return false;
        }
        let (at, align) = self.style.map_or((start, Align2::LEFT_TOP), |(a, _)| {
            (start + Vec2::new(0., height * 0.5), Align2([a.x(), egui::Align::Center]))
        });
        game_font::hit(p, at, align, &self.text, em, pos, opacity).unwrap_or_else(|| {
            let font = FontId::proportional(height.clamp(5., 72.));
            let galley = p.layout_no_wrap(self.text.clone(), font, Color32::WHITE);
            let anchor = self.style.map_or(Align2::LEFT_TOP, |(a, _)| a);
            anchor.anchor_size(start, galley.size()).contains(pos)
        })
    }

    pub(in crate::gui) fn draw(&self, p: &egui::Painter, view: &impl Fn(f64, f64) -> Pos2) {
        if self.text.is_empty() {
            return;
        }
        let clipped;
        let p = if let Some(clip) = self.clip {
            let Some(bounds) = Self::clip_bounds(p, clip, view) else {
                return;
            };
            clipped = p.with_clip_rect(bounds);
            &clipped
        } else {
            p
        };
        let [x, y] = self.at;
        let start = view(x, y);
        let height = start.distance(view(x, y + self.size));
        let width = start.distance(view(x + self.size_x, y));
        let em = Vec2::new(width, height);
        if !start.is_finite() || !em.is_finite() || height < 1.0 || width <= 0. {
            return;
        }
        if let Some((align, colour)) = self.style {
            let centred = Align2([align.x(), egui::Align::Center]);
            if game_font::draw(
                p,
                start + Vec2::new(0., height * 0.5),
                centred,
                &self.text,
                em,
                colour,
            ) {
                return;
            }
        } else if game_font::draw(
            p,
            start + Vec2::splat(1.),
            Align2::LEFT_TOP,
            &self.text,
            em,
            Color32::BLACK,
        ) {
            game_font::draw(
                p,
                start,
                Align2::LEFT_TOP,
                &self.text,
                em,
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
        let [a, b, c, d, x, y] = node.matrix;
        let size = 16. * c.hypot(d);
        if size > 0. && size.is_finite() {
            lines.insert(
                index,
                Caption {
                    order: node.order,
                    placement: index,
                    owner: None,
                    direct,
                    at: [x, y],
                    clip: None,
                    text,
                    size,
                    size_x: 16. * a.hypot(b),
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
    fn nested_map_fields_draw_once_and_do_not_hide_separate_hud_text() {
        let clip = |parent, life, level| Node {
            parent, life, level, clip: true, frame: 1, total: 1, ..sample_node()
        };
        let field = |parent, depth, symbol| Node {
            parent: Some(parent), depth, symbol, level: 2, ..sample_node()
        };
        let labels = ["Stats", "Return Home", "Celebration"];
        let mut level = Tree::default();
        level.nodes.push(clip(None, 71, 0));
        let mut screen = Tree::default();
        screen.nodes.extend([clip(None, 0, 0), clip(Some(0), 71, 1)]);
        let mut records = Vec::new();
        let row = |tree: &str, node: usize, text: &str| serde_json::json!({
            "event": "display_text", "tree": tree, "node": node, "native_text": text
        });
        for (i, text) in labels.iter().enumerate() {
            level.nodes.push(Node { level: 1, ..field(0, i as i32, 24) });
            screen.nodes.push(field(1, i as i32, 24));
            records.push(row("display_tree", i + 1, text));
            records.push(row("screen_tree", i + 2, text));
        }
        // Same label and symbol in another slot, and in another clip.
        screen.nodes.extend([field(1, 5, 24), clip(Some(0), 72, 1), field(6, 0, 24)]);
        records.extend([row("screen_tree", 5, "Stats"), row("screen_tree", 7, "Stats")]);
        let mut d = Detail {
            context: 1, tick: 42, records, rng: vec![], state: None, state_phase: String::new(),
        };
        let ctx = egui::Context::default();
        let mut manifest = assets::Manifest::default();
        manifest.movies.insert("main".into(), World::default());
        let cat = assets::Catalog::new(manifest);
        let scene = assets::Scene { world: Some(World::default()), ..Default::default() };
        let mut settings = Settings::default();
        settings.artwork = true;
        settings.hud = true;
        let mut browser = Browser::default();
        let at = (d.context, d.tick);
        browser.screen_sample = Some((at, Some(Arc::new(screen))));
        let draw = |b: &mut Browser, d: &Detail| {
            b.screen(&ctx, d, Some(&cat), &settings, None, true)
                .captions.into_iter().map(|line| line.placement).collect::<Vec<_>>()
        };
        // Without a level sample the screen is the only source.
        assert_eq!(draw(&mut browser, &d), [2, 3, 4, 5, 7]);
        browser.sample = Some(Arc::new(Sample {
            at, plan: Plan::build(scene.world.as_ref().unwrap(), &level, &d.records),
            tree: level, legacy: false, status: "",
        }));
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let rendered = browser.view(
                ui, &scene, &d, &Info::default(), &settings, None, &HiddenActors::default(),
            );
            assert_eq!(rendered.captions.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), labels);
        });
        output.textures_delta.clear();
        assert_eq!(draw(&mut browser, &d), [5, 7]);
        // Legacy screen-only fields must survive even with a level tree.
        d.records.retain(|v| v["tree"] == "screen_tree");
        assert_eq!(draw(&mut browser, &d), [2, 3, 4, 5, 7]);
    }

    #[test]
    fn issues_011_014_016_017_019_unbound_enemy_requires_unique_recorded_art() {
        let (w, mut tree) = staged_enemy(20);
        let mut movies = BTreeMap::from([("@actor-candidate-ecorn".into(), w.clone())]);
        assert_eq!(unique_actor_movie(&movies, &tree, 1), Some("@actor-candidate-ecorn"));
        tree.nodes[2].total = 1;
        assert!(unique_actor_movie(&movies, &tree, 1).is_none());
        tree.nodes[2].total = 2;
        tree.nodes[3].visible = false;
        assert!(unique_actor_movie(&movies, &tree, 1).is_none());
        tree.nodes[3].visible = true;
        movies.insert("@actor-candidate-other".into(), w);
        assert!(unique_actor_movie(&movies, &tree, 1).is_none());
        movies.remove("@actor-candidate-other");
        tree.nodes.pop();
        assert!(unique_actor_movie(&movies, &tree, 1).is_none());
    }

    #[test]
    fn single_clip_ending_requires_a_unique_complete_outgoing_scene() {
        let (mut w, mut tree) = staged_enemy(20);
        tree.nodes[0].game = false;
        tree.nodes[1].depth = -16383;
        w.stage[0] = w.stage[1].clone();
        let mut scenes = vec![assets::Scene {
            name: "outgoing".into(), world: Some(w), ..Default::default()
        }];
        let movies = BTreeMap::new();
        let resolve = |scenes: &[assets::Scene], tree: &Tree| {
            screen_stage(&movies, scenes, tree, 1).map(|v| v.0)
        };
        assert_eq!(resolve(&scenes, &tree), Some(1));
        tree.nodes[1].frame = 1;
        assert_eq!(resolve(&scenes, &tree), None);
        tree.nodes[1].frame = 2;
        tree.nodes[3].symbol = 21;
        assert_eq!(resolve(&scenes, &tree), None);
        tree.nodes[3].symbol = 20;
        scenes[0].substitute = true;
        assert_eq!(resolve(&scenes, &tree), None);
        scenes[0].substitute = false;
        scenes.push(scenes[0].clone());
        assert_eq!(resolve(&scenes, &tree), None);
        scenes.pop();
        tree.nodes.pop();
        assert_eq!(resolve(&scenes, &tree), None);
    }

    // A stand-in display tree with one nested body selector. The root and
    // body IDs are shared by all variants. Only the current leaf differs.
    fn staged_enemy(symbol: u16) -> (World, Tree) {
        let place = |id: u16| -> artwork::Placement {
            serde_json::from_value(serde_json::json!({
                "id":id, "depth":1, "name":"", "mask":0,
                "transform":[1,0,0,1,0,0],
                "tint":{"multiplier":[1,1,1,1],"offset":[0,0,0,0]}
            })).unwrap()
        };
        let mut w = World::default();
        w.stage = vec![vec![], vec![place(7)]];
        w.clips.insert(7, vec![vec![place(symbol)], vec![place(symbol + 1)]]);
        for id in [symbol, symbol + 1] {
            w.shapes.insert(id, serde_json::from_value(serde_json::json!({
                "tag": 2, "bounds": [0., 0., 400., 200.],
                "data": "r0100000000001015400001e064384c8e09c3873800"
            })).unwrap());
        }
        let mut tree = Tree::default();
        tree.nodes = vec![
            Node { game: true, clip: true, ..sample_node() },
            Node { parent: Some(0), level: 1, clip: true, frame: 2, total: 2,
                life: 111, depth: 60, ..sample_node() },
            Node { parent: Some(1), level: 2, clip: true, frame: 1, total: 2,
                symbol: 7, depth: -16383, ..sample_node() },
            Node { parent: Some(2), level: 3, symbol, order: 60,
                depth: -16383, ..sample_node() },
        ];
        (w, tree)
    }

    #[test]
    fn buried_actor_stays_blank_until_it_emerges_from_its_stencil() {
        let (mut w, mut tree) = staged_enemy(20);
        let frame = &mut w.clips.get_mut(&7).unwrap()[0];
        frame[0].depth = 2;
        frame.insert(0, serde_json::from_value(serde_json::json!({
            "id":21, "depth":1, "name":"", "mask":2,
            "transform":[1,0,0,1,0,0],
            "tint":{"multiplier":[1,1,1,1],"offset":[0,0,0,0]}
        })).unwrap());
        tree.nodes.push(Node { depth: -16382, ..tree.nodes[3].clone() });
        tree.nodes[3].symbol = 21;
        let movies = BTreeMap::from([("@actor-corn".into(), w)]);
        let mut browser = Browser::default();
        let ctx = egui::Context::default();
        let render = |browser: &mut Browser, tree: &Tree| {
            let mut layers = Vec::new();
            let complete = browser.movie_layers(
                &ctx, tree, 1, &movies, &Settings::default(), &mut layers, 0, false,
                Some("@actor-corn"), None,
            );
            (complete, layers.len())
        };
        // Both early rejection and a fully clipped raster (inside the 3 px
        // bounds guard) must suppress the standing sprite, including on seek.
        for (dy, count) in [(100., 0), (12., 0), (0., 1), (12., 0), (100., 0)] {
            tree.nodes[4].matrix[5] = tree.nodes[3].matrix[5] + dy;
            assert_eq!(render(&mut browser, &tree), (true, count));
        }
        tree.nodes[4].symbol = 99;
        assert_eq!(render(&mut browser, &tree), (false, 0));
    }

    #[test]
    fn issues_013_018_020_021_022_recorded_variant_and_animation_follow_seeking() {
        let (normal, mut tree) = staged_enemy(20);
        let (stone, _) = staged_enemy(30);
        let mut manifest = assets::Manifest::default();
        manifest.movies.insert("@actor-normal".into(), normal);
        manifest.movies.insert("@actor-stone".into(), stone);
        manifest.sprites.push(assets::Sprite {
            animation: None, role: "enemy".into(), scene: String::new(),
            properties: BTreeMap::from([("@context".into(), 1.into()), ("@uid".into(), 5.into())]),
            image: "actor-normal".into(), size: [10., 10.], pivot: [0.5, 1.],
        });
        let cat = assets::Catalog::new(manifest);
        let mut d = Detail {
            context: 1, tick: 0, rng: vec![], state: None, state_phase: String::new(),
            records: vec![serde_json::json!({
                "event":"entity","context":1,"role":"enemy","allocation_cookie":111,
                "display_depth":60,"uid":5,"frame":2,"frames":2
            })],
        };
        let ctx = egui::Context::default();
        let mut browser = Browser::default();
        let mut textures = BTreeMap::new();
        for (tick, leaf) in [(1, 20u16), (2, 21), (3, 30), (4, 31), (1, 20), (4, 31), (3, 30)] {
            d.tick = tick;
            tree.nodes[2].frame = 1 + leaf % 2;
            tree.nodes[3].symbol = leaf;
            let mut rendered = Rendered::default();
            browser.draw_external(&ctx, &d, &cat, &tree, &Settings::default(), &mut rendered);
            let layers = rendered.actor(&d.records[0]).unwrap();
            assert_eq!(layers.len(), 1);
            let texture = layers[0].tile.image.id();
            if let Some(prior) = textures.insert(leaf, texture) {
                assert_eq!(texture, prior);
            }
        }
        assert_eq!(textures.len(), 4);
        assert_ne!(textures[&20], textures[&30]);
    }

    #[test]
    fn issue_015_pickup_under_a_text_panel_uses_the_recorded_animal_placement() {
        let (animal, mut tree) = staged_enemy(20);
        tree.nodes[0].game = false;
        tree.nodes[0].frame = 1;
        tree.nodes[0].total = 1;
        tree.nodes[1].depth = -16383;
        let mut panel = World::default();
        let mut placeholder = animal.stage[1][0].clone();
        placeholder.id = tree.nodes[1].symbol;
        panel.stage.push(vec![placeholder]);
        let movies = BTreeMap::from([("main".into(), panel), ("@animals".into(), animal)]);
        let mut layers = Vec::new();
        let mut settings = Settings::default();
        settings.animals = true;
        let mut browser = Browser::default();
        let ctx = egui::Context::default();
        assert!(browser.movie_layers(
            &ctx, &tree, 0, &movies, &settings, &mut layers, 0, false, Some("main"), None,
        ));
        assert_eq!(layers.len(), 1);
        assert_eq!(layers[0].matrix, tree.nodes[3].matrix);
        layers.clear();
        settings.animals = false;
        browser.movie_layers(
            &ctx, &tree, 0, &movies, &settings, &mut layers, 0, false, Some("main"), None,
        );
        assert!(layers.is_empty());
    }

    #[test]
    fn mount_uses_its_own_recorded_pose_and_requires_one_exact_stage() {
        let placement = |id: u16, depth: u16| -> artwork::Placement {
            serde_json::from_value(serde_json::json!({
                "id":id, "depth":depth, "name":"", "mask":0,
                "transform":[1,0,0,1,0,0],
                "tint":{"multiplier":[1,1,1,1],"offset":[0,0,0,0]}
            })).unwrap()
        };
        let mut w = World { stage: vec![vec![]; 7], ..Default::default() };
        w.stage[3] = vec![placement(3, 1), placement(42, 3)];
        w.stage[1] = vec![placement(3, 1), placement(34, 3), placement(35, 18)];
        for (id, total) in [(3, 2), (42, 16), (34, 1), (35, 1)] {
            w.clips.insert(id, vec![vec![]; total]);
        }
        let mut movies = BTreeMap::from([("@mount-test".to_owned(), w.clone())]);
        let clip = |depth, symbol, total| Node {
            clip: true, frame: 1, total, parent: Some(1), level: 2,
            depth: depth - 16384, symbol, ..sample_node()
        };
        let mut tree = Tree {
            nodes: vec![
                Node { game: true, clip: true, ..sample_node() },
                Node { parent: Some(0), level: 1, life: 23, depth: 20, clip: true,
                    frame: 4, total: 7, ..sample_node() },
                clip(1, 3, 2), clip(3, 42, 16),
            ],
            ..Default::default()
        };
        assert_eq!(independent_movie(&movies, &tree, 1, &Plan::default(), false), Some("@mount-test"));
        tree.nodes[3].total = 15;
        assert!(independent_movie(&movies, &tree, 1, &Plan::default(), false).is_none());
        tree.nodes[1].frame = 2;
        tree.nodes[3] = clip(3, 34, 1);
        assert!(independent_movie(&movies, &tree, 1, &Plan::default(), false).is_none());
        tree.nodes.push(clip(18, 35, 1));
        assert_eq!(independent_movie(&movies, &tree, 1, &Plan::default(), false), Some("@mount-test"));
        movies.insert("@mount-other".into(), w);
        assert!(independent_movie(&movies, &tree, 1, &Plan::default(), false).is_none());
        assert!(independent_movie(&BTreeMap::new(), &tree, 1, &Plan::default(), false).is_none());
    }

    #[test]
    fn detached_character_branch_uses_recorded_shape_once_without_an_entity() {
        let place = |id, depth, name: &str| -> artwork::Placement {
            serde_json::from_value(serde_json::json!({
                "id":id, "depth":depth, "name":name, "mask":0,
                "transform":[1,0,0,1,0,0],
                "tint":{"multiplier":[1,1,1,1],"offset":[0,0,0,0]}
            })).unwrap()
        };
        let mut w = World { stage: vec![vec![]; 4], ..Default::default() };
        w.stage[2] = vec![place(1, 1, "shadow"), place(2, 5, "body")];
        w.clips.insert(1, vec![vec![]]);
        w.clips.insert(2, vec![vec![], vec![place(3, 1, "")]]);
        w.shapes.insert(3, serde_json::from_value(serde_json::json!({
            "tag": 2, "bounds": [0., 0., 400., 200.],
            "data": "r0100000000001015400001e064384c8e09c3873800"
        })).unwrap());
        let mut movies = BTreeMap::from([("@player".into(), w.clone())]);
        let mut tree = Tree::default();
        tree.nodes = vec![
            Node { game: true, clip: true, ..sample_node() },
            Node { parent: Some(0), level: 1, clip: true, frame: 3, total: 4,
                life: 33, depth: 42, ..sample_node() },
            Node { parent: Some(1), level: 2, clip: true, frame: 1, total: 1,
                symbol: 1, depth: -16383, ..sample_node() },
            Node { parent: Some(1), level: 2, clip: true, frame: 2, total: 2,
                symbol: 2, depth: -16379, ..sample_node() },
            Node { parent: Some(3), level: 3, symbol: 3, depth: -16383, order: 42,
                ..sample_node() },
        ];
        let level = World::default();
        let plan = Plan::build(&level, &tree, &[]);
        assert!(independent_movie(&movies, &tree, 1, &plan, false).is_none());
        let stem = independent_movie(&movies, &tree, 1, &plan, true).unwrap();
        assert_eq!(stem, "@player");
        let mut layers = Vec::new();
        assert!(Browser::default().movie_layers(
            &egui::Context::default(), &tree, 1, &movies, &Settings::default(),
            &mut layers, 0, false, Some(stem), None,
        ));
        assert_eq!(layers.len(), 1);
        assert_eq!((layers[0].depth, layers[0].placement), (42, 4));
        assert_eq!(layers[0].matrix, tree.nodes[4].matrix);
        let actor = serde_json::json!({
            "event":"entity","role":"enemy","allocation_cookie":33,"display_depth":42
        });
        let owned = Plan::build(&level, &tree, &[actor]);
        assert!(independent_movie(&movies, &tree, 1, &owned, true).is_none());
        movies.insert("@player_new".into(), w);
        assert!(independent_movie(&movies, &tree, 1, &plan, true).is_none());
    }

    #[test]
    fn pause_movie_uses_recorded_screen_order_and_independent_visibility() {
        let place = |id, depth| -> artwork::Placement {
            serde_json::from_value(serde_json::json!({
                "id":id, "depth":depth, "name":"", "mask":0,
                "transform":[1,0,0,1,0,0],
                "tint":{"multiplier":[1,1,1,1],"offset":[0,0,0,0]}
            })).unwrap()
        };
        let mut main = World::default();
        main.stage.push(vec![place(54, 1), place(13, 2), place(54, 3)]);
        main.clips.insert(13, vec![vec![]]);
        let mut pause = World::default();
        pause.stage = vec![vec![]; 5];
        pause.stage[1] = vec![place(54, 1), place(626, 4)];
        pause.clips.insert(626, vec![vec![place(54, 1)]]);
        for w in [&mut main, &mut pause] {
            w.shapes.insert(54, serde_json::from_value(serde_json::json!({
                "tag":2, "bounds":[0,0,400,200], "data":"r0100000000001015400001e064384c8e09c3873800"
            })).unwrap());
        }
        let movies = BTreeMap::from([("main".to_owned(), main), ("pause".to_owned(), pause)]);
        let node = |parent, symbol, depth, frame, total, level, order| Node {
            parent, symbol, depth: depth - 16384, frame, total, level, order,
            key: order as u64, clip: total > 0, ..sample_node()
        };
        let mut tree = Tree {
            nodes: vec![
                node(None, 0, 0, 1, 1, 0, 0),
                node(Some(0), 54, 1, 0, 0, 1, 1),
                node(Some(0), 13, 2, 2, 5, 1, 2),
                node(Some(2), 54, 1, 0, 0, 2, 3),
                node(Some(2), 626, 4, 1, 1, 2, 4),
                node(Some(4), 54, 1, 0, 0, 3, 5),
                node(Some(0), 54, 3, 0, 0, 1, 6),
            ],
            ..Default::default()
        };
        let mut browser = Browser::default();
        let ctx = egui::Context::default();
        let render = |browser: &mut Browser, tree: &Tree| {
            let mut layers = Vec::new();
            let mut lines = BTreeMap::new();
            let mut text = MovieText::Screen { scenes: &[], lines: &mut lines };
            browser.movie_layers(
                &ctx, tree, 0, &movies, &Settings::default(), &mut layers, 0,
                false, None, Some(&mut text),
            );
            layers.iter().map(|layer| layer.pick.unwrap()).collect::<Vec<_>>()
        };
        assert_eq!(pause_stage(&movies, &tree, false).unwrap().0, 2);
        assert_eq!(render(&mut browser, &tree), [1, 3, 5, 6]);
        browser.pause.hidden.insert(4);
        assert_eq!(render(&mut browser, &tree), [1, 3, 6]);
        browser.pause.blocked.insert(54);
        assert_eq!(render(&mut browser, &tree), [1, 6]);
        let mut root = movie_tree(&tree, 2);
        assert_eq!(pause_stage(&movies, &root, true).unwrap().0, 0);
        tree.nodes[2].visible = false;
        assert!(pause_stage(&movies, &tree, false).is_none());
        tree.nodes[2].visible = true;
        tree.nodes[4].depth += 1;
        assert!(pause_stage(&movies, &tree, false).is_none());

        // A separately recorded pause stage has its own screen indices
        // and may have no camera fields. It fits over the frozen game.
        for (i, n) in root.nodes.iter_mut().enumerate() {
            n.order = i as i64;
        }
        let mut manifest = assets::Manifest::default();
        manifest.movies = movies;
        // 010. A shared stage signature stays ambiguous in a generic
        // loader, but tick_end identifies a separately recorded pause.
        let duplicate = manifest.movies["pause"].clone();
        manifest.movies.insert("main".into(), duplicate);
        assert!(dictionary(&manifest.movies, &root, 0, false, None).is_none());
        assert_eq!(pause_stage(&manifest.movies, &root, true).unwrap().1.1, "pause");
        let cat = assets::Catalog::new(manifest);
        let d = Detail {
            context: 4, tick: 1, records: vec![serde_json::json!({
                "event":"tick_end", "scene":"pause"
            })],
            rng: vec![], state: None, state_phase: String::new(),
        };
        let mut browser = Browser::default();
        browser.screen_sample = Some(((d.context, d.tick), Some(Arc::new(root))));
        let mut settings = Settings::default();
        settings.menus = false;
        settings.hud = true;
        let screen = browser.screen(&ctx, &d, Some(&cat), &settings, None, false);
        assert_eq!(screen.bounds, Some([0., 848., 0., 480.]));
        assert_eq!(screen.layers.iter().map(|l| l.pick).collect::<Vec<_>>(), [Some(1), Some(3)]);
        let camera = Some([80., 928., -630., -150.]);
        let screen = browser.screen(&ctx, &d, Some(&cat), &settings, camera, false);
        assert_eq!(screen.bounds, camera);
        assert_eq!(screen.size, [848., 480.]);
        settings.hud = false;
        settings.menus = true;
        assert!(browser.screen(&ctx, &d, Some(&cat), &settings, camera, false).layers.is_empty());
    }

    #[test]
    fn issue_010_pause_without_a_matching_pack_keeps_only_visible_native_text() {
        // The stage slots and timeline lengths match the recorded menu.
        // Use synthetic text and a hidden dynamic child for the regression.
        let mut bytes = vec![];
        for (parent, symbol, depth, frame, total, flags) in [
            (0u16, 0u16, 0i32, 2u16, 4u16, 15u16),
            (1, 20, -16383, 0, 0, 2),
            (1, 556, -16382, 25, 264, 3),
            (1, 276, 2003, 17, 29, 1),
            (4, 22, -16383, 0, 0, 2),
            (1, 23, 3001, 0, 0, 2),
            (1, 24, 3002, 0, 0, 2),
        ] {
            bytes.extend(parent.to_le_bytes());
            bytes.extend(symbol.to_le_bytes());
            bytes.extend(depth.to_le_bytes());
            for v in [frame, total, 0, flags] { bytes.extend(v.to_le_bytes()); }
            for v in [100f32, 100., 0., 0., 0., 0.] { bytes.extend(v.to_le_bytes()); }
            bytes.extend(0u32.to_le_bytes());
        }
        let menu = Detail {
            context: 4, tick: 25, rng: vec![], state: None, state_phase: String::new(),
            records: vec![
                serde_json::json!({"event":"screen_tree", "first":0, "flags":5,
                    "nodes":container::hex(&bytes)}),
                serde_json::json!({"event":"display_text","tree":"screen_tree","node":4,"native_text":"hidden"}),
                serde_json::json!({"event":"display_text","tree":"screen_tree","node":5,"native_text":"visible"}),
                serde_json::json!({"event":"display_text","tree":"screen_tree","node":6,
                    "text":{"status":"ok","string_status":1,"value":"template"}}),
                serde_json::json!({"event":"tick_end","scene":"pause"}),
            ],
        };
        let ctx = egui::Context::default();
        let camera = Some([80., 928., -630., -150.]);
        let mut browser = Browser::default();
        let mut settings = Settings { hud: true, menus: false, ..Settings::default() };
        let screen = browser.screen(&ctx, &menu, None, &settings, camera, false);
        assert!(screen.missing_pause_art && screen.layers.is_empty());
        assert_eq!(screen.bounds, camera);
        assert_eq!(screen.size, [848., 480.]);
        assert_eq!(screen.captions.len(), 1);
        assert_eq!(screen.captions[0].text, "visible");
        settings.hud = false;
        settings.menus = true;
        let disabled = browser.screen(&ctx, &menu, None, &settings, camera, false);
        assert!(!disabled.missing_pause_art && disabled.captions.is_empty());

        // 023. Each independent clock keeps one decoded tree, even when
        // the library and viewport alternate reads within a single repaint.
        let mut game = menu.clone();
        game.context = 10;
        game.tick = 14015;
        game.records.last_mut().unwrap()["scene"] = "level15".into();
        let hud = browser.screen_tree(&game).unwrap();
        let previous = browser.screen_tree(&menu).unwrap();
        let next = Detail { tick: 26, ..menu };
        assert!(!Arc::ptr_eq(&previous, &browser.screen_tree(&next).unwrap()));
        assert!(Arc::ptr_eq(&hud, &browser.screen_tree(&game).unwrap()));
    }

    #[test]
    fn screen_clicks_follow_camera_clip_paint_order_and_alpha() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let texture = ui.ctx().load_texture(
                "HUD test",
                egui::ColorImage::new([2, 1], vec![Color32::WHITE; 2]),
                egui::TextureOptions::NEAREST,
            );
            let layer = |index, alpha: [u8; 2], opacity| Layer {
                rgb: Color32::WHITE, pick: Some(index), placement: index,
                reserve: false, depth: index as i64,
                tile: Tile {
                    alpha: Arc::from(alpha), image: texture.clone(),
                    rect: [0., 0., 100., 80.], cost: 10,
                },
                matrix: [1., 0., 0., 1., 0., 0.], opacity,
            };
            let mut screen = Screen {
                bounds: Some([25., 225., 40., 120.]),
                size: [100., 80.],
                layers: vec![
                    layer(2, [255, 255], 0.22), // insane_overlay
                    layer(4, [255, 0], 1.),     // hud1
                    layer(10, [255, 255], 0.),
                ],
                ..Default::default()
            };
            let view = |x: f64, y: f64| Pos2::new(x as f32, y as f32);
            let pick = |s: &Screen, x| s.clicked(ui.painter(), Pos2::new(x, 60.), &view);
            assert_eq!(pick(&screen, 50.), Some(4));
            assert_eq!(pick(&screen, 170.), Some(2)); // idle go_arrow is empty
            assert_eq!(pick(&screen, 23.), None);

            // The hand is drawn only at x=165..185, y=50..70. Its transparent
            // half must pass through to the filter while the opaque half wins.
            let mut hand = layer(6, [255, 0], 1.);
            hand.matrix = [0.1, 0., 0., 0.25, 70., 10.];
            screen.layers.push(hand);
            assert_eq!(pick(&screen, 170.), Some(6));
            assert_eq!(pick(&screen, 180.), Some(2));
            assert_eq!(pick(&screen, 200.), Some(2));
            let clipped = ui.painter().with_clip_rect(Rect::from_min_max(
                Pos2::new(25., 40.), Pos2::new(160., 120.),
            ));
            assert_eq!(screen.clicked(&clipped, Pos2::new(170., 60.), &view), None);
            screen.layers[0].opacity = 0.;
            assert_eq!(pick(&screen, 180.), None);
            assert_eq!(pick(&screen, 200.), None);
            assert_eq!(screen.clicked(ui.painter(), Pos2::new(170., 75.), &view), None);
        });
        out.textures_delta.clear();
    }

    #[test]
    fn orb_shadow_switch_matches_only_the_current_stage_placement() {
        let place = |id: u16, depth: u16, name: &str| -> artwork::Placement {
            serde_json::from_value(serde_json::json!({
                "id": id, "depth": depth, "name": name, "mask": 0,
                "transform": [1, 0, 0, 1, 0, 0],
                "tint": {"multiplier": [1, 1, 1, 1], "offset": [0, 0, 0, 0]}
            }))
            .unwrap()
        };
        let child = |symbol, depth| Node {
            parent: Some(0),
            symbol,
            depth: depth - 16384,
            clip: true,
            ..sample_node()
        };
        let mut tree = Tree::default();
        tree.nodes = vec![sample_node(), child(2, 1), child(7, 3), child(2, 5)];
        let page = [place(2, 1, "fake_shadow"), place(7, 3, "bubble")];
        assert!(filter_orb_shadow(&mut tree, &page, false, true));
        assert!(tree.nodes[1].visible);
        assert!(filter_orb_shadow(&mut tree, &page, false, false));
        assert!(!tree.nodes[1].visible);
        assert!(tree.nodes[2].visible && tree.nodes[3].visible);
        assert!(filter_orb_shadow(&mut tree, &page, false, true));
        assert!(!tree.nodes[1].visible);

        // Frame 23 starts with a bubble. Even a mismatched atlas must
        // never make its first named placement disappear.
        tree.nodes.remove(1);
        assert!(!filter_orb_shadow(&mut tree, &page[1..], true, false));
        assert!(tree.nodes.iter().all(|n| n.visible));
        assert!(!filter_orb_shadow(
            &mut tree,
            &[place(7, 3, "")],
            true,
            true
        ));
        assert!(!tree.nodes[1].visible && tree.nodes[2].visible);
    }

    #[test]
    fn rectangular_caption_masks_intersect_and_other_masks_stay_hidden() {
        // Synthetic DefineShape polygons with the same advertised bounds.
        // The first draws a 20 by 10 rectangle. The other has a sloping top.
        let mut w = World::default();
        for (id, data) in [
            (77, "r0100000000001015400001e064384c8e09c3873800"),
            (78, "r0100000000001015400001e2c800bc261f04e1c39c00"),
        ] {
            w.shapes.insert(
                id,
                serde_json::from_value(serde_json::json!({
                    "tag": 2, "bounds": [0., 0., 400., 200.], "data": data
                }))
                .unwrap(),
            );
        }
        assert_eq!(w.rectangular_mask(77), Some([0., 0., 20., 10.]));
        assert!(w.rectangular_mask(78).is_none());
        let mut tree = Tree::default();
        tree.nodes.push(sample_node());
        tree.nodes.push(Node {
            matrix: [-1., 0., 0., 1., 37., 68.],
            ..sample_node()
        });
        tree.nodes.push(sample_node());
        let mut plan = Plan::default();
        plan.info.resize_with(3, Default::default);
        plan.info[2].masks = vec![0, 1];
        plan.stencils.insert(0, vec![0]);
        plan.stencils.insert(1, vec![1]);
        let caption = || {
            Caption::literal(
                &artwork::FieldLabel {
                    origin: [0., 0.],
                    text: "text".into(),
                    height: 18.,
                    align: 0,
                    colour: [255; 4],
                },
                &sample_node(),
                1.,
            )
        };
        let mut line = caption();
        let enabled = [true; 3];
        let mut clips = CaptionMasks::default();
        assert!(clips.apply(&mut line, &w, &tree, &plan, &enabled, 2));
        assert_eq!(line.clip, Some([17., 70., 29., 78.]));
        assert!(!clips.apply(&mut caption(), &w, &tree, &plan, &[false, true, true], 2));
        tree.nodes[1].matrix[1] = 0.1;
        assert!(!CaptionMasks::default().apply(&mut caption(), &w, &tree, &plan, &enabled, 2));
        tree.nodes[1].matrix = [1., 0., 0., 1., 500., 500.];
        assert!(!CaptionMasks::default().apply(&mut caption(), &w, &tree, &plan, &enabled, 2));
        plan.stencils.insert(0, vec![0, 1]);
        assert!(!CaptionMasks::default().apply(&mut caption(), &w, &tree, &plan, &enabled, 2));
    }

    #[test]
    #[ignore = "requires CT_MAP_SESSION with the Hall of Fame gallery and level24"]
    fn clipped_text_uses_recorded_scroll_positions() {
        let path = std::env::var_os("CT_MAP_SESSION").unwrap();
        let mut session = session::Session::open(std::path::Path::new(&path), |_| {}).unwrap();
        let info = session.info.clone();
        let ctx = egui::Context::default();
        let mut browser = Browser::default();
        for (tick, expected) in [(3030, "Oak"), (7331, "167")] {
            let i = info
                .ticks
                .iter()
                .position(|t| t.context == 11 && t.tick == tick)
                .unwrap();
            let detail = session.detail(i).unwrap();
            let scene = info
                .assets
                .as_ref()
                .unwrap()
                .manifest
                .scenes
                .iter()
                .find(|s| s.name == info.ticks[i].scene())
                .unwrap();
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let result = browser.view(
                    ui,
                    scene,
                    &detail,
                    &info,
                    &Settings::default(),
                    None,
                    &HiddenActors::default(),
                );
                assert!(
                    result
                        .captions
                        .iter()
                        .any(|c| c.text == expected && c.clip.is_some())
                );
            });
            output.textures_delta.clear();
        }
    }

    #[test]
    fn a_field_keeps_independent_horizontal_and_vertical_scales() {
        let n = Node {
            matrix: [0.75, 0., 0., 1.5, 40., 12.],
            ..sample_node()
        };
        let field = artwork::FieldLabel {
            origin: [8., 2.],
            text: "20".into(),
            height: 18.,
            align: 2,
            colour: [255; 4],
        };
        let line = Caption::literal(&field, &n, 1.);
        assert_eq!(line.at, [46., 15.]);
        assert_eq!((line.size_x, line.size), (13.5, 27.));
    }

    #[test]
    #[ignore = "requires CT_MAP_SESSION with the item delivery screen"]
    fn map_prices_use_the_recorded_viewport_and_their_own_fields() {
        let path = std::env::var_os("CT_MAP_SESSION").unwrap();
        let mut session = session::Session::open(std::path::Path::new(&path), |_| {}).unwrap();
        let info = session.info.clone();
        let i = info.ticks.iter().position(|t| t.context == 11 && t.tick == 7625).unwrap();
        let d = session.detail(i).unwrap();
        let mut browser = Browser::default();
        let screen = browser.screen(
            &egui::Context::default(), &d, info.assets.as_deref(), &Settings::default(), None, true,
        );
        assert!(!screen.gameplay);
        assert_eq!(screen.bounds, Some([0., 848., 0., 480.]));
        for (order, value) in [(636, "16"), (654, "20"), (672, "20")] {
            let price = screen.captions.iter().find(|c| c.order == order).unwrap();
            assert_eq!(price.text, value);
            assert_eq!(price.style.unwrap().0, Align2::CENTER_TOP);
            assert!((price.size - 18. * 1.06599525).abs() < 0.001);
        }
    }

    #[test]
    fn world_text_obeys_depth_and_placement_and_stays_with_its_actor() {
        let ctx = egui::Context::default();
        let tile = Tile {
            alpha: vec![255].into(),
            image: ctx.load_texture(
                "test",
                egui::ColorImage::from_rgba_unmultiplied([1, 1], &[255; 4]),
                Default::default(),
            ),
            rect: [0., 0., 1., 1.],
            cost: 4,
        };
        let art = |depth, placement| Layer {
            rgb: Color32::WHITE,
            pick: None,
            placement,
            reserve: false,
            depth,
            tile: tile.clone(),
            matrix: sample_node().matrix,
            opacity: 1.,
        };
        let mut tree = Tree::default();
        for order in [-20, 8, 8, 8, 12] {
            tree.nodes.push(Node {
                order,
                ..sample_node()
            });
        }
        let rows = [0, 2, 4].map(|i| {
            serde_json::json!({
                "event":"display_text","tree":"display_tree","node":i,"native_text":"observed"
            })
        });
        let mut scene = Rendered::default();
        scene.layers = vec![art(8, 1), art(8, 3)];
        scene.captions = captions(&rows, &tree, "display_tree", None)
            .into_values()
            .collect();
        scene.captions[2].owner = Some((42, 12));
        let order = |item: Paint<'_>| match item {
            Paint::Art(part) => part.placement,
            Paint::Text(line) => line.placement,
        };
        assert_eq!(
            scene.world_paint().map(order).collect::<Vec<_>>(),
            [0, 1, 2, 3]
        );
        let parts = [art(12, 3), art(12, 5)];
        let actor = |id| serde_json::json!({"allocation_cookie":id,"display_depth":12});
        assert_eq!(
            scene
                .actor_paint(&actor(42), &parts)
                .map(order)
                .collect::<Vec<_>>(),
            [3, 4, 5]
        );
        assert_eq!(
            scene
                .actor_paint(&actor(43), &parts)
                .map(order)
                .collect::<Vec<_>>(),
            [3, 5]
        );
    }

    #[test]
    #[ignore = "requires CT_MAP_SESSION with the level39 dialogue"]
    fn level39_counters_are_behind_the_bubble_and_its_text_is_in_front() {
        let path = std::env::var_os("CT_MAP_SESSION").unwrap();
        let mut session = session::Session::open(std::path::Path::new(&path), |_| {}).unwrap();
        let info = session.info.clone();
        let i = info
            .ticks
            .iter()
            .position(|t| t.context == 11 && t.tick == 8268)
            .unwrap();
        let detail = session.detail(i).unwrap();
        let scene = info
            .assets
            .as_ref()
            .unwrap()
            .manifest
            .scenes
            .iter()
            .find(|s| s.name == info.ticks[i].scene())
            .unwrap();
        let mut output = egui::Context::default().run_ui(egui::RawInput::default(), |ui| {
            let view = Browser::default().view(
                ui,
                scene,
                &detail,
                &info,
                &Settings::default(),
                None,
                &HiddenActors::default(),
            );
            let sequence: Vec<_> = view
                .world_paint()
                .filter_map(|item| match item {
                    Paint::Art(part) if part.placement == 569 => Some(part.placement),
                    Paint::Text(line) if [161, 211, 570, 571].contains(&line.placement) => {
                        Some(line.placement)
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(sequence, [161, 211, 569, 570, 571]);
        });
        output.textures_delta.clear();
    }

    #[test]
    fn screen_text_stays_between_earlier_and_later_layers() {
        let mut tree = Tree::default();
        let mut rows = vec![];
        for (i, order) in [10, 11, 42].into_iter().enumerate() {
            tree.nodes.push(Node {
                order,
                ..sample_node()
            });
            rows.push(
                serde_json::json!({"event":"display_text","tree":"screen_tree",
                "node":i,"native_text":"observed"}),
            );
        }
        rows.reverse();
        let lines: Vec<_> = captions(&rows, &tree, "screen_tree", None)
            .into_values()
            .collect();
        let mut rest = lines.as_slice();
        assert!(before_layer(&mut rest, 9).is_empty());
        let covered = before_layer(&mut rest, 21);
        assert_eq!(covered.len(), 2);
        assert_eq!((covered[0].order, covered[1].order), (10, 11));
        assert!(before_layer(&mut rest, 23).is_empty());
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].order, 42);
    }

    #[test]
    fn actor_waterbox_at_runtime_depth_does_not_paint_over_the_level() {
        let place = |id, depth, label: &str| -> artwork::Placement {
            serde_json::from_value(serde_json::json!({
                "id": id, "depth": depth, "name": label, "mask": 0,
                "transform": [1, 0, 0, 1, 0, 0],
                "tint": {"multiplier": [1, 1, 1, 1], "offset": [0, 0, 0, 0]}
            }))
            .unwrap()
        };
        let mut w = World::default();
        w.stage.push(vec![place(368, 84, "waterbox"), place(379, 86, "wateroverlay")]);
        w.clips.insert(368, vec![vec![], vec![place(367, 1, "")], vec![]]);
        w.clips.insert(367, vec![vec![place(16, 1, "")]]);
        // The visible overlay deliberately reuses the same shape.
        w.clips.insert(379, vec![vec![place(16, 1, "")]]);
        w.shapes.insert(16, serde_json::from_value(serde_json::json!({
            "tag": 2, "bounds": [0., 0., 400., 200.],
            "data": "r0100000000001015400001e064384c8e09c3873800"
        })).unwrap());
        let node = |parent, symbol, depth, frame, total, level| Node {
            parent, symbol, depth: depth - 16384, frame, total, level,
            clip: total > 0,
            ..sample_node()
        };
        let mut tree = Tree::default();
        tree.nodes = vec![
            node(None, 0, 0, 1, 1, 0),
            node(Some(0), 368, 0, 2, 3, 1), // moved from 84 at runtime
            node(Some(1), 367, 1, 1, 1, 2),
            node(Some(2), 16, 1, 0, 0, 3),
            node(Some(0), 379, 86, 1, 1, 1),
            node(Some(4), 16, 1, 0, 0, 2),
        ];
        for stem in ["@player", "@player_new", "@actor-test", "main"] {
            let movies = BTreeMap::from([(stem.to_owned(), w)]);
            let mut layers = Vec::new();
            assert!(Browser::default().movie_layers(
                &egui::Context::default(), &tree, 0, &movies, &Settings::default(),
                &mut layers, 0, false, Some(stem), None,
            ));
            let drawn: Vec<_> = layers.iter().map(|l| l.placement).collect();
            assert_eq!(drawn, if stem == "main" { vec![3, 5] } else { vec![5] });
            w = movies.into_values().next().unwrap();
        }
    }

    #[test]
    fn shared_player_symbols_do_not_mix_names_or_fall_back_to_templates() {
        let placement = |id, depth, label: &str, mask| {
            serde_json::from_value(serde_json::json!({
                "id": id, "depth": depth, "name": label, "mask": mask,
                "transform": [1, 0, 0, 1, 0, 0],
                "tint": {"multiplier": [1, 1, 1, 1], "offset": [0, 0, 0, 0]}
            }))
            .unwrap()
        };
        let mut w = World::default();
        w.stage.push(vec![placement(11, 9, "overlay", 0)]);
        w.clips
            .insert(11, vec![vec![placement(12, 3, "nameoverlay", 0)]]);
        w.clips.insert(12, vec![vec![placement(13, 4, "name", 0)]]);
        w.captions.insert(
            13,
            artwork::FieldLabel {
                text: "template".into(),
                origin: [1., 2.],
                height: 23.,
                align: 2,
                colour: [255; 4],
            },
        );
        let mut tree = Tree::default();
        tree.nodes.push(Node {
            clip: true,
            ..sample_node()
        });
        let mut rows = Vec::new();
        for (base, value) in [(1usize, "One"), (6, "Two")] {
            for (parent, symbol, depth, level) in [
                (0, 0, 0, 1),
                (base, 11, 9, 2),
                (base + 1, 12, 3, 3),
                (base + 2, 20, 2, 4),
                (base + 2, 13, 4, 4),
            ] {
                tree.nodes.push(Node {
                    parent: Some(parent),
                    symbol,
                    depth: depth - 16384,
                    level,
                    frame: 1,
                    total: 1,
                    clip: symbol < 13,
                    ..sample_node()
                });
            }
            rows.push(serde_json::json!({"event":"display_text","tree":"display_tree","node":base+4,"native_text":value, "text":{"status":"ok","string_status":1,"value":"stale"}}));
        }
        let mut movies = BTreeMap::from([("@player".to_string(), w)]);
        let render = |records: &[Value], tree: &Tree, movies: &BTreeMap<String, World>| {
            let mut browser = Browser::default();
            let mut lines = captions(records, tree, "display_tree", None);
            let mut result = Vec::new();
            for base in [1, 6] {
                let mut fields = MovieText::Player {
                    slot: 1,
                    lines: &mut lines,
                    output: &mut result,
                };
                browser.movie_layers(
                    &egui::Context::default(),
                    tree,
                    base,
                    movies,
                    &Settings::default(),
                    &mut Vec::new(),
                    0,
                    false,
                    Some("@player"),
                    Some(&mut fields),
                );
            }
            result
        };
        let text = render(&rows, &tree, &movies);
        assert_eq!(text.len(), 2);
        assert_eq!(text[0].text, "One");
        assert_eq!(text[1].text, "Two");
        assert_eq!(text[1].style, Some((Align2::CENTER_TOP, Color32::WHITE)));
        movies
            .get_mut("@player")
            .unwrap()
            .clips
            .get_mut(&12)
            .unwrap()[0]
            .insert(0, placement(20, 2, "mask", 4));
        assert!(render(&rows, &tree, &movies).is_empty());
        movies
            .get_mut("@player")
            .unwrap()
            .clips
            .get_mut(&12)
            .unwrap()[0]
            .remove(0);
        rows[0]["native_text"] = Value::Null;
        tree.nodes[10].visible = false;
        assert!(render(&rows, &tree, &movies).is_empty());
        tree.nodes[10].visible = true;
        tree.nodes[8].depth += 1;
        assert!(render(&rows, &tree, &movies).is_empty());
    }

    #[test]
    #[ignore = "requires CT_FADE_SESSION with lobby and MAIN"]
    fn lobby_uses_local_text_fields_under_the_main_loader() {
        let path = std::env::var_os("CT_FADE_SESSION").unwrap();
        let mut session = session::Session::open(std::path::Path::new(&path), |_| {}).unwrap();
        let info = session.info.clone();
        let i = info
            .ticks
            .iter()
            .position(|t| t.context == 10 && t.tick == 83)
            .unwrap();
        let d = session.detail(i).unwrap();
        let screen = Browser::default().screen(
            &egui::Context::default(),
            &d,
            info.assets.as_deref(),
            &Settings::default(),
            None,
            false,
        );
        for (order, x, height, align) in [
            (26, 324.24, 21.91, Align2::CENTER_TOP),
            (38, 527.53, 21.91, Align2::CENTER_TOP),
            (48, 725.47, 21.91, Align2::CENTER_TOP),
            (71, 161.21, 17.53, Align2::RIGHT_TOP),
            (73, 124.85, 19.18, Align2::CENTER_TOP),
            (428, 425.53, 24.54, Align2::CENTER_TOP),
        ] {
            let field = screen.captions.iter().find(|c| c.order == order).unwrap();
            assert_eq!(field.style.unwrap().0, align, "node {order}");
            assert!(
                (field.at[0] - x).abs() < 0.1 && (field.size - height).abs() < 0.1,
                "node {order} at {:?} height {}",
                field.at,
                field.size
            );
        }
    }

    #[test]
    #[ignore = "requires CT_FADE_SESSION with a player name above the arrow"]
    fn player_arrow_uses_two_recorded_fields_without_annotations() {
        let path = std::env::var_os("CT_FADE_SESSION").unwrap();
        let mut session = session::Session::open(std::path::Path::new(&path), |_| {}).unwrap();
        let info = session.info.clone();
        let i = info
            .ticks
            .iter()
            .position(|t| t.context == 10 && t.tick == 752)
            .unwrap();
        let mut d = session.detail(i).unwrap();
        let cat = info.assets.as_deref().unwrap();
        let tree = Tree::read(&d.records).unwrap().unwrap();
        let mut browser = Browser::default();
        let ctx = egui::Context::default();
        let mut render = |detail: &Detail, settings: &Settings| {
            let mut drawn = Rendered::default();
            browser.draw_external(&ctx, detail, cat, &tree, settings, &mut drawn);
            drawn.captions
        };
        let mut settings = Settings::default();
        settings.hide_labels = true;
        let lines = render(&d, &settings);
        assert_eq!(lines.len(), 2);
        for (k, rgb) in [Color32::BLACK, Color32::from_rgb(255, 172, 0)]
            .into_iter()
            .enumerate()
        {
            let row = d
                .records
                .iter()
                .find(|v| {
                    v["event"] == "display_text"
                        && v["tree"] == "display_tree"
                        && v["node"] == 1064 + k
                })
                .unwrap();
            assert!(!lines[k].text.is_empty());
            assert_eq!(lines[k].text, row["native_text"]);
            assert_eq!(lines[k].style, Some((Align2::CENTER_TOP, rgb)));
        }
        assert!((lines[0].at[0] + 1. - lines[1].at[0]).abs() < 0.05);
        assert!((lines[0].at[1] - 2. - lines[1].at[1]).abs() < 0.05);
        settings.players = false;
        assert!(render(&d, &settings).is_empty());
        settings.players = true;
        for v in &mut d.records {
            if v["event"] == "display_text" && v["tree"] == "display_tree" {
                v["native_text"] = Value::Null;
            }
        }
        assert!(render(&d, &settings).is_empty());
    }

    #[test]
    #[ignore = "requires CT_FADE_SESSION with a level transition"]
    fn screen_fade_covers_hud_during_level_transition() {
        let path = std::env::var_os("CT_FADE_SESSION").unwrap();
        let mut session = session::Session::open(std::path::Path::new(&path), |_| {}).unwrap();
        let info = session.info.clone();
        let cat = info.assets.as_deref().unwrap();
        let ctx = egui::Context::default();
        let mut browser = Browser::default();
        let settings = Settings::default();
        let i = info
            .ticks
            .iter()
            .position(|t| t.context == 10 && t.tick == 692)
            .unwrap();
        let d = session.detail(i).unwrap();
        let screen = browser.screen(&ctx, &d, Some(cat), &settings, None, true);
        assert_eq!(screen.bounds, Some([0., 848., 0., 480.]));
        assert!(
            screen
                .layers
                .windows(2)
                .all(|pair| pair[0].depth <= pair[1].depth)
        );
        let fade = screen
            .layers
            .iter()
            .find(|layer| layer.depth == 146)
            .unwrap();
        assert_eq!(fade.rgb, Color32::BLACK);
        assert!(fade.opacity > 0.99);
        let mut rest = screen.captions.as_slice();
        let covered = before_layer(&mut rest, fade.depth);
        for i in [87, 88, 90, 91, 93] {
            assert!(covered.iter().any(|c| c.order == i && !c.text.is_empty()));
        }
        assert!(rest.iter().all(|line| line.order > fade.depth));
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
