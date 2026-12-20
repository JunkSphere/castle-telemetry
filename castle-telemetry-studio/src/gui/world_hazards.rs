//! Issue 009. A level's named collision marker describes its authored zone,
//! not a dispatch or damage verdict. Never infer a box from the trap's art.
//! Fire and geyser dispatches are handled separately by hitboxes::areas.
use super::*;
use overlays::{MELEE, WORLD_HAZARD};

// The holder can be an external movie with overlapping symbol IDs. Require
// the exact parent frame, depth and symbol in the level dictionary. A name
// found on another frame or a sibling with the same symbol is not evidence.
fn placement<'a>(w: &'a World, tree: &Tree, n: &Node) -> Option<&'a artwork::Placement> {
    let p = tree.nodes.get(n.parent?)?;
    let frame = usize::from(p.frame.checked_sub(1)?);
    let page = if p.game && p.symbol == 0 {
        // A world-only sample strips the root symbol. The level's selected
        // page comes from frame 3 when present and otherwise from frame 1.
        if frame != if p.total >= 3 { 2 } else { 0 } {
            return None;
        }
        &w.items
    } else {
        let frames = w.clips.get(&p.symbol)?;
        if frames.len() != usize::from(p.total) {
            return None;
        }
        frames.get(frame)?
    };
    let slot = u16::try_from(n.depth.checked_add(16384)?).ok()?;
    let item = &page[page.binary_search_by_key(&slot, |x| x.depth).ok()?];
    (item.id == n.symbol).then_some(item)
}

fn token(name: &str) -> String {
    name.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end_matches('_').to_ascii_lowercase()
}

fn device(name: &str) -> bool {
    matches!(token(name).as_str(),
        "trap" | "saw" | "sawblade" | "saw_blade" | "buzzsaw" | "blade"
        | "crusher" | "press" | "piston" | "spike" | "spikes" | "spike_trap"
        | "electric" | "electricity" | "electric_trap" | "electric_fence"
        | "tesla" | "shock" | "zap" | "laser" | "steam" | "steam_vent"
    )
}

fn marker(w: &World, tree: &Tree, n: &Node) -> bool {
    let Some(item) = placement(w, tree, n) else { return false };
    if item.name.is_empty() {
        return false;
    }
    let name = token(&item.name);
    if matches!(name.as_str(), "hazard_zone" | "hazard_hitbox" | "damage_zone" | "damage_hitbox") {
        return true;
    }
    // A generic zone may be a switch, camera trigger or scenery. Only
    // consider the zone of a named device, never the enclosing device.
    if ["_hitbox", "_zone", "_damage"].iter()
        .any(|suffix| name.strip_suffix(*suffix).is_some_and(device))
    {
        return true;
    }
    if !matches!(name.as_str(), "zone" | "hitbox" | "hit_area" | "hitarea" | "damage") {
        return false;
    }
    n.parent.and_then(|p| tree.nodes.get(p))
        .and_then(|p| placement(w, tree, p))
        .is_some_and(|parent| device(&parent.name))
}

fn limits(w: &World, sample: &Sample, at: usize) -> Option<[f64; 4]> {
    let root = sample.tree.nodes.get(at)?;
    let mut left = f64::INFINITY;
    let mut right = f64::NEG_INFINITY;
    let mut top = f64::INFINITY;
    let mut bottom = f64::NEG_INFINITY;
    for (i, n) in sample.tree.nodes.iter().enumerate().skip(at) {
        if i != at && n.level <= root.level {
            break;
        }
        let ink = sample.plan.info.get(i)?;
        if ink.external || ink.actor.is_some() || ink.stencil.is_some()
            || !ink.masks.is_empty() || !n.visible || ink.opacity <= 0.
        {
            return None;
        }
        placement(w, &sample.tree, n)?;
        if n.clip {
            if n.frame == 0 || w.clips.get(&n.symbol)?.len() != usize::from(n.total) {
                return None;
            }
            continue;
        }
        let [l, t, r, b] = w.bounds_for_leaf(n.symbol)?;
        if l >= r || t >= b {
            return None;
        }
        // These matrices already contain all parent transforms in world
        // coordinates. A reflection or rotation can swap either extreme.
        let [a, b1, c, d, tx, ty] = n.matrix;
        for (x, y) in [(l, t), (l, b), (r, t), (r, b)] {
            let (x, y) = (a * x + c * y + tx, b1 * x + d * y + ty);
            if !x.is_finite() || !y.is_finite() || x.abs() > 1e9 || y.abs() > 1e9 {
                return None;
            }
            left = left.min(x);
            right = right.max(x);
            top = top.min(y);
            bottom = bottom.max(y);
        }
    }
    (left < right && top < bottom).then_some([left, top, right, bottom])
}

fn zones(w: &World, sample: &Sample) -> Vec<[f64; 4]> {
    if sample.legacy || sample.plan.info.len() != sample.tree.nodes.len() {
        return vec![];
    }
    let mut result = Vec::new();
    let mut seen = BTreeSet::new();
    let mut game = None;
    for (i, n) in sample.tree.nodes.iter().enumerate() {
        if n.game {
            game = Some(n.level);
            continue;
        }
        let Some(level) = game else { continue };
        if n.level <= level {
            break;
        }
        let ink = &sample.plan.info[i];
        if !n.visible || ink.external || ink.actor.is_some() || ink.stencil.is_some() {
            continue;
        }
        if marker(w, &sample.tree, n)
            && let Some(bounds) = limits(w, sample, i)
            && seen.insert(bounds.map(f64::to_bits))
        {
            result.push(bounds);
        }
    }
    result
}

