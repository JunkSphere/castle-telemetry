//! Join random(n) results to draws by recorded IDs. Native sequence
//! numbers, dispatch IDs and RNG wrapper IDs are separate namespaces.
use super::*;
#[derive(Default)]
pub(super) struct Panel {
    mode: u8,
    selected: Option<(u32, u64, u64)>,
    raw: bool,
}
impl Panel {
    pub(super) fn focus(&mut self, ctx: u32, t: u64, seq: u64) {
        self.mode = 3;
        self.selected = Some((ctx, t, seq));
    }
}
fn number(v: &Value) -> String {
    if v.is_number() {
        // Keep large native counters as integers instead of going through f64.
        attributes::value_text(v)
    } else {
        v.as_str().unwrap_or("—").to_owned()
    }
}
#[test]
fn native_counters_keep_every_digit() {
    assert_eq!(number(&Value::from(u64::MAX)), u64::MAX.to_string());
    assert_eq!(number(&Value::from(-3135.073486328125)), "-3135.073486328125");
    assert_eq!(number(&Value::Null), "—");
}

fn source(v: &Value) -> &'static str {
    match v["decoded"]["source"].as_u64() {
        Some(1) => "random(n)",
        Some(2) => "Math.random",
        _ => "Other native",
    }
}
fn parent<'a>(v: &Value, d: &'a Detail) -> Option<&'a Value> {
    let id = v["decoded"]["parent_as_call"].as_u64().filter(|x| *x > 0)?;
    d.records
        .iter()
        .find(|r| r["event"] == "call_enter" && r["call_id"] == id)
}
// The tick reader has already separated contexts. Duplicate or missing IDs
// are ambiguous. Never join on a timestamp, bound or enclosing AS call.
type Sites<'a> = BTreeMap<u64, Option<&'a Value>>;

fn sites(records: &[Value]) -> Sites<'_> {
    let mut index = Sites::new();
    for row in records {
        if row["event"] == "rng_site"
            && let Some(id) = row["rng_call_id"].as_u64().filter(|&id| id != 0)
        {
            index.entry(id).and_modify(|slot| *slot = None).or_insert(Some(row));
        }
    }
    index
}

fn operation_id(v: &Value) -> Option<u64> {
    // State checkpoints have their own ID sequence.
    if !matches!(v["event"].as_str(), Some("rng_random_n" | "rng_draw" | "rng_string_arg")) {
        return None;
    }
    v["call_id"].as_u64().filter(|&id| id != 0)
}

fn site<'a>(v: &Value, index: &Sites<'a>) -> Option<&'a Value> {
    index.get(&operation_id(v)?).copied().flatten()
}

