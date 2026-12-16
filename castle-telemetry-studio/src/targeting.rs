//! Interpret the vanilla assignment rules from a single expanded tick.
//! Never reconstruct a rank by sorting slots or a target by proximity.
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
struct Target {
    prefix: &'static str,
    slot: u64,
    uid: u64,
}
impl Target {
    fn from_record(v: &Value) -> Option<Self> {
        if v["event"] != "entity" { return None; }
        let prefix = match v["role"].as_str()? {
            "player" => "P",
            "ally" => "A",
            "enemy" => "E",
            _ => return None,
        };
        Some(Self { prefix, slot: v["slot"].as_u64()?, uid: v["uid"].as_u64().unwrap_or(0) })
    }

    fn label(self, records: &[Value]) -> String {
        let mut label = format!("{}{}", self.prefix, self.slot);
        if self.prefix == "P" && let Some(name) = player_name(records, self.slot) {
            label.push_str(&format!(" · {name}"));
        }
        if self.uid != 0 {
            label.push_str(&format!(" #{}", self.uid));
        }
        label
    }
}

/// Only identify a player using a name and a unique slot from this same tick.
pub fn player_name(records: &[Value], slot: u64) -> Option<String> {
    let name = crate::names::at(records, slot)?;
    let players = records.iter().filter(|v| {
        v["event"] == "entity" && v["role"] == "player" && v["slot"] == slot
    });
    (players.take(2).count() == 1).then_some(name)
}

