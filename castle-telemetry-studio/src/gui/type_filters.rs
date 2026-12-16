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

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Scope {
    Artwork,
    Labels,
}

pub(super) const COUNT_HELP: &str = "The number in brackets counts distinct recorded instances of this type across the entire recording. An instance seen over many ticks counts once. This is not a cast count. The number is omitted if an instance ID is missing.";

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
    default: bool,
    scope: Scope,
) -> bool {
    let labels = scope == Scope::Labels;
    let filter = if labels {
        !search.is_empty() // The label list already removed category words.
    } else {
        matches(kinds, search) && !attributes::matches_words(search, label)
    };
    let id = ui.make_persistent_id(("recorded-types", labels, group, filter));
    let mut header =
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
    if filter {
        header.set_open(true);
    }
    let mut changed = false;
    let partial = *on && hidden.contains_key(group);
    header.show_header(ui, |ui| {
        let edited = *on != default || partial;
        let result = ui.scope(|ui| {
            if edited {
                let reserve = 24. + ui.spacing().item_spacing.x;
                ui.set_max_width((ui.available_width() - reserve).max(20.));
            }
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            ui.add(egui::Checkbox::new(on, label).indeterminate(partial))
        }).inner;
        let reset = defaults::compact(ui, edited, "Restore this group and all its types");
        if result.changed() || reset {
            if reset {
                *on = default;
            }
            hidden.remove(group);
            changed = true;
        }
        result.on_hover_ui(|ui| {
            ui.strong(label);
            if !hint.is_empty() {ui.label(hint);}
            ui.label("Expand to choose recorded types. The group tickbox switches every type off or on, including those hidden by a search.");
            ui.label(COUNT_HELP);
        });
    }).body(|ui| {
        for (key, title) in kinds {
            if filter {
                let found = if labels {
                    label_options::kind_matches(search, title)
                } else {
                    attributes::matches_words(search, title)
                };
                if !found { continue; }
            }
            let mut enabled = *on && !hidden.get(group).is_some_and(|set| set.contains(key));
            if ui.push_id(key,|ui| {
                let caption = labels.then(|| label_options::kind_caption(title));
                let text = caption.as_deref().unwrap_or(title);
                defaults::compact_checkbox(ui, &mut enabled, default, text)
                    .on_hover_ui(|ui| {
                        ui.strong(format!("{label} · {text}"));
                        if text != title { ui.label(format!("Recorded as {title}")); }
                        if labels {
                            ui.label("Changes only the Studio label for this type in this recording.");
                        } else {
                            ui.label("Changes the display for this recording only.");
                        }
                        ui.label(COUNT_HELP);
                    })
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
    fn parent_default_restores_filtered_out_children_only_in_its_group() {
        let kinds = Kinds::from([("a".into(), "Fire".into()), ("b".into(), "Ice".into())]);
        let mut s = Settings::default();
        s.hidden_types.insert("splash".into(), BTreeSet::from(["b".into()]));
        s.hidden_types.insert("enemy".into(), BTreeSet::from(["other".into()]));
        let ctx = egui::Context::default();
        let frame = |s: &mut Settings, events| {
            let mut changed = false;
            let mut out = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                ui.set_width(180.);
                changed |= row(
                    ui, ("splash", &kinds), &mut s.hidden_types, &mut s.splash,
                    "Splash magic", "", "fire", defaults::settings().splash, Scope::Artwork,
                );
            });
            out.textures_delta.clear();
            (out, changed)
        };
        let (out, _) = frame(&mut s, vec![]);
        // Fire is already visible. Only the partially hidden parent needs a reset.
        let pos = out.shapes.iter().find_map(|shape| {
            let egui::Shape::Text(t) = &shape.shape else { return None };
            (t.galley.text() == "↺").then(|| t.visual_bounding_rect().center())
        }).expect("partial group default");
        let event = |pressed| egui::Event::PointerButton {
            pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut s, vec![egui::Event::PointerMoved(pos), event(true)]);
        assert!(frame(&mut s, vec![event(false)]).1);
        assert!(s.splash && !s.hidden_types.contains_key("splash"));
        assert!(s.hidden_types["enemy"].contains("other"));
    }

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
