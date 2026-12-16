//! Origin of a defender at a recorded check. The marker is deliberately
//! constant screen size. It represents a point, never a hit radius.
use super::*;

fn origin(check: &Value, records: &[Value]) -> Option<(f64, f64, bool)> {
    if check["event"] != "call_enter" || check["name"] == "f_ProjectileHit"
        || (check["name"] != "f_MeleeCheckHit" && check.get("hazard").is_none())
    { return None; }
    let target = &check["hit_state"]["target"];
    if target.get("x").is_some() || target.get("y").is_some() {
        let x = target["x"].as_f64()?;
        let y = target["y"].as_f64()?;
        return (x.abs() <= 1e9 && y.abs() <= 1e9).then_some((x, y, true));
    }
    // Older recordings only have the entity sampled on this tick. Require
    // a unique UID and reject conflicting handles. Don't combine two samples.
    let arg = &check["args"][1];
    let uid = arg["uid"].as_u64().filter(|id| *id > 0)?;
    let mut candidates = records.iter().filter(|r| r["event"] == "entity" && r["uid"] == uid);
    let record = candidates.next()?;
    if candidates.next().is_some() || ["object", "allocation_cookie"].iter().any(|&k|
        arg.get(k).is_some() && record.get(k).is_some() && arg[k] != record[k])
    { return None; }
    let (x, y) = session::display_position(record)?;
    (x.abs() <= 1e9 && y.abs() <= 1e9).then_some((x, y, false))
}

pub(super) fn draw(
    p: &egui::Painter,
    view: &impl Fn(f64, f64) -> Pos2,
    records: &[Value],
    pointer: Option<Pos2>,
) -> Option<u64> {
    let mut marked = BTreeSet::new();
    let mut selected = None;
    for check in records {
        let Some((x, y, exact)) = origin(check, records) else { continue };
        if !marked.insert((x.to_bits(), y.to_bits(), exact)) { continue; }
        let pos = view(x, y);
        if !p.clip_rect().contains(pos) { continue; }
        let (color, caption) = if exact {
            (Color32::from_rgb(100, 255, 218), "Target · at check")
        } else {
            (Color32::from_rgb(255, 215, 112), "Target · tick sample")
        };
        for stroke in [Stroke::new(4., Color32::BLACK), Stroke::new(2., color)] {
            for axis in [Vec2::X, Vec2::Y] {
                p.line_segment([pos - axis * 6., pos + axis * 6.], stroke);
            }
        }
        let anchor = pos + Vec2::new(8., 5.);
        let font = FontId::proportional(11.);
        let bg = p.layout_no_wrap(caption.to_owned(), font.clone(), color);
        p.rect_filled(Rect::from_min_size(anchor, bg.size()).expand(2.), 2., Color32::from_black_alpha(210));
        p.galley(anchor, bg, color);
        if pointer.is_some_and(|point| point.distance(pos) <= 9.) {
            selected = check["call_id"].as_u64();
        }
    }
    selected
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn exact_points_and_legacy_samples_are_distinct_and_never_invent_bounds() {
        let mut check = json!({"event":"call_enter","name":"f_MeleeCheckHit","args":[{},{"uid":7}]});
        let actor = json!({"event":"entity","uid":7,"role":"player","properties":{
            "x":{"status":"ok","value":10},"y":{"status":"ok","value":22}}});
        assert_eq!(origin(&check, std::slice::from_ref(&actor)), Some((10.,22.,false)));
        assert_eq!(origin(&check, &[actor.clone(), actor.clone()]), None);
        check["hit_state"] = json!({"target":{"x":11,"y":null}});
        assert_eq!(origin(&check, &[actor]), None);
        check["hit_state"]["target"]["y"] = json!(-12);
        assert_eq!(origin(&check, &[]), Some((11.,-12.,true)));
        check["name"] = json!("f_ProjectileHit");
        assert_eq!(origin(&check, &[]), None);
    }
}
