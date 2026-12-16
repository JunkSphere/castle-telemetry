//! Collect the types observed in this recording during the ordinary index pass.
//! The display list can contain unused symbols. It is not a list of observed types.
use super::{is_effect, property};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

pub type VisualTypes = BTreeMap<String, BTreeMap<String, String>>;

fn text<'a>(record: &'a Value, field: &str) -> Option<&'a str> {
    let cell = &record["properties"][field];
    if cell["status"] != "ok" {
        return None;
    }
    cell["value"].as_str().filter(|s| !s.trim().is_empty())
}
fn number(record: &Value, field: &str) -> Option<u64> {
    property(record, field)
        .filter(|v| *v > 0. && v.fract() == 0.)
        .map(|v| v as u64)
}
fn boss(appearance: &Value) -> bool {
    matches!(
        text(appearance, "instance_name"),
        Some("e_barboss2" | "e_warmach2")
    ) || ["boss_meter", "boss"].iter().any(|k| {
        let p = &appearance["properties"][k];
        p["status"] == "ok" && p["value"] == true
    })
}

/// Display group for a recorded sample. Pass Value::Null if it has no appearance.
pub fn visual_group<'a>(record: &'a Value, appearance: &Value) -> &'a str {
    match record["role"].as_str().unwrap_or("unknown") {
        "enemy" if boss(appearance) => "boss",
        "fx" if crate::animation::is_popup(record) => "damage",
        role => role,
    }
}

fn actor_type(role: &str, look: &Value) -> String {
    if role == "enemy" || role == "boss" {
        let family = text(look, "spawn_family");
        let kind = number(look, "e_type");
        match (family, kind) {
            (Some(family), Some(id)) => return format!("Enemy {id} · {family}"),
            (Some(family), None) => return format!("Family · {family}"),
            (None, Some(id)) => return format!("Enemy {id}"),
            _ => {}
        }
        if boss(look)
            && let Some(name) = text(look, "instance_name")
        {
            return format!("Instance · {name}");
        }
    } else if let Some(id) = number(look, "p_type") {
        return format!("Character {id}");
    }
    if let Some(id) = number(look, "helmet") {
        return format!("Helmet {id}");
    }
    "Unknown type".into()
}

/// Stable within a group. Keys never include a pool slot, UID, position,
/// animation playhead, damage amount or a predicted elemental affinity.
pub fn visual_type(record: &Value, appearance: &Value) -> String {
    let role = record["role"].as_str().unwrap_or_default();
    match role {
        "player" | "ally" | "enemy" | "boss" => return actor_type(role, appearance),
        "animal" => {
            if let Some(id) = number(record, "animal_type") {
                return format!("Orb {id}");
            }
        }
        "drop" => {
            if let Some(id) = number(record, "item_type") {
                // Ignore unrelated properties retained by reused item slots.
                let variant = match id {
                    9 | 15 => number(record, "gem_type").map(|n| format!("Gem {n}")),
                    10 | 14 => number(record, "weapon_type").map(|n| format!("Weapon {n}")),
                    _ => None,
                };
                return match variant {
                    Some(name) => format!("Item {id} · {name}"),
                    None => format!("Item {id}"),
                };
            }
        }
        "projectile" => {
            if let Some(id) = number(record, "projectile_type") {
                return format!("Projectile {id}");
            }
            // Only the named form is meaningful on a shot. Numeric item_type
            // can still refer to an earlier drop in the same FX pool slot.
            if let Some(name) = text(record, "item_type") {
                return format!("Named · {name}");
            }
        }
        name if is_effect(name) => {
            let label = record["fx_label"].as_str().filter(|s| !s.trim().is_empty());
            // The recorder only samples magic_type on auras and magic jumps.
            // Splash FX have their own labels, including mod-defined names.
            if matches!(name, "aura" | "magic_jump")
                && let Some(id) = number(record, "magic_type")
            {
                return match label {
                    Some(label) => format!("Magic {id} · {label}"),
                    None => format!("Magic {id}"),
                };
            }
            if let Some(label) = label {
                return format!("FX · {label}");
            }
            // In this pool the outer frame selects the kind of FX. Leave
            // animation of the body and child clips out of the key.
            if let (Some(frame), Some(total)) =
                (record["frame"].as_u64(), record["frames"].as_u64())
                && frame > 0
                && frame <= total
            {
                return format!("Unlabelled FX · root {frame}/{total}");
            }
        }
        _ => {}
    }
    "Unknown type".into()
}