fn describe(v: &Value, d: &Detail, index: &Sites<'_>) -> String {
    let z = &v["decoded"];
    let action = match v["event"].as_str().unwrap_or("") {
        "rng_random_n" => {
            let arg = if v["flags"].as_u64().unwrap_or(0) & 64 != 0 {
                "undefined".into()
            } else {
                let s = number(&z["argument"]["value"]);
                if s == "—" {
                    d.rng
                        .iter()
                        .find(|s| s["event"] == "rng_string_arg" && s["call_id"] == v["call_id"])
                        .and_then(|s| s["decoded"]["text"].as_str())
                        .map_or(s, |s| format!("{s:?}"))
                } else {
                    s
                }
            };
            format!(
                "random({arg}) → {}     {} draws",
                number(&z["result"]["value"]),
                number(&z["draws"])
            )
        }
        "rng_draw" => format!(
            "{}     raw {}     draw #{}",
            source(v),
            z["raw_output"],
            z["ordinal"]
        ),
        "rng_seed" => format!("Reseed   {}", z["seed_argument"]),
        "rng_tick_begin" => "Start of tick".into(),
        "rng_tick_end" => "End of tick".into(),
        "rng_state" => "Full state checkpoint".into(),
        "rng_state_words" => format!("Checkpoint words from {}", z["word_offset"]),
        "rng_string_arg" => format!("String argument {}", z["text"]),
        _ => v["event"].as_str().unwrap_or("Record").to_owned(),
    };
    if let Some(s) = site(v, index) {
        let location = s["function"].as_str().or_else(|| s["code_hash"].as_str()).unwrap_or("?");
        let offset = s["offset"].as_u64().map(|n| {
            let marker = if s["offset_source"] == "cursor_candidate" { "?" } else { "" };
            format!("+{n}{marker}")
        }).unwrap_or_default();
        let receiver = match (s["attribution"].as_str(), s["uid"].as_u64()) {
            (Some("actor"), Some(id)) if id > 0 => format!("UID {id}"),
            (Some("global"), None) => "global".into(),
            _ => "unknown".into(),
        };
        let mut name = format!("#{}    {action}   {location}{offset} · {receiver}", v["seq"]);
        if let Some(args) = s["actor_args"].as_array() {
            for arg in args.iter().take(8) {
                if let (Some(i @ 0..=7), Some(uid @ 1..)) =
                    (arg["index"].as_u64(), arg["uid"].as_u64())
                {
                    name.push_str(&format!(" · arg[{i}] UID {uid}"));
                }
            }
        }
        if v["event"] == "rng_random_n"
            && let Some(status @ ("partial" | "snapshot_rejected" | "snapshot_missing"
                | "dispatch_mismatch" | "depth_mismatch" | "actor_changed")) =
                s["actor_arg_status"].as_str()
        {
            name.push_str(&format!(" · args: {status}"));
        }
        return name;
    }
    let caller = parent(v, d).and_then(|p| p["name"].as_str()).unwrap_or("");
    format!("#{}    {action}   {caller}", v["seq"])
}
#[test]
fn same_tick_calls_use_the_rng_id_even_without_a_parent_or_draw() {
    use serde_json::json;
    let call = |id| json!({"event":"rng_random_n","seq":id,"qpc":98,"call_id":id,
        "decoded":{"argument":{"value":1},"result":{"value":0},"draws":0}});
    let row = |id, actor| json!({"event":"rng_site","qpc":98,"rng_call_id":id,
        "function":"choose","offset":0,"attribution":"actor","uid":actor});
    let d = Detail {
        context: 2, tick: 7, state: None, state_phase: String::new(),
        records: vec![
            row(4, 12), row(3, 11),
            json!({"event":"rng_site","rng_call_id":5,"attribution":"global"}),
            json!({"event":"rng_site","rng_call_id":6,"attribution":"unknown"}),
            row(7, 15), row(7, 16),
            json!({"event":"rng_site","rng_call_id":10,"function":"f_EnemyMagicClock",
                "attribution":"global","uid":null,"actor_args":[{"index":0,"uid":52}]}),
            json!({"event":"rng_site","rng_call_id":9,"function":"f_EnemyMagicClock",
                "attribution":"global","uid":null,"actor_args":[{"index":0,"uid":51}]}),
            json!({"event":"rng_site","rng_call_id":11,"attribution":"unknown",
                "actor_args":[{"index":0,"uid":52},{"index":2,"uid":51}]}),
        ],
        rng: vec![call(3), call(4)],
    };
    let index = sites(&d.records);
    let first = describe(&d.rng[0], &d, &index);
    assert!(first.contains("random(1) → 0") && first.ends_with("choose+0 · UID 11"));
    assert!(describe(&d.rng[1], &d, &index).ends_with("choose+0 · UID 12"));
    assert!(describe(&call(5), &d, &index).ends_with(" · global"));
    assert!(describe(&call(6), &d, &index).ends_with(" · unknown"));
    assert!(site(&call(7), &index).is_none());
    assert!(site(&call(8), &index).is_none());
    assert!(describe(&call(9), &d, &index).ends_with("f_EnemyMagicClock · global · arg[0] UID 51"));
    assert!(describe(&call(10), &d, &index).ends_with("f_EnemyMagicClock · global · arg[0] UID 52"));
    assert!(describe(&call(11), &d, &index).ends_with("unknown · arg[0] UID 52 · arg[2] UID 51"));
    assert!(site(&json!({"event":"rng_state","call_id":3}), &index).is_none());
    assert_eq!(site(&json!({"event":"rng_draw","call_id":4}), &index).unwrap()["uid"], 12);
}