impl Browser {
    pub(in super::super) fn draw_hazards(
        &mut self,
        painter: &egui::Painter,
        transform: &impl Fn(f64, f64) -> Pos2,
        scene: &assets::Scene,
        detail: &Detail,
        info: &Info,
        styles: &overlays::Styles,
    ) {
        if !styles.enabled[WORLD_HAZARD - MELEE] || scene.substitute {
            return;
        }
        let Some(w) = &scene.world else { return };
        if w.map_id().is_some() {
            return;
        }
        // Reuse the exact, current sample even if level art is hidden. An
        // incomplete display tree never reaches this path as guessed poses.
        let sample = self.prepare(scene, w, detail, info);
        let style = styles.items[WORLD_HAZARD];
        for [l, t, r, b] in zones(w, &sample) {
            style.quad(
                painter,
                [transform(l, t), transform(r, t), transform(r, b), transform(l, b)],
                i18n::tr("Hazard zone · tick sample"),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Synthetic level tree. The device also carries a large decorative blade.
    // Only the named collision area on the active frame supplies its bounds.
    fn industrial_fixture(owner: &str, zone: &str) -> (World, Sample) {
        let placement = |id, depth, name: &str| json!({
            "id":id, "depth":depth, "name":name, "mask":0,
            "transform":[1,0,0,1,0,0],
            "tint":{"multiplier":[1,1,1,1],"offset":[0,0,0,0]}
        });
        let w: World = serde_json::from_value(json!({
            "items":[placement(1,1,owner)],
            "clips":{
                "1":[[placement(10,1,"decoration"), placement(2,2,zone)], [placement(10,1,"decoration")]],
                "2":[[placement(11,1,"")]]
            },
            "shapes":{
                "10":{"tag":2,"bounds":[-10000,-10000,10000,10000],"data":[]},
                "11":{"tag":2,"bounds":[-100,-40,200,80],"data":[]}
            },
            "omitted":0, "rect":[0,0,200,200]
        })).unwrap();
        let node = |parent, symbol, depth, total, level| Node {
            parent, symbol, depth: depth - 16384, total, level,
            life: 0, frame: u16::from(total != 0), clip: total != 0, game: parent.is_none(),
            matrix: [1., 0., 0., 1., 0., 0.], own_visible: true, visible: true,
            live_colour: None, colour_sampled: false, order: 0, key: 0,
        };
        let mut tree = Tree {
            nodes: vec![
                node(None, 0, 1, 1, 0),
                node(Some(0), 1, 1, 2, 1),
                node(Some(1), 10, 1, 0, 2),
                node(Some(1), 2, 2, 1, 2),
                node(Some(3), 11, 1, 0, 3),
            ],
            world_only: true,
        };
        tree.nodes[4].matrix = [0., -1., -2., 0., 60., 80.];
        let plan = Plan::build(&w, &tree, &[]);
        (w, Sample { at: (1, 1), tree, plan, legacy: false, status: "" })
    }

    #[test]
    fn issue_009_industrial_zone_uses_recorded_frame_and_transformed_marker_only() {
        for owner in ["electric_trap1", "saw_2", "piston", "crusher", "spikes", "laser"] {
            let (w, mut sample) = industrial_fixture(owner, "zone");
            assert_eq!(zones(&w, &sample), vec![[52., 70., 64., 85.]], "{owner}");
            sample.tree.nodes[1].frame = 2;
            assert!(zones(&w, &sample).is_empty());
            sample.tree.nodes[1].frame = 1;
            sample.tree.nodes[3].depth += 1;
            assert!(zones(&w, &sample).is_empty());
            sample.tree.nodes[3].depth -= 1;
            sample.tree.nodes[4].matrix[4] += 20.;
            assert_eq!(zones(&w, &sample), vec![[72., 70., 84., 85.]]);
        }
    }

    #[test]
    fn issue_009_omit_scenery_actors_and_unavailable_shapes() {
        for (owner, marker) in [("saw_bg","zone"), ("laser","glow"), ("door","zone")] {
            let (w, sample) = industrial_fixture(owner, marker);
            assert!(zones(&w, &sample).is_empty());
        }
        let (mut w, mut sample) = industrial_fixture("piston", "hitbox");
        assert_eq!(zones(&w, &sample).len(), 1);
        sample.legacy = true;
        assert!(zones(&w, &sample).is_empty());
        sample.legacy = false;
        sample.tree.nodes[3].visible = false;
        assert!(zones(&w, &sample).is_empty());
        sample.tree.nodes[3].visible = true;
        sample.plan.info[3].actor = Some((1, -16383));
        assert!(zones(&w, &sample).is_empty());
        sample.plan.info[3].actor = None;
        sample.plan.info[4].external = true;
        assert!(zones(&w, &sample).is_empty());
        sample.plan.info[4].external = false;
        w.shapes.remove(&11);
        assert!(zones(&w, &sample).is_empty());
    }
}
