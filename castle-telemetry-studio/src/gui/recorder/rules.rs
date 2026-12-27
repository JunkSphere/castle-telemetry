use super::{
    Editor,
    config::{DEFAULTS, Draft},
    egui,
    schema::{self, FIELDS, Field, Kind},
};
use crate::gui::{attributes::matches_words, i18n::tr};
use castle_telemetry_studio::{attributes::VANILLA, session::Info};

const GROUPS: &[&str] = &[
    "Recording",
    "Gameplay",
    "Attributes",
    "Animation",
    "Effects",
    "Diagnostics",
    "Performance",
];

fn hint(d: &Draft, key: &str) -> Option<&'static str> {
    if !d.on("enabled") && key != "enabled" {
        return Some("Inactive while recording is off.");
    }
    if d.on("diagnostic_only") && !matches!(key, "enabled" | "diagnostic_only" | "flush_ms") {
        return Some("Startup checks only skips gameplay capture.");
    }
    if d.on("paranoid") {
        if !matches!(
            key,
            "enabled"
                | "diagnostic_only"
                | "paranoid"
                | "properties"
                | "world_path"
                | "player_names"
                | "ordered_inputs"
                | "movement_trace"
                | "clip_player"
                | "clip_enemy"
                | "rng_sites"
                | "projectile_contacts"
                | "sounds"
                | "flush_ms"
                | "diagnostic_properties"
                | "demo"
        ) {
            return Some("Paranoid mode overrides this setting.");
        }
    } else {
        if key == "compact_timing" && !d.on("demo") {
            return Some("Requires demo=1.");
        }
        if matches!(key, "enemy_parts" | "unnamed_frames") && !d.on("animation_frames") {
            return Some("Requires animation_frames=1.");
        }
        if matches!(
            key,
            "stat_arrays"
                | "attribute_depth"
                | "attribute_children"
                | "attribute_limit"
                | "attribute_budget_us"
        ) && !d.on("all_attributes")
        {
            return Some("Requires all_attributes=1.");
        }
        if key == "trace_functions" && d.on("trace_all") {
            return Some("Trace all is already enabled.");
        }
        if key == "resistances" && d.on("all_attributes") && d.on("stat_arrays") {
            return Some("Resistances are already included with unlocks.");
        }
    }
    None
}

fn available(d: &Draft, key: &str) -> bool {
    match key {
        "ordered_inputs" | "movement_trace" | "clip_player" | "clip_enemy" => !d.on("demo"),
        "rng_sites" => !d.on("demo") && (d.on("rng_enabled") || d.on("paranoid")),
        "projectile_contacts" => !d.on("demo") && (d.on("hitboxes") || d.on("paranoid")),
        _ => true,
    }
}

fn edit(ui: &mut egui::Ui, d: &mut Draft, f: &Field) {
    let key = f.key;
    let default = &DEFAULTS[key];
    let mut reset = false;
    let available = available(d, key);
    let clip_limit = d.clip_limit(key);
    let value = d.values.get_mut(key).unwrap();
    ui.push_id(key, |ui| {
        ui.horizontal_wrapped(|ui| {
            reset = ui
                .add_enabled(value != default, egui::Button::new(tr("Default")).small())
                .on_hover_text(format!(
                    "Restore {key}={default} in this draft. Other rules stay unchanged."
                ))
                .on_disabled_hover_text(tr("Already at the recorder default."))
                .clicked();
            match f.kind {
                Kind::Toggle => {
                    // Switching the format alone preserves the saved Log setting.
                    let mut on = available && value == "1";
                    if ui.add_enabled(available, egui::Checkbox::new(&mut on, tr(f.label))).changed() {
                        *value = u8::from(on).to_string();
                    }
                }
                Kind::Number(lo, hi) => {
                    ui.strong(tr(f.label));
                    ui.add_enabled(
                        available,
                        egui::TextEdit::singleline(value)
                            .desired_width(92.)
                            .font(egui::TextStyle::Monospace),
                    );
                    let hi = clip_limit.map_or(hi, |(_, max)| hi.min(max));
                    ui.small(format!("{lo}–{hi}"));
                }
                Kind::List(sep, max) => {
                    ui.strong(tr(f.label));
                    let n = if value.is_empty() {
                        0
                    } else {
                        value.split(sep).count()
                    };
                    ui.weak(format!("{n} / {max}"));
                }
            }
            ui.small(egui::RichText::new(key).monospace());
            if !matches!(f.kind, Kind::List(..)) {
                let caption = match f.kind {
                    Kind::Toggle if default == "1" => tr("On"),
                    Kind::Toggle => tr("Off"),
                    _ => default.as_str(),
                };
                ui.weak(format!("{} · {caption}",tr("Default")));
            }
        });
        if let Kind::List(..) = f.kind {
            ui.add(
                egui::TextEdit::singleline(value)
                    .desired_width(f32::INFINITY)
                    .font(egui::TextStyle::Monospace),
            );
            ui.small(format!("{}   {default}",tr("Default")));
        }
        ui.label(tr(f.help));
    });
    if reset {
        d.reset_rule(key);
    }
    if let Err(msg) = d.validate(key) {
        ui.colored_label(ui.visuals().error_fg_color, tr(&msg));
    } else if let Some(msg) = hint(d, key) {
        ui.weak(tr(msg));
    }
    ui.separator();
}

