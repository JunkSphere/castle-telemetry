//! Optional playback exports only. Missing event clocks stay absent. Never
//! substitute the tick clock for a sample or change a tick's first fallback.
use serde_json::Value;

const EVENTS: [&str; 9] = [
    "visual_tree", "screen_tree", "display_tree", "display_text", "attack_tree",
    "camera_state", "player_name", "call_enter", "call_exit",
];

#[derive(Default)]
pub(super) struct Timing {
    // If contexts alternate we conservatively keep additional clocks.
    // This avoids building an unbounded history for mixed-context files.
    anchor: Option<(u64, u64)>,
}

impl Timing {
    pub(super) fn apply(&mut self, event: &str, fields: &mut serde_json::Map<String, Value>) {
        let Some(clock) = fields.get("qpc").and_then(Value::as_u64) else { return };
        let Some(context) = fields.get("context").and_then(Value::as_u64) else { return };
        let Some(tick) = fields.get("tick").and_then(Value::as_u64) else { return };
        let key = (context, tick);
        if self.anchor == Some(key) && EVENTS.contains(&event) {
            fields.remove("qpc");
        } else if clock != 0 {
            self.anchor = Some(key);
        } else if event == "tick_end" {
            self.anchor = None;
        }
    }
}

pub(super) fn describe(row: &mut Value, compact: bool) {
    let previous = row["demo_conversion"]["event_timing_omitted"].clone();
    let mut conversion = serde_json::json!({"version":1, "purpose":"playback"});
    if compact || previous.is_array() {
        let mut events = previous.as_array().cloned().unwrap_or_default();
        if compact {
            for event in EVENTS {
                if !events.iter().any(|v| v == event) {
                    events.push(Value::from(event));
                }
            }
        }
        conversion["derived"] = Value::Bool(true);
        conversion["event_timing_omitted"] = Value::Array(events);
    }
    row["demo_conversion"] = conversion;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keeps_fallback_clocks_input_actor_sound_and_call_duration() {
        let mut policy = Timing::default();
        let mut clock = |event: &str, ctx: u64, tick: u64, qpc: u64| {
            let mut row = json!({"context":ctx,"tick":tick,"qpc":qpc,"duration_qpc":43});
            policy.apply(event, row.as_object_mut().unwrap());
            assert_eq!(row["duration_qpc"], 43);
            row.get("qpc").and_then(Value::as_u64)
        };
        assert_eq!(clock("display_tree", 1, 1, 0), Some(0));
        assert_eq!(clock("camera_state", 1, 1, 5), Some(5));
        for name in EVENTS { assert_eq!(clock(name, 1, 1, 7), None); }
        for name in ["entity", "appearance", "input_state", "sound", "tick_begin", "tick_end", "unknown"] {
            assert_eq!(clock(name, 1, 1, 9), Some(9));
        }
        assert_eq!(clock("visual_tree", 2, 1, 11), Some(11));
        assert_eq!(clock("visual_tree", 1, 2, 12), Some(12));
        assert_eq!(clock("tick_end", 1, 2, 0), Some(0));
        assert_eq!(clock("display_tree", 1, 2, 13), Some(13));
    }

    #[test]
    fn reexport_keeps_the_disclosure() {
        let mut header = json!({});
        describe(&mut header, false);
        assert!(header["demo_conversion"].get("event_timing_omitted").is_none());
        describe(&mut header, true);
        let saved = header.clone();
        describe(&mut header, false);
        assert_eq!(header, saved);
        describe(&mut header, true);
        assert_eq!(header, saved);
    }
}
