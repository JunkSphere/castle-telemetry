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

fn placement(actor: Actor<'_>) -> Option<(u32, u64)> {
    match actor.id {
        attributes::Identity::Tracked { context, uid } => Some((context, uid)),
        attributes::Identity::Sample { .. } => None,
    }
}

fn artwork_group<'a>(actor: Actor<'a>) -> &'a str {
    if actor.boss_name().is_some() {
        "boss"
    } else {
        session::visual_group(actor.record, actor.appearance())
    }
}

impl Settings {
    pub(super) fn render_actor(&self, actor: Actor<'_>) -> bool {
        if !self.visible(actor)
            || (!self.hidden_placements.is_empty()
                && placement(actor).is_some_and(|key| self.hidden_placements.contains(&key)))
        {
            return false;
        }
        if self.hidden_types.is_empty() {
            return true;
        }
        !self.hidden_types.get(artwork_group(actor)).is_some_and(|hidden| {
            hidden.contains(&session::visual_type(actor.record, actor.appearance()))
        })
    }

    pub(super) fn selected_render_options(
        &mut self, ui: &mut egui::Ui, actor: Actor<'_>, info: Option<&Info>, nav: &mut inspect::CheckRows,
    ) -> bool {
        let mut changed = false;
        if let Some(key) = placement(actor) {
            let mut show = !self.hidden_placements.contains(&key);
            let r = defaults::compact_checkbox(ui, &mut show, true, crate::gui::i18n::tr("Show this placement"))
                .on_hover_text(crate::gui::i18n::tr("Only this recorded instance, across ticks. The type filter also applies."));
            nav.add(("placement", key), &r);
            if r.changed() {
                if show {
                    self.hidden_placements.remove(&key);
                } else {
                    self.hidden_placements.insert(key);
                }
                changed = true;
            }
        } else {
            ui.weak(crate::gui::i18n::tr("No recorded ID for individual visibility."));
        }

        let group = artwork_group(actor);
        let Some(kinds) = info.and_then(|i| i.visual_types.get(group)) else { return changed };
        let id = session::visual_type(actor.record, actor.appearance());
        let Some(title) = kinds.get(&id) else { return changed };
        let d = defaults::settings();
        let (on, default) = match group {
            "player" => (&mut self.players, d.players),
            "enemy" => (&mut self.enemies, d.enemies),
            "boss" => (&mut self.bosses, d.bosses),
            "ally" => (&mut self.allies, d.allies),
            "animal" => (&mut self.animals, d.animals),
            "drop" => (&mut self.drops, d.drops),
            "projectile" => (&mut self.projectiles, d.projectiles),
            "splash" => (&mut self.splash, d.splash),
            "magic_jump" => (&mut self.magic_jump, d.magic_jump),
            "aura" => (&mut self.aura, d.aura),
            "boomerang_trail" => (&mut self.boomerang_trails, d.boomerang_trails),
            "impact" => (&mut self.impacts, d.impacts),
            "explosion" => (&mut self.explosions, d.explosions),
            "dust" => (&mut self.dust, d.dust),
            "fx" => (&mut self.other_fx, d.other_fx),
            "damage" => (&mut self.damage_numbers, d.damage_numbers),
            _ => return changed,
        };
        let mut show = *on && !self.hidden_types.get(group).is_some_and(|set| set.contains(&id));
        let r = defaults::compact_checkbox(ui, &mut show, default, &format!("Show all {title}"))
            .on_hover_text(format!("Show or hide all placements of {title}. Individually hidden placements stay hidden.\n{COUNT_HELP}"));
        nav.add(("all-type", group, &id), &r);
        if r.changed() {
            set_child(on, &mut self.hidden_types, group, kinds, &id, show);
            changed = true;
        }
        changed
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
            .any(|text| label_options::kind_matches(query, text))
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
    nav: &mut inspect::CheckRows,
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
    let caption = if labels && !crate::gui::i18n::english() {
        label.strip_suffix(" labels").unwrap_or(label)
    } else {
        label
    };
    header.show_header(ui, |ui| {
        let edited = *on != default || partial;
        let mut result = ui.scope(|ui| {
            if edited {
                let reserve = defaults::compact_space(ui);
                ui.set_max_width((ui.available_width() - reserve).max(20.));
            }
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            ui.add(egui::Checkbox::new(on, crate::gui::i18n::tr(caption)).indeterminate(partial))
        }).inner;
        if defaults::compact(ui, edited, crate::gui::i18n::tr("Restore this group and all its types")) {
            *on = default;
            result.mark_changed();
        }
        nav.add(("type-group", labels, group), &result);
        if result.changed() {
            hidden.remove(group);
            changed = true;
        }
        result.on_hover_ui(|ui| {
            ui.strong(crate::gui::i18n::tr(caption));
            if !hint.is_empty() {ui.label(crate::gui::i18n::tr(hint));}
            ui.label(crate::gui::i18n::tr("Expand to choose recorded types. The group tickbox switches every type off or on, including those hidden by a search."));
            ui.label(COUNT_HELP);
        });
    }).body(|ui| {
        for (key, title) in kinds {
            if filter && !label_options::kind_matches(search, title) {
                continue;
            }
            let mut enabled = *on && !hidden.get(group).is_some_and(|set| set.contains(key));
            if ui.push_id(key,|ui| {
                // Keep the raw artwork name unless the search matched its
                // friendly label. Both names stay available in the tooltip.
                let caption = (labels || (filter && !attributes::matches_words(search, title)))
                    .then(|| label_options::kind_caption(title));
                let text = caption.as_deref().unwrap_or(title);
                let r = defaults::compact_checkbox(ui, &mut enabled, default, text);
                nav.add(("type-child", labels, group, key), &r);
                r
                    .on_hover_ui(|ui| {
                        ui.strong(format!("{label} · {text}"));
                        if text != title { ui.label(format!("Recorded as {title}")); }
                        if labels {
                            ui.label(crate::gui::i18n::tr("Changes only the Studio label for this type in this recording."));
                        } else {
                            ui.label(crate::gui::i18n::tr("Changes the display for this recording only."));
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
    fn artwork_search_accepts_the_same_effect_names_as_entity_labels() {
        let kinds = Kinds::from([
            ("penguin".into(), "penguin_explode (4)".into()),
            ("grass".into(), "grass1 (3)".into()),
        ]);
        for (query, caption) in [
            ("Penguin explosion", "Penguin explosion (4)"),
            ("penguin_explode", "penguin_explode (4)"),
        ] {
            assert!(matches(&kinds, query));
            let ctx = egui::Context::default();
            let mut s = Settings::default();
            let mut draw = |time| ctx.run_ui(egui::RawInput { time: Some(time), ..Default::default() }, |ui| {
                ui.set_width(230.);
                row(
                    ui, ("fx", &kinds), &mut s.hidden_types, &mut s.other_fx, "Other FX",
                    "", query, true, Scope::Artwork, &mut inspect::CheckRows::default(),
                );
            });
            draw(0.).textures_delta.clear();
            let mut out = draw(0.5);
            out.textures_delta.clear();
            let visible = |label: &str| out.shapes.iter().any(|s| {
                matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == label)
            });
            assert!(visible(caption));
            assert!(!visible("grass1 (3)"));
        }
    }

    #[test]
    fn inspect_placement_and_type_switches_are_independent_and_reversible() {
        let mut detail = session::Detail {
            context: 10, tick: 12, rng: vec![], state: None, state_phase: String::new(),
            records: [(7, "impact1"), (8, "impact1"), (9, "impact2")].into_iter()
                .map(|(uid, label)| serde_json::json!({
                    "event":"entity","role":"impact","uid":uid,"fx_label":label
                })).collect(),
        };
        let mut info = Info::default();
        info.visual_types.insert("impact".into(), Kinds::from([
            ("FX · impact1".into(), "impact1 (2)".into()),
            ("FX · impact2".into(), "impact2 (1)".into()),
        ]));
        let mut settings = Settings::default();
        settings.hidden_label_types.insert("impact".into(), BTreeSet::from(["FX · impact2".into()]));
        let original = settings.clone();
        let ctx = egui::Context::default();
        let actors = attributes::actors(&detail);
        let frame = |s: &mut Settings, events| {
            let mut out = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                ui.set_width(230.);
                s.selected_render_options(ui, actors[0], Some(&info), &mut inspect::CheckRows::default());
            });
            out.textures_delta.clear();
            out
        };
        let click = |s: &mut Settings, text: &str| {
            let _ = frame(s, vec![]);
            let out = frame(s, vec![]);
            let pos = out.shapes.iter().find_map(|shape| {
                let egui::Shape::Text(t) = &shape.shape else { return None };
                (t.galley.text() == text).then(|| t.visual_bounding_rect().center())
            }).unwrap_or_else(|| panic!("Missing {text}"));
            let button = |pressed| egui::Event::PointerButton {
                pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
            };
            let _ = frame(s, vec![egui::Event::PointerMoved(pos), button(true)]);
            let _ = frame(s, vec![button(false)]);
        };
        let visible = |s: &Settings| actors.iter().map(|a| s.render_actor(*a)).collect::<Vec<_>>();
        click(&mut settings, "Show this placement");
        assert_eq!(visible(&settings), [false, true, true]);
        assert!(!serde_json::to_string(&settings).unwrap().contains("hidden_placements"));
        click(&mut settings, "Show all impact1 (2)");
        assert_eq!(visible(&settings), [false, false, true]);
        assert!(settings.hidden_types["impact"].contains("FX · impact1"));
        click(&mut settings, "Show all impact1 (2)");
        assert_eq!(visible(&settings), [false, true, true]);
        click(&mut settings, "Default");
        assert_eq!(visible(&settings), [true, true, true]);
        click(&mut settings, "Show all impact1 (2)");
        click(&mut settings, "Default");
        assert!(settings == original);
        settings.hidden_placements.insert((10, 7));
        detail.tick += 1;
        assert!(!settings.render_actor(attributes::actors(&detail)[0]));
        detail.context += 1;
        assert!(settings.render_actor(attributes::actors(&detail)[0]));
    }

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
                let mut nav = inspect::CheckRows::default();
                changed |= row(
                    ui, ("splash", &kinds), &mut s.hidden_types, &mut s.splash,
                    "Splash magic", "", "fire", defaults::settings().splash, Scope::Artwork,
                    &mut nav,
                );
                nav.finish(ui, "display-checklist");
            });
            out.textures_delta.clear();
            (out, changed)
        };
        let (out, _) = frame(&mut s, vec![]);
        // Fire is already visible. Only the partially hidden parent needs a reset.
        let pos = out.shapes.iter().find_map(|shape| {
            let egui::Shape::Text(t) = &shape.shape else { return None };
            (t.galley.text() == "Default").then(|| t.visual_bounding_rect().center())
        }).expect("partial group default");
        let event = |pressed| egui::Event::PointerButton {
            pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut s, vec![egui::Event::PointerMoved(pos), event(true)]);
        assert!(frame(&mut s, vec![event(false)]).1);
        assert!(s.splash && !s.hidden_types.contains_key("splash"));
        assert!(s.hidden_types["enemy"].contains("other"));
        let group = egui::Id::unique(("type-group", false, "splash"));
        assert_eq!(inspect::row_selection(&ctx, "display-checklist", &[group], |id| *id).0, Some(0));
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
