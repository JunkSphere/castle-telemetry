use super::*;
use attributes::{actors, value_text};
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
                    ui.heading("Live values");
                    if ui.small_button("Auto").clicked() {
                        self.live.mode = None
                    }
                    if ui.small_button("Hide").clicked() {
                        self.live.mode = Some(false)
                    }
                });
                let Some(d) = &self.detail else { return };
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.live.compare, false, "Focus");
                    ui.selectable_value(&mut self.live.compare, true, "Compare");
                    ui.weak(format!("Tick {}", d.tick));
                });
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
                let mut choose = None;
                ui.horizontal_wrapped(|ui| {
                    egui::ComboBox::from_id_salt("live-actor")
                        .selected_text(
                            current.map_or_else(|| "Select actor".to_owned(), |a| a.name()),
                        )
                        .show_ui(ui, |ui| {
                            for a in &list {
                                if ui
                                    .selectable_label(Some(a.id) == self.selected, a.name())
                                    .clicked()
                                {
                                    choose = Some(a.id);
                                }
                            }
                        });
                    let default = defaults::settings().by_slot;
                    let toggle = ui.checkbox(&mut self.settings.by_slot, "By slot");
                    let reset = defaults::compact(
                        ui,
                        self.settings.by_slot != default,
                        "Restore follow mode",
                    );
                    if reset {
                        self.settings.by_slot = default;
                    }
                    if toggle.changed() || reset {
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
                    ui.weak("No sample on this tick. Select another actor or follow the slot.");
                }
                if self.settings.attributes.is_empty() {
                    ui.weak("Choose fields in Display or Inspect.");
                }
                egui::ScrollArea::both()
                    .id_salt("live-table")
                    .show(ui, |ui| {
                        egui::Grid::new("live-fields")
                            .striped(true)
                            .spacing([13., 6.])
                            .show(ui, |ui| {
                                ui.weak("Attribute");
                                for a in &columns {
                                    if ui
                                        .selectable_label(Some(a.id) == self.selected, a.name())
                                        .clicked()
                                    {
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
