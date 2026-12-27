//! Project a recording onto the Demo fields without materialising its entire
//! history. IDs belong to the file. Baselines belong to one context and UID.
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Life {
    last: Option<u64>,
    active: BTreeSet<u32>,
    kept: usize,
}

#[derive(Default)]
pub(super) struct Filter {
    names: BTreeMap<u32, bool>,
    labels: BTreeSet<String>,
    lives: BTreeMap<(u32, u64), Life>,
    samples: u64,
    partial: u64,
    fields: u64,
    changes: u64,
}

// Only direct resistance elements are relevant. In particular, do not copy
// nested script objects just because their names start with "resists".
fn resistance(key: &str) -> bool {
    matches!(key, "resists" | "resists.length")
        || key.strip_prefix("resists[")
            .and_then(|n| n.strip_suffix(']'))
            .is_some_and(|n| n.bytes().all(|c| c.is_ascii_digit()) && n.parse::<u16>().is_ok())
}

fn keep(key: &str, properties: &BTreeSet<String>) -> bool {
    properties.contains(key)
        || resistance(key)
        || matches!(
            key,
            "helmet" | "shield" | "emblem" | "weapon" | "flag" | "wings" | "beefy"
                | "e_type" | "instance_name" | "spawn_family" | "animal_type" | "item_type"
                | "gem_type" | "weapon_type"
        )
        || (key.starts_with("weapon_")
            && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
}

fn number(v: &Value) -> Result<u32> {
    Ok(u32::try_from(v.as_u64().context("Missing attribute number")?)?)
}

fn header(row: &mut Value, properties: &BTreeSet<String>) -> Result<()> {
    // Keep paranoid and script_scope so linked artwork rebuilds the same
    // manifest. The Demo omits the VM audit and recorded script events.
    row["demo_conversion"]["vm_audit"] = false.into();
    if let Some(fields) = row.as_object_mut() {
        fields.remove("script_capture");
    }
    if let Some(fields) = row.get_mut("properties") {
        fields.as_array_mut().context("Invalid session property list")?
            .retain(|v| v.as_str().is_some_and(|s| keep(s, properties)));
    }
    let resistances = row["resistances"] == true
        || (row["all_attributes"] == true
            && (row["stat_arrays"] == true || row["attribute_depth"].as_u64().unwrap_or(0) > 0));
    row["resistances"] = resistances.into();
    for key in ["all_attributes", "attribute_children", "stat_arrays", "intra_tick", "rng_enabled"] {
        row[key] = false.into();
    }
    row["attribute_depth"] = 0.into();
    let map = row.as_object_mut().context("Invalid session header")?;
    map.remove("rng_format");
    map.remove("rng_stream");
    map.remove("rng_sites");
    map.remove("movement_trace");
    map.remove("movement_limit");
    map.remove("clip_player");
    map.remove("clip_enemy");
    map.remove("clip_limit");
    map.remove("projectile_contacts");
    map.remove("projectile_contact_limit");
    Ok(())
}

impl Filter {
    pub(super) fn filter(&mut self, row: &mut Value, properties: &BTreeSet<String>) -> Result<bool> {
        match row["event"].as_str().context("Missing recording event")? {
            "session" => header(row, properties)?,
            "entity" => {
                // FX, pickups and projectiles have separate compact schemas.
                // Cropping those properties to actor fields breaks rendering.
                if matches!(row["role"].as_str(), Some("player" | "ally" | "enemy" | "boss"))
                    && let Some(props) = row.get_mut("properties")
                {
                    props.as_object_mut().context("Invalid actor properties")?
                        .retain(|name, _| keep(name, properties));
                }
                if row.get("attrs").is_some() {
                    self.attributes(row, properties)?;
                }
            }
            "tick_end" => {
                let map = row.as_object_mut().context("Invalid tick footer")?;
                map.remove("writes");
                map.remove("write_flags");
            }
            "stats" | "stopped" | "stopped_callbacks_pending" => {
                let map = row.as_object_mut().context("Invalid recording statistics")?;
                map.retain(|key, _| !key.starts_with("rng_"));
                for (key, count) in [
                    ("attribute_samples", self.samples),
                    ("attribute_partial", self.partial),
                    ("attribute_fields", self.fields),
                    ("attribute_changes", self.changes),
                ] {
                    if let Some(value) = map.get_mut(key) {
                        *value = count.into();
                    }
                }
            }
            // Artwork reconstruction uses recorded movie references in extra
            // arguments. Keep those complete rows, including their call IDs.
            "vm_args" => {
                return Ok(row["args"].as_array().is_some_and(|args| {
                    args.iter().any(|v| {
                        v["status"] == "ok" && v["string_status"] == 1
                            && v["value"].as_str()
                                .is_some_and(|s| s.len() >= 4
                                    && s.as_bytes()[s.len() - 4..].eq_ignore_ascii_case(b".swf"))
                    })
                }));
            }
            // A playback export must not quietly share embedded mod code.
            "script_archive" | "script_gap" => return Ok(false),
            "attribute_writes" | "property" | "rng" | "movement_trace" | "clip_trace"
            | "projectile_contact" => return Ok(false),
            kind if kind.starts_with("vm_") || kind.starts_with("rng_") => return Ok(false),
            // call_exit, attack_tree and nested callers reference call_enter.
            // Keep both sides, even where a call straddles a tick boundary.
            _ => {}
        }
        Ok(true)
    }

    fn attributes(&mut self, row: &mut Value, properties: &BTreeSet<String>) -> Result<()> {
        let ctx = number(&row["context"])?;
        let uid = row["uid"].as_u64().context("Missing actor UID")?;
        let tick = row["tick"].as_u64().context("Missing actor tick")?;
        let attrs = &mut row["attrs"];
        let count = number(&attrs["count"])? as usize;
        let flags = attrs.get("flags").map(number).transpose()?.unwrap_or(0);
        let reset = attrs["reset"] == true;
        let map = attrs.as_object_mut().context("Invalid actor attributes")?;
        self.samples += 1;
        if flags != 0 {
            self.partial += 1;
        }
        // A field can be declared on a different entity from the one that
        // uses it. Preserve original dictionary IDs, including non-dense IDs
        // from an exported selection, and the original declaration order.
        if let Some(mut names) = map.remove("names") {
            let mut kept = Vec::new();
            for pair in names.as_array_mut().context("Invalid attribute dictionary")?.drain(..) {
                let id = number(&pair[0])?;
                let name = pair[1].as_str().context("Missing attribute name")?;
                let selected = keep(name, properties);
                ensure!(
                    id != 0 && !name.is_empty() && name.len() <= 1024
                        && self.names.insert(id, selected).is_none()
                        && self.labels.insert(name.to_owned()),
                    "Conflicting attribute name"
                );
                if selected {
                    self.fields += 1;
                    kept.push(pair);
                }
            }
            if !kept.is_empty() {
                map.insert("names".into(), Value::Array(kept));
            }
        }
        if uid == 0 {
            ensure!(flags != 0 && count == 0, "Anonymous actor cannot inherit fields");
            map.remove("changes");
            return Ok(());
        }

        let life = self.lives.entry((ctx, uid)).or_default();
        ensure!(life.last.is_none_or(|last| last <= tick), "Out-of-order actor snapshots");
        ensure!(reset || life.last.is_some(), "Actor delta has no baseline");
        ensure!(flags == 0 || reset, "Incomplete actor snapshot requires a reset");
        life.last = Some(tick);
        if reset {
            life.active.clear();
            life.kept = 0;
        }
        if let Some(mut changes) = map.remove("changes") {
            let mut kept = Vec::new();
            let mut previous = 0;
            for change in changes.as_array_mut().context("Invalid attribute changes")?.drain(..) {
                let cells = change.as_array().context("Invalid attribute tuple")?;
                ensure!(matches!(cells.len(), 1 | 4 | 6), "Invalid attribute tuple");
                let id = number(&cells[0])?;
                ensure!(id > previous, "Unordered or duplicate attribute");
                previous = id;
                let selected = *self.names.get(&id).context("Unknown attribute ID")?;
                if cells.len() == 1 {
                    ensure!(life.active.remove(&id), "Cannot remove unknown attribute");
                    if selected {
                        life.kept -= 1;
                    }
                } else {
                    ensure!((1..=3).contains(&number(&cells[1])?), "Unknown attribute status");
                    let tag = number(&cells[2])?;
                    number(&cells[3])?;
                    if tag == 8 {
                        ensure!(cells.len() == 6 && cells[4].is_string(), "Missing attribute text");
                    } else if cells.len() == 6 {
                        number(&cells[4])?;
                    }
                    if cells.len() == 6 {
                        number(&cells[5])?;
                    }
                    if life.active.insert(id) && selected {
                        life.kept += 1;
                    }
                }
                if selected {
                    self.changes += 1;
                    kept.push(change);
                }
            }
            if !kept.is_empty() {
                map.insert("changes".into(), Value::Array(kept));
            }
        }
        ensure!(life.active.len() == count, "Actor attribute count mismatch at tick {tick}, UID {uid}");
        map.insert("count".into(), life.kept.into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attributes::Index;
    use serde_json::json;

    fn props() -> BTreeSet<String> {
        ["health", "prey", "x", "mod_field"].map(String::from).into()
    }

    fn actor(ctx: u32, tick: u64, attrs: Value) -> Value {
        json!({
            "event":"entity", "role":"enemy", "uid":99, "tick":tick, "context":ctx,
            "weapon_stats_id":81, "weapon_stats_tick":1, "walk_priority":3,
            "properties":{"x":{"status":"ok","value":0.1234567891234567},"unselected":true},
            "attrs":attrs
        })
    }

    #[test]
    fn retained_cells_round_trip_across_sparse_baselines_removals_and_partial_resets() -> Result<()> {
        // A selection can start mid-life. Its dictionary IDs can be sparse,
        // and one context can introduce a field before another uses it.
        let mut filter = Filter::default();
        let mut original = Index::default();
        let mut converted = Index::default();
        let first = json!({
            "reset":true, "count":8,
            "names":[[3,"prey"],[7,"combo_unlocks[0]"],[14,"resists.length"],
                [16,"resists[0]"],[23,"resists[0].private"],[45,"weapon_magic"],
                [58,"flag"],[61,"mod_field"]],
            "changes":[[3,1,1024,0,1001,88],[7,1,4,42],[14,1,4,1],
                [16,1,4,25],[23,1,4,77],[45,1,4,5],[58,1,4,7],[61,1,8,4,"é",1]]
        });
        let rows = [
            actor(1, 500, first),
            actor(2, 1, json!({"reset":true,"count":1,"changes":[[16,1,4,39]]})),
            actor(1, 501, json!({"count":7,"changes":[[7],[16,1,4,26]]})),
            actor(1, 502, json!({"count":6,"changes":[[16]]})),
            actor(2, 2, json!({"count":1})),
            actor(1, 503, json!({"reset":true,"flags":8,"count":1,"changes":[[23,1,4,9]]})),
            actor(1, 504, json!({"reset":true,"count":1,"changes":[[16,1,4,100]]})),
        ];
        let expected_counts = [6u64, 1, 6, 5, 1, 0, 1];
        for (mut before, count) in rows.into_iter().zip(expected_counts) {
            let mut after = before.clone();
            assert!(filter.filter(&mut after, &props())?);
            assert_eq!(after["attrs"]["count"], count);
            assert_eq!(after["attrs"]["flags"], before["attrs"]["flags"]);
            assert_eq!(after["walk_priority"], 3);
            assert_eq!(after["weapon_stats_id"], 81);
            original.ingest(&before)?;
            converted.ingest(&after)?;
            let mut budget = usize::MAX;
            original.expand(&mut before, &mut budget)?;
            converted.expand(&mut after, &mut budget)?;
            for key in ["x", "prey", "resists.length", "resists[0]", "weapon_magic", "flag", "mod_field"] {
                assert_eq!(before["properties"].get(key), after["properties"].get(key));
            }
            for key in ["combo_unlocks[0]", "resists[0].private", "unselected"] {
                assert!(after["properties"].get(key).is_none());
            }
        }
        assert_eq!(converted.names().count(), 6);
        let mut stats = json!({"event":"stopped","attribute_samples":7,"attribute_changes":14,
            "attribute_fields":8,"attribute_partial":1,"rng_records":456,"dropped_records":3});
        assert!(filter.filter(&mut stats, &props())?);
        assert_eq!(stats["attribute_samples"], 7);
        assert_eq!(stats["attribute_fields"], 6);
        assert_eq!(stats["attribute_changes"], 10);
        assert!(stats.get("rng_records").is_none());
        assert_eq!(stats["dropped_records"], 3);
        Ok(())
    }

    #[test]
    fn demo_keeps_artwork_script_scope_without_claiming_capture() -> Result<()> {
        let mut filter = Filter::default();
        let mut header = json!({"event":"session","demo":true,"script_capture":true,"script_scope":"gameplay"});
        assert!(filter.filter(&mut header, &props())?);
        assert_eq!(header["script_scope"], "gameplay");
        assert!(header.get("script_capture").is_none());
        Ok(())
    }

    #[test]
    fn removes_write_pages_and_vm_audit_but_preserves_gameplay_and_movie_references() -> Result<()> {
        let mut filter = Filter::default();
        let mut header = json!({"event":"session","demo":true,"script_capture":true,"combat":true,"role_evidence":true,
            "properties":["x","unselected"],"intra_tick":true,"rng_enabled":true,
            "rng_stream":2,"rng_sites":true,"movement_trace":true,"movement_limit":32,
            "clip_player":1,"clip_enemy":0,"clip_limit":128,
            "projectile_contacts":true,"projectile_contact_limit":16,"hitboxes":true,
            "all_attributes":true,"stat_arrays":true,
            "selection":{"equipment":[{"uid":5,"applied":3}]}});
        assert!(filter.filter(&mut header, &props())?);
        assert_eq!(header["properties"], json!(["x"]));
        assert_eq!(header["selection"]["equipment"][0]["applied"], 3);
        assert_eq!(header["resistances"], true);
        assert_eq!(header["combat"], true);
        assert_eq!(header["role_evidence"], true);
        assert_eq!(header["intra_tick"], false);
        assert_eq!(header["rng_enabled"], false);
        assert!(header.get("rng_stream").is_none());
        assert!(header.get("rng_sites").is_none());
        assert!(header.get("movement_trace").is_none());
        assert!(header.get("movement_limit").is_none());
        assert!(header.get("clip_player").is_none());
        assert!(header.get("clip_enemy").is_none());
        assert!(header.get("clip_limit").is_none());
        assert!(header.get("projectile_contacts").is_none());
        assert!(header.get("projectile_contact_limit").is_none());
        assert_eq!(header["hitboxes"], true);
        assert!(header.get("script_capture").is_none());
        for event in ["script_archive", "script_gap", "attribute_writes", "property", "vm_tree", "vm_set", "vm_name", "vm_fields",
                      "vm_snapshot", "vm_args", "rng_draw", "rng_site", "movement_trace", "clip_trace", "projectile_contact"] {
            assert!(!filter.filter(&mut json!({"event":event}), &props())?);
        }
        let mut end = json!({"event":"tick_end","writes":8,"write_flags":1,"flags":4});
        assert!(filter.filter(&mut end, &props())?);
        assert_eq!(end, json!({"event":"tick_end","flags":4}));

        let mut samples = vec![
            json!({"event":"vm_args","args":[{"status":"ok","string_status":1,"value":"test.SwF"}]}),
            json!({"event":"identity","checkout_state":[1,4,2,3]}),
            json!({"event":"call_enter","call_id":15,"parent_call_id":2,"name":"f_Damage",
                "weapon_critical":{"status":"ok","value":3}}),
            json!({"event":"call_exit","call_id":15,"hp_after":{"status":"ok","value":1}}),
            json!({"event":"attack_tree","call_id":15,"nodes":"01234567"}),
            json!({"event":"screen_tree","nodes":"1234"}),
            json!({"event":"sound","name":"gong"}),
            json!({"event":"player_name","name":"A"}),
            json!({"event":"appearance","properties":{"helmet":15}}),
        ];
        for role in ["projectile", "animal", "drop", "impact", "fx", "boomerang_trail",
            "explosion", "magic_jump", "dust", "magic_aura", "splash"] {
            samples.push(json!({"event":"entity","role":role,"properties":{"fx_label":"impact1","timer":4}}));
        }
        for sample in samples {
            let mut row = sample.clone();
            assert!(filter.filter(&mut row, &props())?);
            assert_eq!(row, sample);
        }
        Ok(())
    }

    #[test]
    fn minimal_source_needs_no_properties_or_attribute_rows() -> Result<()> {
        let mut filter = Filter::default();
        let mut header = json!({"event":"session","schema":1,"paranoid":true,
            "demo_conversion":{"version":1,"purpose":"playback"}});
        assert!(filter.filter(&mut header, &props())?);
        assert_eq!(header["paranoid"], true);
        assert_eq!(header["demo_conversion"]["vm_audit"], false);
        assert_eq!(header["demo_conversion"]["version"], 1);
        assert!(header.get("properties").is_none());
        let mut entity = json!({"event":"entity","role":"player","uid":1,"tick":7});
        let before = entity.clone();
        assert!(filter.filter(&mut entity, &props())?);
        assert_eq!(entity, before);
        Ok(())
    }

    #[test]
    fn rejects_invalid_source_deltas_even_for_removed_fields() {
        let first = json!({"reset":true,"count":1,"names":[[1,"unselected"]],"changes":[[1,1,4,45]]});
        for invalid in [
            json!({"count":1,"changes":[[2,1,4,100]]}),
            json!({"count":0}),
            json!({"count":1,"changes":[[1,1,4,5],[1,1,4,6]]}),
            json!({"count":0,"reset":true,"changes":[[1]]}),
            json!({"count":1,"flags":8}),
        ] {
            let mut filter = Filter::default();
            filter.filter(&mut actor(1, 1, first.clone()), &props()).unwrap();
            assert!(filter.filter(&mut actor(1, 2, invalid), &props()).is_err());
        }
        assert!(Filter::default().filter(&mut actor(2, 2, json!({"count":0})), &props()).is_err());
    }
}
