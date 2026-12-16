//! Per-recording display choices. The parent controls the whole group,
//! even when a search only shows a subset of its children.
use super::*;

const GROUPS: &[(&str, &str, &str)] = &[
    ("Players", "players", "player"),
    ("Enemies", "enemies", "enemy"),
    ("Bosses", "bosses", "boss"),
    ("NPC allies", "allies", "ally"),
    ("Animal orbs", "animals", "animal"),
    ("Item drops", "drops", "drop"),
    ("Projectiles", "projectiles", "projectile"),
    ("Splash magic", "splash", "splash"),
    ("Magic jumps", "magic_jump", "magic_jump"),
    ("Magic auras", "aura", "aura"),
    ("Boomerang trails", "boomerang_trails", "boomerang_trail"),
    ("Projectile impacts", "impacts", "impact"),
    ("Bomb explosions", "explosions", "explosion"),
    ("Footstep dust", "dust", "dust"),
    ("Other FX", "other_fx", "fx"),
    ("Damage numbers", "damage_numbers", "damage"),
];

pub(super) type Exclusions = BTreeMap<String, BTreeSet<String>>;
type Kinds = BTreeMap<String, String>;

impl Settings {
    pub(super) fn render_actor(&self, actor: Actor<'_>) -> bool {
        if !self.visible(actor) {
            return false;
        }
        if self.hidden_types.is_empty() {
            return true;
        }
        let group = if actor.boss_name().is_some() {
            "boss"
        } else {
            session::visual_group(actor.record, actor.appearance())
        };
        !self.hidden_types.get(group).is_some_and(|hidden| {
            hidden.contains(&session::visual_type(actor.record, actor.appearance()))
        })
    }

    pub(super) fn reset_type_filter(&mut self, action: &str) {
        if let Some((_, _, group)) = GROUPS.iter().find(|(_, key, _)| *key == action) {
            self.hidden_types.remove(*group);
        }
    }
}

pub(super) fn types<'a>(info: Option<&'a Info>, name: &str) -> Option<(&'static str, &'a Kinds)> {
    let group = GROUPS.iter().find(|(label, _, _)| *label == name)?.2;
    let kinds = info?.visual_types.get(group)?;
    (!kinds.is_empty()).then_some((group, kinds))
}

pub(super) fn matches(kinds: &Kinds, query: &str) -> bool {
    !query.trim().is_empty()
        && kinds
            .values()
            .any(|text| attributes::matches_words(query, text))
}

fn set_child(
    on: &mut bool,
    hidden: &mut Exclusions,
    group: &str,
    kinds: &Kinds,
    id: &str,
    show: bool,
) {
    if !*on {
        if !show {
            return;
        }
        hidden.insert(group.to_owned(), kinds.keys().cloned().collect());
    }
    let set = hidden.entry(group.to_owned()).or_default();
    if show {
        set.remove(id);
    } else {
        set.insert(id.to_owned());
    }
    *on = set.len() < kinds.len();
    if !*on || set.is_empty() {
        hidden.remove(group);
    }
}

pub(super) fn row(
    ui: &mut egui::Ui,
    (group, kinds): (&str, &Kinds),
    hidden: &mut Exclusions,
    on: &mut bool,
    label: &str,
    hint: &str,
    search: &str,
) -> bool {
    let filter = matches(kinds, search) && !attributes::matches_words(search, label);
    let id = ui.make_persistent_id(("recorded-types", group, filter));
    let mut header =
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
    if filter {
        header.set_open(true);
    }
    let mut changed = false;
    let partial = *on && hidden.contains_key(group);
    header.show_header(ui, |ui| {
        let result = ui.add(egui::Checkbox::new(on, label).indeterminate(partial));
        if result.changed() {
            hidden.remove(group);
            changed = true;
        }
        result.on_hover_ui(|ui| {
            if !hint.is_empty() {ui.label(hint);}
            ui.label("Expand to choose recorded types. The group tickbox switches every type off or on, including those hidden by a search.");
        });
    }).body(|ui| {
        for (key, title) in kinds {
            if filter && !attributes::matches_words(search,title) {continue;}
            let mut enabled = *on && !hidden.get(group).is_some_and(|set| set.contains(key));
            if ui.push_id(key,|ui| {
                ui.checkbox(&mut enabled,title.as_str())
                    .on_hover_text(format!("{label} · {title}\nChanges the display for this recording only."))
                    .changed()
            }).inner {
                set_child(on,hidden,group,kinds,key,enabled);
                changed = true;
            }
        }
    });
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_off_group_can_enable_one_type_then_restore_or_clear_everything() {
        let kinds = Kinds::from([("a".into(), "A".into()), ("b".into(), "B".into())]);
        let mut s = Settings::default();
        s.splash = false;
        let edit = |s: &mut Settings, id: &str, v| {
            set_child(&mut s.splash, &mut s.hidden_types, "splash", &kinds, id, v)
        };
        edit(&mut s, "a", true);
        assert!(s.splash && s.hidden_types["splash"].contains("b"));
        edit(&mut s, "a", false);
        assert!(!s.splash && s.hidden_types.is_empty());
        edit(&mut s, "b", true);
        edit(&mut s, "a", true);
        assert!(s.splash && s.hidden_types.is_empty());
        edit(&mut s, "b", false);
        let saved = serde_json::to_string(&s).unwrap();
        assert!(!saved.contains("hidden_types"));
    }
}
