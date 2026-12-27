//! The recorder reads [telemetry] at game startup. Keep the bounds in step
//! with read_config and split in castle-telemetry/src/worker.cpp.
#[derive(Clone, Copy)]
pub(super) enum Kind {
    Toggle,
    Number(u32, u32),
    List(char, usize),
}

#[derive(Clone, Copy)]
pub(super) struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub group: &'static str,
    pub kind: Kind,
}

const fn field(
    group: &'static str,
    key: &'static str,
    kind: Kind,
    label: &'static str,
    help: &'static str,
) -> Field {
    Field {
        group,
        key,
        kind,
        label,
        help,
    }
}

use Kind::{List, Number, Toggle};

pub(super) const FIELDS: &[Field] = &[
    field(
        "Recording",
        "enabled",
        Toggle,
        "Enable recording",
        "Switch off to stop the plugin creating new logs from the next game launch. Existing recordings are kept.",
    ),
    field(
        "Recording",
        "demo",
        Toggle,
        "Use prediction for demos",
        "Save a separate .cctdemo with predictions and corrections. This switch keeps your current capture rules. New Demos require Studio 0.9.2 or newer.",
    ),
    field(
        "Recording",
        "compact_timing",
        Toggle,
        "Omit selected Demo timestamps",
        "Only affects Demos. Keeps tick timing and input, sound and actor timestamps. Some drawing, camera, player name and call timestamps are omitted.",
    ),
    field(
        "Recording",
        "player_names",
        Toggle,
        "Player names",
        "Record display names for P1 to P4. Screen text and script data can still contain names when this is off.",
    ),
    field(
        "Recording",
        "sounds",
        Toggle,
        "Sounds and music",
        "Record which sounds and music the game requests. The microphone is never used.",
    ),
    field(
        "Recording",
        "paranoid",
        Toggle,
        "Paranoid mode",
        "Record detailed script activity and override most capture limits. This can slow the game and produce very large files containing names, text and scripts.",
    ),
    field(
        "Recording",
        "diagnostic_only",
        Toggle,
        "Startup checks only",
        "Create a diagnostic log and stop before recording any gameplay. Leave this off to record a run.",
    ),
    field(
        "Gameplay",
        "rng_enabled",
        Toggle,
        "Random number generation (RNG)",
        "Include generator checkpoints, native draws and random(n) calls for the RNG analysis.",
    ),
    field(
        "Gameplay",
        "rng_sites",
        Toggle,
        "Record random(n) call sites",
        "Logs only. Requires RNG recording. Include the script location and actor for each random(n) call when known.",
    ),
    field(
        "Gameplay",
        "movement_trace",
        Toggle,
        "Record movement requests and results",
        "Logs only. Record up to 32 moves per tick with the requested step, final position and number omitted.",
    ),
    field(
        "Gameplay",
        "clip_player",
        Number(0, 16),
        "Player slot for clip tracing",
        "Logs only. Trace animation clips for one player or ally up to max_players. Set clip_enemy to 0 first. Leave both at 0 to keep tracing off, even in Paranoid mode.",
    ),
    field(
        "Gameplay",
        "clip_enemy",
        Number(0, 512),
        "Enemy slot for clip tracing",
        "Logs only. Trace animation clips for one enemy up to max_enemies. Set clip_player to 0 first. Capture is partial and limited to 128 observations per tick.",
    ),
    field(
        "Gameplay",
        "ordered_inputs",
        Toggle,
        "Record input checks in order",
        "Logs only. Keep the first 128 input checks and their results in order each tick. The summary still covers all checks.",
    ),
    field(
        "Gameplay",
        "combat",
        Toggle,
        "Damage and healing",
        "Record damage and healing calls and the values shown in combat.",
    ),
    field(
        "Gameplay",
        "hitboxes",
        Toggle,
        "Attack checks and hitboxes",
        "Record the game's hit tests for the hitbox overlay and target analysis.",
    ),
    field(
        "Gameplay",
        "projectile_contacts",
        Toggle,
        "Record projectile contacts",
        "Logs only. Requires Attack checks and hitboxes. Record each directly observed projectile target and the result when known.",
    ),
    field(
        "Gameplay",
        "role_evidence",
        Toggle,
        "Enemy roles and slot changes",
        "Record movement, deaths and role changes to help identify behaviour carried over when an enemy slot is reused.",
    ),
    field(
        "Gameplay",
        "weapon_calls",
        Toggle,
        "Weapon stats and appearance",
        "Track the weapon used to set stats separately from the one shown on screen.",
    ),
    field(
        "Gameplay",
        "animal_orbs",
        Toggle,
        "Animal orbs",
        "Track animal companions and their positions.",
    ),
    field(
        "Gameplay",
        "item_drops",
        Toggle,
        "Item drops",
        "Record dropped items and evidence of their source when available.",
    ),
    field(
        "Attributes",
        "all_attributes",
        Toggle,
        "Discover all direct attributes",
        "Look for named attributes on each actor, including fields added by mods. Switch off to use only the property list for attribute tracking.",
    ),
    field(
        "Attributes",
        "properties",
        List(',', 24),
        "Properties to sample every tick",
        "Separate up to 24 names with commas. These fast fields are read even when automatic discovery is off. Removing position or health fields can affect playback.",
    ),
    field(
        "Attributes",
        "intra_tick",
        Toggle,
        "Changes within each tick",
        "Keep the observed order of changes, including values that change back before the tick ends. Switch off for snapshots only.",
    ),
    field(
        "Attributes",
        "stat_arrays",
        Toggle,
        "Resistances and unlocks",
        "With attribute discovery on, read the resistance, combo and magic unlock lists even at depth zero.",
    ),
    field(
        "Attributes",
        "resistances",
        Toggle,
        "Resistances only",
        "Record resistances without requiring attribute discovery or capturing the combo and magic unlock lists.",
    ),
    field(
        "Attributes",
        "attribute_children",
        Toggle,
        "Named child objects",
        "With attribute discovery on, include named children and their direct properties.",
    ),
    field(
        "Attributes",
        "attribute_depth",
        Number(0, 4),
        "Nested object depth",
        "With attribute discovery on, follow nested data objects and lists. Zero stores references only, apart from separately selected children and stat lists.",
    ),
    field(
        "Attributes",
        "attribute_limit",
        Number(16, 4096),
        "Fields per actor",
        "Maximum number of discovered fields to record for each actor per tick. A lower limit may omit properties.",
    ),
    field(
        "Animation",
        "scenery",
        Toggle,
        "Level scenery and placements",
        "Record where the game puts shapes and sprites, including their current frames and draw order. Playback needs these for level artwork.",
    ),
    field(
        "Animation",
        "screens",
        Toggle,
        "Menus and HUD",
        "Include on-screen layers such as the lobby, player HUD and text. These may contain display names.",
    ),
    field(
        "Animation",
        "animation_frames",
        Toggle,
        "Character animation and facing",
        "Track the current character and body frames, plus facing direction when available.",
    ),
    field(
        "Animation",
        "enemy_parts",
        Toggle,
        "Animated enemy parts",
        "With character animation enabled, record the positions and frames of named parts inside enemies.",
    ),
    field(
        "Animation",
        "unnamed_frames",
        Toggle,
        "Unnamed animations",
        "With character animation enabled, include moving parts without names when the plugin can identify them unambiguously.",
    ),
    field(
        "Effects",
        "projectiles",
        Toggle,
        "Projectiles",
        "Track projectiles and their animation frames even when character animation is off.",
    ),
    field(
        "Effects",
        "projectile_impacts",
        Toggle,
        "Projectile impacts",
        "Record the effects that appear when a projectile hits something.",
    ),
    field(
        "Effects",
        "explosions",
        Toggle,
        "Explosions",
        "Include observed explosions such as bomb blasts.",
    ),
    field(
        "Effects",
        "boomerang_trails",
        Toggle,
        "Boomerang trails",
        "Include the afterimages behind a moving boomerang.",
    ),
    field(
        "Effects",
        "splash_magic",
        Toggle,
        "Splash magic",
        "Track area magic effects such as tornadoes.",
    ),
    field(
        "Effects",
        "magic_aura",
        Toggle,
        "Magic auras",
        "Record the aura around a character using magic.",
    ),
    field(
        "Effects",
        "magic_jump",
        Toggle,
        "Magic jumps",
        "Record visual effects created by magic jumps.",
    ),
    field(
        "Effects",
        "dust",
        Toggle,
        "Footstep dust",
        "Include dust effects from character movement.",
    ),
    field(
        "Effects",
        "other_fx",
        Toggle,
        "Other effects",
        "Include additional short-lived effects that have no separate switch.",
    ),
    field(
        "Diagnostics",
        "trace_functions",
        List(',', 16),
        "Functions to trace",
        "Separate up to 16 exact function names with commas. Leave blank for no extra traces. Other capture options can still record calls.",
    ),
    field(
        "Diagnostics",
        "trace_all",
        Toggle,
        "Trace all recognised calls",
        "Request every recognised script call within the call budget. This can increase log size considerably.",
    ),
    field(
        "Diagnostics",
        "diagnostic_properties",
        Toggle,
        "Inspect sample properties",
        "Include extra property details for the root object and sample player and enemy objects. Intended for troubleshooting.",
    ),
    field(
        "Diagnostics",
        "auxiliary_ticks",
        Toggle,
        "All auxiliary ticks",
        "Include every tick from additional game contexts. The usual sampling already keeps actual random calls when RNG capture is on.",
    ),
    field(
        "Diagnostics",
        "world_path",
        List('.', 8),
        "Path to the game world",
        "Separate object names with dots. Keep loader.game.game unless a mod changes the structure. A wrong path can leave the recording without actors.",
    ),
    field(
        "Performance",
        "flush_ms",
        Number(100, 10000),
        "Write interval (ms)",
        "How often the writer flushes buffered data. Shorter intervals reduce how much unsaved data a crash can lose.",
    ),
    field(
        "Performance",
        "max_players",
        Number(10, 16),
        "Player and ally slots",
        "Include slots for NPC allies as well as human players. Increase this if a mod uses slots beyond P10.",
    ),
    field(
        "Performance",
        "max_enemies",
        Number(1, 512),
        "Enemy slots",
        "Maximum number of enemy slots to inspect per tick. A lower limit may leave enemies out of the recording.",
    ),
    field(
        "Performance",
        "snapshot_budget_us",
        Number(100, 10000),
        "Actor scan time (µs)",
        "Time available for the basic actor scan each tick. A short budget can skip actors in busy scenes.",
    ),
    field(
        "Performance",
        "attribute_budget_us",
        Number(100, 15000),
        "Attribute scan time (µs)",
        "Time available for discovered attributes across all actors each tick. A short budget can leave fields missing.",
    ),
    field(
        "Performance",
        "world_budget_us",
        Number(0, u32::MAX),
        "Item and effect scan time (µs)",
        "Time available to scan orbs, items, projectiles and effects. Set zero for no time limit.",
    ),
    field(
        "Performance",
        "placement_budget_us",
        Number(0, u32::MAX),
        "Artwork placement time (µs)",
        "Time available for each level or screen placement pass. Set zero for no time limit.",
    ),
    field(
        "Performance",
        "name_batch",
        Number(16, 4096),
        "Names per batch",
        "Number of script names to look up at once. Smaller batches can delay recognition when a scene loads.",
    ),
    field(
        "Performance",
        "call_budget",
        Number(1, 4096),
        "Traced calls per tick",
        "Limit routine call traces per tick. When the budget runs out, some function calls may be missing.",
    ),
];

