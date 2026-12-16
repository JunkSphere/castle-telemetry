use super::{Actor, Info, Settings, attributes, defaults, egui, session, type_filters};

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

    fn label_checkbox(&mut self, ui: &mut egui::Ui, key: &str, caption: &str) -> bool {
        let mut show = self.label_type_enabled(key);
        let default = defaults::settings().label_type_enabled(key);
        let changed = ui.horizontal_wrapped(|ui| {
            let partial = show && self.hidden_label_types.contains_key(key);
            let toggle = ui.add(egui::Checkbox::new(&mut show, caption).indeterminate(partial))
                .on_hover_text("Applies to every label of this type. Sprites, shadows and health bars are unchanged.");
            toggle.changed() || defaults::compact(ui, show != default, "Restore this label type")
        }).inner;
        if !changed {
            return false;
        }
        self.toggle_label_type(key);
        ui.ctx().request_repaint();
        true
    }

    pub(super) fn selected_label_option(&mut self, ui: &mut egui::Ui, actor: Actor<'_>) -> bool {
        let (key, category) = Self::label_type(actor);
        let name = match category {
            "NPC allies" => category.to_owned(),
            "Other FX" => "other FX".into(),
            _ => category.to_lowercase(),
        };
        let changed = self.label_checkbox(ui, key, &format!("Show labels for all {name}"));
        if self.gameplay_only {
            ui.weak("Gameplay only hides all labels.");
        }
        changed
    }

    pub(super) fn label_options(&mut self, ui: &mut egui::Ui, search: &str, info: Option<&Info>) -> bool {
        let query = search.trim().to_lowercase();
        let filter = query.split_whitespace()
            .filter(|word| !matches!(*word, "entity" | "label" | "labels"))
            .collect::<Vec<_>>().join(" ");
        let attack = attributes::matches_words(&filter, "Attack hitboxes hit boxes");
        let hurt = attributes::matches_words(&filter, "Hurtbox targets hurtboxes hurt boxes");
        let groups: Vec<_> = TYPES.into_iter().filter_map(|(key, label)| {
            let kinds = info.and_then(|i| i.visual_types.get(key));
            let query = filter.split_whitespace()
                .filter(|word| !attributes::matches_words(word, label))
                .collect::<Vec<_>>().join(" ");
            let kinds = kinds.filter(|m| !m.is_empty());
            (query.is_empty() || kinds.is_some_and(|m| m.values().any(|t| kind_matches(&query, t))))
                .then_some((key, label, kinds, query))
        }).collect();
        if groups.is_empty() && !attack && !hurt {
            return false;
        }
        let mut changed = false;
        let mut header = egui::CollapsingHeader::new("Entity labels").id_salt("entity-labels");
        if !query.is_empty() { header = header.open(Some(true)); }
        header.show(ui, |ui| {
            let d = defaults::settings();
            if attack {
                changed |= defaults::compact_checkbox(ui, &mut self.hitboxes, d.hitboxes, "Attack hitboxes")
                    .on_hover_text("Show the recorded attack checks. Customise their appearance in Overlays.").changed();
            }
            if hurt {
                changed |= defaults::compact_checkbox(ui, &mut self.hurt_targets, d.hurt_targets, "Hurtbox targets")
                    .on_hover_text("Mark defenders’ ground positions during checks. Older recordings use tick samples. Click a cross to inspect the check.").changed();
            }
            if groups.is_empty() { return; }
            if attack || hurt { ui.separator(); }
            if self.gameplay_only {
                ui.weak("Turn off Gameplay only to see entity labels.");
            } else {
                ui.weak("These controls change text only. Expand a category to choose recorded types.")
                    .on_hover_text(type_filters::COUNT_HELP);
            }
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("Show all").clicked() {
                    self.show_all_labels();
                    changed = true;
                }
                if ui.small_button("Hide all").clicked() {
                    self.hide_labels = true;
                    changed = true;
                }
                if defaults::button(
                    ui,
                    self.hide_labels != d.hide_labels || self.hidden_labels != d.hidden_labels
                        || !self.hidden_label_types.is_empty(),
                    "Restore all entity label choices",
                ) {
                    self.hide_labels = d.hide_labels;
                    self.hidden_labels.clone_from(&d.hidden_labels);
                    self.hidden_label_types.clear();
                    changed = true;
                }
            });
            for (key, label, kinds, search) in groups {
                let Some(kinds) = kinds else {
                    changed |= self.label_checkbox(ui, key, label);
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
                    type_filters::Scope::Labels)
                {
                    // A child can enable its parent without losing the other exclusions.
                    if was_on != on { self.flip_category(key); }
                    changed = true;
                }
            }
        });
        changed
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
