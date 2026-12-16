//! The same inclusive tick selection is used by reports, scripts and graphs.
//! A scene is a visit, so returning to a level selects a different interval.
use super::*;

// A pause-only root can have snapshots but it does not advance gameplay.
pub(super) fn pause_only(info: &Info, context: u32) -> bool {
    info.context_details.get(&context)
        .is_some_and(|d| d.levels.len() == 1 && d.levels.contains("pause"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Choice {
    pub(super) all: bool,
    context: Option<u32>,
    pub(super) start: u64,
    pub(super) end: u64,
}

impl Default for Choice {
    fn default() -> Self {
        Self { all: true, context: None, start: 0, end: 0 }
    }
}
impl Choice {
    pub(super) fn valid_bounds(&self) -> bool {
        self.all || self.start <= self.end
    }

    pub(super) fn ranges(&self, info: &Info, ctx: u32) -> Vec<(u32, u64, u64)> {
        if !self.all {
            if self.context != Some(ctx) || !self.valid_bounds() {
                return vec![];
            }
            return vec![(ctx, self.start, self.end)];
        }
        // Session ticks are sorted by (context, tick). Walk the partitions once
        // per context, without building an additional tick index.
        let mut tail = info.ticks.as_slice();
        let mut spans = Vec::new();
        while let Some(first) = tail.first() {
            let n = tail.partition_point(|t| t.context == first.context);
            spans.push((first.context, first.tick, tail[n - 1].tick));
            tail = &tail[n..];
        }
        spans
    }

    pub(super) fn show(
        &mut self, ui: &mut egui::Ui, info: &Info, indices: &[usize],
        scenes: &[scenes::SceneSpan], ctx: u32, cursor: usize,
    ) {
        if indices.is_empty() { return; }
        let at = |i: usize| info.ticks[indices[i]].tick;
        let whole = (at(0), at(indices.len() - 1));
        let visit = |s: &scenes::SceneSpan| (at(s.start), at(s.end - 1));
        let current = scenes.iter().find(|s| (s.start..s.end).contains(&cursor)).map(visit);
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.all, true, "Entire recording");
            ui.selectable_value(&mut self.all, false, "Tick range");
            if ui.add_enabled(current.is_some(), egui::Button::new("Current scene")).clicked() {
                self.all = false;
                self.context = Some(ctx);
                (self.start, self.end) = current.unwrap_or(whole);
            }
            if !self.all {
                ui.weak(format!("Context {ctx}"));
            }
        });
        if self.all { return; }
        if self.context != Some(ctx) {
            self.context = Some(ctx);
            (self.start, self.end) = current.unwrap_or(whole);
        }
        ui.horizontal_wrapped(|ui| {
            let selected = scenes.iter().find(|s| visit(s) == (self.start, self.end));
            let title = |s: &scenes::SceneSpan| {
                let name = if s.name.is_empty() { "Loading" } else { &s.name };
                let (a, b) = visit(s);
                format!("{name}   {a} – {b}")
            };
            egui::ComboBox::from_id_salt("analysis-visit")
                .selected_text(selected.map_or_else(|| "Custom range".to_owned(), title))
                .show_ui(ui, |ui| {
                    let mut nav = dropdown::Cursor::new(ui);
                    for s in scenes {
                        let span = visit(s);
                        let active = (self.start, self.end) == span;
                        let row = ui.selectable_label(active, title(s));
                        if nav.activate(ui, &row, active) {
                            ui.close();
                            (self.start, self.end) = span;
                        }
                    }
                });
            if ui.button("Whole context").clicked() { (self.start, self.end) = whole; }
        });
        // Measure the final tick once for both fields, regardless of the selected scene.
        let font = egui::TextStyle::Monospace.resolve(ui.style());
        let digits = ui.painter().layout_no_wrap(
            whole.1.to_string(), font, ui.visuals().text_color(),
        ).size().x.ceil();
        let size = egui::vec2(
            (digits + 2. * ui.spacing().button_padding.x).max(ui.spacing().interact_size.x),
            ui.spacing().interact_size.y,
        );
        ui.horizontal_wrapped(|ui| {
            ui.label("From");
            ui.add_sized(size, egui::DragValue::new(&mut self.start).range(whole.0..=whole.1));
            if ui.small_button("Start here").clicked() { self.start = at(cursor); }
            ui.label("To");
            ui.add_sized(size, egui::DragValue::new(&mut self.end).range(whole.0..=whole.1));
            if ui.small_button("End here").clicked() { self.end = at(cursor); }
            ui.weak("Inclusive");
        });
        if !self.valid_bounds() { ui.label("The start must be at or before the end."); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_recording_keeps_independent_tick_numbers_and_inclusive_bounds() {
        let mut info = Info::default();
        for (context, tick) in [(2,4), (2,9), (10,4), (10,5), (13,80)] {
            info.ticks.push(session::Tick { context, tick, ..Default::default() });
        }
        let mut scope = Choice::default();
        assert_eq!(scope.ranges(&info, 10), [(2,4,9), (10,4,5), (13,80,80)]);
        scope = Choice { all: false, context: Some(10), start: 4, end: 4 };
        assert_eq!(scope.ranges(&info, 10), [(10,4,4)]);
        assert!(scope.ranges(&info, 2).is_empty());
        scope.end = 3;
        assert!(scope.ranges(&info, 10).is_empty());
        assert!(Choice::default().ranges(&Info::default(), 0).is_empty());
    }
}
