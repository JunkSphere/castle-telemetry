//! Matrix presence was absent from early display-tree captures. The game
//! returns identity for a missing matrix, even when the object's backing
//! storage still contains values from its previous use.
use super::*;

// Old recordings cannot distinguish an omitted matrix from an explicit one.
// Only use a verified PAK and placements where a RemoveObject2 was immediately
// followed at the same depth and frame by PlaceObject2(flags=2, len=5), with
// the new character a DefineShape, not an addressable clip. For example, the
// 40th head has payload 02 01 00 80 08. No matrix is read for those tags.
const SOURCE: &str = "176c5e03c46b1c85946de268e8673760fc2e9500ef1e8103bcabdc62d7800cd0";
// (parent symbol, frame count, frame, authored depth, shape) in player.pak.
#[rustfmt::skip]
const OMITTED: &[(u16, u16, u16, u16, u16)] = &[
    (138, 59, 39, 1, 2146), (138, 59, 40, 1, 2176), (138, 59, 41, 1, 2240),
    (138, 59, 42, 1, 2270), (430, 43, 33, 1, 1944), (430, 43, 39, 1, 2147),
    (430, 43, 41, 1, 2241), (430, 43, 42, 1, 2271), (537, 43, 38, 1, 2076),
    (537, 43, 39, 1, 2152), (537, 43, 41, 1, 2246), (537, 43, 42, 1, 2276),
    (575, 43, 39, 1, 2148), (575, 43, 41, 1, 2242), (575, 43, 42, 1, 2272),
    (641, 43, 33, 1, 1946), (641, 43, 39, 1, 2149), (641, 43, 41, 1, 2243),
    (641, 43, 42, 1, 2273), (687, 43, 33, 1, 1947), (687, 43, 39, 1, 2150),
    (687, 43, 41, 1, 2244), (687, 43, 42, 1, 2274), (947, 43, 41, 3, 2249),
    (947, 43, 42, 3, 2277), (969, 43, 41, 1, 2255), (969, 43, 42, 1, 2283),
    (992, 43, 41, 1, 2256), (992, 43, 42, 1, 2284), (1070, 43, 41, 1, 2257),
    (1070, 43, 42, 1, 2285), (1152, 43, 41, 1, 2258), (1152, 43, 42, 1, 2286),
    (1175, 43, 41, 1, 2259), (1175, 43, 42, 1, 2287), (1204, 43, 41, 1, 2250),
    (1204, 43, 42, 1, 2278), (1227, 43, 41, 1, 2260), (1227, 43, 42, 1, 2288),
    (1251, 43, 41, 1, 2261), (1251, 43, 42, 1, 2289), (1280, 43, 41, 3, 2251),
    (1280, 43, 42, 3, 2279), (1303, 43, 41, 1, 2262), (1303, 43, 42, 1, 2290),
    (1326, 43, 41, 1, 2263), (1326, 43, 42, 1, 2291), (1390, 43, 41, 1, 2264),
    (1390, 43, 42, 1, 2292), (1432, 43, 41, 3, 2252), (1432, 43, 42, 3, 2280),
    (1455, 43, 41, 1, 2265), (1455, 43, 42, 1, 2293), (1489, 43, 41, 1, 2266),
    (1489, 43, 42, 1, 2294), (1526, 43, 41, 1, 2267), (1526, 43, 42, 1, 2295),
    (1564, 43, 41, 1, 2253), (1564, 43, 42, 1, 2281), (1587, 43, 41, 1, 2268),
    (1587, 43, 42, 1, 2296), (1617, 43, 41, 1, 2254), (1617, 43, 42, 1, 2282),
    (1640, 43, 41, 1, 2269), (1640, 43, 42, 1, 2297),
];

pub(super) fn verified_source(rows: &[Value]) -> bool {
    let mut found = false;
    for row in rows {
        if row["event"] == "actor_source" && row["pak"] == "player" {
            if row["sha256"] != SOURCE {
                return false;
            }
            found = true;
        }
    }
    found
}

