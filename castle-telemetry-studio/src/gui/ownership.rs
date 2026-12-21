//! A display node can be a level object, an attached movie or an actor that
//! already has an entity record. Placement names alone cannot distinguish them.
use super::super::tree::{inv, mul};
use super::*;
pub(super) fn name<'a>(w: &'a World, tree: &Tree, n: &super::super::tree::Node) -> &'a str {
    let Some(p) = n.parent.and_then(|i| tree.nodes.get(i)) else {
        return "Level";
    };
    let frame = (p.frame as usize).saturating_sub(1);
    let items = if p.parent.is_none() && !p.game {
        w.stage.get(frame)
    } else if p.game && !w.clips.contains_key(&p.symbol) {
        Some(&w.items)
    } else {
        w.clips.get(&p.symbol).and_then(|v| v.get(frame))
    };
    let Some(items) = items else { return "" };
    let mut candidates = items
        .iter()
        .filter(|v| v.id == n.symbol && !v.name.is_empty());
    if let Some(exact) = candidates
        .clone()
        .find(|v| i32::from(v.depth) - 16384 == n.depth)
    {
        return &exact.name;
    }
    if let Some(v) = candidates.next()
        && candidates.next().is_none()
    {
        return &v.name;
    }
    ""
}
pub(crate) fn prominent(name: &str) -> bool {
    is_prominent(&name.to_ascii_lowercase())
}

fn is_prominent(lower: &str) -> bool {
    lower.contains("boss") || lower.contains("paint") || lower.contains("canvas")
}

pub(super) fn tally_clip(name: &str) -> bool {
    name.strip_prefix("tally")
        .is_some_and(|suffix| suffix.bytes().all(|b| b.is_ascii_digit()))
}

fn reserve_world_clip(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    if tally_clip(&name) {
        return true;
    }
    if !is_prominent(&name) {
        return false;
    }
    // A boss can be nested inside scenery. Inheriting the flag from
    // boss_bg, for example, would protect every tile in the whole room.
    !name.split(['_', '-', '.']).any(|part| {
        matches!(
            part.trim_end_matches(|c: char| c.is_ascii_digit()),
            "bg" | "background" | "backdrop" | "fg" | "foreground" | "wall" | "floor" | "door"
        )
    })
}

pub(super) type ActorKey = (u32, i32);
pub(super) fn actor_key(v: &Value) -> Option<ActorKey> {
    let cookie = u32::try_from(v["allocation_cookie"].as_u64()?).ok()?;
    let depth = i32::try_from(v["display_depth"].as_i64()?).ok()?;
    (cookie != 0).then_some((cookie, depth))
}

// A script can clear one coordinate while the display clip keeps moving.
// Use only the actor root in game space, never a translated body or weapon.
// The property and the recorded matrix are both single-precision samples.
fn root_position(v: &Value, n: &Node, parent: &Node) -> Option<(f64, f64)> {
    if !parent.game || !n.visible || n.frame == 0 || v["frame"] != n.frame || v["frames"] != n.total {
        return None;
    }
    let [_, _, _, _, x, y] = n.matrix;
    let agrees = |a: f64, b: f64| a as f32 == b as f32 || (a - b).abs() < 1e-6;
    match (session::property(v, "x"), session::property(v, "y")) {
        (Some(px), None) if agrees(px, x) => Some((px, y)),
        (None, Some(py)) if agrees(py, y) => Some((x, py)),
        _ => None,
    }
}
#[derive(Default, Clone)]
pub(super) struct Ink {
    pub external: bool,
    pub reserve: bool,
    pub actor: Option<ActorKey>,
    pub stencil: Option<usize>,
    pub opacity: f32,
    pub colour: artwork::Colour,
    pub(super) masks: Vec<usize>,
}
#[derive(Default)]
pub(super) struct Plan {
    pub info: Vec<Ink>,
    pub stencils: BTreeMap<usize, Vec<usize>>,
    pub actors: BTreeSet<ActorKey>,
    // Includes external and hidden entities, even if they drew no layers.
    pub claimed: BTreeSet<ActorKey>,
    pub fallback_positions: BTreeMap<ActorKey, (f64, f64)>,
    pub external: usize,
}

