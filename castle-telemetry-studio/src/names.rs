// The writer escapes VM bytes individually. Prefer UTF-8 when all bytes form
// valid UTF-8. Keep the original byte-preserving text otherwise.
use serde_json::Value;
pub fn decoded(text: &str) -> String {
    if text.is_ascii() {
        return text.to_owned();
    }
    let raw: Option<Vec<u8>> = text
        .chars()
        .map(|ch| u8::try_from(ch as u32).ok())
        .collect();
    raw.and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_else(|| text.to_owned())
}
pub fn name(v: &Value) -> Option<(u64, String)> {
    if v["event"] != "player_name" || v["string_status"] != 1 {
        return None;
    }
    let slot = v["slot"].as_u64().filter(|s| (1..=4).contains(s))?;
    let mut s = decoded(v["name"].as_str()?);
    if matches!(
        v["source"].as_str(),
        Some("hud" | "hud_field" | "lobby_field")
    ) {
        if matches!(&*s, "Gamertag" | "MMMMMMMMMMMMMMM") {
            return None;
        }
        if let Some((start, suffix)) = s.rsplit_once(" (")
            && let Some(n) = suffix.strip_suffix(')').and_then(|n| n.parse::<u64>().ok())
        {
            if n != slot {
                return None;
            }
            s = start.to_owned();
        }
    }
    let s = s.replace(char::is_control, " ");
    (!s.trim().is_empty()).then_some((slot, s))
}
pub fn at(rows: &[Value], slot: u64) -> Option<String> {
    rows.iter()
        .rev()
        .filter(|v| v["event"] == "player_name" && v["slot"] == slot)
        .filter_map(name)
        .next()
        .map(|(_, n)| n)
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn slot_specific_no_fabrication_or_stale_names() {
        let rows = vec![
            json!({"event":"player_name","source":"hud","slot":2,"name":"One (2)","string_status":1}),
            json!({"event":"player_name","slot":1,"name":"RenÃ©","source":"GetPlayerGamerTag","string_status":1}),
            json!({"event":"player_name","slot":3,"name":"Wrong (2)","source":"hud","string_status":1}),
            json!({"event":"player_name","slot":4,"name":"incomplete","string_status":2}),
        ];
        assert_eq!(at(&rows, 1).as_deref(), Some("René"));
        assert_eq!(at(&rows, 2).as_deref(), Some("One"));
        assert!(at(&rows, 3).is_none() && at(&rows, 4).is_none() && at(&[], 2).is_none());
    }
}