pub(super) fn normalise(w: &World, nodes: &mut [Node]) {
    for i in 1..nodes.len() {
        let n = &nodes[i];
        if n.colour_sampled || n.clip || n.life != 0 {
            continue;
        }
        let Some(p) = n.parent.and_then(|j| nodes.get(j)) else {
            continue;
        };
        let Some(depth) = n
            .depth
            .checked_add(16384)
            .and_then(|x| u16::try_from(x).ok())
        else {
            continue;
        };
        if OMITTED
            .binary_search(&(p.symbol, p.total, p.frame, depth, n.symbol))
            .is_err()
        {
            continue;
        }
        let Some(clip) = w.clips.get(&p.symbol) else {
            continue;
        };
        if clip.len() == usize::from(p.total)
            && w.shapes.contains_key(&n.symbol)
            && !w.captions.contains_key(&n.symbol)
            && clip[usize::from(p.frame - 1)].iter().any(|place| {
                place.depth == depth
                    && place.id == n.symbol
                    && place.name.is_empty()
                    && place.coefficients() == [1., 0., 0., 1., 0., 0.]
            })
        {
            // Use the parent's measured world matrix, including its rotation.
            // The original recorded node remains available in the inspector.
            nodes[i].matrix = p.matrix;
        }
    }
}

// A visible clip can still be fully transparent. Positive child alpha offsets
// can make a leaf visible even if its parent's effective opacity is zero.
pub(super) fn transparent_branch(tree: &Tree, i: usize) -> bool {
    let n = &tree.nodes[i];
    n.live_colour.is_some_and(|c| c[3] == 0.)
        && tree.nodes[i + 1..]
            .iter()
            .take_while(|child| child.level > n.level)
            .filter(|child| child.visible && !child.clip)
            .all(|child| child.live_colour.is_some_and(|c| c[3] == 0.))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Tree {
        let parent = Node {
            parent: None,
            symbol: 138,
            life: 129139,
            depth: -16365,
            frame: 40,
            total: 59,
            clip: true,
            visible: true,
            own_visible: true,
            game: false,
            matrix: [0.95, 0.3, -0.3, 0.95, 14300., -860.],
            live_colour: None,
            colour_sampled: false,
            order: 0,
            key: 0,
            level: 0,
        };
        let leaf = Node {
            parent: Some(0),
            symbol: 2176,
            life: 0,
            depth: -16383,
            frame: 0,
            total: 0,
            clip: false,
            level: 1,
            matrix: [0.95, 0.3, -0.3, 0.95, 14000., -830.],
            ..parent.clone()
        };
        Tree {
            nodes: vec![parent, leaf],
            world_only: false,
        }
    }

    #[test]
    fn omitted_shape_matrix_keeps_the_measured_parent_only_on_verified_legacy_frames() {
        let source = json!({"event":"actor_source","pak":"player","sha256":SOURCE});
        assert!(!verified_source(&[]));
        assert!(verified_source(std::slice::from_ref(&source)));
        assert!(!verified_source(&[
            source,
            json!({"event":"actor_source","pak":"player","sha256":"different"})
        ]));
        assert!(OMITTED.windows(2).all(|v| v[0] < v[1]));
        let mut w = World::default();
        let mut pages = vec![Vec::new(); 59];
        pages[39].push(
            serde_json::from_value(json!({
                "id":2176,"depth":1,"name":"","mask":0,"transform":[1,0,0,1,0,0],
                "tint":{"multiplier":[1,1,1,1],"offset":[0,0,0,0]}
            }))
            .unwrap(),
        );
        w.clips.insert(138, pages);
        w.shapes.insert(
            2176,
            serde_json::from_value(json!({"tag":32,"bounds":[-298,-840,529,-46],"data":"r00"}))
                .unwrap(),
        );
        let mut nodes = sample().nodes;
        let stale = nodes[1].matrix;
        normalise(&w, &mut nodes);
        assert_eq!(nodes[1].matrix, nodes[0].matrix);
        for kind in 0..5 {
            let mut nodes = sample().nodes;
            match kind {
                0 => nodes[1].colour_sampled = true,
                1 => nodes[0].frame = 41,
                2 => nodes[1].clip = true,
                3 => nodes[1].depth += 1,
                _ => nodes[1].symbol += 1,
            }
            normalise(&w, &mut nodes);
            assert_eq!(nodes[1].matrix, stale);
        }
    }

    #[test]
    fn transparency_requires_a_recorded_zero_and_no_visible_child() {
        let mut tree = sample();
        assert!(!transparent_branch(&tree, 0));
        for node in &mut tree.nodes {
            node.colour_sampled = true;
            node.live_colour = Some([255., 255., 255., 0.]);
        }
        assert!(transparent_branch(&tree, 0));
        tree.nodes[1].live_colour = Some([255., 255., 255., 12.]);
        assert!(!transparent_branch(&tree, 0));
        tree.nodes[1].live_colour = None;
        assert!(!transparent_branch(&tree, 0));
        tree.nodes[1].visible = false;
        assert!(transparent_branch(&tree, 0));
        tree.nodes[0].live_colour = Some([255., 255., 255., 1.]);
        assert!(!transparent_branch(&tree, 0));
    }
}
