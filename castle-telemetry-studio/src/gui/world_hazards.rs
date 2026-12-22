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

// These two levels share the same collision scripts, despite using different
// game and spike symbols. Never select a script from a translated level name.
fn industrial_spike(scene: &str, sha: &str) -> Option<u16> {
    match (scene, sha) {
        ("level58", "42bc4249034c00fed48bb99f8e88956fed3612075585cd67259dac7f937775e2") => Some(377),
        ("level77", "ba253fe3204604e1f04bcd440f482ca422e8ede03ad6efd39352578b1d5b8c25") => Some(380),
        _ => None,
    }
}

type Quad = [[f64; 2]; 4];

// f_LaserWallHit requires x strictly between the endpoints and a
// horizontal error < 20 from the line at y. Clip at the two x limits.
fn laser([x, y]: [f64; 2], [u, v]: [f64; 2]) -> Option<Quad> {
    if (u - x).abs() < 1e-6 || (v - y).abs() < 1e-6 {
        return None;
    }
    let h = (20. * (v - y) / (u - x)).abs();
    let quad = [[x, y-h], [u, v-h], [u, v+h], [x, y+h]];
    quad.iter().flatten().all(|a| a.is_finite() && a.abs() <= 1e9).then_some(quad)
}

fn industrial(w: &World, tree: &Tree, i: usize, spike: u16) -> Option<Quad> {
    let n = tree.nodes.get(i)?;
    let electric = match (n.symbol, n.total, n.frame) {
        (252, 86, 3..=10) => true,
        (s, 81, 5..=60) if s == spike => false,
        _ => return None,
    };
    if !n.visible || !tree.nodes.get(n.parent?)?.game {
        return None;
    }
    // f_Depth moves both devices to dynamic display depths. Check the
    // named level slot by its stationary origin instead of the new depth.
    let [a,b,c,d,x,y] = n.matrix;
    if (a.abs()-1.).abs() > 1e-5 || (d-1.).abs() > 1e-5 || b.abs()+c.abs() > 1e-5 {
        return None;
    }
    let owner = if electric { "electro" } else { "spike" };
    if !w.items.iter().any(|p| {
        let [u,v] = p.origin();
        p.id == n.symbol && token(&p.name) == owner && (x-u).abs() < 0.1 && (y-v).abs() < 0.1
    }) {
        return None;
    }
    // The enterFrame collision handler is itself a placed sprite. Its
    // sibling endpoints persist through several non-damaging frames.
    let child = |slot: i32| {
        tree.nodes[i+1..].iter().take_while(|p| p.level > n.level)
            .find(|p| p.parent == Some(i) && p.depth == slot - 16384 && p.symbol == 5 && p.clip)
    };
    if electric {
        child(22)?;
        let point = |p: &Node| [p.matrix[4], p.matrix[5]];
        laser(point(child(18)?), point(child(20)?))
    } else {
        child(27)?;
        // Spike enterFrame checks |dx| < 70 and |dy| < 20. Its separate
        // body-height and invincibility checks depend on the player.
        Some([[x-70.,y-20.], [x+70.,y-20.], [x+70.,y+20.], [x-70.,y+20.]])
    }
}

impl Browser {
    pub(in super::super) fn draw_hazards(
        &mut self,
        painter: &egui::Painter,
        transform: &impl Fn(f64, f64) -> Pos2,
        scene: &assets::Scene,
        detail: &Detail,
        info: &Info,
        settings: &Settings,
    ) {
        let styles = &settings.styles;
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
        let label = if settings.hitbox_labels {
            i18n::tr("Hazard zone · tick sample")
        } else {
            ""
        };
        if !sample.legacy && let Some(spike) = info.metadata.iter().find_map(|m| {
            if m["event"] != "art_source" || m["scene"].as_str() != Some(scene.name.as_str()) {
                return None;
            }
            industrial_spike(&scene.name, m["sha256"].as_str()?)
        }) {
            for i in 0..sample.tree.nodes.len() {
                if let Some(q) = industrial(w, &sample.tree, i, spike) {
                    style.quad(painter, q.map(|[x,y]| transform(x,y)), label);
                }
            }
        }
        for [l, t, r, b] in zones(w, &sample) {
            style.quad(
                painter,
                [transform(l, t), transform(r, t), transform(r, b), transform(l, b)],
                label,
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
    fn issue_009_industrial_handlers_use_script_checks_and_live_endpoints() {
        let sha = "ba253fe3204604e1f04bcd440f482ca422e8ede03ad6efd39352578b1d5b8c25";
        assert_eq!(industrial_spike("level77", sha), Some(380));
        assert_eq!(industrial_spike("level58", sha), None);
        assert_eq!(industrial_spike("level77", "unverified"), None);
        let (mut w, mut sample) = industrial_fixture("electro4", "");
        let t = &mut sample.tree;
        w.items[0].id = 252;
        t.nodes[1].symbol = 252;
        t.nodes[1].depth = 1737109;
        t.nodes[1].total = 86;
        t.nodes[1].frame = 4;
        // Parent-relative offsets from the electrical wall's handler page.
        for (index, slot, x, y) in [(2,18,-377.,-296.), (3,20,0.05,0.05), (4,22,-173.95,-373.95)] {
            let p = &mut t.nodes[index];
            p.parent = Some(1);
            p.level = 2;
            p.symbol = 5;
            p.clip = true;
            p.depth = slot - 16384;
            p.matrix = [1.,0.,0.,1.,x,y];
        }
        let q = industrial(&w, t, 1, 380).unwrap();
        assert_eq!(q[0][0], -377.);
        assert!((q[1][1] - (0.05 - 20. * 296.05 / 377.05)).abs() < 1e-8);
        assert_eq!(laser([0.,1.], [0.,5.]), None);
        t.nodes[1].frame = 20;
        assert_eq!(industrial(&w, t, 1, 380), None);
        t.nodes[1].frame = 7;
        t.nodes[4].depth = 27 - 16384;
        assert_eq!(industrial(&w, t, 1, 380), None);
        w.items[0].id = 380;
        w.items[0].name = "spike1".into();
        t.nodes[1].symbol = 380;
        t.nodes[1].total = 81;
        let q = industrial(&w, t, 1, 380).unwrap();
        assert_eq!([q[0],q[2]], [[-70.,-20.], [70.,20.]]);
        assert_eq!(industrial(&w, t, 1, 377), None);
        t.nodes[1].frame = 61;
        assert_eq!(industrial(&w, t, 1, 380), None);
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
