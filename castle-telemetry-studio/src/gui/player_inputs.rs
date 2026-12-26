use super::{Detail, egui, i18n, names, session};

// Inputs can carry a slot's ping without a player name or a
// local button mapping. Only use the current tick's four-slot snapshot.
pub(super) fn slot_labels(detail: &Detail) -> impl Iterator<Item = String> + '_ {
    let end = detail.records.iter().rev().find(|r| {
        r["event"] == "tick_end"
            && r.get("context").is_none_or(|v| v.as_u64() == Some(u64::from(detail.context)))
            && r.get("tick").is_none_or(|v| v.as_u64() == Some(detail.tick))
    });
    let pings = end.and_then(|r| r["ping_ms"].as_array()).filter(|v| v.len() == 4);
    let local = end.and_then(|r| r["ping_local"].as_array()).filter(|v| v.len() == 4);
    (0usize..4).filter_map(move |i| {
        let slot = i as u64 + 1;
        let name = names::at(&detail.records, slot);
        let ms = pings.and_then(|values| values[i].as_u64())
            .filter(|&n| n < i32::MAX as u64);
        let here = local.and_then(|v| v[i].as_bool());
        if name.is_none() && ms.is_none() && here.is_none() { return None; }
        let mut label = format!("P{slot}");
        if here == Some(true) {
            label.push_str("   ");
            label.push_str(i18n::tr("Local"));
        }
        if ms.is_some() || here.is_some() {
            let ping = i18n::tr("Ping");
            let value = ms.map_or_else(|| i18n::tr("Unavailable").to_owned(), |n| format!("{n} ms"));
            label.push_str(&format!("   {ping} {value}"));
        }
        if let Some(name) = name { label.push_str(&format!("   {name}")); }
        Some(label)
    })
}