// Some animated stage clips report one more frame at runtime than their
// dictionary contains. Only trust the local movie if the stage placement
// and the observed children identify the same artwork. This check never
// changes the sampled playhead or substitutes an authored transform.
fn verified_stage_frame(w: &World, tree: &Tree, i: usize) -> bool {
    let n = &tree.nodes[i];
    let root = &tree.nodes[0];
    if n.parent != Some(0)
        || root.game
        || root.frame == 0
        || n.frame == 0
        || root.total as usize != w.stage.len()
        || n.total < 3
    {
        return false;
    }
    let Some(clip) = w.clips.get(&n.symbol) else {
        return false;
    };
    if clip.len() + 1 != usize::from(n.total)
        || w.paint_info(None, root.frame, n.depth, n.symbol).is_none()
    {
        return false;
    }
    let Some(relative) = inv(n.matrix) else {
        return false;
    };
    let mut children = tree.nodes[i + 1..]
        .iter()
        .take_while(|v| v.level > n.level)
        .filter(|v| v.parent == Some(i));
    let Some(page) = clip.get(usize::from(n.frame - 1)) else {
        // The extra terminal sample has no authored frame. Only admit a
        // single child whose slot, identity and neutral paint are constant
        // across the entire movie. Its recorded matrix supplies the position.
        let Some(v) = children.next() else {
            return false;
        };
        return n.frame == n.total
            && children.next().is_none()
            && v.clip
            && w.clips
                .get(&v.symbol)
                .is_some_and(|c| c.len() == usize::from(v.total))
            && clip.iter().enumerate().all(|(j, page)| {
                page.len() == 1
                    && w.paint_info(Some(n.symbol), j as u16 + 1, v.depth, v.symbol)
                        .is_some_and(|(end, alpha, colour)| {
                            end == -16384
                                && alpha == 1.
                                && colour.key() == artwork::Colour::default().key()
                        })
            });
    };
    if page.is_empty() {
        return false;
    }
    for p in page {
        let Some(v) = children.next() else {
            return false;
        };
        if v.symbol != p.id
            || v.depth != i32::from(p.depth) - 16384
            || v.clip != w.clips.contains_key(&v.symbol)
            || (!v.clip && !w.shapes.contains_key(&v.symbol))
        {
            return false;
        }
        let sample = mul(relative, v.matrix);
        let mut authored = p.coefficients();
        authored[4] /= 20.;
        authored[5] /= 20.;
        // The sampled position drifts by up to two twips through the
        // sky loop. Allow a small margin for f32 conversion.
        if !sample
            .iter()
            .zip(authored)
            .enumerate()
            .all(|(j, (x, y))| (x - y).abs() <= if j < 4 { 0.0001 } else { 0.101 })
        {
            return false;
        }
    }
    children.next().is_none()
}

// 017, 019. A loader can keep the level's placeholder symbol even if the
// incoming clip has the same number of frames. A different authored child
// at that depth rules out the local dictionary. Dynamic additions provide
// no such evidence.
fn conflicts_with_placeholder(w: &World, tree: &Tree, i: usize) -> bool {
    let node = &tree.nodes[i];
    let Some(page) = w.clips.get(&node.symbol)
        .and_then(|frames| frames.get(usize::from(node.frame.checked_sub(1)?))) else {
        return false;
    };
    tree.nodes[i + 1..].iter().take_while(|n| n.level > node.level)
        .filter(|n| n.parent == Some(i) && (-16384..0).contains(&n.depth))
        .any(|n| {
            let depth = (n.depth + 16384) as u16;
            match page.binary_search_by_key(&depth, |p| p.depth) {
                Ok(j) => page[j].id != n.symbol,
                Err(_) => page.is_empty(),
            }
        })
}

