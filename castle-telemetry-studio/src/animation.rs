//! Time-independent playback. A frame is selected by the tick being inspected.
//! An unrecorded playhead cannot advance from elapsed time.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Animation {
    pub total: u16,
    pub poses: BTreeMap<u16, Pose>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pose {
    /// Non-default palette for a measured popup, keyed by context and FX life.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub popup_palette: BTreeMap<String, u16>,
    pub label: String,
    /// Zero means the complete root display list is rendered in actor space.
    pub body_total: u16,
    /// Zero uses the logged body playhead. Nonzero uses the unnamed clip's duration.
    pub period: u16,
    pub tiles: BTreeMap<u64, Tile>,
    /// Selector step to length of an independently playing child. Present
    /// only for complete cycles verified to have no frame scripts.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub cycles: BTreeMap<u16, u16>,
    /// Optional viewer art for a legacy trajectory ending at ground level.
    /// These frames never enter the capture's gameplay or RNG streams.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bursts: BTreeMap<u16, Vec<Tile>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub left_buttons: BTreeMap<u16, Tile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<Rotation>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub layers: BTreeMap<u16, Vec<Layer>>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rotation {
    pub reflected: bool,
    pub property: String,
    pub pivot: [f32; 2],
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    pub name: String,
    pub origin: [f32; 2],
    pub total: u16,
    pub reflected: bool,
    pub images: BTreeMap<u16, Tile>,
}
impl Layer {
    pub fn select(&self, v: &Value) -> Option<(&Tile, [f32; 2])> {
        let fallback = self.images.get(&0)?;
        if self.name.is_empty() {
            return Some((fallback, [0., 0.]));
        }
        let direction = if self.reflected { -1. } else { 1. };
        let part = &v["body_parts"][&self.name];
        let (image, x, y) = {
            let p = part
                .as_array()
                .filter(|p| p.len() == 4 && p[3].as_u64() == Some(self.total.into()))?;
            let step = u16::try_from(p[2].as_u64()?).ok()?;
            (self.images.get(&step)?, p[0].as_f64()?, p[1].as_f64()?)
        };
        if !x.is_finite() || !y.is_finite() || x.abs() > 10000. || y.abs() > 10000. {
            return None;
        }
        Some((
            image,
            [
                direction * (x as f32 - self.origin[0]),
                y as f32 - self.origin[1],
            ],
        ))
    }
}
impl<'a> Selected<'a> {
    pub fn layers(self, v: &Value) -> Option<Vec<(&'a Tile, [f32; 2])>> {
        let frame = u16::try_from(v["body_frame"].as_u64()?).ok()?;
        self.pose
            .layers
            .get(&frame)?
            .iter()
            .map(|l| l.select(v))
            .collect()
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tile {
    pub sheet: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub blank: bool,
    /// Top left and bottom right, normalized in the sprite sheet.
    pub uv: [f32; 4],
    /// Local game coordinates relative to the actual registration point.
    pub bounds: [f32; 4],
}
#[derive(Debug, Clone, Copy)]
pub struct Selected<'a> {
    pub pose: &'a Pose,
    pub index: u16,
    pub estimated: bool,
    pub cycle: u16,
    pub tile: &'a Tile,
}
// Four 16-bit fields, low to high. A missing child is zero so legacy
// keys remain exactly the one-based body (or unnamed child) frame.
pub(crate) fn tile_key(step: u16, inner: u16, total: u16, laser: u16) -> u64 {
    u64::from(step) | (u64::from(inner) << 16) | (u64::from(total) << 32) | (u64::from(laser) << 48)
}
// A measured f_ShowVal custom-colour request does not itself describe
// the live transform. Keep its blanks separate from normal red artwork.
pub(crate) const CUSTOM_POPUP: u16 = 3;
pub(crate) fn popup_code(n: i64, crit: bool, palette: u16) -> Option<u16> {
    let amount = n.unsigned_abs();
    if amount > 999 || palette > CUSTOM_POPUP {
        return None;
    }
    Some(1 + amount as u16 + 1000 * u16::from(crit) + 2000 * palette)
}
pub fn is_popup(v: &Value) -> bool {
    v["fx_label"].as_str().is_some_and(popup_label) || v.get("display_number").is_some()
}
pub(crate) fn popup_label(label: &str) -> bool {
    matches!(label, "damage_val" | "damage_val_big" | "beefycount")
}
// Older tiles contained the whole authored wrapper. A separate selector
// marks tiles restricted to the numeral layers, as distinct from a child
// clock or an atlas with an unobserved CRIT banner painted into the image.
pub(crate) fn popup_key(step: u16, code: u16) -> u64 {
    tile_key(step, code, if code > 6000 { 8000 } else { 6000 }, 0xfff3)
}

fn legacy_digits(
    world: &crate::artwork::World,
    total: u16,
    root: u16,
    duration: u16,
    step: u16,
) -> Option<()> {
    // The original baker only removed a nine-frame, unnamed sibling of
    // the digit container. A named or longer sibling is unsafe even when
    // the amount, body index and crit flag match the old tile key.
    if world.stage.len() != usize::from(total) {
        return None;
    }
    let [parent] = world
        .stage
        .get(usize::from(root.checked_sub(1)?))?
        .as_slice()
    else {
        return None;
    };
    let pages = world.clips.get(&parent.id)?;
    if parent.name != "body" || pages.len() != usize::from(duration) {
        return None;
    }
    let [wrapper] = pages.get(usize::from(step.checked_sub(1)?))?.as_slice() else {
        return None;
    };
    let [page] = world.clips.get(&wrapper.id)?.as_slice() else {
        return None;
    };
    if wrapper.name != "body" || page.len() != 2 {
        return None;
    }
    let banner = page.iter().find(|p| p.name.is_empty())?;
    if world.clips.get(&banner.id)?.len() != 9 {
        return None;
    }
    let body = page.iter().find(|p| p.name == "body")?;
    let [digits] = world.clips.get(&body.id)?.as_slice() else {
        return None;
    };
    (digits.len() == 3
        && ["one", "ten", "hundred"].iter().all(|name| {
            digits
                .iter()
                .any(|p| p.name == *name && world.frames(p.id) == 11)
        }))
    .then_some(())
}
impl Animation {
    pub fn select(&self, record: &Value, _age: u64) -> Option<Selected<'_>> {
        self.select_with_effects(record, None)
    }
    pub fn select_with_effects(
        &self,
        record: &Value,
        effects: Option<&crate::artwork::World>,
    ) -> Option<Selected<'_>> {
        let number = |s: &str| u16::try_from(record[s].as_u64()?).ok();
        if number("frames")? != self.total {
            return None;
        }
        let pose = self.poses.get(&number("frame")?)?;
        let effect = record["role"]
            .as_str()
            .is_some_and(crate::session::is_effect);
        if effect
            && record["fx_label"].as_str().is_some_and(|s| {
                !pose.label.is_empty()
                    && s != pose.label
                    && !(pose.period == 1 && pose.label.strip_suffix(" (root only)") == Some(s))
            })
        {
            return None;
        }
        let index = if pose.period != 0 {
            if !record["body_frame"].is_null() {
                return None;
            }
            if !record["child_frame"].is_null() || !record["child_frames"].is_null() {
                if number("child_frames")? != pose.period {
                    return None;
                }
                number("child_frame")?
            } else {
                if pose.period != 1 {
                    return None;
                }
                1
            }
        } else {
            if number("body_frames")? != pose.body_total {
                return None;
            }
            number("body_frame")?
        };
        let mut key = u64::from(index);
        let estimated = false;
        let mut display = index;
        let mut cycle = pose.period;
        if pose.label == "burried"
            && pose.period == 41
            && record["role"] == "player"
            && (30..=37).contains(&index)
        {
            let phase = number("prompt_frame")
                .filter(|i| (1..=9).contains(i) && number("prompt_frames") == Some(9));
            if let Some(step) = phase
                && pose.tiles.contains_key(&tile_key(index, step, 9, 0))
            {
                key = tile_key(index, step, 9, 0);
                cycle = 9;
                display = step;
            }
        }
        if pose.body_total > 0 {
            let inner = number("inner_frame").unwrap_or(0);
            let total = number("inner_frames").unwrap_or(0);
            let laser = if pose.label == "tornado" {
                number("spin_frame").unwrap_or(0)
            } else {
                number("laser_frame").unwrap_or(0)
            };
            if inner != 0 || laser != 0 {
                let exact = tile_key(index, inner, total, laser);
                if pose.tiles.contains_key(&exact) {
                    key = exact;
                    if inner > 0 && record["role"] == "projectile" {
                        cycle = total;
                        display = inner;
                    }
                } else if pose.label == "tornado"
                    && pose.tiles.contains_key(&tile_key(index, inner, total, 0))
                {
                    key = tile_key(index, inner, total, 0);
                }
            } else if pose.cycles.contains_key(&index) {
                return None;
            }
        }
        if effect && (is_popup(record) || popup_label(&pose.label)) {
            let id = format!(
                "{}/{}",
                record["context"].as_u64()?,
                record["uid"].as_u64()?
            );
            let palette = pose.popup_palette.get(&id).copied().unwrap_or(0);
            let code = popup_code(
                record["display_number"].as_i64()?,
                record["display_critical"].as_bool()?,
                palette,
            )?;
            key = popup_key(index, code);
            // Preserve the authored blank on a stationary terminal frame.
            // Otherwise the recorded display tree or a numeric readout
            // supplies the display, never a colour guessed from the value.
            if palette == CUSTOM_POPUP && !pose.tiles.get(&key)?.blank {
                return None;
            }
            if !pose.tiles.contains_key(&key) {
                let old = tile_key(index, code, 6000, 0);
                if !pose.tiles.get(&old)?.blank {
                    if record["display_critical"] == true {
                        return None;
                    }
                    legacy_digits(
                        effects?,
                        self.total,
                        number("frame")?,
                        pose.body_total,
                        index,
                    )?;
                }
                key = old;
            }
        }
        if pose.period == 5 && pose.label == "swordlock" {
            if number("inner_frames") != Some(2) || number("child_frames") != Some(5) {
                return None;
            }
            let inner = number("inner_frame")?;
            if !(1..=2).contains(&inner) {
                return None;
            }
            key = tile_key(index, inner, 2, 0);
        }
        if key == u64::from(index) && pose.body_total > 0 {
            for (selector, field) in [(0xfff1u16, "face_hit1"), (0xfff2, "face_hit2")] {
                let Some(i) = record["properties"][field]["value"]
                    .as_f64()
                    .filter(|n| n.fract() == 0. && (1.0..=64.0).contains(n))
                else {
                    continue;
                };
                let range =
                    (u64::from(selector) << 48)..=((u64::from(selector) << 48) | 0xffff_ffff_ffff);
                if let Some((&k, _)) = pose
                    .tiles
                    .range(range)
                    .find(|(k, _)| **k as u16 == index && (**k >> 16) as u16 == i as u16)
                {
                    key = k;
                    break;
                }
            }
        }
        Some(Selected {
            pose,
            index: display,
            tile: if record["facing"] == "left" && key == u64::from(index) {
                pose.left_buttons
                    .get(&index)
                    .or_else(|| pose.tiles.get(&key))?
            } else {
                pose.tiles.get(&key)?
            },
            estimated,
            cycle,
        })
    }
}
pub(crate) fn validate(list: &[Animation], ids: &BTreeSet<&String>) -> Result<()> {
    for animation in list {
        ensure!(
            animation.total > 0 && !animation.poses.is_empty(),
            "Empty animation set"
        );
        for (root, pose) in &animation.poses {
            ensure!(
                (1..=animation.total).contains(root)
                    && pose.label.len() <= 128
                    && (pose.period == 0) != (pose.body_total == 0)
                    && !pose.tiles.is_empty(),
                "Invalid animation timeline"
            );
            if let Some(binding) = &pose.rotation {
                ensure!(
                    pose.period == 1
                        && !binding.property.is_empty()
                        && binding.property.len() <= 64
                        && binding
                            .property
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || c == b'_')
                        && binding
                            .pivot
                            .iter()
                            .all(|v| v.is_finite() && v.abs() <= 10000.),
                    "Invalid sprite rotation"
                );
            }
            ensure!(
                pose.cycles.len() <= pose.tiles.len(),
                "Invalid nested cycle table"
            );
            for (&step, &n) in &pose.cycles {
                ensure!(
                    step > 0
                        && step <= pose.body_total
                        && n >= 2
                        && pose.tiles.contains_key(&u64::from(step))
                        && (1..=n).all(|i| pose.tiles.contains_key(&tile_key(step, i, n, 0))),
                    "Incomplete nested cycle"
                );
            }
            for (step, layers) in &pose.layers {
                ensure!(
                    pose.tiles.contains_key(&u64::from(*step)) && !layers.is_empty(),
                    "Invalid layer group"
                );
                for l in layers {
                    ensure!(
                        l.name.len() <= 64
                            && l.images.contains_key(&0)
                            && l.images.keys().all(|k| *k <= l.total)
                            && l.origin.iter().all(|v| v.is_finite() && v.abs() <= 10000.),
                        "Invalid body part"
                    );
                }
            }
            let layers = pose.layers.iter().flat_map(|(step, ls)| {
                ls.iter()
                    .flat_map(move |l| l.images.values().map(move |t| (u64::from(*step), t)))
            });
            ensure!(
                pose.bursts
                    .iter()
                    .all(|(&step, tiles)| pose.cycles.contains_key(&step)
                        && (1..=32).contains(&tiles.len())),
                "Invalid burst preview"
            );
            let bursts = pose
                .bursts
                .iter()
                .flat_map(|(&step, tiles)| tiles.iter().map(move |tile| (u64::from(step), tile)));
            for (frame, tile) in pose
                .tiles
                .iter()
                .map(|(&k, t)| (k, t))
                .chain(layers)
                .chain(bursts)
                .chain(
                    pose.left_buttons
                        .iter()
                        .map(|(&step, t)| (u64::from(step), t)),
                )
            {
                let [l, t, r, b] = tile.uv;
                let [x, y, u, v] = tile.bounds;
                ensure!(
                    (1..=pose.period.max(pose.body_total)).contains(&(frame as u16))
                        && (pose.body_total > 0
                            || frame <= u64::from(u16::MAX)
                            || (pose.label == "swordlock" && pose.period == 5 && frame >> 32 == 2)
                            || (pose.label == "burried"
                                && pose.period == 41
                                && (30..=37).contains(&(frame as u16))
                                && frame >> 32 == 9))
                        && {
                            let inner = (frame >> 16) as u16;
                            let total = (frame >> 32) as u16;
                            inner <= total && (inner == 0) == (total == 0)
                        }
                        && ids.contains(&tile.sheet)
                        && l >= 0.
                        && t >= 0.
                        && r <= 1.
                        && b <= 1.
                        && r > l
                        && b > t
                        && tile
                            .bounds
                            .iter()
                            .all(|n| n.is_finite() && n.abs() <= 10000.)
                        && u > x
                        && v > y
                        && u - x <= 10000.
                        && v - y <= 10000.,
                    "Invalid animation tile"
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn tile() -> Tile {
        Tile {
            sheet: "sheet".into(),
            blank: false,
            uv: [0., 0., 1., 1.],
            bounds: [-20., -80., 35., 4.],
        }
    }
    #[test]
    fn root_effect_annotation_does_not_hide_an_exact_match() {
        let p = Pose {
            label: "smokefade (root only)".into(),
            period: 1,
            tiles: BTreeMap::from([(1, tile())]),
            ..Default::default()
        };
        let f = Animation {
            total: 227,
            poses: BTreeMap::from([(13, p)]),
        };
        let mut e = json!({"role":"fx","frames":227,"frame":13,"fx_label":"smokefade"});
        assert!(f.select(&e, 0).is_some());
        e["fx_label"] = "different".into();
        assert!(f.select(&e, 0).is_none());
    }
    #[test]
    fn popup_selector_rejects_legacy_banners_and_requires_measured_values() {
        use crate::artwork::World;
        let place = |id, name: &str| {
            json!({
                "id":id,"name":name,"depth":1,"mask":0,
                "transform":[1,0,0,1,0,0],"tint":{"multiplier":[1,1,1,1],"offset":[0,0,0,0]}
            })
        };
        let mut world: World = serde_json::from_value(json!({
            "stage":[[place(11, "body")]],"items":[],"shapes":{}, "omitted":0, "rect":[0,0,10,10],
            "clips":{
                "11":[[place(12,"body")]],
                "12":[[place(13,"body"),place(14,"critical")]],
                "13":[[place(15,"one"),place(15,"ten"),place(15,"hundred")]],
                "14":vec![json!([]);17],"15":vec![json!([]);11]
            }
        }))
        .unwrap();
        let mut record = json!({"context":10,"uid":2127,"role":"fx","frames":1,"frame":1,
            "body_frames":1,"body_frame":1,"fx_label":"damage_val","display_number":112,"display_critical":false});
        let code = popup_code(112, false, 1).unwrap();
        let mut film = Animation {
            total: 1,
            poses: BTreeMap::from([(
                1,
                Pose {
                    label: "damage_val".into(),
                    body_total: 1,
                    popup_palette: BTreeMap::from([("10/2127".into(), 1)]),
                    tiles: BTreeMap::from([(tile_key(1, code, 6000, 0), tile())]),
                    ..Default::default()
                },
            )]),
        };
        assert!(film.select(&record, 0).is_none());
        assert!(film.select_with_effects(&record, Some(&world)).is_none());
        world.clips.get_mut(&14).unwrap().truncate(9);
        assert!(film.select_with_effects(&record, Some(&world)).is_none());
        world.clips.get_mut(&12).unwrap()[0][1].name.clear();
        assert!(film.select_with_effects(&record, Some(&world)).is_some());
        film.poses
            .get_mut(&1)
            .unwrap()
            .tiles
            .insert(popup_key(1, code), tile());
        assert!(film.select(&record, 0).is_some());
        record["display_critical"] = Value::Null;
        assert!(film.select(&record, 0).is_none());
        record["display_number"] = Value::Null;
        record["fx_label"] = json!("damage_val_big");
        assert!(is_popup(&record));
    }
    #[test]
    fn popup_custom_palette_cannot_reuse_red_and_preserves_blanks() {
        let custom = popup_code(37, false, CUSTOM_POPUP).unwrap();
        let red = popup_code(37, false, 0).unwrap();
        let mut blank = tile();
        blank.blank = true;
        let pose = Pose {
            label: "damage_val".into(),
            body_total: 42,
            popup_palette: BTreeMap::from([("10/415".into(), CUSTOM_POPUP)]),
            tiles: BTreeMap::from([
                (popup_key(40, red), tile()),
                (popup_key(40, custom), tile()),
                (popup_key(42, custom), blank),
            ]),
            ..Default::default()
        };
        let film = Animation {
            total: 249,
            poses: BTreeMap::from([(34, pose)]),
        };
        let mut record = json!({"context":10,"uid":415,"role":"fx","frames":249,"frame":34,
            "body_frames":42,"body_frame":40,"fx_label":"damage_val",
            "display_number":37,"display_critical":false});
        assert!(film.select(&record, 0).is_none());
        record["uid"] = 416.into();
        assert!(!film.select(&record, 0).unwrap().tile.blank);
        record["uid"] = 415.into();
        record["body_frame"] = 42.into();
        assert!(film.select(&record, 0).unwrap().tile.blank);
    }
    #[test]
    fn no_critical_or_value_substitution() {
        let code = popup_code(10, false, 2).unwrap();
        let p = Pose {
            label: "beefycount".into(),
            body_total: 21,
            popup_palette: BTreeMap::from([("10/402".to_string(), 2)]),
            tiles: BTreeMap::from([(1, tile()), (popup_key(1, code), tile())]),
            ..Default::default()
        };
        let f = Animation {
            total: 227,
            poses: BTreeMap::from([(35, p)]),
        };
        let mut e = json!({"context":10,"uid":402,"role":"fx","frames":227,"frame":35,"body_frames":21,"body_frame":1,"fx_label":"beefycount","display_number":10,"display_critical":false});
        assert!(f.select(&e, 0).is_some());
        e["display_critical"] = true.into();
        assert!(f.select(&e, 0).is_none());
        e["display_critical"] = false.into();
        e["display_number"] = 11.into();
        assert!(f.select(&e, 0).is_none());
        e["display_number"] = json!(null);
        assert!(f.select(&e, 0).is_none());
        assert!(popup_code(i64::MIN, false, 0).is_none());
    }
    #[test]
    fn legacy_projectile_cycle_requires_actual_child() {
        let mut p = Pose {
            body_total: 59,
            ..Default::default()
        };
        p.cycles.insert(32, 5);
        p.tiles.insert(32, tile());
        for i in 1..=5 {
            p.tiles.insert(tile_key(32, i, 5, 0), tile());
        }
        let a = Animation {
            total: 170,
            poses: BTreeMap::from([(15, p)]),
        };
        let mut shot = json!({"role":"projectile","frame":15,"frames":170,"body_frame":32,"body_frames":59,"tick":11,"context":1,"uid":4});
        for age in [0, 1, 8, 90] {
            assert!(a.select(&shot, age).is_none());
        }
        shot["inner_frame"] = 2.into();
        shot["inner_frames"] = 5.into();
        let exact = a.select(&shot, 8).unwrap();
        assert_eq!((exact.index, exact.cycle, exact.estimated), (2, 5, false));
        shot["body_frame"] = 12.into();
        assert!(a.select(&shot, 8).is_none());
    }
    #[test]
    fn prompt_only_changes_with_recorded_frames() {
        let mut p = Pose {
            label: "burried".into(),
            period: 41,
            ..Default::default()
        };
        p.tiles.insert(30, tile());
        for i in 1..=9 {
            p.tiles.insert(tile_key(30, i, 9, 0), tile());
        }
        let a = Animation {
            total: 254,
            poses: BTreeMap::from([(173, p)]),
        };
        let mut r =
            json!({"frame":173,"frames":254,"child_frame":30,"child_frames":41,"role":"player"});
        for age in [29, 30, 38] {
            assert_eq!(a.select(&r, age).unwrap().index, 30);
        }
        r["prompt_frame"] = 4.into();
        r["prompt_frames"] = 9.into();
        assert_eq!(a.select(&r, 44).unwrap().index, 4);
        assert!(!a.select(&r, 44).unwrap().estimated);
        r["role"] = "ally".into();
        assert_eq!(a.select(&r, 44).unwrap().index, 30);
    }
    #[test]
    fn layer_positions_and_frames_require_samples() {
        let mut next = tile();
        next.blank = true;
        let layer = Layer {
            name: "head".into(),
            origin: [0., -60.],
            total: 2,
            reflected: false,
            images: BTreeMap::from([(0, tile()), (2, next)]),
        };
        let r = json!({"body_parts":{"head":[-2,-59,2,2]}});
        let (t, pos) = layer.select(&r).unwrap();
        assert_eq!(pos, [-2., 1.]);
        assert!(t.blank);
        assert!(
            layer
                .select(&json!({"body_parts":{"head":[2,4,1,2]}}))
                .is_none()
        );
        let v = json!({"x_scale":-100,"properties":{"head_x":{"value":15,"status":"ok"},"head_y":{"value":3,"status":"ok"}}});
        assert!(layer.select(&v).is_none());
    }
    #[test]
    fn timeline_allows_more_than_32768_frames_and_still_validates_the_last() {
        let mut movie = Animation {
            total: 1,
            ..Default::default()
        };
        let pose = Pose {
            body_total: 40000,
            tiles: (1..=40000).map(|n| (n, tile())).collect(),
            ..Default::default()
        };
        movie.poses.insert(1, pose);
        let name = "sheet".to_string();
        let ids = BTreeSet::from([&name]);
        validate(std::slice::from_ref(&movie), &ids).unwrap();
        let r = json!({"frame":1,"frames":1,"body_frame":40000,"body_frames":40000});
        assert_eq!(movie.select(&r, 0).unwrap().index, 40000);
        movie
            .poses
            .get_mut(&1)
            .unwrap()
            .tiles
            .get_mut(&40000)
            .unwrap()
            .uv[2] = 1.1;
        assert!(validate(&[movie], &ids).is_err());
    }
    #[test]
    fn exact_seek_and_held_pose_require_both_movie_and_body() {
        let mut a = Animation {
            total: 257,
            ..Default::default()
        };
        a.poses.insert(
            5,
            Pose {
                body_total: 12,
                tiles: BTreeMap::from([(3, tile()), (7, tile())]),
                ..Default::default()
            },
        );
        let mut r = json!({"frame":5,"frames":257,"body_frame":7,"body_frames":12});
        for age in [77, 1, 5] {
            assert_eq!(a.select(&r, age).unwrap().index, 7);
        }
        r["body_frame"] = 3.into();
        assert_eq!(a.select(&r, 100).unwrap().index, 3);
        for (field, x) in [
            ("body_frames", 13),
            ("frames", 258),
            ("body_frame", 4),
            ("frame", 6),
        ] {
            let mut bad = r.clone();
            bad[field] = x.into();
            assert!(a.select(&bad, 1).is_none());
        }
    }
    #[test]
    fn anonymous_children_require_explicit_playheads() {
        let a = Animation {
            total: 7,
            poses: BTreeMap::from([(
                2,
                Pose {
                    period: 2,
                    tiles: BTreeMap::from([(1, tile()), (2, tile())]),
                    ..Default::default()
                },
            )]),
        };
        let mut r = json!({"frame":2,"frames":7});
        assert!(a.select(&r, 2).is_none());
        r["child_frames"] = 2.into();
        r["child_frame"] = 2.into();
        assert_eq!(a.select(&r, 2).unwrap().index, 2);
        assert!(!a.select(&r, 2).unwrap().estimated);
        r["child_frames"] = 5.into();
        assert!(a.select(&r, 2).is_none());
        r["child_frames"] = 2.into();
        r["body_frame"] = 1.into();
        assert!(a.select(&r, 3).is_none());
    }
    #[test]
    fn invalid_sheet_and_rectangles_rejected() {
        let mut a = Animation {
            total: 2,
            poses: BTreeMap::from([(
                2,
                Pose {
                    period: 2,
                    tiles: BTreeMap::from([(1, tile())]),
                    ..Default::default()
                },
            )]),
        };
        let name = "sheet".to_string();
        assert!(validate(&[a.clone()], &BTreeSet::new()).is_err());
        assert!(validate(&[a.clone()], &BTreeSet::from([&name])).is_ok());
        a.poses.get_mut(&2).unwrap().tiles.get_mut(&1).unwrap().uv[2] = 1.5;
        assert!(validate(&[a], &BTreeSet::from([&name])).is_err());
    }
}
