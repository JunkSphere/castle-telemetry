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
    pub(super) fn label_enabled(&self, actor: Actor<'_>) -> bool {
        let key = match actor.role() {
            "enemy" if actor.boss_name().is_some() => "boss",
            role if TYPES.iter().any(|&(key, _)| key == role) => role,
            _ if actor.boss_name().is_some() => "boss",
            _ => "enemy",
        };
        !self.hidden_labels.contains(key)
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
                let mut show = !self.hidden_labels.contains(key);
                if ui.checkbox(&mut show, label).changed() {
                    if show {
                        self.hidden_labels.remove(key);
                    } else {
                        self.hidden_labels.insert(key.into());
                    }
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