fn add(list: &mut VisualTypes, group: &str, key: String) {
    let kinds = match list.get_mut(group) {
        Some(kinds) => kinds,
        None => list.entry(group.to_owned()).or_default(),
    };
    if !kinds.contains_key(&key) {
        let name = key
            .strip_prefix("FX · ")
            .or_else(|| key.strip_prefix("Named · "))
            .unwrap_or(&key);
        kinds.insert(key.clone(), name.to_owned());
    }
}

// Appearance records can come before or after the entity within one tick.
// Keep only consecutive role ranges and sparse changes, never full frames.
// The latest appearance of this UID in the same context is valid until
// replaced. A gap between observations cannot introduce extra options.
#[derive(Default)]
struct Life {
    runs: Vec<(u64, u64, &'static str)>,
    looks: BTreeMap<u64, Look>,
}
struct Look {
    boss: bool,
    enemy: String,
    player: String,
}
#[derive(Default)]
pub(super) struct Collector {
    list: VisualTypes,
    actors: HashMap<(u32, u64), Life>,
    untracked: Option<(&'static str, [u64; 6])>,
}

fn pairing(v: &Value) -> Option<[u64; 6]> {
    let flags = v["flags"].as_u64()?;
    if v["uid"] != 0 || flags & 2 == 0 {
        return None;
    }
    Some([
        v["seq"].as_u64()?,
        flags,
        v["context"].as_u64()?,
        v["tick"].as_u64()?,
        v["slot"].as_u64()?,
        v["qpc"].as_u64()?,
    ])
}

impl Collector {
    pub(super) fn observe(&mut self, event: &str, context: u32, tick: u64, v: &Value) {
        if let Some((role, expected)) = self.untracked.take() {
            if event == "appearance" && pairing(v) == Some(expected) {
                let group = if role == "enemy" && boss(v) {
                    "boss"
                } else {
                    role
                };
                add(&mut self.list, group, actor_type(role, v));
                return;
            }
            add(&mut self.list, role, "Unknown type".into());
        }
        let uid = v["uid"].as_u64().unwrap_or(0);
        if event == "appearance" {
            if uid != 0 {
                self.actors.entry((context, uid)).or_default().looks.insert(
                    tick,
                    Look {
                        boss: boss(v),
                        enemy: actor_type("enemy", v),
                        player: actor_type("player", v),
                    },
                );
            }
            return;
        }
        let role = match v["role"].as_str() {
            Some("player") => "player",
            Some("enemy") => "enemy",
            Some("ally") => "ally",
            Some("boss") => "boss",
            Some(group)
                if is_effect(group) || matches!(group, "animal" | "drop" | "projectile") =>
            {
                add(
                    &mut self.list,
                    visual_group(v, &Value::Null),
                    visual_type(v, &Value::Null),
                );
                return;
            }
            _ => return,
        };
        if uid == 0 {
            if let Some(mut pair) = pairing(v)
                && let Some(next) = pair[0].checked_add(1)
            {
                pair[0] = next;
                self.untracked = Some((role, pair));
            } else {
                add(&mut self.list, role, "Unknown type".into());
            }
            return;
        }
        let runs = &mut self.actors.entry((context, uid)).or_default().runs;
        if let Some((_, end, prev)) = runs.last_mut()
            && *prev == role
            && tick == end.saturating_add(1)
        {
            *end = tick;
        } else {
            runs.push((tick, tick, role));
        }
    }

