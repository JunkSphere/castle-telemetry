use super::{Actor, Info, Settings, attributes, defaults, egui, session, type_filters};
use super::inspect::CheckRows;
use super::{i18n::tr, labels};

pub(super) const TYPES: [(&str, &str); 16] = [
    ("player", "Players"),
    ("enemy", "Enemies"),
    ("ally", "NPC allies"),
    ("boss", "Bosses"),
    ("animal", "Animal orbs"),
    ("drop", "Item drops"),
    ("projectile", "Projectiles"),
    ("splash", "Splash magic"),
    ("magic_jump", "Magic jumps"),
    ("aura", "Magic auras"),
    ("boomerang_trail", "Boomerang trails"),
    ("explosion", "Bomb explosions"),
    ("impact", "Projectile impacts"),
    ("dust", "Footstep dust"),
    ("fx", "Other FX"),
    ("damage", "Damage numbers"),
];

// Keep original keys for matching and filtering, even when an effect has a
// friendlier caption. Only the trailing instance count is removed for lookup.
pub(super) fn kind_caption(title: &str) -> String {
    let raw = title.rsplit_once(" (").and_then(|(name, rest)| {
        rest.strip_suffix(')')?.parse::<usize>().ok().map(|_| name)
    }).unwrap_or(title);
    let name = match raw {
        "damage_val" => "Damage numbers",
        "damage_val_big" => "Large damage numbers",
        "enemy_healthbar" => "Enemy health bar",
        "smokefade" => "Fading smoke",
        "beefycount" => "Beefy countdown",
        "dust_custom" => "Custom dust",
        "generaljump" => "Magic jump",
        "generaltrail" => "General trail",
        "grass1" => "Grass 1",
        "grass2" => "Grass 2",
        "sparkleblast_fx" => "Sparkle blast",
        "penguintrail" => "Penguin trail",
        "penguin_explode" => "Penguin explosion",
        _ => {
            let mut text = title.replace('_', " ");
            if let Some(first) = text.get_mut(..1) { first.make_ascii_uppercase(); }
            return text;
        }
    };
    format!("{name}{}", &title[raw.len()..])
}

pub(super) fn kind_matches(search: &str, title: &str) -> bool {
    attributes::matches_words(search, title)
        || attributes::matches_words(search, &kind_caption(title))
}

impl Settings {
    fn label_type(actor: Actor<'_>) -> (&'static str, &'static str) {
        let role = if actor.boss_name().is_some() {
            "boss"
        } else {
            session::visual_group(actor.record, actor.appearance())
        };
        TYPES
            .into_iter()
            .find(|&(key, _)| key == role)
            .unwrap_or(TYPES[1])
    }

    pub(super) fn label_enabled(&self, actor: Actor<'_>) -> bool {
        let group = Self::label_type(actor).0;
        self.label_type_enabled(group) && !self.hidden_label_types.get(group).is_some_and(|hidden| {
            hidden.contains(&session::visual_type(actor.record, actor.appearance()))
        })
    }

    fn label_type_enabled(&self, key: &str) -> bool {
        !self.hide_labels && !self.hidden_labels.contains(key)
    }

    fn show_all_labels(&mut self) {
        self.hide_labels = false;
        self.hidden_labels.clear();
        self.hidden_label_types.clear();
    }

    pub(super) fn toggle_all_labels(&mut self) {
        // Restore the previous selection, unless every category was individually hidden.
        if TYPES.iter().all(|&(key, _)| self.hidden_labels.contains(key)) {
            self.show_all_labels();
        } else {
            self.hide_labels = !self.hide_labels;
        }
    }

    pub(super) fn toggle_label_type(&mut self, key: &str) {
        if !TYPES.iter().any(|&(k, _)| k == key) {
            return;
        }
        self.hidden_label_types.remove(key);
        self.flip_category(key);
    }

    fn flip_category(&mut self, key: &str) {
        // A fresh profile or the global shortcut may have hidden every label.
        // Enabling one type should leave the other unchecked types hidden.
        if self.hide_labels {
            self.hidden_labels.extend(TYPES.map(|(k, _)| k.to_owned()));
            self.hide_labels = false;
        }
        if !self.hidden_labels.remove(key) {
            self.hidden_labels.insert(key.into());
        }
    }