#[test]
fn actor_argument_diagnostics_only_flag_incomplete_calls() {
    use serde_json::json;
    let call = json!({"event":"rng_random_n","call_id":7,"seq":15,
        "decoded":{"argument":{"value":1},"result":{"value":0},"draws":0}});
    let mut detail = Detail {
        context: 2, tick: 7, state: None, state_phase: String::new(), rng: vec![],
        records: vec![json!({"event":"rng_site","rng_call_id":7,
            "function":"choose","attribution":"global"})],
    };
    let label = |d: &Detail| describe(&call, d, &sites(&d.records));
    let original = label(&detail);
    assert!(original.ends_with("choose · global"));
    for status in ["no_args", "no_actor"] {
        detail.records[0]["actor_arg_status"] = json!(status);
        assert_eq!(label(&detail), original);
    }
    for status in ["snapshot_rejected", "snapshot_missing", "dispatch_mismatch",
                   "depth_mismatch", "actor_changed"] {
        detail.records[0]["actor_arg_status"] = json!(status);
        assert_eq!(label(&detail), format!("{original} · args: {status}"));
    }
    detail.records[0]["actor_args"] = json!([{"index":0,"uid":51}]);
    detail.records[0]["actor_arg_status"] = json!("verified");
    assert_eq!(label(&detail), format!("{original} · arg[0] UID 51"));
    detail.records[0]["actor_arg_status"] = json!("partial");
    assert_eq!(label(&detail), format!("{original} · arg[0] UID 51 · args: partial"));
}