    pub(super) fn finish(mut self) -> VisualTypes {
        if let Some((role, _)) = self.untracked {
            add(&mut self.list, role, "Unknown type".into());
        }
        for Life { runs, looks } in self.actors.into_values() {
            for (first, last, role) in runs {
                let start = if let Some((&tick, _)) = looks.range(..=first).next_back() {
                    tick
                } else {
                    add(&mut self.list, role, "Unknown type".into());
                    first
                };
                for (_, look) in looks.range(start..=last) {
                    let group = if role == "enemy" && look.boss {
                        "boss"
                    } else {
                        role
                    };
                    let kind = if matches!(role, "enemy" | "boss") {
                        &look.enemy
                    } else {
                        &look.player
                    };
                    add(&mut self.list, group, kind.clone());
                }
            }
        }
        self.list
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cell(value: impl Into<Value>) -> Value {
        json!({"status":"ok","value":value.into()})
    }

    #[test]
    fn new_labels_and_magic_ids_are_observations_not_playheads() {
        let mut index = Collector::default();
        for (context, tick, label) in [
            (9, 1, "area_fire1"),
            (9, 2, "area_fire1"),
            (6, 2, "area_mod_fx"),
        ] {
            let row = json!({"role":"splash","fx_label":label,"body_frame":tick,"properties":{"attack_type":cell(tick)}});
            index.observe("entity", context, tick, &row);
        }
        for id in [1, 6, 6] {
            let row = json!({"role":"magic_jump","fx_label":"generaljump","properties":{"magic_type":cell(id)}});
            index.observe("entity", 4, 1, &row);
        }
        for label in ["smoke", "damage_val"] {
            index.observe("entity", 4, 1, &json!({"role":"fx","fx_label":label}));
        }
        let list = index.finish();
        assert_eq!(list["splash"].len(), 2);
        assert_eq!(list["splash"]["FX · area_mod_fx"], "area_mod_fx");
        assert_eq!(list["magic_jump"].len(), 2);
        assert_eq!(list["fx"].len(), 1);
        assert_eq!(list["damage"]["FX · damage_val"], "damage_val");
    }

    #[test]
    fn sparse_appearances_only_apply_to_matching_actors_and_observed_ticks() {
        let mut index = Collector::default();
        let enemy = json!({"role":"enemy","uid":7});
        let look = |id, boss| json!({"uid":7,"properties":{"e_type":cell(id),"boss":cell(boss)}});
        index.observe("entity", 3, 1, &enemy);
        index.observe("appearance", 3, 1, &look(71, false));
        index.observe("entity", 3, 2, &enemy);
        index.observe("appearance", 3, 3, &look(97, false)); // No entity on this tick.
        index.observe("appearance", 3, 4, &look(72, true));
        index.observe("entity", 3, 4, &enemy);
        index.observe("entity", 4, 5, &enemy);
        index.observe("appearance", 4, 5, &look(73, false));
        let list = index.finish();
        assert_eq!(list["enemy"].len(), 2);
        assert_eq!(list["boss"].len(), 1);
        for (id, is_boss) in [(71, false), (72, true), (73, false)] {
            let a = look(id, is_boss);
            assert!(list[visual_group(&enemy, &a)].contains_key(&visual_type(&enemy, &a)));
        }
        assert!(!list["enemy"].contains_key("Enemy 97"));
    }

    #[test]
    fn recycled_world_slots_do_not_identify_unrelated_effects() {
        let unlabelled = json!({"role":"splash","frame":54,"frames":227,
            "properties":{"item_type":cell(9),"magic_type":cell(15)}});
        assert_eq!(
            visual_type(&unlabelled, &Value::Null),
            "Unlabelled FX · root 54/227"
        );
        let shot = json!({"role":"projectile","properties":{"item_type":cell(9),"projectile_type":{"status":"fault","value":7}}});
        assert_eq!(visual_type(&shot, &Value::Null), "Unknown type");
        let drop = json!({"role":"drop","properties":{"item_type":cell(9),"gem_type":cell(12),"weapon_type":cell(45)}});
        assert_eq!(visual_type(&drop, &Value::Null), "Item 9 · Gem 12");
        let orb = json!({"role":"animal","properties":{"animal_type":cell(40)}});
        assert_eq!(visual_type(&orb, &Value::Null), "Orb 40");
    }

    #[test]
    #[ignore = "Set CT_VISUAL_LOG to inspect an attached recording"]
    fn recorded_visual_types() {
        let path = std::path::PathBuf::from(std::env::var_os("CT_VISUAL_LOG").unwrap());
        let session = crate::session::Session::open(&path, |_| {}).unwrap();
        for (role, kinds) in &session.info.visual_types {
            println!(
                "{role}  {}  {:?}",
                kinds.len(),
                kinds.values().collect::<Vec<_>>()
            );
        }
        assert!(!session.info.visual_types.is_empty());
    }
}