    fn label_checkbox(&mut self, ui: &mut egui::Ui, key: &str, caption: &str, nav: &mut CheckRows) -> bool {
        let mut show = self.label_type_enabled(key);
        let default = defaults::settings().label_type_enabled(key);
        let changed = ui.horizontal_wrapped(|ui| {
            let partial = show && self.hidden_label_types.contains_key(key);
            let mut toggle = ui.add(egui::Checkbox::new(&mut show, crate::gui::i18n::tr(caption)).indeterminate(partial))
                .on_hover_text(crate::gui::i18n::tr("Applies to every label of this type. Sprites, shadows and health bars are unchanged."));
            if defaults::compact(ui, show != default || partial, crate::gui::i18n::tr("Restore this label type")) {
                show = default;
                toggle.mark_changed();
            }
            nav.add(("label", key), &toggle);
            toggle.changed()
        }).inner;
        if !changed {
            return false;
        }
        self.hidden_label_types.remove(key);
        if self.label_type_enabled(key) != show {
            self.flip_category(key);
        }
        ui.ctx().request_repaint();
        true
    }

    pub(super) fn selected_label_option(&mut self, ui: &mut egui::Ui, actor: Actor<'_>) -> bool {
        let mut nav = CheckRows::default();
        let changed = self.actor_label_option(ui, actor, &mut nav);
        nav.finish(ui, "change-log-visibility");
        changed
    }

    pub(super) fn actor_label_option(&mut self, ui: &mut egui::Ui, actor: Actor<'_>, nav: &mut CheckRows) -> bool {
        let (key, category) = Self::label_type(actor);
        let name = match category {
            "NPC allies" => category.to_owned(),
            "Other FX" => "other FX".into(),
            _ => category.to_lowercase(),
        };
        let changed = self.label_checkbox(ui, key, &format!("Show labels for all {name}"), nav);
        if self.gameplay_only {
            ui.weak(crate::gui::i18n::tr("Gameplay only hides all labels."));
        }
        changed
    }

