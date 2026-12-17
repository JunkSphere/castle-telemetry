use super::*;
use attributes::{actors, numeric_width, value_text};
#[derive(Default)]
pub(super) struct Live {
    pub(super) mode: Option<bool>,
    compare: bool,
}
impl App {
    pub(super) fn live_visible(&self) -> bool {
        self.live.mode.unwrap_or_else(|| {
            self.settings
                .attributes
                .iter()
                .filter(|f| !f.is_health())
                .count()
                > 4
        })
    }
    pub(super) fn live_panel(&mut self, ui: &mut egui::Ui) {
        if self.tab != 0 || !self.live_visible() || self.info.is_none() {
            return;
        }
        egui::Panel::right("live-values")
            .default_size(315.)
            .min_size(205.)
            .resizable(true)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.heading(crate::gui::i18n::tr("Live values"));
                    if ui.small_button(crate::gui::i18n::tr("Auto")).clicked() {
                        self.live.mode = None
                    }
                    if ui.small_button(crate::gui::i18n::tr("Hide")).clicked() {
                        self.live.mode = Some(false)
                    }
                });
                let Some(d) = &self.detail else { return };
                // Decide the row from the available space, never the current tick.
                let tick = format!("Tick {}", d.tick);
                let same_row = ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.live.compare, false, crate::gui::i18n::tr("Focus"));
                    ui.selectable_value(&mut self.live.compare, true, crate::gui::i18n::tr("Compare"));
                    let width = ui.painter().layout_no_wrap(
                        "Tick 88888888888888888888".into(),
                        egui::TextStyle::Body.resolve(ui.style()),
                        ui.visuals().text_color(),
                    ).size().x;
                    let fits = ui.available_width() >= width;
                    if fits {
                        ui.weak(tick.as_str());
                    }
                    fits
                }).inner;
                if !same_row {
                    ui.weak(tick);
                }
                let samples = actors(d);
                let list: Vec<_> = samples
                    .iter()
                    .filter(|a| !a.effect() && (self.settings.inactive || a.active()))
                    .copied()
                    .collect();
                let current = self.resolve_actor(&samples).or_else(|| {
                    if self.selected.is_none() {
                        list.first().copied()
                    } else {
                        None
                    }
                });
                const LIST: &str = "live-actors";
                let index = current.and_then(|a| list.iter().position(|row| row.id == a.id));
                let moved = list_focus::moved(ui.ctx(), LIST, index, list.len()).map(|i| list[i]);
                let current = moved.or(current);
                let mut choose = moved.map(|a| a.id);
                ui.horizontal_wrapped(|ui| {
                    egui::ComboBox::from_id_salt("live-actor")
                        .selected_text(
                            current.map_or_else(|| "Select actor".to_owned(), |a| a.name()),
                        )
                        .show_ui(ui, |ui| {
                            let mut nav = dropdown::Cursor::new(ui);
                            for a in &list {
                                let active = current.is_some_and(|c| c.id == a.id);
                                let row = ui.selectable_label(active, a.name());
                                if nav.activate(ui, &row, active) {
                                    ui.close();
                                    list_focus::claim(ui.ctx(), LIST);
                                    choose = Some(a.id);
                                }
                            }
                        });
                    let default = defaults::settings().by_slot;
                    let toggle = ui.checkbox(&mut self.settings.by_slot, crate::gui::i18n::tr("By slot"));
                    let reset = defaults::compact(
                        ui,
                        self.settings.by_slot != default,
                        crate::gui::i18n::tr("Restore follow mode"),
                    );
                    if reset {
                        self.settings.by_slot = default;
                    }
                    if toggle.changed() || reset {
                        // Follow the actor currently shown, even with Inspect
                        // closed. Its slot or occupant can change between ticks.
                        if let Some(actor) = current {
                            self.selected = Some(actor.id);
                            self.selected_slot = Slot::from_record(d.context, actor.record);
                        }
                        self.settings.save();
                    }
                });
                ui.separator();
                let columns = if self.live.compare {
                    list
                } else {
                    current.into_iter().collect()
                };
                if columns.is_empty() {
                    ui.weak(crate::gui::i18n::tr("No sample on this tick. Select another actor or follow the slot."));
                }
                if self.settings.attributes.is_empty() {
                    ui.weak(crate::gui::i18n::tr("Choose fields in Display or Inspect."));
                }
                egui::ScrollArea::both()
                    .id_salt("live-table")
                    .show(ui, |ui| {
                        // Reserve one long value per actor even on empty/short samples.
                        // Anything wider can scroll horizontally with its header.
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                        let font = egui::TextStyle::Monospace.resolve(ui.style());
                        // Health counters use less room than coordinates. Keep
                        // multiple actor selectors reachable in the default panel.
                        let width = if self.settings.attributes.iter().all(Field::is_health) {
                            ui.painter().layout_no_wrap(
                                "-0000000000".into(), font, ui.visuals().text_color(),
                            ).size().x.ceil()
                        } else {
                            numeric_width(ui, font)
                        };
                        egui::Grid::new("live-fields")
                            .striped(true)
                            .spacing([13., 6.])
                            .show(ui, |ui| {
                                ui.weak(crate::gui::i18n::tr("Attribute"));
                                for a in &columns {
                                    let selected = current.is_some_and(|c| c.id == a.id);
                                    let header = ui.add(
                                        egui::Button::selectable(selected, a.name())
                                            .min_size(Vec2::new(width, 0.)),
                                    );
                                    if moved.is_some() && selected {
                                        header.scroll_to_me(None);
                                    }
                                    if header.clicked() {
                                        list_focus::claim(ui.ctx(), LIST);
                                        choose = Some(a.id)
                                    }
                                }
                                ui.end_row();
                                for field in &self.settings.attributes {
                                    ui.label(field.caption()).on_hover_text(field.name());
                                    for a in &columns {
                                        ui.monospace(
                                            a.readout(field).as_deref()
                                                .map_or_else(|| "—".to_owned(), value_text),
                                        );
                                    }
                                    ui.end_row();
                                }
                            });
                    });
                if let Some(id) = choose {
                    self.select_actor(Some(id))
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_values_keep_the_grid_in_place_across_long_ticks_and_decimals() {
        let ctx = egui::Context::default();
        let mut app = App::create(ctx.clone(), None, false);
        app.info = Some(Arc::new(Info::default()));
        app.live.mode = Some(true);
        app.context = 10;
        app.settings.attributes = [Field::Property("x".into()), Field::Property("y".into())].into();
        let mut draw = |tick, x: f64| {
            app.detail = Some(Detail {
                context: 10, tick,
                records: vec![serde_json::json!({
                    "event":"entity","role":"enemy","slot":1,"uid":8,
                    "properties":{"x":{"value":x},"y":{"value":987}}
                })],
                rng: vec![], state: None, state_phase: String::new(),
            });
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900., 600.))),
                ..Default::default()
            }, |ui| app.live_panel(ui));
            output.textures_delta.clear();
            output
        };
        let position = |out: &egui::FullOutput, text: &str| {
            out.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text() == text => Some(t.pos),
                _ => None,
            }).unwrap_or_else(|| panic!("missing live value {text}"))
        };
        draw(1, 1.);
        let short = draw(1, 1.);
        let long = draw(u64::MAX, -3135.073486328125);
        assert_eq!(position(&short, "1"), position(&long, "-3135.073486328125"));
        assert_eq!(position(&short, "987"), position(&long, "987"));
    }

    #[test]
    fn changing_follow_mode_keeps_the_displayed_actor_without_inspect() {
        let ctx = egui::Context::default();
        let mut app = App::create(ctx.clone(), None, false);
        app.info = Some(Arc::new(Info::default()));
        app.live.mode = Some(true);
        app.context = 10;
        app.settings.ui.sidebar = false;
        app.settings.by_slot = true;
        app.selected = Some(Identity::Tracked { context: 10, uid: 2 });
        app.detail = Some(Detail {
            context: 10, tick: 21,
            records: vec![serde_json::json!({"event":"entity","role":"enemy","slot":3,"uid":8})],
            rng: vec![], state: None, state_phase: String::new(),
        });
        app.selected_slot = Slot::from_record(10, &app.detail.as_ref().unwrap().records[0]);
        let draw = |app: &mut App, events| {
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900., 600.))),
                events, ..Default::default()
            }, |ui| app.live_panel(ui));
            output.textures_delta.clear();
            output
        };
        draw(&mut app, vec![]);
        let out = draw(&mut app, vec![]);
        let pos = out.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(t) if t.galley.text() == "By slot" => Some(t.visual_bounding_rect().center()),
            _ => None,
        }).unwrap();
        for pressed in [true, false] {
            draw(&mut app, vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
            }]);
        }
        assert!(!app.settings.by_slot);
        assert_eq!(app.selected, Some(Identity::Tracked { context: 10, uid: 8 }));
    }
}