/// Ignore unknown keys so a newer plugin's settings can survive an edit.
pub(super) fn validate(key: &str, value: &str) -> Result<(), String> {
    let Some(field) = FIELDS
        .iter()
        .find(|field| field.key.eq_ignore_ascii_case(key))
    else {
        return Ok(());
    };
    let value = value.trim_matches([' ', '\t']);
    let label = field.label;
    match field.kind {
        Toggle if !matches!(value, "0" | "1") => return Err(format!("{label} must be 0 or 1.")),
        Number(min, max) => {
            if !value.bytes().all(|c| c.is_ascii_digit())
                || !value.parse::<u32>().is_ok_and(|n| (min..=max).contains(&n))
            {
                return Err(format!(
                    "{label} must be a whole number from {min} to {max}."
                ));
            }
        }
        List(separator, limit) => {
            let path = field.key == "world_path";
            if value.is_empty() && !path {
                return Ok(());
            }
            // The native buffers hold UTF-8 bytes, including a final NUL.
            if value.len() > 1023 {
                return Err(format!(
                    "{label} exceeds 1,023 UTF-8 bytes. Shorten the list."
                ));
            }
            for (index, part) in value.split(separator).enumerate() {
                if index >= limit {
                    return Err(format!("{label} can contain up to {limit} names."));
                }
                let name = part.trim_matches([' ', '\t']);
                if name.is_empty() {
                    return Err(format!(
                        "{label} has an empty name at position {}.",
                        index + 1
                    ));
                }
                if name.len() > 63 {
                    return Err(format!(
                        "Name {} in {label} exceeds 63 UTF-8 bytes.",
                        index + 1
                    ));
                }
                if name.chars().any(char::is_control)
                    || name.starts_with(['"', '\''])
                    || name.ends_with(['"', '\''])
                {
                    return Err(format!(
                        "Enter {label} without quotes or control characters."
                    ));
                }
                if path && name.contains([',', '/', '\\', '[', ']']) {
                    return Err(
                        "Separate the game world object names with dots, as in loader.game.game."
                            .into(),
                    );
                }
            }
        }
        Toggle => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn covers_the_distributed_ini_once_and_accepts_its_defaults() {
        let mut keys = BTreeSet::new();
        for line in include_str!("../../../../castle-telemetry/castle-telemetry.ini").lines() {
            if line.starts_with([';', '[']) || line.trim().is_empty() {
                continue;
            }
            let (key, value) = line.split_once('=').unwrap();
            assert!(keys.insert(key));
            validate(key, value).unwrap();
        }
        assert_eq!(keys.len(), FIELDS.len());
        assert_eq!(keys, FIELDS.iter().map(|field| field.key).collect());
    }

    #[test]
    fn numeric_fields_check_both_native_bounds() {
        for field in FIELDS {
            let (lo, hi) = match field.kind {
                Number(lo, hi) => (lo, hi),
                Toggle => (0, 1),
                List(..) => continue,
            };
            for n in [lo, hi] {
                validate(field.key, &n.to_string()).unwrap();
            }
            for n in [lo as i64 - 1, hi as i64 + 1] {
                assert!(
                    validate(field.key, &n.to_string()).is_err(),
                    "{}",
                    field.key
                );
            }
            assert!(validate(field.key, "2.1").is_err());
            assert!(validate(field.key, "1\nenabled=0").is_err());
        }
        assert!(validate("ENABLED", "yes").is_err());
        validate("future_plugin_key", "custom").unwrap();
    }

    #[test]
    fn checks_names_and_full_list_in_utf8_bytes() {
        for key in ["properties", "trace_functions"] {
            validate(key, "").unwrap();
            validate(key, "a, b").unwrap();
            let name = "a".repeat(63);
            let full = vec![name; 16].join(",");
            assert_eq!(full.len(), 1023);
            validate(key, &full).unwrap();
            let cap = if key == "properties" { 24 } else { 16 };
            validate(key, &vec!["x"; cap].join(",")).unwrap();
            for invalid in [
                full.replacen(',', ", ", 1),
                "é".repeat(32),
                vec!["x"; cap + 1].join(","),
            ] {
                assert!(validate(key, &invalid).is_err());
            }
            for invalid in ["a,,b", "a, ", "x\n[evil]", "x\0", "\"x\""] {
                assert!(validate(key, invalid).is_err());
            }
        }
        validate("world_path", "a.b.c.d.e.f.g.h").unwrap();
        for path in [
            "",
            "world..game",
            ".game",
            "loader/game",
            "a.b.c.d.e.f.g.h.i",
        ] {
            assert!(validate("world_path", path).is_err());
        }
    }
}
