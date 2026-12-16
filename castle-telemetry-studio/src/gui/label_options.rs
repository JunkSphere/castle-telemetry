use super::{Actor, Settings, egui};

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
        !self.hidden_labels.contains(Self::label_type(actor).0)
    }

    fn label_checkbox(&mut self, ui: &mut egui::Ui, key: &str, caption: &str) -> bool {
        let mut show = !self.hidden_labels.contains(key);
        if !ui.checkbox(&mut show, caption)
            .on_hover_text("Applies to every label of this type. Sprites, shadows and health bars are unchanged.")
            .changed()
        {
            return false;
        }
        if show {
            self.hidden_labels.remove(key);
        } else {
            self.hidden_labels.insert(key.into());
        }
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
        } else if self.hide_labels {
            ui.weak("Hide labels is on for every type.");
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
            ui.weak("Hide text without hiding sprites or changing Inspect.");
            ui.horizontal(|ui| {
                if ui.small_button("Show all").clicked() {
                    self.hidden_labels.clear();
                    changed = true;
                }
                if ui.small_button("Hide all").clicked() {
                    self.hidden_labels
                        .extend(TYPES.iter().map(|(k, _)| (*k).to_owned()));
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