/// Resolve other object-valued fields using the same evidence as prey.
/// Numeric properties might be scores, depths or indices. Never treat them as IDs.
pub fn reference_label(records: &[Value], cell: &Value) -> Option<String> {
    if cell["status"] != "ok" { return None; }
    let uid = cell["uid"].as_u64().filter(|n| *n != 0);
    let h = handle(cell);
    if h.is_none() && (cell.get("object").is_some() || uid.is_none()) {
        return None;
    }
    let mut matches = records.iter().filter_map(|v| {
        let t = Target::from_record(v)?;
        let ok = match h {
            Some(key) => handle(v) == Some(key),
            None => Some(t.uid) == uid,
        };
        ok.then_some(t)
    });
    let target = matches.next()?;
    if matches.next().is_some() || uid.is_some_and(|id| id != target.uid) {
        return None;
    }
    Some(target.label(records))
}
fn truth(cell: &Value) -> Option<bool> {
    if cell["status"] != "ok" {
        return None;
    }
    cell["value"]
        .as_bool()
        .or_else(|| cell["value"].as_f64().map(|n| n != 0.))
}
fn handle(v: &Value) -> Option<(&str, u64)> {
    let address = v["object"].as_str()?;
    if address.is_empty() || address == "0x00000000" || address.len() > 32 {
        return None;
    }
    Some((address, v["allocation_cookie"].as_u64().filter(|n| *n != 0)?))
}
fn priority_role(n: f64) -> Option<&'static str> {
    if n.fract() != 0. || n < 1. {
        return None;
    }
    Some(match n as u64 {
        1 => "Chaser",
        2 => "Primary assist",
        3 => "Secondary assist",
        _ => "Strafer",
    })
}
fn assignment(v: &Value, prey: Option<Target>, boss: bool) -> Option<&'static str> {
    let p = &v["properties"];
    if truth(&p["active"]) == Some(false) || truth(&p["alive"]) == Some(false) {
        return Some("Inactive");
    }
    if truth(&p["skiptarget"]) == Some(true) {
        return Some("Custom targeting");
    }
    if truth(&p["chases"]) == Some(false) {
        return Some("Non-chasing");
    }
    if v["attribute_flags"].as_u64().is_some_and(|f| f != 0) {
        return None;
    }
    if let Some(t) = prey
        && t.prefix == "E"
    {
        return Some("Enemy target");
    }
    if prey.is_none() || p["priority"]["status"] != "ok" || truth(&p["chases"]) != Some(true) {
        return boss.then_some("Boss · unconfirmed");
    }
    priority_role(p["priority"]["value"].as_f64()?)
}
pub(crate) fn resolve(records: &mut [Value]) {
    // A target clip may occupy a different slot after a respawn. Never keep
    // these maps across ticks. A duplicate handle or ID becomes ambiguous.
    let computed = {
        let mut handles = BTreeMap::new();
        let mut uids = BTreeMap::new();
        let mut bosses = BTreeMap::new();
        for v in records.iter() {
            let uid = v["uid"].as_u64().unwrap_or(0);
            if v["event"] == "appearance" && uid != 0 {
                let p = &v["properties"];
                bosses.insert(
                    uid,
                    truth(&p["boss_meter"]) == Some(true) || truth(&p["boss"]) == Some(true),
                );
            }
            let Some(t) = Target::from_record(v) else { continue };
            if uid != 0 {
                uids.entry(uid).and_modify(|a| *a = None).or_insert(Some(t));
            }
            if let Some(h) = handle(v) {
                handles
                    .entry(h)
                    .and_modify(|a| *a = None)
                    .or_insert(Some(t));
            }
        }
        let mut out = Vec::new();
        for (i, v) in records.iter().enumerate() {
            if v["event"] != "entity" || v["role"] != "enemy" {
                continue;
            }
            let p = &v["properties"];
            if p.get("prey").is_none()
                && p.get("priority").is_none()
                && p.get("chases").is_none()
                && p.get("skiptarget").is_none()
            {
                continue;
            }
            let cell = &p["prey"];
            let uid = cell["uid"].as_u64().filter(|n| *n != 0);
            let target = if cell["status"] != "ok" {
                None
            } else if let Some(h) = handle(cell) {
                handles
                    .get(&h)
                    .copied()
                    .flatten()
                    .filter(|t| uid.is_none_or(|n| t.uid == n))
            } else if cell.get("object").is_none() {
                uid.and_then(|n| uids.get(&n).copied().flatten())
            } else {
                None
            };
            let prey = if let Some(t) = target {
                Some(t.label(records))
            } else if cell["status"] != "ok" {
                None
            } else if cell["type"] == 0x8000_0000u32 || cell["value"] == false || cell["value"] == 0
            {
                Some("None".to_owned())
            } else {
                Some("Unresolved".to_owned())
            };
            let boss = v["slot"] == 0
                || v["uid"]
                    .as_u64()
                    .and_then(|n| bosses.get(&n))
                    .copied()
                    .unwrap_or(false);
            let role = assignment(v, target, boss);
            out.push((i, prey, role));
        }
        out
    };
    for (i, prey, role) in computed {
        if let Some(name) = prey {
            records[i]["prey_target"] = name.into();
        }
        if let Some(name) = role {
            records[i]["ai_role"] = name.into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn actor(role: &str, n: u64, slot: u64) -> Value {
        json!({"event":"entity","uid":n,"slot":slot,"role":role,"object":format!("0x{n:08x}"),"allocation_cookie":n+100})
    }
    fn e(n: u64, prey: u64, rank: u64) -> Value {
        let mut v = actor("enemy", n, n);
        v["properties"] = json!({"priority":{"status":"ok","value":rank},"chases":{"status":"ok","value":true},
            "prey":{"status":"ok","object":format!("0x{prey:08x}"),"allocation_cookie":prey+100}});
        v
    }
    #[test]
    fn names_follow_only_unique_player_references_from_this_tick() {
        let mut records = vec![
            actor("player", 12, 2), e(5, 12, 1), actor("player", 13, 1),
            json!({"event":"player_name","slot":1,"name":"Another","string_status":1}),
            json!({"event":"player_name","slot":2,"source":"hud","name":"RenÃ© (2)","string_status":1}),
        ];
        let mut cell = records[1]["properties"]["prey"].clone();
        resolve(&mut records);
        assert_eq!(records[1]["prey_target"], "P2 · René #12");
        assert_eq!(records[1]["properties"]["prey"], cell);
        assert_eq!(reference_label(&records, &cell).as_deref(), Some("P2 · René #12"));
        assert!(reference_label(&records, &json!({"status":"ok","value":2})).is_none());
        cell["allocation_cookie"] = 0.into();
        assert!(reference_label(&records, &cell).is_none());
        cell["allocation_cookie"] = 112.into();
        records.push(actor("player", 14, 2));
        assert_eq!(reference_label(&records, &cell).as_deref(), Some("P2 #12"));
        records.push(records[0].clone());
        assert!(reference_label(&records, &cell).is_none());
        assert!(reference_label(&[], &cell).is_none());
    }

    #[test]
    fn independent_targets_use_observed_priority_even_out_of_order() {
        let mut records = vec![
            e(53, 4, 3),
            e(12, 5, 1),
            actor("player", 4, 1),
            e(3, 4, 1),
            actor("player", 5, 3),
            e(6, 4, 2),
            e(7, 5, 5),
        ];
        resolve(&mut records);
        for (i, target, role) in [
            (0, "P1 #4", "Secondary assist"),
            (1, "P3 #5", "Chaser"),
            (3, "P1 #4", "Chaser"),
            (5, "P1 #4", "Primary assist"),
            (6, "P3 #5", "Strafer"),
        ] {
            assert_eq!(records[i]["prey_target"], target);
            assert_eq!(records[i]["ai_role"], role);
        }
    }
    #[test]
    fn bosses_overrides_unresolved_and_stale_slots() {
        let mut records = vec![
            actor("ally", 1, 5),
            e(2, 1, 2),
            e(3, 1, 2),
            e(4, 1, 2),
            e(5, 1, 2),
            e(6, 1, 2),
            e(7, 3, 1),
            e(8, 1, 1),
        ];
        records[1]["properties"]["skiptarget"] = json!({"status":"ok","value":true});
        records[2]["properties"]["chases"]["value"] = false.into();
        records[3]["properties"]["prey"]["allocation_cookie"] = 102.into();
        records[4]["attribute_flags"] = 8.into();
        records[5]["slot"] = 0.into();
        records[5]["properties"]["priority"] = Value::Null;
        records.push(json!({"event":"appearance","uid":8,"properties":{"boss_meter":{"status":"ok","value":true}}}));
        resolve(&mut records);
        assert_eq!(records[1]["ai_role"], "Custom targeting");
        assert_eq!(records[2]["ai_role"], "Non-chasing");
        assert_eq!(records[3]["prey_target"], "Unresolved");
        assert!(records[3]["ai_role"].is_null());
        assert!(records[4]["ai_role"].is_null());
        assert_eq!(records[5]["ai_role"], "Boss · unconfirmed");
        assert_eq!(records[6]["prey_target"], "E3 #3");
        assert_eq!(records[6]["ai_role"], "Enemy target");
        assert_eq!(records[7]["prey_target"], "A5 #1");
        assert_eq!(records[7]["ai_role"], "Chaser");
    }
}
