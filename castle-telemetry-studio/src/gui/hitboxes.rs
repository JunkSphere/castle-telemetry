//! The rectangles are the spatial inputs to collision tests, never a decision
//! about whether an attack hit. No extrapolation to adjacent ticks.
use super::*;
use castle_telemetry_studio::reference::Baseline;
use overlays::{EXPLOSION, MAGIC, MELEE, PROJECTILE, WORLD_HAZARD};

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

#[derive(Clone, Copy, PartialEq, Debug)]
enum ShotRules {
    Standard,
    Extended,
    TeamChecked,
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
            // Chaos Unleashed 4.0.7.4 also checks non-human shots against
            // enemies (2439..4159), with the player band gated at 4205..4270.
            Some("7405c34232258d1bd8dd6d1372dec86b0b98596d7618f62663e349512cfe8a75"
                | "f3b14b8f35a213b6002e05a5af4a841134fa52b74cec40d00fdbff7fc3fe5922") => {
                Self::Extended
            }
            // Refracted calls f_TeamCheck per candidate in both loops.
            Some("f4f2c3e9f3775a7c941714ce24f75f3795b279c88abc861b5f50da197bc71d90") => {
                Self::TeamChecked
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
enum Melee {
    Empty,
    Bounds(Area),
}
fn melee(call: &Value) -> Option<Melee> {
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
    // Only four successfully read zeroes establish an empty check.
    if rect == [0.; 4] {
        return Some(Melee::Empty);
    }
    // A measured top equal to the bottom is a segment, including melee
    // checks. Do not swap inverted edges or substitute missing coordinates.
    if rect[0] >= rect[1] || rect[2] > rect[3] {
        return None;
    }
    let (kind, label) = if eligibility::splash(call) {
        (MAGIC, "Splash")
    } else {
        (MELEE, "Melee")
    };
    Some(Melee::Bounds(Area { kind, label, rect }))
}

// The explosion is checked on the owner, while the jump animation is
// a separate clip. Its position and lifetime never supply attack bounds.
pub(super) fn magic_jump(call: &Value, d: &Detail) -> bool {
    if call["name"] != "f_MagicExplosionCheckHit"
        || call["tick"] != d.tick
        || call["context"] != d.context
    {
        return false;
    }
    let attacker = &call["args"][0];
    if attacker["status"] != "ok"
        || attacker["object"]
            .as_str()
            .and_then(|s| s.strip_prefix("0x"))
            .and_then(|s| u32::from_str_radix(s, 16).ok())
            .unwrap_or(0) == 0
        || attacker["allocation_cookie"].as_u64().unwrap_or(0) == 0
    {
        return false;
    }
    d.records.iter().any(|fx| {
        if fx["role"] != "magic_jump"
            || fx["event"] != "entity"
            || fx["tick"] != d.tick
            || fx["context"] != d.context
            || fx["inner_frame"] != 1
        {
            return false;
        }
        let owner = &fx["properties"]["owner"];
        owner["status"] == "ok"
            && owner["object"] == attacker["object"]
            && owner["allocation_cookie"] == attacker["allocation_cookie"]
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
// Chaos Unleashed, BossR and Locked Level 1 have matching resolved
// distance checks to Crusades. Vanilla+ shares the vanilla stomp tests.
// The complete method fingerprint still gates each entry individually.
fn verified_distances(name: &str, digest: Option<&str>) -> bool {
    matches!(
        (name, digest),
        (
            "f_MagicExplosionCheckHit",
            Some(
                "13a6bc0a65414b3337c119841580e67896cf8ef2b5badbf30756edd9df513049"
                    | "7cd3e290b009f52f85b746e17f4a1fd44926e186e2ab628d86f7bbf96dba7919"
                    | "119c0129689c39a5d9c5f669ab2c714f0f3b0fef51b4b475d4598003365d2ee7" // Chaos Unleashed
                    | "2e5b1e68fe3d7800b9beb24a37153dee0c56ebcd2214e74f94e745c513a1a6b3" // BossR
                    | "779510b6aed7f95b4ce34e52ccc19762b9c18f4f3e86289fa4f4b56fcff348b0" // Locked Level 1
            )
        ) | (
            "f_StompCheckHit",
            Some(
                "30061e204a5a280e09bba2658a4af6881b32706b83d19143d0951f63b013b473"
                    | "1a36791074e6b699dbe4c6ed54ed56693af7f14f436790567778b1aa72b66cec"
                    | "ef771c2341d1966e63f4a1334df03329f98d55b15628b89b1d13d08e7b6b1eef" // Chaos Unleashed
                    | "be507d3daebb1654e43537dbefc6ecfd90c2c1891c23347ae74c64a4d4448f4d" // BossR
                    | "5af1cf3c509bb2507a9b91ff9e80997c5e95aa61ecf6029b6d377d1198db3f24" // Locked Level 1
                    | "ce60261ee3954e5941c229e2de619cb60c8b5f99ec114294a0b2e9ab385d1861" // Vanilla+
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
#[derive(Clone, Copy, PartialEq, Debug)]
enum Distances {
    Fixed,
    TargetRadius,
    Unverified,
}
impl Distances {
    fn for_check(name: &str, digest: Option<&str>, vanilla: bool) -> Self {
        if name == "f_FireBurnHit"
            && digest == Some("615a4540755da8c4f46864f61484c4ae39e224f2518b973cd2e385807a3e6442")
        {
            Self::TargetRadius
        } else if vanilla || verified_distances(name, digest) {
            Self::Fixed
        } else {
            Self::Unverified
        }
    }
}

// Refracted f_FireBurnHit, offsets 46..133. A known zero or undefined
// selects the script default. A failed read or an older log proves neither.
fn geyser_radius(call: &Value) -> Option<f64> {
    let state = call.get("hit_state")?;
    let z = state.get("target")?.get("geyser_z")?;
    if z.is_null() {
        return (state.get("absent")?.as_u64()? & (1 << 26) != 0).then_some(10.);
    }
    let n = z.as_f64().filter(|n| n.is_finite())?;
    Some(if n == 0. { 10. } else { n })
}
// Only the ground checks have a verified depth radius. The melee edges
// and the projectile's display_y, body offset and h do not establish one.
fn depth_radius(call: &Value, distances: Distances) -> Option<f64> {
    match (call["name"].as_str()?, distances) {
        ("f_ExplosionCheckHit", _) => scalar(&call["hazard"]["range_y"]),
        ("f_MagicExplosionCheckHit", Distances::Fixed) => Some(30.),
        ("f_StompCheckHit", Distances::Fixed) => Some(20.),
        ("f_FireBurnHit", Distances::Fixed) => Some(10.),
        ("f_FireBurnHit", Distances::TargetRadius) => geyser_radius(call),
        _ => None,
    }
}

fn depth_caption(call: &Value, distances: Distances) -> Option<String> {
    match depth_radius(call, distances) {
        Some(r) if r >= 0. => Some(format!("Depth ±{r}")),
        Some(_) => Some(i18n::tr("No valid depth range").into()),
        None if distances == Distances::TargetRadius => Some(i18n::tr("Depth varies by target").into()),
        None => None,
    }
}

fn attack_caption(mut name: String, call: &Value, distances: Distances) -> String {
    if let Some(depth) = depth_caption(call, distances) {
        name.push_str(" · ");
        name.push_str(&depth);
    }
    name
}

pub(super) fn depth_note(call: &Value, baseline: Baseline<'_>) -> String {
    let name = call["name"].as_str().unwrap_or_default();
    if name == "f_MeleeCheckHit" {
        return match melee(call) {
            Some(Melee::Empty) => "Empty melee check · All four recorded edges are zero.",
            Some(Melee::Bounds(_)) => "",
            None => "Unverified melee bounds · Missing or invalid edges.",
        }
        .into();
    }
    let baseline = baseline.for_geometry();
    let digest = baseline
        .rules
        .and_then(|r| r.functions.get(name))
        .map(String::as_str);
    let distances = Distances::for_check(name, digest, baseline.known_gate(name));
    let mut notes: Vec<_> = depth_caption(call, distances).into_iter().collect();
    if let Some(y) = scalar(&call["hazard"]["y"]) {
        notes.push(format!("Ground Y {y}"));
    }
    match (name, distances) {
        ("f_ProjectileHit", _) => notes.push("The band shows projectile height.".into()),
        ("f_FireBurnHit", Distances::TargetRadius) => notes.push("Target geyser_z".into()),
        ("f_ExplosionCheckHit", _) => {
            if depth_radius(call, distances).is_some() { notes.push("Explosion range_y".into()); }
        }
        (_, Distances::Fixed) if depth_radius(call, distances).is_some() => notes.push("Script range".into()),
        _ => {}
    }
    notes.join(" · ")
}

pub(super) fn geometry_note(call: &Value, baseline: Baseline<'_>) -> Option<&'static str> {
    let name = call.get("name")?.as_str()?;
    let digest = baseline.for_geometry().rules?.functions.get(name).map(String::as_str);
    if name == "f_ProjectileHit" && ShotRules::from_digest(digest) == ShotRules::TeamChecked {
        return Some(
            "Team checks use the full band for enemies and the upper half for players. A frame with no shape has no measurable width. Individual target decisions were not recorded.",
        );
    }
    if Distances::for_check(name, digest, false) == Distances::TargetRadius {
        return Some(match geyser_radius(call) {
            None => {
                "This target’s geyser_z was not recorded. A line marks the width when available."
            }
            Some(z) if z < 0. => "A negative geyser_z makes the distance check impossible.",
            Some(_) => {
                "The depth uses the target’s geyser_z, with a default of 10 for zero or undefined. Health, geyser_proof and fire_timer also affect the result."
            }
        });
    }
    None
}

fn areas(
    call: &Value,
    d: &Detail,
    m: Option<&assets::Manifest>,
    scene: Option<&assets::Scene>,
    distances: Distances,
    shot_rules: ShotRules,
) -> Option<Vec<Area>> {
    if call["name"] == "f_MeleeCheckHit" {
        return Some(match melee(call)? {
            Melee::Empty => Vec::new(),
            Melee::Bounds(area) => vec![area],
        });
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
            depth_radius(call, distances)?,
        )],
        "f_MagicExplosionCheckHit" if distances == Distances::Fixed => {
            let label = if magic_jump(call, d) {
                "Magic jump"
            } else {
                "Magic"
            };
            vec![ground(MAGIC, label, 60., depth_radius(call, distances)?)]
        }
        "f_StompCheckHit" if distances == Distances::Fixed => {
            vec![ground(MELEE, "Stomp", 60., depth_radius(call, distances)?)]
        }
        "f_FireBurnHit" if distances != Distances::Unverified => {
            let w = scene.filter(|s| !s.substitute)?.world.as_ref()?;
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
            match depth_radius(call, distances) {
                Some(r) if r > 0. => vec![ground(WORLD_HAZARD, label, wide / 2., r)],
                Some(_) => vec![],
                None => vec![ground(
                    WORLD_HAZARD,
                    if label == "Geyser" {
                        "Geyser · width only"
                    } else {
                        "Fire · width only"
                    },
                    wide / 2.,
                    0.,
                )],
            }
        }
        "f_ProjectileHit" => {
            let m = m?;
            let tree = tree()?;
            if m.fx_frames == 0 || m.fx_frames != usize::from(tree.nodes.first()?.total) {
                return None;
            }
            // A complete sample can contain only clips, for example the
            // blank last frame of a shot. There is no shape to measure.
            // Never reuse a previous frame or claim that the game read zero.
            if tree.nodes.iter().all(|n| n.clip) {
                return Some(Vec::new());
            }
            let hw = width(&tree, |k| m.fx_bounds.get(&k).copied())? / 2.;
            let cy = h["display_y"].as_f64()? + h["body_offset_y"].as_f64()?;
            let hh = scalar(&h["h"])?;
            let magic = flag(&h["magic_type"]) == Some(true);
            let kind = if magic { MAGIC } else { PROJECTILE };
            if hh < 0. || !cy.is_finite() {
                return None;
            }
            if shot_rules == ShotRules::TeamChecked {
                // Spatial bands at call entry (223..685, 1844..2004). A hit
                // may move the shot inside the loop. Never project it ahead.
                // Both labels would have the same top-left anchor.
                return Some(vec![
                    Area {
                        kind,
                        label: "Shot · team checks",
                        rect: [x - hw, x + hw, cy - hh, cy + hh],
                    },
                    Area {
                        kind,
                        label: "",
                        rect: [x - hw, x + hw, cy - hh, cy],
                    },
                ]);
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
                    ShotRules::Unverified | ShotRules::TeamChecked => None,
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
fn bounds_summary(missing: usize, empty_melee: usize, blank_shots: usize) -> String {
    let mut notes = Vec::new();
    if missing > 0 {
        notes.push(if missing == 1 {
            "1 check lacks verified bounds".to_owned()
        } else {
            format!("{missing} checks lack verified bounds")
        });
    }
    if empty_melee > 0 {
        let suffix = if empty_melee == 1 { "" } else { "s" };
        notes.push(format!("{empty_melee} empty melee check{suffix}"));
    }
    if blank_shots > 0 {
        let suffix = if blank_shots == 1 { "" } else { "s" };
        notes.push(format!("{blank_shots} projectile check{suffix} without a shape"));
    }
    notes.join(" · ")
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw(
    p: &egui::Painter,
    view: &impl Fn(f64, f64) -> Pos2,
    d: &Detail,
    info: &Info,
    scene: Option<&assets::Scene>,
    settings: &Settings,
    point: Option<Pos2>,
    rules: castle_telemetry_studio::reference::Baseline<'_>,
) -> Option<u64> {
    let s = &settings.styles;
    let mut hit = None;
    let mut seen = BTreeSet::new();
    let mut missing = 0;
    let mut empty_melee = 0;
    let mut blank_shots = 0;
    let mut count = 0;

    let m = info.assets.as_ref().map(|c| &c.manifest);
    let spatial = rules.for_geometry();
    let shot_rules = ShotRules::from_digest(
        spatial
            .rules
            .and_then(|r| r.functions.get("f_ProjectileHit"))
            .map(String::as_str),
    );
    for call in d.records.iter().filter(|r| {
        session::is_attack_check(r)
    }) {
        count += 1;
        let name = call["name"].as_str().unwrap_or("");
        let vanilla = rules.known_gate(name);
        let digest = spatial
            .rules
            .and_then(|r| r.functions.get(name))
            .map(String::as_str);
        let distances = Distances::for_check(name, digest, spatial.known_gate(name));
        let Some(checks) = areas(call, d, m, scene, distances, shot_rules) else {
            missing += 1;
            continue;
        };
        if checks.is_empty() {
            match name {
                "f_ProjectileHit" => blank_shots += 1,
                "f_MeleeCheckHit" => empty_melee += 1,
                _ => {}
            }
        }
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
            let caption = if !settings.hitbox_labels || !style.label || a.label.is_empty() {
                String::new()
            } else {
                let name = eligibility::label(call, i18n::tr(a.label), vanilla);
                attack_caption(name, call, distances)
            };
            style.quad(p, quad, &caption);
        }
    }
    if !settings.hitbox_labels {
        return hit;
    }
    let msg = if missing + empty_melee + blank_shots > 0 {
        bounds_summary(missing, empty_melee, blank_shots)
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
        if missing == 0 && empty_melee > 0 {
            Color32::from_gray(195)
        } else {
            Color32::from_rgb(253, 193, 98)
        },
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

    fn node(parent: u16, symbol: u16, frame: u16, total: u16, flags: u16, scale: f32) -> String {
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

    #[test]
    fn fire_width_stays_measured_when_the_target_depth_is_unknown() {
        let nodes = node(0, 0, 1, 1, 15, 100.) + &node(1, 432, 0, 0, 2, 100.);
        let d = Detail {
            context: 1,
            tick: 2,
            records: vec![
                json!({"event":"attack_tree","call_id":3,"first":0,"flags":5,"nodes":nodes}),
            ],
            rng: vec![],
            state: None,
            state_phase: String::new(),
        };
        let mut world = artwork::World::default();
        world.clips.insert(4, vec![vec![]]);
        world.shapes.insert(
            432,
            serde_json::from_value(json!({"tag":2,"bounds":[-200,-100,200,100],"data":[]}))
                .unwrap(),
        );
        let scene = assets::Scene {
            world: Some(world),
            ..Default::default()
        };
        let mut c = json!({"name":"f_FireBurnHit","call_id":3,"hazard":{
            "zone_symbol":4,"geyser":{"status":"ok","value":true},
            "x":{"status":"ok","value":41},"y":{"status":"ok","value":12}
        }});
        let fire = |call: &Value, distances| {
            areas(
                call,
                &d,
                None,
                Some(&scene),
                distances,
                ShotRules::Unverified,
            )
        };
        assert!(fire(&c, Distances::Unverified).is_none());
        let partial = fire(&c, Distances::TargetRadius).unwrap()[0];
        assert_eq!(partial.kind, WORLD_HAZARD, "009 geyser must use the hazard style");
        assert_eq!(partial.label, "Geyser · width only");
        assert_eq!(partial.rect, [31., 51., 12., 12.]);
        c["hazard"]["geyser"]["value"] = false.into();
        let flame = fire(&c, Distances::Fixed).unwrap()[0];
        assert_eq!((flame.kind, flame.label), (WORLD_HAZARD, "Fire"), "009 retain fire");
        c["hazard"]["geyser"]["value"] = true.into();
        c["hit_state"] = json!({"target":{"geyser_z":14}});
        assert_eq!(
            fire(&c, Distances::TargetRadius).unwrap()[0].rect,
            [31., 51., -2., 26.]
        );
        assert_eq!(
            fire(&c, Distances::Fixed).unwrap()[0].rect,
            [31., 51., 2., 22.]
        );
        let substitute = assets::Scene { substitute: true, ..scene.clone() };
        assert!(areas(
            &c, &d, None, Some(&substitute), Distances::Fixed, ShotRules::Unverified,
        ).is_none());
        c["hit_state"]["target"]["geyser_z"] = json!(-3);
        assert!(fire(&c, Distances::TargetRadius).unwrap().is_empty());
    }

    #[test]
    fn blank_projectile_frame_is_distinct_from_an_incomplete_capture() {
        let nodes = node(0, 0, 239, 274, 15, -100.) + &node(1, 2430, 35, 35, 3, 100.);
        let mut d = Detail {
            context: 11,
            tick: 3587,
            records: vec![
                json!({"event":"attack_tree","call_id":6868,"first":0,"flags":5,"nodes":nodes}),
            ],
            rng: vec![],
            state: None,
            state_phase: String::new(),
        };
        let c = json!({"name":"f_ProjectileHit","call_id":6868,"hazard":{
            "x":{"status":"ok","value":27.8280563},"y":{"status":"ok","value":500.600769},
            "h":{"status":"ok","value":8},"display_y":500.600769,"body_offset_y":0
        }});
        let m = assets::Manifest {
            fx_frames: 274,
            ..Default::default()
        };
        let shot = |d: &Detail| {
            areas(
                &c,
                d,
                Some(&m),
                None,
                Distances::Unverified,
                ShotRules::TeamChecked,
            )
        };
        assert!(shot(&d).unwrap().is_empty());
        d.records[0]["flags"] = 7.into();
        assert!(shot(&d).is_none());
        d.records.clear();
        assert!(shot(&d).is_none());
    }

    #[test]
    fn arrow_bounds_survive_an_undefined_owner_flag() {
        assert_eq!(ShotRules::from_digest(Some("f3b14b8f35a213b6002e05a5af4a841134fa52b74cec40d00fdbff7fc3fe5922")), ShotRules::Extended);
        // Minimal reproduction of tick 13954: an arrow with one unrotated
        // shape under its flipped root. The other child has no leaves.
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
        let checks = areas(&c, &d, Some(&m), None, Distances::Unverified, shot).unwrap();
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
        let standard = areas(
            &c,
            &d,
            Some(&m),
            None,
            Distances::Fixed,
            ShotRules::Standard,
        )
        .unwrap();
        assert_eq!(standard.len(), 1);
        assert_eq!(standard[0].label, "Shot vs players");
        c["hazard"]["h"]["value"] = 0.into();
        let line = areas(
            &c,
            &d,
            Some(&m),
            None,
            Distances::Fixed,
            ShotRules::Standard,
        )
        .unwrap()[0];
        assert_eq!(line.rect[2], line.rect[3]);
        assert!((line.rect[2] + 513.5421752).abs() < 1e-7);
        let (a, b) = (Pos2::new(10., 20.), Pos2::new(30., 40.));
        assert!(on_segment(a, b, Pos2::new(20., 30.)));
        assert!(!on_segment(a, b, Pos2::new(20., 40.)));
        c["hazard"]["h"] = json!({"status":"missing","type":2147483648_u32});
        assert!(areas(&c, &d, Some(&m), None, Distances::Unverified, shot).is_none());
        c["hazard"]["h"] = json!({"status":"ok","value":2});
        c["hazard"]["noTargetPlayers"] = json!({"status":"ok","value":true});
        assert_eq!(
            areas(&c, &d, Some(&m), None, Distances::Unverified, shot)
                .unwrap()
                .len(),
            1
        );
        c["hazard"]["friendly"]["value"] = true.into();
        assert_eq!(
            areas(&c, &d, Some(&m), None, Distances::Unverified, shot)
                .unwrap()
                .len(),
            2
        );
        c["hazard"]["friendly"]["value"] = false.into();
        c["hazard"]["noTargetPlayers"] = json!({"status":"ok","type":2147483648_u32});
        assert_eq!(
            areas(&c, &d, Some(&m), None, Distances::Unverified, shot).unwrap()[1].label,
            "Shot vs players"
        );
        for status in ["fault", "unsupported"] {
            c["hazard"]["human"]["status"] = status.into();
            assert!(areas(&c, &d, Some(&m), None, Distances::Unverified, shot).is_none());
        }
        let team = ShotRules::from_digest(Some(
            "f4f2c3e9f3775a7c941714ce24f75f3795b279c88abc861b5f50da197bc71d90",
        ));
        for human in [
            json!({"status":"unsupported"}),
            json!({"status":"ok","value":true}),
            json!({"status":"ok","value":false}),
        ] {
            c["hazard"]["human"] = human;
            let bands = areas(&c, &d, Some(&m), None, Distances::Unverified, team).unwrap();
            assert_eq!(bands.len(), 2);
            assert_eq!(bands[0].rect, checks[0].rect);
            assert_eq!(bands[1].rect, checks[1].rect);
        }
        c["hazard"]["human"]["status"] = "missing".into();
        d.records[0]["flags"] = 7.into();
        assert!(areas(&c, &d, Some(&m), None, Distances::Unverified, shot).is_none());
        d.records[0]["flags"] = 5.into();
        m.fx_bounds.clear();
        assert!(areas(&c, &d, Some(&m), None, Distances::Unverified, shot).is_none());
    }
    #[test]
    fn geyser_depth_requires_a_measured_or_explicitly_absent_target_field() {
        let digest = Some("615a4540755da8c4f46864f61484c4ae39e224f2518b973cd2e385807a3e6442");
        assert_eq!(
            Distances::for_check("f_FireBurnHit", digest, false),
            Distances::TargetRadius
        );
        assert_eq!(
            Distances::for_check("f_StompCheckHit", digest, false),
            Distances::Unverified
        );
        assert_eq!(
            Distances::for_check("f_FireBurnHit", None, false),
            Distances::Unverified
        );
        let mut call = json!({"hit_state":{"target":{},"absent":(1_u64<<26)}});
        assert_eq!(geyser_radius(&call), None);
        call["hit_state"]["target"]["geyser_z"] = Value::Null;
        assert_eq!(geyser_radius(&call), Some(10.));
        call["hit_state"]["absent"] = 0.into();
        assert_eq!(geyser_radius(&call), None);
        for (measured, expected) in [(0., 10.), (12.25, 12.25), (-1., -1.)] {
            call["hit_state"]["target"]["geyser_z"] = json!(measured);
            assert_eq!(geyser_radius(&call), Some(expected));
        }
    }

    #[test]
    #[ignore = "requires the private Refracted artwork recording in CT_REFRACTED_SESSION"]
    fn refracted_attack_geometry() {
        let path = std::env::var_os("CT_REFRACTED_SESSION").unwrap();
        let mut session = Session::open(std::path::Path::new(&path), |_| {}).unwrap();
        let info = session.info.clone();
        let baseline = info.references.resolve(Default::default());
        let rules = baseline.rules.unwrap();
        let shot =
            ShotRules::from_digest(rules.functions.get("f_ProjectileHit").map(String::as_str));
        let manifest = &info.assets.as_ref().unwrap().manifest;
        let mut counts = BTreeMap::<String, [usize; 5]>::new();
        eprintln!(
            "{} · projectile {:?}, fire {:?}",
            baseline.label(),
            rules.functions.get("f_ProjectileHit"),
            rules.functions.get("f_FireBurnHit")
        );
        for (index, tick) in info.ticks.iter().enumerate() {
            if tick.context != 11 {
                continue;
            }
            let scene = manifest.scenes.iter().find(|s| s.name == tick.scene());
            let d = session.detail(index).unwrap();
            for call in d.records.iter().filter(|r| {
                r["event"] == "call_enter"
                    && (r["name"] == "f_MeleeCheckHit" || r.get("hazard").is_some())
            }) {
                let name = call["name"].as_str().unwrap();
                let distances = Distances::for_check(
                    name,
                    rules.functions.get(name).map(String::as_str),
                    baseline.known_gate(name),
                );
                let result = areas(call, &d, Some(manifest), scene, distances, shot);
                let count = counts.entry(name.to_owned()).or_default();
                count[0] += 1;
                match result {
                    None => {
                        if count[3] == 0 {
                            eprintln!("No bounds for {name} at {} / {}", tick.scene(), tick.tick);
                        }
                        count[3] += 1
                    }
                    Some(v) if v.is_empty() => {
                        assert_eq!(name, "f_ProjectileHit");
                        assert!(matches!(tick.tick, 3587 | 3593));
                        count[4] += 1;
                    }
                    Some(v) if v.iter().any(|a| a.label.ends_with("width only")) => count[2] += 1,
                    Some(v) => {
                        count[1] += 1;
                        if name == "f_ProjectileHit" {
                            assert_eq!(v.len(), 2);
                        }
                    }
                }
            }
        }
        eprintln!("checks [total, full, width only, missing, blank] {counts:?}");
        assert_eq!(counts["f_MeleeCheckHit"], [434, 434, 0, 0, 0]);
        assert_eq!(counts["f_ProjectileHit"], [998, 996, 0, 0, 2]);
        assert_eq!(counts["f_FireBurnHit"], [2845, 0, 2845, 0, 0]);
    }

    fn combat_tick() -> Detail {
        Detail {
            context: 1,
            tick: 17,
            records: vec![],
            rng: vec![],
            state: None,
            state_phase: String::new(),
        }
    }

    #[test]
    fn jump_requires_a_matching_recorded_takeoff_and_keeps_the_call_centre() {
        let mut d = combat_tick();
        let mut call = json!({
            "event":"call_enter","name":"f_MagicExplosionCheckHit","context":1,"tick":17,
            "args":[{"status":"ok","uid":4,"object":"0x00000001","allocation_cookie":2}],
            "hazard":{"x":{"status":"ok","value":66},"y":{"status":"ok","value":22}}
        });
        let fx = json!({
            "event":"entity","role":"magic_jump","context":1,"tick":17,"inner_frame":1,
            "properties":{"x":{"status":"ok","value":81},
                "owner":{"status":"ok","uid":0,"object":"0x00000001","allocation_cookie":2}}
        });
        let area = |c: &Value, d: &Detail, distances| {
            areas(c, d, None, None, distances, ShotRules::Unverified)
        };
        assert_eq!(area(&call, &d, Distances::Fixed).unwrap()[0].label, "Magic");
        d.records.push(fx.clone());
        assert!(area(&call, &d, Distances::Unverified).is_none());
        let jump = area(&call, &d, Distances::Fixed).unwrap()[0];
        assert_eq!((jump.kind, jump.label), (MAGIC, "Magic jump"));
        assert_eq!(jump.rect, [6., 126., -8., 52.]);
        for (key, other) in [("tick", 18), ("context", 2), ("inner_frame", 2)] {
            d.records[0][key] = other.into();
            assert!(!magic_jump(&call, &d));
            d.records[0] = fx.clone();
        }
        for (key, other) in [
            ("allocation_cookie", json!(3)),
            ("object", json!("0x00000002")),
            ("status", json!("missing")),
        ] {
            d.records[0]["properties"]["owner"][key] = other;
            assert!(!magic_jump(&call, &d));
            d.records[0] = fx.clone();
        }
        d.records[0]["properties"]["owner"]["allocation_cookie"] = 0.into();
        call["args"][0]["allocation_cookie"] = 0.into();
        assert!(!magic_jump(&call, &d));
    }

    #[test]
    fn chaos_unleashed_jump_and_stomp_use_only_their_own_verified_distances() {
        let jump = Some("119c0129689c39a5d9c5f669ab2c714f0f3b0fef51b4b475d4598003365d2ee7");
        let stomp = Some("ef771c2341d1966e63f4a1334df03329f98d55b15628b89b1d13d08e7b6b1eef");
        for (name, known, other, y) in [
            ("f_MagicExplosionCheckHit", jump, stomp, 30.),
            ("f_StompCheckHit", stomp, jump, 20.),
        ] {
            let call = serde_json::json!({"name":name});
            assert_eq!(depth_radius(&call, Distances::for_check(name, known, false)), Some(y));
            assert_eq!(depth_radius(&call, Distances::for_check(name, other, false)), None);
        }
    }

    #[test]
    fn script_bands_require_known_main_but_explicit_ranges_do_not() {
        let magic = Some("13a6bc0a65414b3337c119841580e67896cf8ef2b5badbf30756edd9df513049");
        assert!(verified_distances("f_MagicExplosionCheckHit", magic));
        assert!(!verified_distances("f_StompCheckHit", magic));
        assert!(!verified_distances("f_MagicExplosionCheckHit", None));
        let d = combat_tick();
        let mut c = serde_json::json!({"name":"f_MagicExplosionCheckHit","hazard":{"x":{"status":"ok","value":66},"y":{"status":"ok","value":22},"range_x":{"status":"ok","value":23},"range_y":{"status":"ok","value":19}}});
        assert!(
            areas(
                &c,
                &d,
                None,
                None,
                Distances::Unverified,
                ShotRules::Unverified
            )
            .is_none()
        );
        assert_eq!(
            areas(&c, &d, None, None, Distances::Fixed, ShotRules::Unverified).unwrap()[0].rect,
            [6., 126., -8., 52.]
        );
        c["name"] = "f_ExplosionCheckHit".into();
        assert_eq!(
            areas(
                &c,
                &d,
                None,
                None,
                Distances::Unverified,
                ShotRules::Unverified
            )
            .unwrap()[0]
                .rect,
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
        let Some(Melee::Bounds(line)) = melee(&call) else {
            panic!("Expected the recorded line");
        };
        assert_eq!(line.rect, [17753.0449, 17887.1582, -825.75, -825.75]);
        call["args"][7]["value"] = (-826.).into();
        assert!(melee(&call).is_none());
        for i in 6..10 {
            call["args"][i] = json!({"status":"ok","type":16,"raw_bits":"0xffc00000","value":null});
        }
        assert!(melee(&call).is_none());
    }
    #[test]
    fn depth_uses_only_the_ground_check_and_verified_rules() {
        let mut c = json!({"name":"f_ExplosionCheckHit","hazard":{
            "range_y":{"status":"ok","value":12.5},"y":{"status":"ok","value":-45},
            "h":{"status":"ok","value":40},"display_y":-91,"body_offset_y":-20
        }});
        assert_eq!(
            depth_note(&c, Baseline::default()),
            "Depth ±12.5 · Ground Y -45 · Explosion range_y"
        );
        c["hazard"]["range_y"]["status"] = "missing".into();
        assert_eq!(depth_caption(&c, Distances::Fixed), None);
        assert_eq!(depth_note(&c, Baseline::default()), "Ground Y -45");
        c["name"] = "f_StompCheckHit".into();
        assert_eq!(depth_caption(&c, Distances::Unverified), None);
        assert_eq!(depth_caption(&c, Distances::Fixed).as_deref(), Some("Depth ±20"));
        c["name"] = "f_MagicExplosionCheckHit".into();
        assert_eq!(depth_caption(&c, Distances::Fixed).as_deref(), Some("Depth ±30"));
        c["name"] = "f_FireBurnHit".into();
        assert_eq!(
            depth_caption(&c, Distances::TargetRadius).as_deref(),
            Some("Depth varies by target")
        );
        c["hit_state"] = json!({"target":{"geyser_z":14}});
        assert_eq!(depth_caption(&c, Distances::TargetRadius).as_deref(), Some("Depth ±14"));
        assert_eq!(depth_caption(&c, Distances::Fixed).as_deref(), Some("Depth ±10"));
        c["name"] = "f_ProjectileHit".into();
        assert_eq!(
            depth_note(&c, Baseline::default()),
            "Ground Y -45 · The band shows projectile height."
        );
    }

    #[test]
    fn hitbox_names_keep_verified_depth_without_dangling_separators() {
        let c = json!({"name":"f_StompCheckHit"});
        assert_eq!(attack_caption("Stomp".into(), &c, Distances::Unverified), "Stomp");
        assert_eq!(attack_caption("Stomp".into(), &c, Distances::Fixed), "Stomp · Depth ±20");
        assert!(depth_note(&c, Baseline::default()).is_empty());
        let shot = json!({"name":"f_ProjectileHit"});
        assert_eq!(attack_caption("Projectile".into(), &shot, Distances::Fixed), "Projectile");
        assert_eq!(depth_note(&shot, Baseline::default()), "The band shows projectile height.");
    }

    #[test]
    fn empty_melee_requires_four_measured_zeroes_and_does_not_draw() {
        let d = combat_tick();
        let mut call = json!({"name":"f_MeleeCheckHit","args":[{}, {}, {}, {}, {}, {},
            {"status":"ok","value":0},{"status":"ok","value":0},
            {"status":"ok","value":0},{"status":"ok","value":0}]});
        let checks = |c: &Value| {
            areas(c, &d, None, None, Distances::Unverified, ShotRules::Unverified)
        };
        assert!(checks(&call).unwrap().is_empty());
        assert!(depth_note(&call, Baseline::default()).starts_with("Empty melee check"));
        assert_eq!(bounds_summary(0, 1, 0), "1 empty melee check");
        assert_eq!(
            bounds_summary(1, 2, 1),
            "1 check lacks verified bounds · 2 empty melee checks · 1 projectile check without a shape"
        );
        call["args"][6]["status"] = "missing".into();
        assert!(checks(&call).is_none());
        assert!(depth_note(&call, Baseline::default()).starts_with("Unverified melee bounds"));
        call["args"][6]["status"] = "ok".into();
        call["args"][7]["value"] = 2.into();
        assert!(checks(&call).is_none());
    }

    #[test]
    fn hiding_hitbox_labels_preserves_fills_outlines_and_picking() {
        let ctx = egui::Context::default();
        let d = Detail {
            context: 1,
            tick: 1,
            records: vec![json!({
                "event":"call_enter", "name":"f_MeleeCheckHit", "call_id":7,
                "args":[{}, {}, {}, {}, {}, {}, {"status":"ok","value":20},
                    {"status":"ok","value":70}, {"status":"ok","value":30},
                    {"status":"ok","value":110}]
            })],
            rng: vec![],
            state: None,
            state_phase: String::new(),
        };
        let mut settings = Settings::default();
        for show in [true, false, true] {
            settings.hitbox_labels = show;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let hit = draw(
                    ui.painter(),
                    &|x, y| Pos2::new(x as f32, y as f32),
                    &d,
                    &Info::default(),
                    None,
                    &settings,
                    Some(Pos2::new(50., 50.)),
                    Baseline::default(),
                );
                assert_eq!(hit, Some(7));
            });
            out.textures_delta.clear();
            let shapes = || out.shapes.iter().map(|s| &s.shape);
            assert_eq!(shapes().any(|s| matches!(s, egui::Shape::Text(_))), show);
            assert!(shapes().any(|s| matches!(s, egui::Shape::Path(p) if p.points.len() == 4)));
            assert_eq!(shapes().filter(|s| matches!(s, egui::Shape::LineSegment { .. })).count(), 4);
        }
    }

    #[test]
    fn dispatch_arguments_are_the_melee_rectangle() {
        let mut r = serde_json::json!({"name":"f_MeleeCheckHit","args":[{}, {}, {}, {}, {}, {},{"status":"ok","value":-40},{"status":"ok","value":12},{"status":"ok","value":45},{"status":"ok","value":87}]});
        let Some(Melee::Bounds(plain)) = melee(&r) else {
            panic!("Expected melee bounds");
        };
        assert_eq!(plain.rect, [45., 87., -40., 12.]);
        assert_eq!((plain.kind, plain.label), (MELEE, "Melee"));
        r["hit_state"] = json!({"attacker":{"splashattack":1,"punch_num":null}});
        let Some(Melee::Bounds(splash)) = melee(&r) else {
            panic!("Expected splash bounds");
        };
        assert_eq!((splash.kind, splash.label), (MAGIC, "Splash"));
        assert_eq!(splash.rect, plain.rect);
        assert_eq!(depth_caption(&r, Distances::Fixed), None);
        assert!(depth_note(&r, Baseline::default()).is_empty());
        r["args"][7]["status"] = "missing".into();
        assert!(melee(&r).is_none());
    }
}
