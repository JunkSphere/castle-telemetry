//! Decode tick_end flags separately from playback's dropped frame counter.
use super::*;

pub(super) fn loading(end: &Value) -> bool {
    end["scene_status"] == "loading" || end["location"] == "loading"
}
fn end_for<'a>(tick: &session::Tick, detail: Option<&'a Detail>) -> Option<&'a Value> {
    detail
        .filter(|d| (d.context, d.tick) == (tick.context, tick.tick))?
        .records
        .iter()
        .rev()
        .find(|v| v["event"] == "tick_end")
}
fn reason(end: Option<&Value>, map: bool) -> (&'static str, &'static str, bool) {
    if end.is_some_and(loading) {
        (
            "Loading",
            "The scene is loading. No active level was available to sample. The screen and HUD can still be recorded during this transition.",
            true,
        )
    } else if map || end.is_some_and(|v| v["location"] == "map") {
        (
            "World map",
            "The map uses its own display tree. A gameplay level is not expected here.",
            true,
        )
    } else if end.is_some_and(|v| v["scene"] == "lobby" || v["location"] == "other") {
        (
            "Menu or lobby",
            "This screen has no active gameplay level. Menu artwork is recorded separately.",
            true,
        )
    } else {
        (
            "No gameplay world",
            "The recorder could not find the gameplay world. Check nearby ticks for a transition or a different world path in a mod.",
            false,
        )
    }
}
const FLAGS: &[(u64, &str)] = &[
    (1, "Some property names were still being indexed."),
    (2, ""),
    (
        4,
        "The enemy count was unavailable or invalid. Enemy slots were not scanned.",
    ),
    (8, "The enemy count exceeded the configured slot limit."),
    (
        16,
        "The actor snapshot ran out of time. Some actors may be absent.",
    ),
    (
        32,
        "At least one actor or object could not be read or queued.",
    ),
    (
        64,
        "The root timeline advanced more than once during this update.",
    ),
    (
        128,
        "The runtime or root object changed or could not be validated. The recorder skipped this snapshot.",
    ),
    (256, "Some attributes could not be captured completely."),
    (
        512,
        "The world object scan or an object's visual tree was incomplete.",
    ),
    (1024, "The level or map placement sample was incomplete."),
    (2048, "The screen or HUD placement sample was incomplete."),
];
impl App {
    pub(super) fn capture_button(&mut self, ui: &mut egui::Ui, t: &session::Tick, map: bool) {
        if t.flags() == 0 {
            return;
        }
        let (label, explanation, expected) = reason(end_for(t, self.detail.as_ref()), map);
        if t.flags() == 2 && expected {
            ui.weak(i18n::tr(label)).on_hover_text(i18n::tr(explanation));
        } else {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                if t.flags() == 2 {
                    i18n::tr(label)
                } else {
                    i18n::tr("Capture flags")
                },
            );
        }
        if ui
            .link(crate::gui::i18n::tr("Inspect details"))
            .on_hover_text(crate::gui::i18n::tr("Pause and explain the capture flags for the selected tick."))
            .clicked()
        {
            self.playing = false;
            self.held = None;
            self.playback.pause();
            self.capture_open = true;
        }
    }
    pub(super) fn capture_details(&mut self, ctx: &egui::Context) {
        if !self.capture_open {
            return;
        }
        let Some(info) = self.info.as_deref() else {
            return;
        };
        let Some(t) = self
            .indices
            .get(self.cursor)
            .and_then(|&i| info.ticks.get(i))
        else {
            return;
        };
        let detail = self
            .detail
            .as_ref()
            .filter(|d| (d.context, d.tick) == (t.context, t.tick));
        let end = end_for(t, detail);
        let map = info.assets.as_ref().is_some_and(|a| {
            a.manifest.scenes.iter().any(|s| {
                s.name == t.scene() && s.world.as_ref().and_then(artwork::World::map_id).is_some()
            })
        });
        let mut open = true;
        egui::Window::new(crate::gui::i18n::tr("Capture details")).open(&mut open).collapsible(false)
            .default_width(420.).vscroll(true).show(ctx,|ui|{
            ui.strong(format!("Tick {} · {} · Context {}",t.tick,t.scene(),t.context));
            let mut unknown=t.flags();
            for &(bit,desc) in FLAGS {
                if t.flags()&bit==0 {continue}
                unknown &= !bit;
                let text=if bit==2 {reason(end,map).1}else{desc};
                ui.horizontal_top(|ui|{ui.monospace(format!("0x{bit:X}"));ui.label(i18n::tr(text));});
            }
            if unknown!=0 {ui.label(format!("Unrecognised capture flags  0x{unknown:X}"));}
            if t.flags()==0 {ui.label(crate::gui::i18n::tr("No capture flags on this tick."));}
            ui.separator();
            match (detail,end) {
                (None,_)=>{ui.label(crate::gui::i18n::tr("Waiting for this tick’s records…"));},
                (_,None)=>{ui.label(crate::gui::i18n::tr("No tick_end record was captured for this tick."));},
                (Some(d),Some(v))=>{
                    egui::Grid::new("capture_detail_table").spacing([18.,6.]).show(ui,|ui|{
                        for (key,label) in [("scene_status","Scene status"),("location","Location"),("world","World address"),("players","Player slots sampled"),("enemies","Enemy slots sampled"),("missing_slots","Missing slots"),("skipped_calls","Skipped calls"),("writes","Recorded writes"),("write_flags","Write flags")] {
                            if let Some(value)=v.get(key) {
                                ui.label(i18n::tr(label));
                                ui.monospace(match value {Value::String(s)=>s.clone(),Value::Null=>"Unavailable".into(),_=>value.to_string()});
                                ui.end_row();
                            }
                        }
                        for (key,label,bit) in [("display_tree","Level or map data",1024),("screen_tree","Screen and HUD data",2048)] {
                            ui.label(i18n::tr(label));
                            ui.label(i18n::tr(if t.flags()&bit!=0 {"Incomplete"} else if d.records.iter().any(|v|v["event"]==key) {"Present"} else {"No sample"}));
                            ui.end_row();
                        }
                    });
                    ui.collapsing(crate::gui::i18n::tr("Raw tick record"),|ui|{ui.monospace(serde_json::to_string_pretty(v).unwrap_or_default());});
                }
            }
            ui.separator();
            ui.weak(crate::gui::i18n::tr("Capture flags describe what the recorder could read. Dropped frames count ticks skipped by Studio during playback."));
            if ui.button(crate::gui::i18n::tr("Close")).clicked(){self.capture_open=false;}
        });
        self.capture_open &= open;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transition_and_missing_world_are_distinct() {
        let tick = session::Tick {
            context: 10,
            tick: 692,
            ..Default::default()
        };
        let mut d = Detail {
            context: 10,
            tick: 692,
            records: vec![serde_json::json!({"event":"tick_end","scene_status":"loading"})],
            rng: vec![],
            state: None,
            state_phase: String::new(),
        };
        assert_eq!(reason(end_for(&tick, Some(&d)), false).0, "Loading");
        d.context += 1;
        assert!(!reason(end_for(&tick, Some(&d)), false).2);
        assert_eq!(reason(None, true).0, "World map");
        assert_eq!(FLAGS.iter().fold(0u64, |a, (b, _)| a | b), 4095);
    }
}