    pub(super) fn guide_options(&mut self, ui: &mut egui::Ui, search: &str, info: Option<&Info>, nav: &mut CheckRows) -> bool {
        let query = search.trim().to_lowercase();
        let guide_query = query.split_whitespace()
            .filter(|word| !matches!(*word, "guides" | "guide"))
            .collect::<Vec<_>>().join(" ");
        let filter = guide_query.split_whitespace()
            .filter(|word| !matches!(*word, "entity" | "label" | "labels"))
            .collect::<Vec<_>>().join(" ");
        let groups: Vec<_> = TYPES.into_iter().filter_map(|(key, label)| {
            let kinds = info.and_then(|i| i.visual_types.get(key));
            let query = filter.split_whitespace()
                .filter(|word| !attributes::matches_words(word, label))
                .collect::<Vec<_>>().join(" ");
            let kinds = kinds.filter(|m| !m.is_empty());
            (query.is_empty() || kinds.is_some_and(|m| m.values().any(|t| kind_matches(&query, t))))
                .then_some((key, label, kinds, query))
        }).collect();
        let d = defaults::settings();
        // Keep each control and its default tied to the same field.
        type Guide = (fn(&mut Settings) -> &mut bool, bool, &'static str, &'static str, &'static str);
        let rows: &[Guide] = &[
            (|s| &mut s.hitboxes, d.hitboxes, "Attack hitboxes", "hit boxes collision", "Show attack checks and their depth when verified. Customise the style in Overlays."),
            (|s| &mut s.hitbox_labels, d.hitbox_labels, "Hitbox labels", "attack hitboxes hit boxes names text depth hazards", "Show text on attack hitboxes and hazard zones. Choose which names to show in Overlays."),
            (|s| &mut s.hurt_targets, d.hurt_targets, "Hurtbox targets", "hurtboxes hurt boxes defenders", "Mark defenders’ positions during checks. Click a cross to inspect the check. Older recordings use labelled tick samples."),
            (|s| &mut s.entity_circles, d.entity_circles, "Entity circles", "black dots rings ground markers", "Show the small black circles at ground level. This leaves the white selection ring and game shadows unchanged."),
            (|s| &mut s.position_markers, d.position_markers, "Position markers", "white selection ring circle highlight", "Show the white ring around the selected entity and markers for actors without artwork."),
            (|s| &mut s.camera, d.camera, "Camera bounds", "frame", "Change the fill, line pattern and colour in Overlays."),
            (|s| &mut s.height_guides, d.height_guides, "Height guides", "height ground line", "Draw the ground ring and line above the other overlays for airborne sprites."),
            (|s| &mut s.height_values, d.height_values, "Height numbers", "height body_y", "Show nonzero height above ground. Inspect also shows the signed body_y."),
            (|s| &mut s.world_grid, d.world_grid, "World grid", "grid", "Draw the coordinate grid behind the scene."),
            (|s| &mut s.offscreen_arrows, d.offscreen_arrows, "Off-screen arrows", "offscreen outside view", "Point towards entities outside the view. Recorded game arrows are unaffected."),
            (|s| &mut s.origin, d.origin, "World origin (0, 0)", "zero", "Mark world zero or point towards it when outside the view."),
            (|s| &mut s.geometry, d.geometry, "BSP lines", "geometry", "Show the BSP symbols placed on frame 2 of game."),
            (|s| &mut s.waypoints, d.waypoints, "Waypoints", "trailnode", "Show the authored trailnode symbols."),
            (|s| &mut s.frame2_other, d.frame2_other, "Other frame 2 guides", "shapes", "Show other shapes added or changed on the second game frame."),
            (|s| &mut s.screen_shake, d.screen_shake, "Screen shake", "camera rotation", "Apply recorded camera rotation around its stage pivot."),
        ];
        let mut filtered = rows.iter().copied().filter(|(_, _, name, terms, _)| {
            guide_query.is_empty() || attributes::matches_words(&guide_query, &format!("{name} {terms} {}", crate::gui::i18n::tr(name)))
        }).peekable();
        let steady = attributes::matches_words(&filter, "Steady labels smooth movement playback frame advance");
        let scale = attributes::matches_words(&filter, "Label size scale font text alt scroll");
        if !steady && !scale && groups.is_empty() && filtered.peek().is_none() { return false; }
        let mut changed = false;
        let mut header = egui::CollapsingHeader::new(egui::RichText::new(crate::gui::i18n::tr("Guides")).strong())
            .id_salt(("display-guides", !query.is_empty())).default_open(true);
        if !query.is_empty() { header = header.open(Some(true)); }
        header.show(ui, |ui| {
            for (value, default, name, _, hint) in filtered {
                let r = defaults::compact_checkbox(ui, value(self), default, crate::gui::i18n::tr(name)).on_hover_text(crate::gui::i18n::tr(hint));
                nav.add(("guide", name), &r);
                changed |= r.changed();
            }
            if !steady && !scale && groups.is_empty() { return; }
            let searching = !guide_query.is_empty();
            let id = ui.make_persistent_id(("entity-labels", searching));
            let mut labels = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
            if searching { labels.set_open(true); }
            labels.show_header(ui, |ui| {
                let mut enabled = TYPES.iter().any(|&(key, _)| self.label_type_enabled(key));
                let r = ui.checkbox(&mut enabled, tr("Entity labels"))
                    .on_hover_text(tr("Show or hide labels without changing sprites, shadows or health bars."));
                nav.add(("guide", "Entity labels"), &r);
                if r.changed() {
                    self.toggle_all_labels();
                    changed = true;
                }
            }).body(|ui| {
                if self.gameplay_only {
                    ui.weak(crate::gui::i18n::tr("Turn off Gameplay only to see entity labels."));
                } else {
                    ui.weak(crate::gui::i18n::tr("These controls change text only. Expand a category to choose recorded types."))
                        .on_hover_text(type_filters::COUNT_HELP);
                }
                if steady {
                    let r = defaults::compact_checkbox(ui, &mut self.steady_labels, d.steady_labels, tr("Steady labels"))
                        .on_hover_text(tr("Keep labels still where possible during playback and single-tick steps. Values update every tick."));
                    nav.add(("guide", "Steady labels"), &r);
                    changed |= r.changed();
                }
                if scale {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Label size"));
                        let old = self.label_scale;
                        if ui.add_enabled(old > labels::MIN_SCALE, egui::Button::new("−")).clicked() {
                            labels::resize(&mut self.label_scale, -5);
                        }
                        ui.spacing_mut().slider_width = 85.;
                        ui.add(egui::Slider::new(&mut self.label_scale, labels::MIN_SCALE..=labels::MAX_SCALE).suffix("%"));
                        if ui.add_enabled(old < labels::MAX_SCALE, egui::Button::new("+")).clicked() {
                            labels::resize(&mut self.label_scale, 5);
                        }
                        if defaults::compact(ui, self.label_scale != d.label_scale, tr("Restore 100% label size")) {
                            self.label_scale = d.label_scale;
                        }
                        changed |= self.label_scale != old;
                    });
                    ui.small(tr("Alt + scroll over the scene to resize labels."));
                }
                if groups.is_empty() { return; }
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button(crate::gui::i18n::tr("Enable all")).clicked() {
                        self.show_all_labels();
                        changed = true;
                    }
                    if ui.small_button(crate::gui::i18n::tr("Disable all")).clicked() {
                        self.hide_labels = true;
                        changed = true;
                    }
                });
                for (key, label, kinds, search) in groups {
                    let Some(kinds) = kinds else {
                        changed |= self.label_checkbox(ui, key, label, nav);
                        continue;
                    };
                    let was_on = self.label_type_enabled(key);
                    let mut on = was_on;
                    let hint = if session::is_effect(key) || key == "damage" {
                        "Select an effect in the scene to see its label. The game’s artwork stays visible."
                    } else {
                        "Show or hide labels without changing sprites, shadows or health bars."
                    };
                    if type_filters::row(ui, (key, kinds), &mut self.hidden_label_types, &mut on,
                        &format!("{label} labels"), hint, &search, d.label_type_enabled(key),
                        type_filters::Scope::Labels, nav)
                    {
                        // A child can enable its parent without losing the other exclusions.
                        if was_on != on { self.flip_category(key); }
                        changed = true;
                    }
                }
            });
        });
        changed
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapsed_entity_labels_toggle_preserves_categories_and_recorded_types() {
        let ctx = egui::Context::default();
        let mut s = Settings { hide_labels: false, ..Settings::default() };
        s.hidden_labels.insert("animal".into());
        s.hidden_label_types.entry("impact".into()).or_default().insert("FX · impact2".into());
        let original = s.clone();
        let frame = |s: &mut Settings, events| {
            let mut changed = false;
            let mut out = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                ui.set_width(260.);
                changed |= s.guide_options(ui, "", None, &mut CheckRows::default());
            });
            out.textures_delta.clear();
            (out, changed)
        };
        let _ = frame(&mut s, vec![]);
        for hidden in [true, false] {
            let (out, _) = frame(&mut s, vec![]);
            let position = |text: &str| out.shapes.iter().find_map(|shape| {
                let egui::Shape::Text(t) = &shape.shape else { return None };
                (t.galley.text() == text).then(|| t.visual_bounding_rect().center())
            });
            assert!(position("Enable all").is_none());
            let pos = position("Entity labels").expect("visible even while collapsed");
            let button = |pressed| egui::Event::PointerButton {
                pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
            };
            let _ = frame(&mut s, vec![egui::Event::PointerMoved(pos), button(true)]);
            assert!(frame(&mut s, vec![button(false)]).1);
            assert_eq!(s.hide_labels, hidden);
            assert_eq!(s.hidden_labels, original.hidden_labels);
            assert_eq!(s.hidden_label_types, original.hidden_label_types);
        }
        assert!(s == original);
    }

    #[test]
    fn effect_captions_preserve_counts_and_support_both_search_spellings() {
        let title = "penguin_explode (4)";
        assert_eq!(kind_caption(title), "Penguin explosion (4)");
        assert!(kind_matches("penguin_explode", title));
        assert!(kind_matches("explosion", title));
        assert_eq!(kind_caption("blood_drop"), "Blood drop");
        assert_eq!(kind_caption("sparkleblast_fx (12)"), "Sparkle blast (12)");
    }

    #[test]
    fn steady_labels_default_on_and_respect_saved_choices() {
        assert!(defaults::settings().steady_labels);
        let mut settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(settings.steady_labels);
        for choice in [false, true] {
            settings.steady_labels = choice;
            let saved = serde_json::to_vec(&settings).unwrap();
            let restored: Settings = serde_json::from_slice(&saved).unwrap();
            assert_eq!(restored.steady_labels, choice);
        }
    }

    #[test]
    fn hiding_orb_labels_preserves_actor_and_settings() {
        let mut s = Settings::default();
        s.hidden_labels.insert("animal".into());
        let saved = serde_json::to_vec(&s).unwrap();
        let s: Settings = serde_json::from_slice(&saved).unwrap();
        assert!(s.animals && s.labels);
        assert!(s.hidden_labels.contains("animal"));
        assert!(!s.hidden_labels.contains("enemy"));
        let before: Settings =
            serde_json::from_str(r#"{"labels":true,"animals":true,"estimate_bombs":true}"#)
                .unwrap();
        assert!(before.hidden_labels.is_empty() && before.animals);
        assert!(
            !serde_json::to_string(&before)
                .unwrap()
                .contains("estimate_bombs")
        );
    }
}