impl Plan {
    pub fn build(w: &World, tree: &Tree, records: &[Value]) -> Self {
        let mut keys = BTreeSet::new();
        let mut missing = BTreeMap::new();
        for v in records.iter().filter(|v| v["event"] == "entity") {
            let Some(key) = actor_key(v) else { continue };
            if !keys.insert(key) {
                missing.remove(&key);
            } else if matches!(v["role"].as_str(), Some("enemy" | "player" | "ally"))
                && v["display_visible"] == true && session::display_position(v).is_none()
            {
                missing.insert(key, v);
            }
        }
        let mut plan = Self {
            info: Vec::with_capacity(tree.nodes.len()),
            ..Default::default()
        };
        // A mask covers subsequent siblings through its inclusive clip depth.
        // Descendants inherit their parent's mask stack. A mask's own geometry
        // can never appear as painted content.
        let mut active = BTreeMap::<usize, Vec<(usize, i32)>>::new();
        for (i, node) in tree.nodes.iter().enumerate() {
            let mut ink = Ink {
                opacity: 1.,
                ..Default::default()
            };
            if let Some(pi) = node.parent {
                let parent = &tree.nodes[pi];
                ink = plan.info[pi].clone();
                if let Some(spans) = active.get_mut(&pi) {
                    spans.retain(|&(_, end)| node.depth <= end);
                    for &(index, _) in spans.iter() {
                        if ink.masks.len() >= 8 {
                            ink.opacity = 0.;
                            break;
                        }
                        ink.masks.push(index);
                    }
                }
                // A source symbol resolves inside its own movie dictionary.
                // In particular an externally loaded character can keep the ID
                // of a one-frame level placeholder while running 254 frames.
                if node.clip
                    && !node.game
                    && node.total > 0
                    && w.clips
                        .get(&node.symbol)
                        .is_none_or(|c| c.len() != usize::from(node.total))
                    && (keys.contains(&(node.life, node.depth))
                        || !verified_stage_frame(w, tree, i))
                {
                    ink.external = true;
                }
                let key = (node.life, node.depth);
                if node.clip && !node.game && keys.contains(&key) {
                    // Consume the only eligible row. A second clip with this
                    // key invalidates the result even if its frame differs.
                    if let Some(v) = missing.remove(&key) {
                        if let Some(point) = root_position(v, node, parent) {
                            plan.fallback_positions.insert(key, point);
                        }
                    } else {
                        plan.fallback_positions.remove(&key);
                    }
                    if !ink.external && node.total > 0 && w.clips.contains_key(&node.symbol)
                        && !conflicts_with_placeholder(w, tree, i)
                    {
                        ink.actor = Some(key);
                        plan.actors.insert(key);
                    } else {
                        ink.external = true;
                    }
                }
                if !ink.external {
                    // Clip children inherit this flag. Masks and hidden layers
                    // never reach the drawn geometry used for label placement.
                    if node.clip && !node.game && !ink.reserve {
                        ink.reserve = reserve_world_clip(name(w, tree, node));
                    }
                    let symbol = (parent.parent.is_some() || parent.game).then_some(parent.symbol);
                    if let Some((end, opacity, colour)) =
                        w.paint_info(symbol, parent.frame, node.depth, node.symbol)
                    {
                        if end > node.depth {
                            ink.stencil = Some(i);
                            active.entry(pi).or_default().push((i, end));
                        } else {
                            ink.opacity *= opacity;
                            ink.colour = ink.colour.compose(colour);
                        }
                    }
                }
            }
            if node.colour_sampled {
                // The measured transform already includes the entire branch.
                // Do not multiply its authored colour into the sample again.
                let rgba = node.live_colour.unwrap_or([0.; 4]);
                ink.colour = artwork::Colour::default();
                ink.opacity = rgba[3] / 255.;
            }
            if ink.external {
                plan.external += 1;
            } else if let Some(mask) = ink.stencil
                && !node.clip
            {
                plan.stencils.entry(mask).or_default().push(i);
            }
            plan.info.push(ink);
        }
        plan.claimed = keys;
        plan
    }

