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
// AS tests the truth value of an absent property as undefined. Missing
// telemetry, an unresolved name and a failed read are three different cases.
fn shot_flag(c: &Value) -> Option<bool> {
    if c["type"].as_u64() == Some(0x8000_0000) && (c["status"] == "missing" || c["status"] == "ok")
    {
        return Some(false);
    }
    flag(c)
}

#[derive(Clone, Copy, PartialEq)]
enum ShotRules {
    Standard,
    Extended,
    Unverified,
}
impl ShotRules {
    fn from_digest(digest: Option<&str>) -> Self {
        // The same fingerprint as artwork::rules, including referenced
        // strings. Never select collision rules by a level or mod name.
        match digest {
            Some(
                "cff57908a680a6c45ca68c974b2d871bfb6f7cdad4787aeb0d1727cfa7d6614c"
                | "623d3e013084375f78a48bd9ce4ee4bea4a708066108d35a90db7ca9bf9b937c",
            ) => Self::Standard,
            // f_ProjectileHit at 2838..5063 also tests non-human shots
            // against enemies. 5063..5125 adds owner.noTargetPlayers.
            Some("7405c34232258d1bd8dd6d1372dec86b0b98596d7618f62663e349512cfe8a75") => {
                Self::Extended
            }
            _ => Self::Unverified,
        }
    }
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
    // A measured top equal to the bottom is a segment, including melee
    // checks. Do not swap inverted edges or substitute missing coordinates.
    (rect[0] < rect[1] && rect[2] <= rect[3]).then_some(Area {
        kind: MELEE,
        label: "Melee",
        rect,
    })
}
fn width(tree: &tree::Tree, mut bounds: impl FnMut(u16) -> Option<[f64; 4]>) -> Option<f64> {
    let (mut left, mut right) = (f64::INFINITY, f64::NEG_INFINITY);
    for n in tree.nodes.iter().filter(|n| !n.clip) {
        let [a, _, c, _, tx, _] = n.matrix;
        let [l, t, r, b] = bounds(n.symbol)?;
        if ![l, t, r, b].iter().all(|z| z.is_finite()) || l > r || t > b {
            return None;
        }
        // Native _width (0x482cf0 -> 0x519a50 -> 0x518020) unions the
        // four transformed corners of each shape's stored rectangle. The
        // extremes can be on the other diagonal after a rotation or flip.
        for x in [
            a * l + c * t + tx,
            a * r + c * t + tx,
            a * r + c * b + tx,
            a * l + c * b + tx,
        ] {
            left = left.min(x);
            right = right.max(x);
        }
    }
    let size = right - left;
    (size > 0. && size <= 1e7).then_some(size)
}
// These function bodies have the same initial distance tests as vanilla.
// That verifies only their spatial bounds. Never promote this result to
// a damage, target or immunity verdict elsewhere in the inspector.
fn verified_distances(name: &str, digest: Option<&str>) -> bool {
    matches!(
        (name, digest),
        (
            "f_MagicExplosionCheckHit",
            Some(
                "13a6bc0a65414b3337c119841580e67896cf8ef2b5badbf30756edd9df513049"
                    | "7cd3e290b009f52f85b746e17f4a1fd44926e186e2ab628d86f7bbf96dba7919"
            )
        ) | (
            "f_StompCheckHit",
            Some(
                "30061e204a5a280e09bba2658a4af6881b32706b83d19143d0951f63b013b473"
                    | "1a36791074e6b699dbe4c6ed54ed56693af7f14f436790567778b1aa72b66cec"
            )
        ) | (
            "f_FireBurnHit",
            Some(
                "26ca9e224a3b4592ec9f0476bd4ce4b19b22b6b42fbd44778fcfc2c04fd2b90c"
                    | "cf814205260f0a467066f10cadce058df0b3fccd8c7def08f1e3a0acfc9d7ae7"
            )
        )
    )
}
fn areas(
    call: &Value,
    d: &Detail,
    m: Option<&assets::Manifest>,
    scene: Option<&assets::Scene>,
    distances_known: bool,
    shot_rules: ShotRules,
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
        "f_MagicExplosionCheckHit" if distances_known => vec![ground(MAGIC, "Magic", 60., 30.)],
        "f_StompCheckHit" if distances_known => vec![ground(MELEE, "Stomp", 60., 20.)],
        "f_FireBurnHit" if distances_known => {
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
            if hh < 0. || !cy.is_finite() {
                return None;
            }
            let human = shot_flag(&h["human"])?;
            let friendly = shot_flag(&h["friendly"]);
            let extended = shot_rules == ShotRules::Extended;
            // The extended enemy loop checks damage_all, prey and neutral
            // for each candidate. A band is geometry, not a hit verdict.
            let mut out = Vec::new();
            if human || extended {
                out.push(Area {
                    kind,
                    label: if !human {
                        "Shot · enemy band"
                    } else if magic {
                        "Magic shot"
                    } else {
                        "Shot"
                    },
                    rect: [x - hw, x + hw, cy - hh, cy + hh],
                });
            }
            // The shorter player band is independently defined by the
            // script. A recording predating the owner flag may establish
            // both edges without establishing that the loop ran.
            let players = if friendly == Some(true) {
                Some(true)
            } else if human {
                friendly
            } else {
                match shot_rules {
                    ShotRules::Standard => Some(true),
                    ShotRules::Extended => match shot_flag(&h["noTargetPlayers"]) {
                        Some(true) => friendly,
                        Some(false) => Some(true),
                        None => None,
                    },
                    ShotRules::Unverified => None,
                }
            };
            if players == Some(true) || (players.is_none() && (extended || !human)) {
                out.push(Area {
                    kind,
                    label: if players.is_some() {
                        "Shot vs players"
                    } else {
                        "Shot · player band (conditional)"
                    },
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
    rules: castle_telemetry_studio::reference::Baseline<'_>,
) -> Option<u64> {
    let mut hit = None;
    let mut seen = BTreeSet::new();
    let mut missing = 0;
    let mut count = 0;

    let m = info.assets.as_ref().map(|c| &c.manifest);
    let shot_rules = ShotRules::from_digest(
        rules
            .rules
            .and_then(|r| r.functions.get("f_ProjectileHit"))
            .map(String::as_str),
    );
    for call in d.records.iter().filter(|r| {
        r["event"] == "call_enter" && (r["name"] == "f_MeleeCheckHit" || r.get("hazard").is_some())
    }) {
        count += 1;
        let name = call["name"].as_str().unwrap_or("");
        let vanilla = rules.known_gate(name);
        let digest = rules
            .rules
            .and_then(|r| r.functions.get(name))
            .map(String::as_str);
        let distances_known = vanilla || verified_distances(name, digest);
        let Some(checks) = areas(call, d, m, scene, distances_known, shot_rules) else {
            missing += 1;
            continue;
        };
        for a in checks {
            let [l, r, t, b] = a.rect;
            if !s.enabled[a.kind - 1]
                || l >= r
                || t > b
                || !seen.insert((a.kind, a.rect.map(f64::to_bits)))
            {
                continue;
            }
            let quad = [view(l, t), view(r, t), view(r, b), view(l, b)];
            let style = &s.items[a.kind];
            if point.is_some_and(|pos| {
                if t == b {
                    style.line && on_segment(quad[0], quad[1], pos)
                } else {
                    (style.line || style.fill) && inside(quad, pos)
                }
            }) {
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
fn on_segment(a: Pos2, b: Pos2, point: Pos2) -> bool {
    // Three screen points of pointer tolerance, never added to game bounds.
    let d = b - a;
    let len = d.length_sq();
    if len <= 0. || !len.is_finite() {
        return false;
    }
    let t = ((point - a).dot(d) / len).clamp(0., 1.);
    (point - (a + d * t)).length_sq() <= 9.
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
    use serde_json::json;

    #[test]
    fn arrow_bounds_survive_an_undefined_owner_flag() {
        // Minimal reproduction of tick 13954: an arrow with one unrotated
        // shape under its flipped root. The other child has no leaves.
        fn node(
            parent: u16,
            symbol: u16,
            frame: u16,
            total: u16,
            flags: u16,
            scale: f32,
        ) -> String {
            let mut raw = [0_u8; 44];
            for (offset, value) in [
                (0, parent),
                (2, symbol),
                (8, frame),
                (10, total),
                (14, flags),
            ] {
                raw[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
            }
            raw[16..20].copy_from_slice(&scale.to_le_bytes());
            raw[20..24].copy_from_slice(&100_f32.to_le_bytes());
            raw.iter().map(|v| format!("{v:02x}")).collect()
        }
        let nodes = node(0, 0, 45, 249, 15, -100.)
            + &node(1, 442, 6, 16, 3, 100.)
            + &node(2, 432, 0, 0, 2, 100.)
            + &node(1, 389, 1, 1, 3, 100.);
        let mut d = Detail {
            context: 10,
            tick: 13954,
            records: vec![
                json!({"event":"attack_tree","call_id":19959,"first":0,"flags":5,"nodes":nodes}),
            ],
            rng: vec![],
            state: None,
            state_phase: String::new(),
        };
        let mut c = json!({"name":"f_ProjectileHit","call_id":19959,"hazard":{
            "x":{"status":"ok","value":4831.18848},"y":{"status":"ok","value":-483.842163},
            "h":{"status":"ok","value":2},"display_y":-483.842163,"body_offset_y":-29.7000122,
            "human":{"status":"missing","type":2147483648_u32},
            "friendly":{"status":"ok","value":false}
        }});
        let mut m = assets::Manifest {
            fx_frames: 249,
            fx_bounds: [(432, [-31.9, -9.35, 31.35, 7.65])].into(),
            ..Default::default()
        };
        let shot = ShotRules::from_digest(Some(
            "7405c34232258d1bd8dd6d1372dec86b0b98596d7618f62663e349512cfe8a75",
        ));
        let checks = areas(&c, &d, Some(&m), None, false, shot).unwrap();
        assert_eq!(checks.len(), 2);
        assert!(checks[1].label.contains("conditional"));
        for (edge, expected) in
            checks[1]
                .rect
                .into_iter()
                .zip([4799.56348, 4862.81348, -515.5421752, -513.5421752])
        {
            assert!((edge - expected).abs() < 1e-7);
        }
        assert!((checks[0].rect[3] + 511.5421752).abs() < 1e-7);
        let mut tree = tree::Tree::read_call(&d.records, "attack_tree", Some(19959))
            .unwrap()
            .unwrap();
        // Same matrices and leaf as the executable fixture in emulate_native.py.
        for (a, c, expected) in [
            (-1., 0., 63.25),
            (0.6, -0.8, 51.55),
            (0.5, 0.75, 44.375),
            (0., -1., 17.),
        ] {
            tree.nodes[2].matrix = [a, 0., c, 1., 50., -25.];
            let measured = width(&tree, |id| m.fx_bounds.get(&id).copied()).unwrap();
            assert!((measured - expected).abs() < 0.0001);
        }
        let standard = areas(&c, &d, Some(&m), None, true, ShotRules::Standard).unwrap();
        assert_eq!(standard.len(), 1);
        assert_eq!(standard[0].label, "Shot vs players");
        c["hazard"]["h"]["value"] = 0.into();
        let line = areas(&c, &d, Some(&m), None, true, ShotRules::Standard).unwrap()[0];
        assert_eq!(line.rect[2], line.rect[3]);
        assert!((line.rect[2] + 513.5421752).abs() < 1e-7);
        let (a, b) = (Pos2::new(10., 20.), Pos2::new(30., 40.));
        assert!(on_segment(a, b, Pos2::new(20., 30.)));
        assert!(!on_segment(a, b, Pos2::new(20., 40.)));
        c["hazard"]["h"] = json!({"status":"missing","type":2147483648_u32});
        assert!(areas(&c, &d, Some(&m), None, false, shot).is_none());
        c["hazard"]["h"] = json!({"status":"ok","value":2});
        c["hazard"]["noTargetPlayers"] = json!({"status":"ok","value":true});
        assert_eq!(areas(&c, &d, Some(&m), None, false, shot).unwrap().len(), 1);
        c["hazard"]["friendly"]["value"] = true.into();
        assert_eq!(areas(&c, &d, Some(&m), None, false, shot).unwrap().len(), 2);
        c["hazard"]["friendly"]["value"] = false.into();
        c["hazard"]["noTargetPlayers"] = json!({"status":"ok","type":2147483648_u32});
        assert_eq!(
            areas(&c, &d, Some(&m), None, false, shot).unwrap()[1].label,
            "Shot vs players"
        );
        for status in ["fault", "unsupported"] {
            c["hazard"]["human"]["status"] = status.into();
            assert!(areas(&c, &d, Some(&m), None, false, shot).is_none());
        }
        c["hazard"]["human"]["status"] = "missing".into();
        d.records[0]["flags"] = 7.into();
        assert!(areas(&c, &d, Some(&m), None, false, shot).is_none());
        d.records[0]["flags"] = 5.into();
        m.fx_bounds.clear();
        assert!(areas(&c, &d, Some(&m), None, false, shot).is_none());
    }
    #[test]
    fn script_bands_require_known_main_but_explicit_ranges_do_not() {
        let magic = Some("13a6bc0a65414b3337c119841580e67896cf8ef2b5badbf30756edd9df513049");
        assert!(verified_distances("f_MagicExplosionCheckHit", magic));
        assert!(!verified_distances("f_StompCheckHit", magic));
        assert!(!verified_distances("f_MagicExplosionCheckHit", None));
        let d = Detail {
            context: 1,
            tick: 17,
            records: vec![],
            rng: vec![],
            state: None,
            state_phase: String::new(),
        };
        let mut c = serde_json::json!({"name":"f_MagicExplosionCheckHit","hazard":{"x":{"status":"ok","value":66},"y":{"status":"ok","value":22},"range_x":{"status":"ok","value":23},"range_y":{"status":"ok","value":19}}});
        assert!(areas(&c, &d, None, None, false, ShotRules::Unverified).is_none());
        assert_eq!(
            areas(&c, &d, None, None, true, ShotRules::Unverified).unwrap()[0].rect,
            [6., 126., -8., 52.]
        );
        c["name"] = "f_ExplosionCheckHit".into();
        assert_eq!(
            areas(&c, &d, None, None, false, ShotRules::Unverified).unwrap()[0].rect,
            [43., 89., 3., 41.]
        );
    }
    #[test]
    fn coincident_melee_edges_preserve_the_line_but_reject_invalid_data() {
        // Tick 10878 has a finite line. The next tick contains NaNs
        // serialised as null, which must not acquire the previous bounds.
        let mut call = json!({"name":"f_MeleeCheckHit","args":[{}, {}, {}, {}, {}, {},
            {"status":"ok","value":-825.75},{"status":"ok","value":-825.75},
            {"status":"ok","value":17753.0449},{"status":"ok","value":17887.1582}]});
        let line = melee(&call).unwrap();
        assert_eq!(line.rect, [17753.0449, 17887.1582, -825.75, -825.75]);
        call["args"][7]["value"] = (-826.).into();
        assert!(melee(&call).is_none());
        for i in 6..10 {
            call["args"][i] = json!({"status":"ok","type":16,"raw_bits":"0xffc00000","value":null});
        }
        assert!(melee(&call).is_none());
    }
    #[test]
    fn dispatch_arguments_are_the_melee_rectangle() {
        let mut r = serde_json::json!({"name":"f_MeleeCheckHit","args":[{}, {}, {}, {}, {}, {},{"status":"ok","value":-40},{"status":"ok","value":12},{"status":"ok","value":45},{"status":"ok","value":87}]});
        assert_eq!(melee(&r).unwrap().rect, [45., 87., -40., 12.]);
        r["args"][7]["status"] = "missing".into();
        assert!(melee(&r).is_none());
    }
}
