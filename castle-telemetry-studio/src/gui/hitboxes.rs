//! The rectangles are the spatial inputs to collision tests, never a decision
//! about whether an attack hit. No extrapolation to adjacent ticks.
use super::*;
use overlays::{EXPLOSION, FIRE, MAGIC, MELEE, PROJECTILE};

fn scalar(c: &Value) -> Option<f64> {
    (c["status"] == "ok")
        .then(|| c["value"].as_f64())
        .flatten()
        .filter(|x| x.is_finite() && x.abs() <= 1e9)
}
fn flag(c: &Value) -> Option<bool> {
    if c["status"] != "ok" {
        return None;
    }
    c["value"].as_bool().or_else(|| scalar(c).map(|n| n != 0.))
}
#[derive(Clone, Copy)]
struct Area {
    kind: usize,
    label: &'static str,
    rect: [f64; 4],
}
fn melee(call: &Value) -> Option<Area> {
    let a = call["args"].as_array()?;
    if call["name"] != "f_MeleeCheckHit" || a.len() != 10 {
        return None;
    }
    let rect = [
        scalar(&a[8])?,
        scalar(&a[9])?,
        scalar(&a[6])?,
        scalar(&a[7])?,
    ];
    (rect[0] < rect[1] && rect[2] < rect[3]).then_some(Area {
        kind: MELEE,
        label: "Melee",
        rect,
    })
}
fn width(tree: &tree::Tree, mut bounds: impl FnMut(u16) -> Option<[f64; 4]>) -> Option<f64> {
    let (mut left, mut right) = (f64::INFINITY, f64::NEG_INFINITY);
    for n in tree.nodes.iter().filter(|n| !n.clip) {
        let [a, _, c, _, tx, _] = n.matrix;
        // A rotated curve's extrema cannot be recovered from its bounds alone.
        if a.abs() > 1e-6 && c.abs() > 1e-6 {
            return None;
        }
        let [l, t, r, b] = bounds(n.symbol)?;
        if ![l, t, r, b].iter().all(|z| z.is_finite()) || l > r || t > b {
            return None;
        }
        for x in [a * l + c * t + tx, a * r + c * b + tx] {
            left = left.min(x);
            right = right.max(x);
        }
    }
    let size = right - left;
    (size > 0. && size <= 1e7).then_some(size)
}
fn areas(
    call: &Value,
    d: &Detail,
    m: Option<&assets::Manifest>,
    scene: Option<&assets::Scene>,
    vanilla: bool,
) -> Option<Vec<Area>> {
    if let Some(area) = melee(call) {
        return Some(vec![area]);
    }
    let h = call.get("hazard")?;
    let x = scalar(&h["x"])?;
    let y = scalar(&h["y"])?;
    let ground = |kind, label, rx: f64, ry: f64| Area {
        kind,
        label,
        rect: [x - rx, x + rx, y - ry, y + ry],
    };
    let tree = || {
        tree::Tree::read_call(&d.records, "attack_tree", Some(call["call_id"].as_u64()?))
            .ok()
            .flatten()
    };
    Some(match call["name"].as_str()? {
        "f_ExplosionCheckHit" => vec![ground(
            EXPLOSION,
            "Blast",
            scalar(&h["range_x"])?,
            scalar(&h["range_y"])?,
        )],
        "f_MagicExplosionCheckHit" if vanilla => vec![ground(MAGIC, "Magic", 60., 30.)],
        "f_StompCheckHit" if vanilla => vec![ground(MELEE, "Stomp", 60., 20.)],
        "f_FireBurnHit" if vanilla => {
            let w = scene?.world.as_ref()?;
            let id = u16::try_from(h["zone_symbol"].as_u64()?).ok()?;
            let tree = tree()?;
            if w.clips.get(&id)?.len() != usize::from(tree.nodes.first()?.total) {
                return None;
            }
            let wide = width(&tree, |k| w.bounds_for_leaf(k))?;
            let label = if flag(&h["geyser"]) == Some(true) {
                "Geyser"
            } else {
                "Fire"
            };
            vec![ground(FIRE, label, wide / 2., 10.)]
        }
        "f_ProjectileHit" => {
            let m = m?;
            let tree = tree()?;
            if m.fx_frames == 0 || m.fx_frames != usize::from(tree.nodes.first()?.total) {
                return None;
            }
            let hw = width(&tree, |k| m.fx_bounds.get(&k).copied())? / 2.;
            let cy = h["display_y"].as_f64()? + h["body_offset_y"].as_f64()?;
            let hh = scalar(&h["h"])?;
            let magic = flag(&h["magic_type"]) == Some(true);
            let kind = if magic { MAGIC } else { PROJECTILE };
            let human = flag(&h["human"])?;
            let mut out = Vec::new();
            if human {
                out.push(Area {
                    kind,
                    label: if magic { "Magic shot" } else { "Shot" },
                    rect: [x - hw, x + hw, cy - hh, cy + hh],
                });
            }
            if !human || flag(&h["friendly"]) == Some(true) {
                out.push(Area {
                    kind,
                    label: "Shot vs players",
                    rect: [x - hw, x + hw, cy - hh, cy],
                });
            }
            out
        }
        _ => return None,
    })
}
#[allow(clippy::too_many_arguments)]
pub(super) fn draw(
    p: &egui::Painter,
    view: &impl Fn(f64, f64) -> Pos2,
    d: &Detail,
    info: &Info,
    scene: Option<&assets::Scene>,
    s: &overlays::Styles,
    point: Option<Pos2>,
    rules:castle_telemetry_studio::reference::Baseline<'_>,
) -> Option<u64> {
    let mut hit = None;
    let mut seen = BTreeSet::new();
    let mut missing = 0;
    let mut count = 0;

    let m = info.assets.as_ref().map(|c| &c.manifest);
    for call in d.records.iter().filter(|r| {
        r["event"] == "call_enter" && (r["name"] == "f_MeleeCheckHit" || r.get("hazard").is_some())
    }) {
        count += 1;
        let vanilla=rules.known_gate(call["name"].as_str().unwrap_or(""));
        let Some(checks) = areas(call, d, m, scene, vanilla) else {
            missing += 1;
            continue;
        };
        for a in checks {
            let [l, r, t, b] = a.rect;
            if !s.enabled[a.kind - 1]
                || l >= r
                || t >= b
                || !seen.insert((a.kind, a.rect.map(f64::to_bits)))
            {
                continue;
            }
            let quad = [view(l, t), view(r, t), view(r, b), view(l, b)];
            let style = &s.items[a.kind];
            if (style.line || style.fill) && point.is_some_and(|pos| inside(quad, pos)) {
                hit = call["call_id"].as_u64();
            }
            style.quad(p, quad, &eligibility::label(call, a.label, vanilla));
        }
    }
    let msg = if missing > 0 {
        format!("{missing} checks lack verified bounds")
    } else if count == 0
        && !info
            .metadata
            .iter()
            .any(|r| r["event"] == "session" && r["hitboxes"] == true)
    {
        "Attack checks unavailable in this recording".to_owned()
    } else {
        return hit;
    };
    p.text(
        p.clip_rect().right_bottom() - Vec2::splat(10.),
        Align2::RIGHT_BOTTOM,
        msg,
        FontId::proportional(12.),
        Color32::from_rgb(253, 193, 98),
    );
    hit
}
fn inside([o, x, _, y]: [Pos2; 4], point: Pos2) -> bool {
    let (a, b, d) = (x - o, y - o, point - o);
    let det = a.x * b.y - a.y * b.x;
    if det.abs() < 0.001 {
        return false;
    }
    let u = (d.x * b.y - d.y * b.x) / det;
    let v = (d.y * a.x - d.x * a.y) / det;
    (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn script_bands_require_known_main_but_explicit_ranges_do_not() {
        let d = Detail {
            context: 1,
            tick: 17,
            records: vec![],
            rng: vec![],
            state: None,
            state_phase: String::new(),
        };
        let mut c = serde_json::json!({"name":"f_MagicExplosionCheckHit","hazard":{"x":{"status":"ok","value":66},"y":{"status":"ok","value":22},"range_x":{"status":"ok","value":23},"range_y":{"status":"ok","value":19}}});
        assert!(areas(&c, &d, None, None, false).is_none());
        assert_eq!(
            areas(&c, &d, None, None, true).unwrap()[0].rect,
            [6., 126., -8., 52.]
        );
        c["name"] = "f_ExplosionCheckHit".into();
        assert_eq!(
            areas(&c, &d, None, None, false).unwrap()[0].rect,
            [43., 89., 3., 41.]
        );
    }
    #[test]
    fn dispatch_arguments_are_the_melee_rectangle() {
        let mut r = serde_json::json!({"name":"f_MeleeCheckHit","args":[{}, {}, {}, {}, {}, {},{"status":"ok","value":-40},{"status":"ok","value":12},{"status":"ok","value":45},{"status":"ok","value":87}]});
        assert_eq!(melee(&r).unwrap().rect, [45., 87., -40., 12.]);
        r["args"][7]["status"] = "missing".into();
        assert!(melee(&r).is_none());
    }
}
