//! Verification is a subset of logs. Demo is an explicit predictive format.
//! Compare effective capture coverage, never the file name or an exact INI.
use crate::session::Info;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

const CHANNELS: &[&str] = &[
    "enabled", "screens", "player_names", "sounds", "hitboxes", "role_evidence",
    "combat", "scenery", "rng_enabled", "all_attributes", "intra_tick", "stat_arrays",
    "animation_frames", "enemy_parts", "unnamed_frames", "weapon_calls", "animal_orbs",
    "item_drops", "projectiles", "splash_magic", "magic_aura", "magic_jump", "dust",
    "boomerang_trails", "explosions", "projectile_impacts", "other_fx",
];

// Zero removes the cutoff for the two placement scans only. File flushing,
// discovery batch size and the path to the world are not capture channels.
// A complete scan at the previous 2000 µs actor budget still qualifies.
const LIMITS: &[(&str, u64)] = &[
    ("world_budget_us", 0), ("placement_budget_us", 0), ("max_players", 10),
    ("max_enemies", 256), ("call_budget", 128), ("snapshot_budget_us", 2000),
    ("attribute_limit", 4096), ("attribute_budget_us", 2500),
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Log,
    Verification,
    Demo,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Assessment {
    pub kind: Kind,
    /// Required settings and the smallest changes that restore coverage.
    pub missing: BTreeMap<&'static str, String>,
    pub unknown: Vec<&'static str>,
    pub extract: bool,
    pub issues: Vec<&'static str>,
    /// First actor scan cut short, in file order (context, tick).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_actor_timeout: Option<(u64, u64)>,
}

impl Assessment {
    fn check(&mut self, key: &'static str, ok: Option<bool>, required: impl ToString) {
        match ok {
            Some(true) => {}
            Some(false) => { self.missing.insert(key, required.to_string()); }
            None => self.unknown.push(key),
        }
    }

    fn settings(header: &Value) -> Self {
        let mut result = Self::default();
        if crate::demo::is_demo_header(header) {
            result.kind = Kind::Demo;
            return result;
        }
        for key in ["demo", "diagnostic_only"] {
            result.check(key, header[key].as_bool().map(|v| !v), 0);
        }
        for &key in CHANNELS {
            // Expanding every top-level array already includes all stat arrays.
            if key == "stat_arrays" && header["attribute_depth"].as_u64().is_some_and(|v| v >= 1) {
                continue;
            }
            result.check(key, header[key].as_bool(), 1);
        }
        for &(key, minimum) in LIMITS {
            let ok = header[key].as_u64().map(|n| if minimum == 0 { n == 0 } else { n >= minimum });
            result.check(key, ok, minimum);
        }
        result.names(header, "properties", &["x", "y", "health", "active", "alive", "health_max", "body_y"]);
        if header["trace_all"] != true {
            // The combat observer unconditionally traces f_Damage.
            result.names(header, "trace_functions", &["f_NewEnemy", "f_InsertEnemy"]);
        }
        if result.missing.is_empty() && result.unknown.is_empty() {
            result.kind = Kind::Verification;
        }
        result
    }

    fn names(&mut self, header: &Value, key: &'static str, required: &[&str]) {
        let Some(names) = header[key].as_array().filter(|v| v.iter().all(Value::is_string)) else {
            self.unknown.push(key);
            return;
        };
        let absent: Vec<_> = required.iter().copied()
            .filter(|&name| !names.iter().any(|item| item.as_str() == Some(name)))
            .collect();
        if !absent.is_empty() {
            self.missing.insert(key, absent.join(","));
        }
    }

    /// Preview exactly the overrides made by read_config. Recorded headers are
    /// already effective and must never get missing settings filled in this way.
    pub fn draft(values: &BTreeMap<String, String>) -> Self {
        let on = |k: &str| values.get(k).is_some_and(|v| v == "1");
        let forced = on("paranoid");
        let mut header = serde_json::json!({
            "demo": on("demo"), "diagnostic_only": on("diagnostic_only"),
            "trace_all": forced || on("trace_all"),
            "attribute_depth": values.get("attribute_depth").and_then(|v| v.parse::<u64>().ok()),
        });
        for &key in CHANNELS {
            let overridden = forced && !matches!(key, "enabled" | "player_names" | "sounds");
            header[key] = (overridden || on(key)).into();
        }
        for &(key, minimum) in LIMITS {
            header[key] = if forced { Some(minimum) } else {
                values.get(key).and_then(|v| v.parse::<u64>().ok())
            }.into();
        }
        for key in ["properties", "trace_functions"] {
            let names: Vec<_> = values.get(key).into_iter().flat_map(|v| v.split(','))
                .map(str::trim).filter(|v| !v.is_empty()).collect();
            header[key] = serde_json::json!(names);
        }
        Self::settings(&header)
    }

    /// Assess once on open. An eligible configuration cannot certify a partial
    /// recording, and a complete log says nothing about who played the game.
    pub fn recording(info: &Info, gaps: Gaps) -> Self {
        let find = |name: &str| info.metadata.iter().find(|m| m["event"] == name);
        let Some(header) = find("session") else {
            return Self { unknown: vec!["session"], ..Self::default() };
        };
        let mut result = Self::settings(header);
        if result.kind == Kind::Demo { return result; }
        result.extract = header.get("selection").is_some() || header.get("compact_copy").is_some()
            || find("recovery").is_some();
        let issues = &mut result.issues;
        if info.counts.get("session") != Some(&1) || info.counts.get("stopped") != Some(&1)
            || !info.closed || info.incomplete_container || !info.normal_exit
            || find("disabled").is_some() || find("diagnostic_complete").is_some()
        {
            issues.push("session");
        }
        if let Some(stop) = find("stopped") {
            for key in ["process_exit_code", "dropped_records", "file_errors", "read_faults",
                "thread_skips", "context_overflow", "placement_timeouts", "rng_dropped",
                "rng_read_faults", "rng_overlaps", "rng_descriptor_mismatches", "rng_file_errors"]
            {
                match stop[key].as_u64() {
                    Some(0) => {}
                    Some(_) => issues.push(key),
                    None => result.unknown.push(key),
                }
            }
        }
        if !info.context_details.values().any(|c| c.snapshots > 0 && c.entity_ticks > 0)
            || info.attributes.samples == 0
        {
            issues.push("gameplay");
        }
        if info.attributes.partial > 0 { issues.push("attribute_partial"); }
        if gaps.sequence { issues.push("seq"); }
        if gaps.calls { issues.push("skipped_calls"); }
        if gaps.writes || !gaps.pending.is_empty() { issues.push("write_flags"); }
        if gaps.no_counts && header["intra_tick"] == true { result.unknown.push("writes"); }
        result.first_actor_timeout = gaps.first_actor_timeout;
        if gaps.snapshots { issues.push("tick_end.flags"); }
        if info.rng_bytes == 0 || !info.rng_clean || info.verified_ticks == 0
            || info.coherence.report(None).status != "Coherent"
        {
            issues.push("rng");
        }
        if result.extract || !issues.is_empty() || !result.unknown.is_empty() {
            result.kind = Kind::Log;
        }
        result
    }
}

#[derive(Default)]
pub struct Gaps {
    seq: u64,
    sequence: bool,
    calls: bool,
    writes: bool,
    snapshots: bool,
    first_actor_timeout: Option<(u64, u64)>,
    no_counts: bool,
    // One current write count per runtime. Interleaved timelines can use
    // the same tick number. Discard each counter as soon as the tick ends.
    pending: BTreeMap<u64, (u64, u64)>,
}

impl Gaps {
    pub fn observe(&mut self, event: &str, row: &Value) {
        if let Some(n) = row["seq"].as_u64() {
            self.sequence |= self.seq.checked_add(1) != Some(n);
            self.seq = n;
        }
        if event == "scene_state" && row["reason"] == "world_unavailable" {
            self.snapshots = true;
        }
        if !matches!(event, "tick_end" | "attribute_writes" | "diagnostic") { return; }
        let context = row["context"].as_u64().unwrap_or_default();
        let tick = row["tick"].as_u64().unwrap_or_default();
        if event == "diagnostic" {
            // The recorder closes the previous advance without a tick_end.
            if row["message"] == "multiple_root_advances_in_node_update" {
                self.pending.remove(&context);
            }
            return;
        }
        if event == "attribute_writes" {
            let Some(rows) = row["changes"].as_array() else {
                self.writes = true;
                return;
            };
            let (t, count) = self.pending.entry(context).or_insert((tick, 0));
            self.writes |= *t != tick || row["flags"].as_u64().unwrap_or(0) != 0;
            for change in rows {
                *count += 1;
                self.writes |= change[0].as_u64() != Some(*count);
            }
            return;
        }
        let (t, count) = self.pending.remove(&context).unwrap_or((tick, 0));
        self.writes |= t != tick || row["writes"].as_u64().is_some_and(|n| n != count);
        self.no_counts |= row["writes"].as_u64().is_none() || row["write_flags"].as_u64().is_none();
        self.calls |= row["skipped_calls"].as_u64().unwrap_or(0) != 0;
        self.writes |= row["write_flags"].as_u64().unwrap_or(0) != 0;
        // Menu/map transitions, indexing names and multiple root advances
        // are expected. Check the actual incomplete snapshot bits.
        let flags = row["flags"].as_u64().unwrap_or(u64::MAX);
        if flags != u64::MAX && flags & 16 != 0 && self.first_actor_timeout.is_none() {
            self.first_actor_timeout = row["context"].as_u64().zip(row["tick"].as_u64());
        }
        self.snapshots |= flags & (8 | 16 | 32 | 128 | 256 | 512 | 1024 | 2048) != 0
            || (flags & 4 != 0 && flags & 2 == 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn defaults() -> BTreeMap<String, String> {
        include_str!("../../castle-telemetry/castle-telemetry.ini").lines()
            .filter(|line| !line.starts_with(';'))
            .filter_map(|line| line.split_once('='))
            .map(|(k, v)| (k.into(), v.into())).collect()
    }

    #[test]
    fn removing_any_required_channel_makes_a_log_while_supersets_still_qualify() {
        let mut v = defaults();
        assert_eq!(Assessment::draft(&v).kind, Kind::Verification);
        for (key, value) in defaults() {
            if value == "1" {
                v.insert(key.clone(), "0".into());
                let r = Assessment::draft(&v);
                assert_eq!(r.kind, Kind::Log, "{key}");
                assert!(r.missing.contains_key(key.as_str()));
                v.insert(key, value);
            }
        }
        assert_eq!(v["snapshot_budget_us"], "4000");
        v.insert("snapshot_budget_us".into(), "2000".into());
        assert_eq!(Assessment::draft(&v).kind, Kind::Verification);
        for &(key, n) in LIMITS {
            assert_eq!(v[key], n.to_string(), "{key}");
            v.insert(key.into(), if n == 0 { "1".to_owned() } else { (n - 1).to_string() });
            assert_eq!(Assessment::draft(&v).kind, Kind::Log);
            v.insert(key.into(), n.to_string());
        }
        v.insert("properties".into(), "extra, health, x, y, alive, active, health_max, body_y".into());
        v.insert("trace_functions".into(), "f_InsertEnemy,f_NewEnemy,f_MyMod".into());
        v.insert("auxiliary_ticks".into(), "1".into());
        v.insert("max_enemies".into(), "512".into());
        v.insert("flush_ms".into(), "800".into());
        assert_eq!(Assessment::draft(&v).kind, Kind::Verification);
        v.insert("trace_functions".into(), "f_MyMod".into());
        assert_eq!(Assessment::draft(&v).kind, Kind::Log);
        v.insert("trace_all".into(), "1".into());
        assert_eq!(Assessment::draft(&v).kind, Kind::Verification);
        v.insert("demo".into(), "1".into());
        assert_eq!(Assessment::draft(&v).kind, Kind::Demo);
    }

    #[test]
    fn respects_actual_recorder_overrides_and_does_not_apply_them_to_incomplete_headers() {
        let mut v = defaults();
        v.insert("paranoid".into(), "1".into());
        v.insert("rng_enabled".into(), "0".into());
        assert_eq!(Assessment::draft(&v).kind, Kind::Verification);
        v.insert("player_names".into(), "0".into());
        assert_eq!(Assessment::draft(&v).kind, Kind::Log);
        let old = Assessment::settings(&json!({"paranoid":true, "demo":false}));
        assert_eq!(old.kind, Kind::Log);
        assert!(old.unknown.contains(&"rng_enabled"));
        assert_eq!(Assessment::settings(&json!({"demo":true})).kind, Kind::Demo);
    }

    #[test]
    fn checks_write_counts_and_order_by_runtime_without_confusing_root_advances() {
        let mut gaps = Gaps::default();
        gaps.observe("scene_state", &json!({"reason":"loader_not_ready"}));
        assert!(!gaps.snapshots);
        gaps.observe("scene_state", &json!({"reason":"world_unavailable"}));
        assert!(gaps.snapshots);
        let write = json!({"context":1,"tick":4,"changes":[[1],[2]]});
        let end = json!({"context":1,"tick":4,"writes":2,"flags":0,"write_flags":0});
        gaps.observe("attribute_writes", &write);
        gaps.observe("tick_end", &json!({"context":2,"tick":4,"writes":0,"flags":0,"write_flags":0}));
        gaps.observe("tick_end", &end);
        assert!(!gaps.writes && gaps.pending.is_empty());
        gaps.observe("attribute_writes", &write);
        gaps.observe("diagnostic", &json!({"context":1,"message":"multiple_root_advances_in_node_update"}));
        assert!(!gaps.writes && gaps.pending.is_empty());
        gaps.observe("tick_end", &end);
        assert!(gaps.writes);
        let mut gaps = Gaps::default();
        gaps.observe("attribute_writes", &json!({"context":1,"tick":4,"changes":[[1],[3]]}));
        assert!(gaps.writes);
    }

    #[test]
    fn clean_log_qualifies_until_capture_is_lost_or_converted() {
        let mut header = json!({"event":"session", "demo":false, "diagnostic_only":false,
            "trace_all":true, "properties":["x","y","health","active","alive","health_max","body_y"]});
        for &key in CHANNELS { header[key] = true.into(); }
        for &(key, value) in LIMITS { header[key] = value.into(); }
        let end = json!({"event":"stopped","process_exit_code":0,"dropped_records":0,"file_errors":0,
            "read_faults":0,"thread_skips":0,"context_overflow":0,"placement_timeouts":0,
            "rng_dropped":0,"rng_read_faults":0,"rng_overlaps":0,"rng_descriptor_mismatches":0,
            "rng_file_errors":0});
        let mut info = Info {
            metadata: vec![header,end], contexts: vec![1], closed:true, normal_exit:true,
            rng_clean:true, rng_bytes:576, verified_ticks:1,
            coherence: crate::rng::coherence::tests::coherent_sample(),
            ..Info::default()
        };
        info.counts.insert("session".into(), 1);
        info.counts.insert("stopped".into(), 1);
        info.context_details.entry(1).or_default().entity_ticks = 1;
        info.attributes.samples = 3;
        let check = |i: &Info| Assessment::recording(i, Gaps::default()).kind;
        assert_eq!(check(&info), Kind::Log);
        info.context_details.entry(1).or_default().snapshots = 1;
        assert_eq!(check(&info), Kind::Verification);
        info.metadata[1]["dropped_records"] = 1.into();
        assert_eq!(check(&info), Kind::Log);
        info.metadata[1]["dropped_records"] = 0.into();
        info.metadata[0]["selection"] = json!({"first":1,"last":42});
        assert_eq!(check(&info), Kind::Log);
        info.metadata[0].as_object_mut().unwrap().remove("selection");
        info.rng_clean = false;
        assert_eq!(check(&info), Kind::Log);
        info.rng_clean = true;
        let mut gaps = Gaps::default();
        gaps.observe("tick_end", &json!({"flags":2,"skipped_calls":0,"writes":0,"write_flags":0,"seq":1}));
        assert_eq!(Assessment::recording(&info,gaps).kind, Kind::Verification);
        let mut gaps = Gaps::default();
        gaps.observe("tick_end", &json!({"flags":16,"context":7,"tick":42,"skipped_calls":0,"writes":0,"write_flags":0,"seq":1}));
        let r = Assessment::recording(&info, gaps);
        assert_eq!(r.kind, Kind::Log);
        assert_eq!(r.issues, ["tick_end.flags"]);
        assert_eq!(r.first_actor_timeout, Some((7, 42)));
        assert!(r.missing.is_empty() && r.unknown.is_empty());
        let mut gaps = Gaps::default();
        gaps.observe("tick_end", &json!({"flags":16,"skipped_calls":4,"write_flags":1,"seq":2}));
        let r = Assessment::recording(&info,gaps);
        assert_eq!(r.kind, Kind::Log);
        assert_eq!(r.issues, ["seq","skipped_calls","write_flags","tick_end.flags"]);
        info.metadata[0]["demo"] = true.into();
        assert_eq!(check(&info), Kind::Demo);
    }
}
