//! Seekable display-tree pages. No cross-tick state or script execution.
use serde_json::Value;
const LIMIT: usize = u16::MAX as usize;
const SIZE: usize = 44;
#[derive(Clone, Debug)]
pub(super) struct Node {
    pub parent: Option<usize>,
    pub symbol: u16,
    pub life: u32,
    pub depth: i32,
    pub frame: u16,
    pub total: u16,
    pub clip: bool,
    pub own_visible: bool,
    pub visible: bool,
    pub game: bool,
    pub matrix: [f64; 6],
    pub colour_sampled: bool,
    // Final RGBA modulation at the simulation endpoint, in 0..255.
    // Precomposed before a loader or actor is split into a separate tree.
    pub live_colour: Option<[f32; 4]>,
    pub order: i64,
    pub key: u64,
    pub level: u8,
}
#[derive(Default)]
pub(super) struct Tree {
    pub nodes: Vec<Node>,
    pub world_only: bool,
}
pub(super) fn mul([a, b, c, d, x, y]: [f64; 6], [e, f, g, h, u, v]: [f64; 6]) -> [f64; 6] {
    [
        a * e + c * f,
        b * e + d * f,
        a * g + c * h,
        b * g + d * h,
        a * u + c * v + x,
        b * u + d * v + y,
    ]
}
pub(super) fn inv([a, b, c, d, x, y]: [f64; 6]) -> Option<[f64; 6]> {
    let k = a * d - b * c;
    if !k.is_finite() || k.abs() < 1e-10 {
        return None;
    }
    Some([
        d / k,
        -b / k,
        -c / k,
        a / k,
        (c * y - d * x) / k,
        (b * x - a * y) / k,
    ])
}
fn finite(m: &[f64; 6]) -> bool {
    m.iter().all(|f| f.is_finite() && f.abs() <= 1e9)
}
fn hex(n: u8) -> Option<u8> {
    match n {
        b'0'..=b'9' => Some(n - b'0'),
        b'a'..=b'f' => Some(n - b'a' + 10),
        _ => None,
    }
}
const WHITE: [f32; 4] = [255.; 4];
const IDENTITY: [i16; 8] = [255, 255, 255, 0, 0, 0, 255, 0];

fn page_colours(cell: Option<&Value>, len: usize) -> Result<[Option<[i16; 8]>; 28], &'static str> {
    let mut transforms = [Some(IDENTITY); 28];
    let Some(cell) = cell else {
        return Ok(transforms);
    };
    let text = cell.as_str().ok_or("Bad colour payload")?.as_bytes();
    if text.len() > len * 34 || text.len() % 2 != 0 {
        return Err("Bad colour payload length");
    }
    let mut bytes = text
        .chunks_exact(2)
        .map(|pair| Some(hex(pair[0])? << 4 | hex(pair[1])?));
    let mut first = 0;
    while let Some(i) = bytes.next() {
        let index = i.ok_or("Bad colour byte")?;
        let j = (index & 127) as usize;
        if j < first || j >= len {
            return Err("Invalid colour index");
        }
        first = j + 1;
        if index & 128 != 0 {
            transforms[j] = None;
            continue;
        }
        let mut row = [0i16; 8];
        for item in &mut row {
            let lo = bytes.next().flatten().ok_or("Bad colour channel")?;
            let hi = bytes.next().flatten().ok_or("Bad colour channel")?;
            *item = i16::from_le_bytes([lo, hi]);
        }
        transforms[j] = Some(row);
    }
    Ok(transforms)
}

// PC renderer RVA 117760 clamps each component after every level,
// before the next child transform. The source scale is 255, not 256.
fn modulate(parent: [f32; 4], channels: [i16; 8]) -> [f32; 4] {
    if channels == IDENTITY {
        return parent;
    }
    std::array::from_fn(|i| {
        let m = channels[[0, 1, 2, 6][i]] as f32;
        let a = channels[[3, 4, 5, 7][i]] as f32;
        (m * (1.0f32 / 255.) * parent[i] + a).clamp(0., 255.)
    })
}