    // Build the cache key from relative transforms so moving the camera or a
    // whole masked object does not invalidate every individual texture.
    pub fn masks(
        &self,
        tree: &Tree,
        enabled: &[bool],
        leaf: usize,
    ) -> Option<Vec<artwork::MaskGroup>> {
        let indices = &self.info[leaf].masks;
        if indices.is_empty() {
            return Some(Vec::new());
        }
        let to_local = inv(tree.nodes[leaf].matrix)?;
        let mut groups = Vec::with_capacity(indices.len());
        let mut remaining = 128usize;
        for idx in indices {
            let parts = self.stencils.get(idx)?;
            remaining = remaining.checked_sub(parts.len())?;
            let mut group = Vec::with_capacity(parts.len());
            for &part in parts {
                if !enabled[part] {
                    continue;
                }
                let n = &tree.nodes[part];
                let coeff = mul(to_local, n.matrix);
                if !coeff.iter().all(|f| f.is_finite() && f.abs() < 1e8) {
                    return None;
                }
                group.push((n.symbol, coeff.map(f64::to_bits)));
            }
            // Hidden or unavailable masks fail closed.
            if group.is_empty() {
                return None;
            }
            groups.push(group);
        }
        Some(groups)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn fixture() -> (World, Tree, Vec<Value>) {
        let child = |id, depth, mask, alpha| json!({"id":id,"depth":depth,"name":"","mask":mask,"transform":[1,0,0,1,0,0],"tint":{"multiplier":[1,1,1,alpha],"offset":[0,0,0,0]}});
        let w:World=serde_json::from_value(json!({
            "items":[],"clips":{"20":[[child(30,3,6,1),child(40,4,0,1),child(50,7,0,0)]],"10":[[]],"40":[[]]},
            "shapes":{},"omitted":0,"rect":[0,0,100,100]})).unwrap();
        let mut nodes = vec![];
        let mut add = |parent, symbol, slot: i32, total, life, game| {
            let index = nodes.len();
            nodes.push(Node {
                live_colour: None,
                colour_sampled: false,
                parent,
                symbol,
                depth: slot - 16384,
                life,
                frame: u16::from(total > 0),
                total,
                clip: total > 0,
                own_visible: true,
                visible: true,
                game,
                matrix: [1., 0., 0., 1., 0., 0.],
                order: 0,
                key: index as u64,
                level: 0,
            });
        };
        add(None, 0, 1, 1, 1, true);
        add(Some(0), 10, 1, 12, 21, false);
        add(Some(1), 30, 1, 0, 0, false);
        add(Some(0), 20, 2, 1, 22, false);
        add(Some(3), 30, 3, 0, 0, false);
        add(Some(3), 40, 4, 1, 0, false);
        add(Some(5), 50, 2, 0, 0, false);
        add(Some(3), 50, 7, 0, 0, false);
        add(Some(0), 30, 8, 0, 0, false);
        (
            w,
            Tree {
                nodes,
                world_only: false,
            },
            vec![
                json!({"event":"entity","allocation_cookie":21,"display_depth":-16383}),
                json!({"event":"entity","allocation_cookie":22,"display_depth":-16382}),
            ],
        )
    }
    #[test]
    fn issues_017_019_equal_length_placeholder_cannot_claim_an_unrelated_enemy() {
        let (mut w, mut tree, records) = fixture();
        tree.nodes.truncate(3);
        tree.nodes[1].level = 1;
        tree.nodes[2].level = 2;
        tree.nodes[1].total = 1;
        let external = |w: &World, tree: &Tree| Plan::build(w, tree, &records).info[2].external;
        assert!(external(&w, &tree));
        let mut shape = w.clips[&20][0][0].clone();
        shape.depth = 1;
        w.clips.get_mut(&10).unwrap()[0].push(shape);
        assert!(!external(&w, &tree));
        tree.nodes[2].symbol = 99;
        assert!(external(&w, &tree));
        tree.nodes[2].depth = 10;
        assert!(!external(&w, &tree));
    }

    #[test]
    fn runtime_loop_extra_frame_needs_matching_stage_and_current_children() {
        let (mut w, mut tree, events) = fixture();
        let mut parent = w.clips[&20][0][1].clone();
        parent.id = 10;
        parent.depth = 1;
        w.stage.push(vec![parent]);
        let item = w.clips[&20][0][1].clone();
        w.clips.insert(10, vec![vec![item.clone()]; 516]);
        tree.nodes.truncate(3);
        tree.nodes[0].game = false;
        tree.nodes[1].level = 1;
        tree.nodes[1].total = 517;
        tree.nodes[1].matrix = [2., 0., 0., 2., 43., 71.];
        tree.nodes[2].level = 2;
        tree.nodes[2].symbol = item.id;
        tree.nodes[2].depth = i32::from(item.depth) - 16384;
        tree.nodes[2].clip = true;
        tree.nodes[2].frame = 1;
        tree.nodes[2].total = 1;
        tree.nodes[2].matrix = [2., 0., 0., 2., 43.2, 71.];
        let external = |w: &World, t: &Tree| Plan::build(w, t, &[]).info[2].external;
        assert!(!external(&w, &tree));
        assert!(Plan::build(&w, &tree, &events).info[2].external);
        tree.nodes[1].total = 518;
        assert!(external(&w, &tree));
        tree.nodes[1].total = 517;
        tree.nodes[1].depth += 1;
        assert!(external(&w, &tree));
        tree.nodes[1].depth -= 1;
        tree.nodes[2].depth += 1;
        assert!(external(&w, &tree));
        tree.nodes[2].depth -= 1;
        tree.nodes[2].matrix[4] = 43.25;
        assert!(external(&w, &tree));
        tree.nodes[1].frame = 517;
        assert!(!external(&w, &tree));
        assert_eq!(tree.nodes[2].matrix[4], 43.25);
        let masked: artwork::Placement = serde_json::from_value(json!({
            "id":item.id, "depth":item.depth, "name":"", "mask":6,
            "transform":[1,0,0,1,0,0],
            "tint":{"multiplier":[1,1,1,1],"offset":[0,0,0,0]}
        }))
        .unwrap();
        w.clips.get_mut(&10).unwrap()[333][0] = masked;
        assert!(external(&w, &tree));
        w.clips.get_mut(&10).unwrap()[333][0] = item;
        tree.nodes.push(tree.nodes[2].clone());
        assert!(external(&w, &tree));
    }

    #[test]
    #[ignore = "Requires CT_SKY_SESSION with level11 at ticks 998 to 1427 in context 10"]
    fn level11_recorded_sky_tiling_is_not_a_second_external_movie() {
        let mut session = Session::open(
            &PathBuf::from(std::env::var_os("CT_SKY_SESSION").unwrap()),
            |_| {},
        )
        .unwrap();
        let info = session.info.clone();
        let manifest = &info.assets.as_ref().unwrap().manifest;
        let w = manifest
            .scenes
            .iter()
            .find(|s| s.name == "level11")
            .unwrap()
            .world
            .as_ref()
            .unwrap();
        let sky = &manifest.movies["sky1"];
        assert!(sky.masked_leaf(2, &[]).is_ok());
        let mut browser = Browser::default();
        let ctx = egui::Context::default();
        let settings = Settings::default();
        for tick in [998, 999, 1425, 1426, 1427] {
            let index = info
                .ticks
                .iter()
                .position(|t| t.context == 10 && t.tick == tick)
                .unwrap();
            let d = session.detail(index).unwrap();
            let tree = Tree::read(&d.records).unwrap().unwrap();
            let base = tree
                .nodes
                .iter()
                .position(|n| n.visible && n.clip && name(w, &tree, n).eq_ignore_ascii_case("sky"))
                .unwrap();
            let source = &tree.nodes[base];
            let branch = &tree.nodes[base + 1..];
            let placements: Vec<_> = branch
                .iter()
                .take_while(|n| n.level > source.level)
                .collect();
            assert!(placements.iter().any(|n| n.total == 517
                && sky.clips.get(&n.symbol).is_some_and(|c| c.len() == 516)
                && (tick != 1426 || n.frame == 517)));
            let mut layers = Vec::new();
            browser.movie_layers(
                &ctx,
                &tree,
                base,
                &manifest.movies,
                &settings,
                &mut layers,
                0,
                true,
                None,
                None,
            );
            assert!(
                layers.iter().any(|layer| placements
                    .iter()
                    .any(|n| n.visible && !n.clip && n.symbol == 2 && layer.matrix == n.matrix)),
                "missing sampled sky tile at tick {tick}"
            );
        }
    }

    #[test]
    fn movie_dictionary_and_actor_ownership_are_per_instance() {
        let (w, t, events) = fixture();
        let plan = Plan::build(&w, &t, &events);
        assert!(plan.info[1].external && plan.info[2].external);
        assert!(!plan.info[8].external && plan.info[8].stencil.is_none());
        assert_eq!(plan.actors, BTreeSet::from([(22, -16382)]));
        assert_eq!(plan.info[6].actor, Some((22, -16382)));
        assert!(
            Plan::build(
                &w,
                &t,
                &[json!({"event":"entity","allocation_cookie":22,"display_depth":20})]
            )
            .actors
            .is_empty()
        );
        assert!(Plan::build(&w, &t, &[]).info[2].external);
    }
    #[test]
    fn scenery_allows_labels_but_the_boss_inside_it_stays_clear() {
        let (mut w, tree, _) = fixture();
        w.items.push(w.clips[&20][0][1].clone());
        w.items[0].id = 20;
        w.items[0].name = "boss_bg".into();
        w.clips.get_mut(&20).unwrap()[0][1].name = "boss".into();
        let plan = Plan::build(&w, &tree, &[]);
        assert!(!plan.info[3].reserve && !plan.info[7].reserve);
        assert!(plan.info[5].reserve && plan.info[6].reserve);
        assert!(!reserve_world_clip("boss_door"));
        assert!(!reserve_world_clip("BG0_boss"));
        assert!(reserve_world_clip("boss_arm"));
        assert!(reserve_world_clip("e_Painting4"));
    }
    #[test]
    fn scoreboards_reserve_only_their_own_visible_art() {
        let (mut w, tree, _) = fixture();
        for name in ["tally", "tally2", "tally17"] {
            w.clips.get_mut(&20).unwrap()[0][1].name = name.into();
            let plan = Plan::build(&w, &tree, &[]);
            assert!(plan.info[5].reserve && plan.info[6].reserve);
            assert!(!plan.info[3].reserve && !plan.info[7].reserve);
        }
        assert!(!reserve_world_clip("tally_bg"));
        assert!(!reserve_world_clip("score_tally"));
    }

    #[test]
    fn paintings_reserve_only_their_own_descendants() {
        let (mut w, tree, _) = fixture();
        w.clips.get_mut(&20).unwrap()[0][1].name = "e_Painting4".into();
        let plan = Plan::build(&w, &tree, &[]);
        assert!(plan.info[5].reserve && plan.info[6].reserve);
        assert!(!plan.info[3].reserve && !plan.info[7].reserve);
    }
    #[test]
    fn mask_range_follows_depth_and_ancestor_visibility() {
        let (w, mut t, events) = fixture();
        let plan = Plan::build(&w, &t, &events);
        let mut visible = vec![true; t.nodes.len()];
        assert_eq!(plan.info[4].stencil, Some(4));
        assert!(plan.info[7].masks.is_empty() && plan.info[7].opacity == 0.);
        let key = plan.masks(&t, &visible, 6).unwrap();
        assert_eq!(key.len(), 1);
        assert_eq!(key[0][0].0, 30);
        for n in &mut t.nodes {
            n.matrix[4] += 55.;
        }
        assert_eq!(plan.masks(&t, &visible, 6).unwrap(), key);
        t.nodes[6].matrix[4] += 22.;
        assert_ne!(plan.masks(&t, &visible, 6).unwrap(), key);
        visible[4] = false;
        assert!(plan.masks(&t, &visible, 6).is_none());
    }

    #[test]
    #[ignore = "Set CT_VANILLA_LEVEL58 to the 155704 artwork recording"]
    fn level58_actor_and_mask_regression() {
        let mut session = Session::open(
            &PathBuf::from(std::env::var_os("CT_VANILLA_LEVEL58").unwrap()),
            |_| {},
        )
        .unwrap();
        let info = session.info.clone();
        let w = info
            .assets
            .as_ref()
            .unwrap()
            .manifest
            .scenes
            .iter()
            .find(|s| s.name == "level58")
            .unwrap()
            .world
            .as_ref()
            .unwrap();
        for tick in [4701, 8631, 4701] {
            let index = info
                .ticks
                .iter()
                .position(|t| t.context == 10 && t.tick == tick)
                .unwrap();
            let d = session.detail(index).unwrap();
            let tree = Tree::read(&d.records).unwrap().unwrap();
            let p = Plan::build(w, &tree, &d.records);
            let visible = allowed(&tree, &BTreeSet::new(), &BTreeSet::new());
            let mut enemy = 0;
            for v in d
                .records
                .iter()
                .filter(|v| v["event"] == "entity" && v["role"] == "enemy")
            {
                let key = actor_key(v).unwrap();
                let pos = tree
                    .nodes
                    .iter()
                    .position(|n| (n.life, n.depth) == key)
                    .unwrap();
                enemy += 1;
                if tick == 4701 {
                    assert!(p.info[pos].external && !p.actors.contains(&key));
                } else {
                    assert_eq!(p.info[pos].actor, Some(key));
                    assert!(!p.info[pos].external);
                }
            }
            assert_eq!(enemy, if tick == 4701 { 8 } else { 7 });
            let mut masked = 0;
            let mut tested = 0;
            for (i, n) in tree.nodes.iter().enumerate() {
                if n.symbol == 412 && visible[i] && !n.clip && !p.info[i].external {
                    assert!(p.info[i].stencil.is_some());
                    masked += 1;
                }
                if !n.clip && visible[i] && !p.info[i].masks.is_empty() && !p.info[i].external {
                    let groups = p.masks(&tree, &visible, i).unwrap();
                    if let Ok(tile) = w.masked_leaf(n.symbol, &groups) {
                        tested += 1;
                        assert!(
                            tile.rgba
                                .as_chunks::<4>()
                                .0
                                .iter()
                                .any(|pixel| pixel[3] == 0)
                        );
                    }
                }
            }
            if tick == 8631 {
                assert_eq!(masked, 5);
                assert!(tested > 0);
            }
            println!(
                "tick {tick}: {enemy} actor matches, {} foreign nodes excluded, {masked} mask shapes, {tested} clipped leaves",
                p.external
            );
        }
    }
}
