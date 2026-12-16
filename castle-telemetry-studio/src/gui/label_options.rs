use super::{Actor, Settings, defaults, egui};

pub(super) const TYPES: [(&str, &str); 15] = [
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
];

impl Settings {
    fn label_type(actor: Actor<'_>) -> (&'static str, &'static str) {
        let role = match actor.role() {
            "enemy" if actor.boss_name().is_some() => "boss",
            role => role,
        };
        TYPES
            .into_iter()
            .find(|&(key, _)| key == role)
            .unwrap_or(TYPES[1])
    }

    pub(super) fn label_enabled(&self, actor: Actor<'_>) -> bool {
        self.label_type_enabled(Self::label_type(actor).0)
    }

    fn label_type_enabled(&self, key: &str) -> bool {
        !self.hide_labels && !self.hidden_labels.contains(key)
    }

    fn show_all_labels(&mut self) {
        self.hide_labels = false;
        self.hidden_labels.clear();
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
            let toggle = ui.checkbox(&mut show, caption)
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

    pub(super) fn label_options(&mut self, ui: &mut egui::Ui, search: &str) -> bool {
        let search = search.trim().to_lowercase();
        let matches = |name: &str| {
            search
                .split_whitespace()
                .all(|s| name.to_lowercase().contains(s) || "labels".contains(s))
        };
        if !TYPES.iter().any(|&(_, label)| matches(label)) {
            return false;
        }
        let mut changed = false;
        let mut header = egui::CollapsingHeader::new("Entity labels").id_salt("entity-labels");
        if !search.is_empty() {
            header = header.open(Some(true));
        }
        header.show(ui, |ui| {
            if self.gameplay_only {
                ui.weak("Turn off Gameplay only to see entity labels.");
            } else {
                ui.weak("Hide text without hiding sprites or changing Inspect.");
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
                let d = defaults::settings();
                if defaults::button(
                    ui,
                    self.hide_labels != d.hide_labels || self.hidden_labels != d.hidden_labels,
                    "Restore all entity label choices",
                ) {
                    self.hide_labels = d.hide_labels;
                    self.hidden_labels.clone_from(&d.hidden_labels);
                    changed = true;
                }
            });
            for (key, label) in TYPES {
                if !matches(label) {
                    continue;
                }
                changed |= self.label_checkbox(ui, key, label);
            }
        });
        changed
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