pub(super) fn show(ui: &mut egui::Ui, detail: &Detail, visible: bool) {
    let players = session::input_summary(detail);
    let color = ui.visuals().hyperlink_color;
    if players.is_empty() {
        let message = i18n::tr("No active player on this tick");
        ui.add_visible(
            visible,
            egui::Label::new(egui::RichText::new(message).color(color)).truncate(),
        )
        .on_hover_text(message);
        return;
    }

    // Reserve the same space on every tick, including in Gameplay only.
    // On narrow views give every slot a second line before eliding a combo.
    let font = egui::TextStyle::Body.resolve(ui.style());
    let height = ui.text_style_height(&egui::TextStyle::Body).ceil();
    let width = ui.available_width();
    let name_width = (width * 0.25).min(8. * height);
    let start = (name_width + ui.spacing().item_spacing.x).min(width);
    let lines = if width - start < 32. * height { 2 } else { 1 };
    let size = egui::vec2(width, height * lines as f32);
    let mut next_slot = 1;
    for player in players {
        // input_summary is sorted by slot. Leave gaps for inactive players.
        while next_slot < player.slot {
            ui.allocate_space(size);
            next_slot += 1;
        }
        next_slot += 1;
        let (row, response) = ui.allocate_exact_size(size, egui::Sense::hover());
        if !visible {
            continue;
        }
        let mut title = format!("P{}", player.slot);
        if let Some(name) = names::at(&detail.records, player.slot) {
            title.push_str("   ");
            title.push_str(&name);
        }
        let summary = player.summary();
        response.on_hover_text(format!("{title}   {summary}"));
        let mut name = row;
        name.max.x = row.left() + name_width;
        let mut buttons = row;
        buttons.min.x = row.left() + start;
        for (rect, text, max_rows) in [(name, title, 1), (buttons, summary, lines)] {
            let mut job = egui::text::LayoutJob::simple(text, font.clone(), color, rect.width());
            job.wrap.max_rows = max_rows;
            job.wrap.break_anywhere = max_rows == 1;
            let painter = ui.painter().with_clip_rect(rect);
            painter.galley(rect.min, painter.layout_job(job), color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tick() -> Detail {
        Detail {
            context: 1,
            tick: 1,
            state: None,
            state_phase: String::new(),
            rng: vec![],
            records: vec![
                json!({"event":"entity","role":"player","slot":1,"uid":11}),
                json!({"event":"entity","role":"player","slot":2,"uid":22}),
                json!({"event":"entity","role":"player","slot":4,"uid":44}),
                json!({"event":"input_mapping","slot":1,"uid":11,"properties":{
                    "left":{"status":"ok","value":1}, "jump":{"status":"ok","value":2},
                    "punch1":{"status":"ok","value":3}, "punch2":{"status":"ok","value":4},
                    "magic":{"status":"ok","value":5}, "shield":{"status":"ok","value":6},
                    "projectile":{"status":"ok","value":7}
                }}),
                json!({"event":"input_mapping","slot":2,"uid":22,"properties":{
                    "right":{"status":"ok","value":8}
                }}),
                json!({"event":"key_queries","returned_true":[1,8]}),
            ],
        }
    }

    #[test]
    fn input_labels_distinguish_local_and_remote_zero_from_unavailable() {
        let mut d = tick();
        d.records.push(json!({"event":"tick_end", "ping_ms":[0,null,0,null],
                              "ping_local":[true,false,false,null]}));
        assert_eq!(slot_labels(&d).collect::<Vec<_>>(), [
            "P1   Local   Ping 0 ms", "P2   Ping Unavailable", "P3   Ping 0 ms",
        ]);
    }

    #[test]
    fn input_labels_keep_ping_in_its_recorded_slot_with_or_without_a_name() {
        let mut d = tick();
        d.records.push(json!({"event":"player_name","slot":2,"string_status":1,"name":"Two"}));
        assert_eq!(slot_labels(&d).collect::<Vec<_>>(), ["P2   Two"]);
        d.records.push(json!({"event":"tick_end","context":1,"tick":1,"ping_ms":[null,42,0,2147483646]}));
        d.records.push(json!({"event":"tick_end","context":2,"tick":1,"ping_ms":[1,2,3,4]}));
        d.records.push(json!({"event":"tick_end","context":1,"tick":2,"ping_ms":[5,6,7,8]}));
        assert_eq!(slot_labels(&d).collect::<Vec<_>>(), [
            "P2   Ping 42 ms   Two", "P3   Ping 0 ms", "P4   Ping 2147483646 ms",
        ]);
        d.records.push(json!({"event":"tick_end"}));
        assert_eq!(slot_labels(&d).collect::<Vec<_>>(), ["P2   Two"]);
    }

    #[test]
    fn invalid_latency_readings_never_shift_slots_or_invent_a_ping() {
        let mut d = tick();
        for value in [json!(null), json!(42), json!([9, 8]), json!([1, 2, 3, 4, 5]),
                      json!(["42", -1, 2.5, 2147483647])] {
            d.records.push(json!({"event":"tick_end","ping_ms":value}));
            assert!(slot_labels(&d).next().is_none());
        }
        d.records.push(json!({"event":"tick_end","ping_ms":[true, null, {}, 91]}));
        assert_eq!(slot_labels(&d).collect::<Vec<_>>(), ["P4   Ping 91 ms"]);
    }

    fn render(detail: &Detail, width: f32, visible: bool) -> (egui::FullOutput, f32) {
        let mut top = 0.;
        let mut output = egui::Context::default().run_ui(egui::RawInput::default(), |ui| {
            ui.set_width(width);
            show(ui, detail, visible);
            top = ui.available_rect_before_wrap().top();
        });
        // This test inspects shapes without a renderer to apply texture updates.
        output.textures_delta.clear();
        (output, top)
    }

    fn cell(output: &egui::FullOutput, text: &str) -> (egui::Rect, bool) {
        output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == text => {
                assert_eq!(t.pos, s.clip_rect.min);
                Some((s.clip_rect, t.galley.elided))
            }
            _ => None,
        }).unwrap_or_else(|| panic!("Missing player input: {text}"))
    }

    #[test]
    fn changing_inputs_and_names_keep_other_slots_and_canvas_fixed() {
        for width in [400., 900.] {
            let mut d = tick();
            let (short, top) = render(&d, width, true);
            d.records.last_mut().unwrap()["returned_true"] = json!([1,2,3,4,5,6,7,8]);
            let name = "A name much longer than the player column";
            d.records.push(json!({"event":"player_name","slot":1,"string_status":1,"name":name}));
            let (long, after) = render(&d, width, true);
            assert_eq!(top, after);
            for label in ["P2", "Right", "P4", "Input unavailable"] {
                assert_eq!(cell(&short, label), cell(&long, label));
            }
            let (title, shortened) = cell(&long, &format!("P1   {name}"));
            assert!(shortened);
            let (combo, elided) = cell(&long,
                "Left + Jump + Light attack + Heavy attack + Magic + Block + Use item");
            assert!(!elided);
            assert_eq!(combo, cell(&short, "Left").0);
            assert!(title.right() <= combo.left());
            assert!(combo.bottom() <= cell(&long, "Right").0.top());
            let (hidden, hidden_top) = render(&d, width, false);
            assert_eq!(hidden_top, top);
            assert!(!hidden.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(_))));
        }
    }

    #[test]
    fn inactive_slots_do_not_move_later_players() {
        let mut d = tick();
        let (both, top) = render(&d, 400., true);
        d.records.remove(0);
        let (later, after) = render(&d, 400., true);
        assert_eq!(top, after);
        assert_eq!(cell(&both, "Right"), cell(&later, "Right"));
        assert_eq!(cell(&both, "P4"), cell(&later, "P4"));
    }
}