impl App {
    pub(super) fn random_inspector(&mut self, ui: &mut egui::Ui) {
        let Some((d, info)) = self.detail.as_ref().zip(self.info.as_ref()) else {
            return;
        };
        if info.demo_without_rng() {
            ui.label(crate::gui::i18n::tr("This Demo contains no RNG data. Chance checks and RNG coherence are unavailable."));
            return;
        }
        let mut seek = None;
        let ticks = info
            .random_ticks
            .get(&d.context)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let prev = ticks
            .partition_point(|&t| t < d.tick)
            .checked_sub(1)
            .map(|i| ticks[i]);
        let next = ticks.get(ticks.partition_point(|&t| t <= d.tick)).copied();
        let mut goto = None;
        let p = &mut self.random;
        let index = sites(&d.records);
        let count = |k: &str| d.rng.iter().filter(|v| v["event"] == k).count();
        let calls = count("rng_random_n");
        let draws = count("rng_draw");
        // Keep the controls at the left edge. Growing counters and state details
        // must not push controls or the event list down a row during playback.
        egui::ScrollArea::horizontal().id_salt("rng-activity").show(ui, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(prev.is_some(), egui::Button::new(crate::gui::i18n::tr("Previous roll")))
                    .clicked()
                {
                    seek = prev;
                }
                if ui
                    .add_enabled(next.is_some(), egui::Button::new(crate::gui::i18n::tr("Next roll")))
                    .clicked()
                {
                    seek = next;
                }
                ui.strong(format!(
                    "Tick {}   ·   {calls} random(n) calls   ·   {draws} native draws   ·   {} reseeds",
                    d.tick,
                    count("rng_seed")
                ));
            });
            ui.horizontal(|ui| {
                let copy = ui.add_enabled(d.state.is_some(), egui::Button::new(crate::gui::i18n::tr("Copy state")).small());
                if let Some(v) = &d.state {
                    if copy.clicked() {
                        ui.ctx().copy_text(v.to_string());
                    }
                    ui.monospace(format!(
                        "MT index {}   /   {} words     ·     {}",
                        v["mt_index"],
                        v["words"].as_array().map_or(0, Vec::len),
                        d.state_phase
                    ));
                } else {
                    ui.weak(crate::gui::i18n::tr("State unavailable at this boundary. Recorded calls are still listed."));
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            ui.weak(format!(
                "Recording   ·   {} verified draws   ·   {} checkpoints   ·   {} tick indices",
                info.verified_draws, info.verified_checkpoints, info.verified_ticks
            ));
            if !info.rng_clean {
                ui.colored_label(Color32::GOLD, crate::gui::i18n::tr("See Session for coverage and warnings"));
            }
        });
        ui.weak(crate::gui::i18n::tr("The game uses a Mersenne Twister (MT19937). Analysis → RNG coherence checks the entire sequence."));
        ui.collapsing(crate::gui::i18n::tr("How to read RNG"),|ui|{
            ui.label(crate::gui::i18n::tr("Castle Crashers uses MT19937. The seed is the first of 624 words. Each subsequent word is the previous word multiplied by 69,069, keeping the lowest 32 bits. The generator twists the state at the boundary and tempers each output."));
            ui.label(crate::gui::i18n::tr("Calls show what ActionScript asked for and what the game returned. Next roll jumps to the next tick in this context with a recorded random(n) call."));
            ui.label(crate::gui::i18n::tr("One call can consume zero, one or several native outputs. Draws includes those same outputs and draws from other code. Do not add these counters together. Click a call to inspect the related draws."));
            ui.label(crate::gui::i18n::tr("Converted n is the integer captured after supported conversions. Effective bound is the bound used after zero handling. The displayed result comes from the game."));
            ui.label(crate::gui::i18n::tr("The MT index identifies the next position in the 624-word generator state. At the boundary the generator refreshes its words. A reseed can change the sequence. Studio checks saved states against recorded draws. The stream is shared, so another context may also advance it."));
            ui.label(crate::gui::i18n::tr("Parent means the nearest recorded ActionScript call. A separate call site can identify the actor even when the parent is missing. The number at the left is the RNG stream sequence, separate from gameplay sequence numbers."));
        });
        ui.horizontal_wrapped(|ui| {
            for (i, name) in ["Calls", "Draws", "Seeds & boundaries", "All"]
                .iter()
                .enumerate()
            {
                ui.selectable_value(&mut p.mode, i as u8, *name);
            }
            ui.checkbox(&mut p.raw, crate::gui::i18n::tr("Raw records"));
            if ui.small_button(crate::gui::i18n::tr("Copy tick")).clicked() {
                ui.ctx().copy_text(
                    d.rng
                        .iter()
                        .chain(d.records.iter().filter(|r| r["event"] == "rng_site"))
                        .map(|v| v.to_string())
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
            }
        });
        let search = self.event_search[3].trim().to_lowercase();
        let rows: Vec<_> = d
            .rng
            .iter()
            .filter(|v| match p.mode {
                0 => v["event"] == "rng_random_n",
                1 => v["event"] == "rng_draw",
                2 => matches!(
                    v["event"].as_str(),
                    Some("rng_state" | "rng_seed" | "rng_tick_begin" | "rng_tick_end")
                ),
                _ => true,
            })
            .filter_map(|v| {
                let name = describe(v, d, &index);
                (search.is_empty()
                    || name.to_lowercase().contains(&search)
                    || site(v, &index).is_some_and(|s| s.to_string().to_lowercase().contains(&search))
                    || v.to_string().to_lowercase().contains(&search))
                .then_some((v, name))
            })
            .collect();
        let selected = p
            .selected
            .filter(|&(c, t, _)| c == d.context && t == d.tick)
            .map(|x| x.2);
        let mut current = rows
            .iter()
            .position(|(v, _)| v["seq"].as_u64() == selected)
            .unwrap_or_default();
        if rows.is_empty() {
            ui.weak(crate::gui::i18n::tr("No matching entries on this tick. Try Draws, All or Next roll."));
        }
        const LIST: &str = "roll_rows";
        let moved = list_focus::moved(ui.ctx(), LIST, Some(current), rows.len());
        if let Some(i) = moved {
            current = i;
            p.selected = Some((d.context, d.tick, rows[i].0["seq"].as_u64().unwrap_or_default()));
        }
        let scroll = egui::ScrollArea::both().max_height((ui.available_height() * 0.45).max(75.));
        inspect::arrow_rows(ui, LIST, scroll, 22., rows.len(), moved, |ui, range| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                for i in range {
                    let (v, name) = &rows[i];
                    if ui
                        .add(
                            egui::Button::selectable(
                                i == current,
                                egui::RichText::new(name).monospace(),
                            ),
                        )
                        .on_hover_text(name)
                        .clicked()
                    {
                        list_focus::claim(ui.ctx(), LIST);
                        current = i;
                        p.selected = Some((d.context, d.tick, v["seq"].as_u64().unwrap_or(0)));
                    }
                }
            });
        ui.separator();
        egui::ScrollArea::both().id_salt("roll_detail").show(ui,|ui|{
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            if let Some((v,name))=rows.get(current){
                ui.strong(name);
                let z=&v["decoded"];
                let flags=v["flags"].as_u64().unwrap_or_default();
                if flags&(2|4|128|256)!=0{ui.colored_label(Color32::GOLD,crate::gui::i18n::tr("Read fault, overlapping activity or incomplete evidence. Inspect flags before attributing this roll."));}
                if z["mt_index_before"].is_number(){ui.monospace(format!("MT index  {} → {}     ·     Native calls  {} → {}",z["mt_index_before"],z["mt_index_after"],number(&z["native_calls_before"]),number(&z["native_calls_after"])));}
                if v["event"]=="rng_random_n"{ui.label(format!("Converted n   {}      Effective bound   {}",number(&z["converted_n"]),number(&z["effective_bound"])));}
                if let Some(call)=parent(v,d){
                    if ui.link(format!("View {}   ·   ActionScript call #{}",call["name"].as_str().unwrap_or("parent"),call["call_id"])).clicked(){goto=call["call_id"].as_u64();}
                }else{ui.weak(crate::gui::i18n::tr("No enclosing ActionScript call recorded here."));}
                if let Some(id) = operation_id(v) {
                    for item in &d.rng{
                        if item["call_id"] == id && item["seq"] != v["seq"]
                            && matches!(item["event"].as_str(), Some("rng_draw" | "rng_random_n"))
                            && ui.link(describe(item, d, &index)).clicked()
                        {
                            list_focus::claim(ui.ctx(), LIST);
                            p.selected=Some((d.context,d.tick,item["seq"].as_u64().unwrap_or(0)));
                            p.mode=if item["event"]=="rng_draw"{1}else{0};self.event_search[3].clear();
                        }
                    }
                }
                if p.raw {
                    render_record(ui, v, &self.settings.hidden);
                    if let Some(s) = site(v, &index) {
                        render_record(ui, s, &self.settings.hidden);
                    }
                }
            }
            if let Some(s)=&d.state{ui.collapsing(crate::gui::i18n::tr("Full state words"),|ui|{
                if let Some(filtered)=session::filter(s,"rng_state",&self.settings.hidden){ui.monospace(serde_json::to_string_pretty(&filtered).unwrap_or_default());}
            });}
        });
        if let Some(t) = seek
            && let Ok(n) = self
                .indices
                .binary_search_by_key(&t, |&i| info.ticks[i].tick)
        {
            self.cursor = n;
            self.playing = false;
            self.held = None;
        }
        if let Some(id) = goto {
            self.reveal(panels::View::Calls);
            self.event_search[2] = format!("\"call_id\":{id},");
            self.playing = false;
        }
    }
}