impl Tree {
    pub fn read(records: &[Value]) -> Result<Option<Self>, &'static str> {
        Self::read_stream(records, "display_tree")
    }
    pub fn read_stream(records: &[Value], stream: &str) -> Result<Option<Self>, &'static str> {
        Self::read_call(records, stream, None)
    }
    pub fn read_call(
        records: &[Value],
        stream: &str,
        id: Option<u64>,
    ) -> Result<Option<Self>, &'static str> {
        let mut result = Self::default();
        let mut end = false;
        let mut game = None;
        let mut found = false;
        let mut ancestors = Vec::new();
        for v in records
            .iter()
            .filter(|v| v["event"] == stream && id.is_none_or(|k| v["call_id"].as_u64() == Some(k)))
        {
            found = true;
            let status = v["flags"].as_u64().ok_or("Missing page flags")?;
            if end
                || status & !7 != 0
                || status & 2 != 0
                || v["first"].as_u64() != Some(result.nodes.len() as u64)
            {
                return Err("Incomplete placement sample");
            }
            let data = v["nodes"].as_str().ok_or("Missing node data")?.as_bytes();
            if data.is_empty() || data.len() > 28 * SIZE * 2 || !data.len().is_multiple_of(2 * SIZE)
            {
                return Err("Invalid placement length");
            }
            end = status & 1 != 0;
            result.world_only = status & 4 != 0;
            let colour_sampled = v.get("colours").is_some();
            let colours = page_colours(v.get("colours"), data.len() / (SIZE * 2))?;
            for (local_index, text) in data.as_chunks::<{ SIZE * 2 }>().0.iter().enumerate() {
                let mut raw = [0; SIZE];
                for (byte, pair) in raw.iter_mut().zip(text.as_chunks::<2>().0.iter()) {
                    *byte = (hex(pair[0]).ok_or("Bad placement byte")? << 4)
                        | hex(pair[1]).ok_or("Bad placement byte")?;
                }
                let u = |i: usize| u16::from_le_bytes([raw[i], raw[i + 1]]);
                let w = |i: usize| u32::from_le_bytes(raw[i..i + 4].try_into().unwrap());
                let f = |i| f64::from(f32::from_bits(w(i)));
                let parent = (u(0) as usize).checked_sub(1);
                let symbol = u(2);
                let depth = w(4) as i32;
                let (frame, total, bits) = (u(8), u(10), u(14));
                let life = w(40);
                let n = result.nodes.len();
                let clip = bits & 1 != 0;
                let own_visible = bits & 2 != 0;
                let is_game = bits & 4 != 0;
                if n >= LIMIT
                    || bits & !15 != 0
                    || (n == 0) != parent.is_none()
                    || (n == 0) != (bits & 8 != 0)
                    || frame > total
                    || (frame == 0) != (total == 0)
                    || (!clip && (frame != 0 || is_game || n == 0))
                {
                    return Err("Invalid placement fields");
                }
                if is_game && game.replace(n).is_some() {
                    return Err("Multiple game anchors");
                }
                let local = [f(16) / 100., f(24), f(28), f(20) / 100., f(32), f(36)];
                if !finite(&local) {
                    return Err("Invalid placement matrix");
                }
                let mut matrix = local;
                let mut visible = own_visible;
                let mut level = 0;
                let mut key = 0xcbf29ce484222325u64;
                let mut order = i64::MIN;
                if let Some(i) = parent {
                    let p = result.nodes.get(i).ok_or("Missing placement parent")?;
                    if !p.clip || p.level >= 48 {
                        return Err("Invalid placement hierarchy");
                    }
                    level = p.level + 1;
                    ancestors.truncate(level as usize);
                    if ancestors.last() != Some(&i) {
                        return Err("Invalid placement order");
                    }
                    key = p.key;
                    matrix = mul(p.matrix, local);
                    visible &= p.visible;
                    order = if p.game {
                        i64::from(depth)
                    } else if p.order != i64::MIN {
                        p.order
                    } else if game.is_some() && !is_game {
                        i64::MAX
                    } else {
                        i64::MIN
                    };
                }
                if !finite(&matrix) {
                    return Err("Invalid composed placement");
                }
                ancestors.push(n);
                for v in [
                    symbol as u64,
                    life as u64,
                    if life == 0 { depth as u64 } else { 0 },
                ] {
                    key = (key ^ v).wrapping_mul(0x100000001b3);
                }
                let live_colour = if colour_sampled {
                    let parent_colour = match parent {
                        None => Some(WHITE),
                        Some(j) => result.nodes[j].live_colour,
                    };
                    parent_colour
                        .zip(colours[local_index])
                        .map(|(p, c)| modulate(p, c))
                } else {
                    None
                };
                result.nodes.push(Node {
                    live_colour,
                    colour_sampled,
                    parent,
                    symbol,
                    life,
                    depth,
                    frame,
                    total,
                    clip,
                    own_visible,
                    visible,
                    game: is_game,
                    matrix,
                    order,
                    key,
                    level,
                });
            }
        }
        if !found {
            return Ok(None);
        }
        if !end {
            return Err("Missing final placement page");
        }
        let anchor = game.ok_or("Missing world anchor")?;
        if matches!(stream, "attack_tree" | "visual_tree") {
            return Ok(Some(result));
        }
        let to_world = inv(result.nodes[anchor].matrix).ok_or("World transform unavailable")?;
        for node in &mut result.nodes {
            node.matrix = mul(to_world, node.matrix);
            if !finite(&node.matrix) {
                return Err("Invalid world placement");
            }
        }
        Ok(Some(result))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn visual_root_keeps_world_matrix_and_nested_spin() {
        fn raw(parent: u16, flags: u16, m: [f32; 6]) -> String {
            let mut bytes = [0u8; 44];
            bytes[0..2].copy_from_slice(&parent.to_le_bytes());
            bytes[8] = 1;
            bytes[10] = 1;
            bytes[14] = flags as u8;
            for (i, value) in m.iter().enumerate() {
                bytes[16 + 4 * i..20 + 4 * i].copy_from_slice(&value.to_le_bytes())
            }
            bytes.iter().map(|v| format!("{v:02x}")).collect()
        }
        let nodes = raw(0, 15, [-100., 100., 0., 0., 7841., -707.])
            + &raw(1, 3, [100., 100., 0., 0., -0.15, -210.5])
            + &raw(2, 3, [-17.365, -17.365, 0.985, -0.985, 0.05, -43.]);
        let sample = [json!({"event":"visual_tree","first":0,"flags":5,"nodes":nodes})];
        let tree = Tree::read_stream(&sample, "visual_tree").unwrap().unwrap();
        let [a, b, c, d, x, y] = tree.nodes[2].matrix;
        assert!((x - 7841.1).abs() < 0.0001 && (y + 960.5).abs() < 0.0001);
        assert!(a > 0.17 && b > 0.98 && c > 0.98 && d < -0.17);
    }
    fn fixtures() -> Vec<Value> {
        include_str!("nodes.txt")
            .lines()
            .map(|s| json!({"event":"display_tree","first":0,"nodes":s,"flags":1}))
            .collect()
    }
    #[test]
    fn colours_follow_the_placement_parent_across_pages() {
        let record = fixtures().remove(0);
        let data = record["nodes"].as_str().unwrap();
        let (root, children) = data.split_at(2 * SIZE);
        for event in ["display_tree", "visual_tree", "screen_tree", "attack_tree"] {
            let mut parts = [
                json!({"event":event, "first":0,"flags":0,"nodes":root,
                    "colours":"00ff0064001900f0ff40000000ff0001ff"}),
                json!({"event":event,"first":1,"flags":1,"nodes":children,"colours":""}),
            ];
            let tree = Tree::read_stream(&parts, event).unwrap().unwrap();
            assert!(tree.nodes.iter().all(|node| node.colour_sampled
                && node.live_colour.unwrap().map(|c| c.round() as u8) == [239, 164, 25, 0]));
            parts[0]["colours"] = "80".into();
            let tree = Tree::read_stream(&parts, event).unwrap().unwrap();
            assert!(
                tree.nodes
                    .iter()
                    .all(|node| node.colour_sampled && node.live_colour.is_none())
            );
        }
        let legacy = Tree::read(&[record]).unwrap().unwrap();
        assert!(
            legacy
                .nodes
                .iter()
                .all(|n| !n.colour_sampled && n.live_colour.is_none())
        );
    }
    #[test]
    fn measured_nested_frames_and_visibility() {
        let inputs = fixtures();
        let [a, b, c, d] = [0, 1, 2, 3].map(|i| Tree::read(&inputs[i..=i]).unwrap().unwrap());
        assert_eq!(a.nodes[1].matrix[4..], [-150., -15.]);
        assert_eq!(a.nodes[4].frame, 7);
        assert_eq!(b.nodes[4].frame, 8);
        assert_eq!(b.nodes[8].frame, 21);
        assert_eq!(a.nodes[4].symbol, b.nodes[8].symbol);
        assert_ne!(a.nodes[4].key, b.nodes[8].key);
        assert_eq!(a.nodes[4].key, b.nodes[4].key);
        assert_eq!(a.nodes[5].order, 1843102);
        assert!(!a.nodes[6].visible && !b.nodes[7].visible);
        assert!(b.nodes[7].own_visible && c.nodes[7].visible);
        assert_eq!(d.nodes.len(), 7);
        assert_eq!(c.nodes[8].key, d.nodes[6].key);
        assert_eq!(Tree::read(&inputs[..1]).unwrap().unwrap().nodes[4].frame, 7);
    }
    #[test]
    fn rejects_gaps_bad_parents_and_partial_pages() {
        let mut p = fixtures().remove(0);
        let data = p["nodes"].as_str().unwrap().to_owned();
        let u = 4 * SIZE * 2;
        p["nodes"] = data[..u].into();
        p["flags"] = 0.into();
        let mut q = json!({"event":"display_tree","first":4,"nodes":&data[u..],"flags":1});
        assert_eq!(
            Tree::read(&[p.clone(), q.clone()])
                .unwrap()
                .unwrap()
                .nodes
                .len(),
            9
        );
        assert!(Tree::read(&[p.clone()]).is_err());
        assert!(Tree::read(&[q.clone()]).is_err());
        q["flags"] = 3.into();
        assert!(Tree::read(&[p.clone(), q.clone()]).is_err());
        q["flags"] = 1.into();
        q["nodes"] = format!("ffff{}", &data[u + 4..]).into();
        assert!(Tree::read(&[p, q]).is_err());
        assert!(Tree::read(&[]).unwrap().is_none());
    }
}

#[test]
fn sparse_transforms_distinguish_clear_missing_and_neutral() {
    let sample = serde_json::json!("01ff0064001900f0ff40000000ff0001ff82");
    let rows = page_colours(Some(&sample), 3).unwrap();
    assert_eq!(rows[0], Some(IDENTITY));
    let child = modulate(WHITE, rows[1].unwrap());
    assert_eq!(child.map(|v| v.round() as i16), [239, 164, 25, 0]);
    assert_eq!(rows[2], None);
    assert_eq!(modulate(child, IDENTITY), child);
    for s in ["80ff", "8181", "0000", "02aa", "0z", "f"] {
        assert!(page_colours(Some(&serde_json::json!(s)), 3).is_err());
    }
}