fn add(d: &mut Draft, key: &str, name: &str) -> Result<(), String> {
    let old = &d.values[key];
    if old.split(',').any(|s| s.trim() == name) {
        return Ok(());
    }
    if name.contains(',') || name.trim() != name || name.is_empty() {
        return Err("Use a single exact name without commas or surrounding spaces.".into());
    }
    let v = if old.is_empty() {
        name.to_owned()
    } else {
        format!("{old},{name}")
    };
    schema::validate(key, &v)?;
    if !name.is_ascii() {
        return Err("Enter non-ASCII names directly in a UTF-16 LE INI.".into());
    }
    d.values.insert(key.to_owned(), v);
    Ok(())
}

impl Editor {
    pub(super) fn rules(&mut self, ui: &mut egui::Ui) {
        let d = self.draft.as_mut().unwrap();
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .desired_width(255.)
                    .hint_text(tr("Search all rules, INI keys or descriptions")),
            );
            if ui.button(tr("Clear")).clicked() {
                self.search.clear();
            }
            ui.weak(format!("{} · {}", tr("Standard rules"), FIELDS.len()));
        });
        ui.horizontal_wrapped(|ui| {
            for (i, g) in GROUPS.iter().enumerate() {
                if ui
                    .selectable_label(self.search.trim().is_empty() && self.group == i, tr(g))
                    .clicked()
                {
                    self.group = i;
                    self.search.clear();
                }
            }
        });
        ui.separator();
        let query = self.search.trim();
        egui::ScrollArea::vertical().id_salt(("rules",self.group,query.is_empty())).auto_shrink([false,false]).show(ui,|ui|{
            let mut count=0;
            for f in FIELDS{
                let include=if query.is_empty(){
                    f.group==GROUPS[self.group]
                }else{
                    matches_words(query,&format!("{} {} {} {} {} {} {}",f.key,f.group,f.label,f.help,tr(f.group),tr(f.label),tr(f.help)))
                };
                if !include{continue;}
                count+=1;
                edit(ui,d,f);
            }
            if count==0{
                ui.label(tr("No matching standard rule. Use Custom rules to look up an actor property or trace a function."));
            }
        });
    }

    fn suggestions(&mut self, ui: &mut egui::Ui, info: Option<&Info>) {
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.property_search)
                    .desired_width(195.)
                    .hint_text(tr("Find an actor property")),
            );
            if ui.button(tr("Clear")).clicked() {
                self.property_search.clear();
            }
            if info.is_some() {
                ui.checkbox(&mut self.observed_only, tr("In this recording only"));
            }
        });
        let observed = info.map(|i| &i.attributes.observed);
        let vanilla = VANILLA
            .iter()
            .copied()
            .filter(|_| !self.observed_only || info.is_none());
        let mut available = vanilla
            .chain(observed.into_iter().flatten().map(String::as_str))
            .filter(|n| {
                !n.contains(['.', '[', ']', ','])
                    && n.is_ascii()
                    && n.len() <= 63
                    && matches_words(&self.property_search, n)
            })
            .collect::<Vec<_>>();
        available.sort_unstable();
        available.dedup();
        let source = match (observed.is_some(), self.observed_only) {
            (false, _) => "Vanilla reference. Open a recording to include its mod fields.",
            (true, true) => "Direct properties observed in this recording.",
            (true, false) => "Vanilla reference and direct properties from this recording.",
        };
        ui.weak(format!("{}   ·   {}", available.len(), tr(source)));
        let d = self.draft.as_mut().unwrap();
        egui::ScrollArea::vertical()
            .id_salt("props")
            .max_height(126.)
            .auto_shrink([false, true])
            .show_rows(
                ui,
                ui.spacing().interact_size.y,
                available.len(),
                |ui, rows| {
                    for index in rows {
                        let name = available[index];
                        let exists = d.values["properties"].split(',').any(|s| s.trim() == name);
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    !exists,
                                    egui::Button::new(tr(if exists { "Added" } else { "Add" }))
                                        .small(),
                                )
                                .clicked()
                            {
                                self.problem = add(d, "properties", name).err().unwrap_or_default();
                            }
                            ui.monospace(name);
                            if observed.is_some_and(|set| set.contains(name)) {
                                ui.small(tr("Recorded"));
                            }
                        });
                    }
                },
            );
    }

    pub(super) fn custom(&mut self, ui: &mut egui::Ui, info: Option<&Info>) {
        egui::ScrollArea::vertical().id_salt("custom_rules").auto_shrink([false,false]).show(ui,|ui|{
            let show=|ui:&mut egui::Ui,d:&mut Draft,key:&str|edit(ui,d,FIELDS.iter().find(|f|f.key==key).unwrap());
            ui.strong(tr("Track a mod or a particular enemy field"));
            ui.label(tr("By default the recorder looks for all direct actor properties, including mod fields. For a shorter list, turn discovery off and add names below. Keep x, y and health for playback."));
            let d=self.draft.as_mut().unwrap();
            show(ui,d,"all_attributes");
            show(ui,d,"intra_tick");
            show(ui,d,"properties");
            ui.horizontal_wrapped(|ui|{
                ui.label(tr("Add examples"));
                for name in ["wander","wander_timer","target_x","target_y"]{
                    if ui.small_button(name).clicked(){self.problem=add(d,"properties",name).err().unwrap_or_default();}
                }
            });
            self.suggestions(ui,info);
            ui.separator();
            ui.strong(tr("Trace a script function"));
            ui.label(tr("Use exact names, including capitalisation. For example, add f_EnemyWalk to see when it runs. Check AS calls in the next recording for captured arguments and returns. Some calls are already traced by other rules."));
            let d=self.draft.as_mut().unwrap();
            show(ui,d,"trace_functions");
            ui.horizontal_wrapped(|ui|{
                ui.label(tr("Add examples"));
                for name in ["f_EnemyWalk","f_EnemyClose","f_EnemyWalkInit","f_Heal"]{
                    if ui.small_button(name).clicked(){self.problem=add(d,"trace_functions",name).err().unwrap_or_default();}
                }
            });
            ui.separator();
            ui.strong(tr("Explore nested data"));
            ui.label(tr("For an object such as stats with a field called bonus, keep discovery on and set attribute_depth to 1. A dot in the properties list is read as part of a name. Increase depth cautiously as it costs time and disk space."));
            show(ui,d,"attribute_depth");
            ui.strong(tr("Writing an INI by hand"));
            ui.label(tr("Use one key=value per line under [telemetry]. Use 1 for on and 0 for off. Omitted keys use the plugin defaults. A semicolon at the start of a line adds a comment."));
            ui.monospace("[telemetry]\nall_attributes=0\nintra_tick=1\nproperties=x,y,health,active,alive,health_max,body_y,wander,wander_timer\ntrace_functions=f_Damage,f_NewEnemy,f_InsertEnemy,f_EnemyWalk");
            ui.label(tr("Use up to 24 properties and 16 functions. Each list allows 1,023 UTF-8 bytes, with up to 63 bytes per name. Use exact names without brackets, wildcards or expressions. New INI keys cannot add capture channels or run code. Use Analysis for calculations on recorded values."));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn log_traces_follow_effective_recording_mode() {
        let mut d = Draft::new(None).unwrap();
        d.values.insert("rng_enabled".into(), "0".into());
        assert!(!available(&d, "rng_sites"));
        assert!(available(&d, "movement_trace"));
        assert!(available(&d, "clip_player"));
        assert!(available(&d, "clip_enemy"));
        assert!(available(&d, "projectile_contacts"));
        d.values.insert("hitboxes".into(), "0".into());
        assert!(!available(&d, "projectile_contacts"));
        d.values.insert("paranoid".into(), "1".into());
        assert!(available(&d, "rng_sites"));
        assert!(available(&d, "projectile_contacts"));
        for key in ["clip_player", "clip_enemy"] {
            assert!(available(&d, key));
            assert!(hint(&d, key).is_none());
            assert_eq!(d.values[key], "0");
        }
        d.values.insert("demo".into(), "1".into());
        for key in ["movement_trace", "rng_sites", "ordered_inputs", "projectile_contacts",
                    "clip_player", "clip_enemy"] {
            assert!(!available(&d, key));
            assert!(hint(&d, key).is_none());
        }
    }

    #[test]
    fn group_membership_examples_and_overrides() {
        for f in FIELDS {
            assert!(GROUPS.contains(&f.group));
        }
        let mut d = Draft::new(None).unwrap();
        add(&mut d, "properties", "wander_timer").unwrap();
        add(&mut d, "properties", "wander_timer").unwrap();
        assert_eq!(d.values["properties"].matches("wander_timer").count(), 1);
        add(&mut d, "trace_functions", "f_EnemyWalk").unwrap();
        assert!(d.preview().unwrap().contains("f_InsertEnemy,f_EnemyWalk"));
        assert!(add(&mut d, "properties", "a,b").is_err());
        assert!(add(&mut d, "properties", "a\nenabled=0").is_err());
        d.values.insert("paranoid".into(), "1".into());
        assert!(hint(&d, "all_attributes").is_some());
        assert!(hint(&d, "sounds").is_none());
        assert!(hint(&d, "ordered_inputs").is_none());
    }
}
