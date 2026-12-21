//! Two independent, inclusive endpoints in the active context's cursor space.
use super::*;

#[derive(Clone, Copy, Default, Debug, PartialEq)]
enum Side {
    #[default]
    Left,
    Right,
}
// Keep the grips and their text in sync. Light surfaces need deeper versions
// of the same cyan and amber used on the dark timeline.
fn endpoint_colours(dark: bool) -> [Color32; 2] {
    if dark {
        [Color32::from_rgb(92, 210, 232), Color32::from_rgb(254, 183, 88)]
    } else {
        [Color32::from_rgb(0, 81, 102), Color32::from_rgb(120, 58, 0)]
    }
}

#[derive(Default, Debug, Clone, Copy)]
pub(super) struct Selection {
    lo: usize,
    hi: usize,
    drag: Option<Side>,
}
impl Selection {
    fn set(&mut self, side: Side, i: usize) -> usize {
        match side {
            Side::Left => {
                self.lo = i.min(self.hi);
                self.lo
            }
            Side::Right => {
                self.hi = i.max(self.lo);
                self.hi
            }
        }
    }
    fn choose(&self, x: f32, a: f32, b: f32) -> Side {
        if x < (a + b) * 0.5 {
            Side::Left
        } else {
            Side::Right
        }
    }
    fn track(&mut self, ui: &mut egui::Ui, track: Rect, n: usize, cursor: usize) -> Option<usize> {
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(track.width(), 24.), egui::Sense::click_and_drag());
        let response = response
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
            .on_hover_text(
                crate::gui::i18n::tr("Drag the left or right marker to preview that endpoint. Both ticks are included."),
            );
        let at = |i| tick_center(track, i, n);
        let mut jump = None;
        if (response.drag_started() || response.clicked())
            && let Some(p) = ui
                .input(|i| i.pointer.press_origin())
                .or_else(|| response.interact_pointer_pos())
        {
            self.drag = Some(self.choose(p.x, at(self.lo), at(self.hi)));
        }
        if (response.dragged() || response.clicked() || response.drag_stopped())
            && let (Some(side), Some(p)) = (self.drag, response.interact_pointer_pos())
        {
            jump = Some(self.set(side, snap(track, n, p.x)));
        }
        if !response.is_pointer_button_down_on() {
            self.drag = None;
        }
        let (a, b, mid) = (at(self.lo), at(self.hi), rect.center().y);
        let paint = ui.painter();
        let rail = Rect::from_min_max(
            Pos2::new(rect.left(), mid - 3.),
            Pos2::new(rect.right(), mid + 3.),
        );
        paint.rect_filled(rail, 3., ui.visuals().extreme_bg_color);
        paint.rect_filled(
            Rect::from_min_max(Pos2::new(a, mid - 4.), Pos2::new(b.max(a + 1.), mid + 4.)),
            1.,
            Color32::from_rgb(43, 135, 170),
        );
        // Outward grips keep both ends accessible even at a one-tick selection.
        let dark = ui.visuals().dark_mode;
        let [left, right] = endpoint_colours(dark);
        let cursor_ink = if dark { Color32::WHITE } else { Color32::BLACK };
        let grip_ink = if dark { Color32::BLACK } else { Color32::WHITE };
        for (x, dir, side, col) in [
            (a, -1., Side::Left, left),
            (b, 1., Side::Right, right),
        ] {
            let x2 = x + dir * 7.;
            let grip = Rect::from_two_pos(Pos2::new(x, mid - 10.), Pos2::new(x2, mid + 10.));
            paint.rect_filled(
                grip,
                2.,
                if self.drag == Some(side) {
                    cursor_ink
                } else {
                    col
                },
            );
            paint.vline(
                grip.center().x,
                mid - 5.0..=mid + 5.,
                Stroke::new(1., grip_ink),
            );
        }
        paint.vline(
            at(cursor),
            mid - 7.0..=mid + 7.,
            Stroke::new(1., cursor_ink),
        );
        jump
    }
}
fn snap(rect: Rect, n: usize, x: f32) -> usize {
    if n <= 1 {
        return 0;
    }
    let a = tick_center(rect, 0, n);
    let width = (tick_center(rect, n - 1, n) - a).max(1.);
    (((x - a) / width).clamp(0., 1.) * (n - 1) as f32).round() as usize
}
fn nearest(indices: &[usize], info: &Info, tick: u64) -> usize {
    let i = indices.partition_point(|j| info.ticks[*j].tick < tick);
    if i == 0 {
        return 0;
    }
    if i == indices.len()
        || tick - info.ticks[indices[i - 1]].tick <= info.ticks[indices[i]].tick - tick
    {
        i - 1
    } else {
        i
    }
}
impl App {
    pub(super) fn current_scene_range(&self) -> Selection {
        let n = self
            .scenes
            .partition_point(|s| s.start <= self.cursor)
            .saturating_sub(1);
        if let Some(s) = self.scenes.get(n) {
            Selection {
                lo: s.start,
                hi: s.end.saturating_sub(1),
                drag: None,
            }
        } else {
            Selection {
                lo: 0,
                hi: self.indices.len().saturating_sub(1),
                drag: None,
            }
        }
    }
    pub(super) fn mark_endpoint(&mut self, left: bool) {
        let mut s = self.selection.unwrap_or_else(|| self.current_scene_range());
        if left {
            s.hi = s.hi.max(self.cursor);
            s.lo = self.cursor;
        } else {
            s.lo = s.lo.min(self.cursor);
            s.hi = self.cursor;
        }
        self.selection = Some(s);
        self.playing = false;
    }
    pub(super) fn selection_button(&mut self, ui: &mut egui::Ui, nav: Option<&mut dropdown::Cursor>) {
        let active = self.selection.is_some();
        let button = ui.add_enabled(
            !self.busy && !self.indices.is_empty(),
            egui::Button::new(crate::gui::i18n::tr("Export selection")).selected(active),
        ).on_hover_text(crate::gui::i18n::tr("Save an inclusive range. The copy keeps recorded events and available verified artwork."));
        let clicked = if let Some(nav) = nav {
            let chosen = nav.activate(ui, &button, false);
            if chosen { ui.close(); }
            chosen
        } else {
            button.clicked()
        };
        if clicked {
            self.playing = false;
            self.held = None;
            self.selection = (!active).then(|| self.current_scene_range());
        }
    }
    pub(super) fn selection_editor(&mut self, ui: &mut egui::Ui, info: &Info, track: Rect) {
        let Some(mut s) = self.selection else {
            return;
        };
        let n = self.indices.len();
        if s.hi >= n || n == 0 {
            self.selection = None;
            return;
        }
        let mut jump = s.track(ui, track, n, self.cursor);
        let tick = |i: usize| info.ticks[self.indices[i]].tick;
        let mut save = false;
        let mut link_code = false;
        let mut demo = None;
        let mut close = false;
        let size = tick_input_size(ui, tick(n - 1));
        ui.horizontal_wrapped(|ui| {
            let [left, right] = endpoint_colours(ui.visuals().dark_mode);
            for (side, name, i, color) in [
                (Side::Left, "Left", s.lo, left),
                (Side::Right, "Right", s.hi, right),
            ] {
                let mut v = tick(i);
                ui.colored_label(color, name);
                if ui
                    .add_sized(
                        size,
                        egui::DragValue::new(&mut v)
                            .range(tick(0)..=tick(n - 1))
                            .speed(1.),
                    )
                    .on_hover_text(crate::gui::i18n::tr("Enter a tick number or drag to adjust"))
                    .changed()
                {
                    jump = Some(s.set(side, nearest(&self.indices, info, v)));
                }
                if ui
                    .small_button(crate::gui::i18n::tr("Set here"))
                    .on_hover_text(format!("Set {name} to the current tick"))
                    .clicked()
                {
                    // When placing an endpoint beyond the other one, move both.
                    if side == Side::Left {
                        s.hi = s.hi.max(self.cursor);
                    } else {
                        s.lo = s.lo.min(self.cursor);
                    }
                    s.set(side, self.cursor);
                }
                ui.separator();
            }
            if ui.button(crate::gui::i18n::tr("Current scene")).clicked() {
                s = self.current_scene_range();
            }
            if ui.button(crate::gui::i18n::tr("All ticks")).clicked() {
                s = Selection {
                    lo: 0,
                    hi: n - 1,
                    drag: None,
                };
            }
            let count = s.hi - s.lo + 1;
            let sample = ui.painter().layout_no_wrap(
                format!("{n} ticks · inclusive"),
                egui::TextStyle::Body.resolve(ui.style()),
                ui.visuals().text_color(),
            );
            let ticks = if count == 1 { "tick" } else { "ticks" };
            let summary = egui::RichText::new(format!("{count} {ticks} · inclusive")).strong();
            ui.add_sized([sample.size().x.ceil(), size.y], egui::Label::new(summary).extend());
            if info.assets.as_ref().is_some_and(|art| art.pack_preview.is_some()) {
                ui.weak(crate::gui::i18n::tr("The local artwork preview stays out of the exported selection."));
            }
            save = ui
                .add_enabled(!self.busy, egui::Button::new(crate::gui::i18n::tr("Save selection…")))
                .clicked();
            if !info.demo() && !info.recorded_scripts.scripts.is_empty() {
                let hint = self.code_hint(info);
                link_code = ui.add_enabled(!self.busy && self.can_link_code(), egui::Button::new(i18n::tr("Save with linked code…")))
                    .on_hover_text(&hint)
                    .on_disabled_hover_text(&hint)
                    .clicked();
            }
            for mode in [DemoExport::Standard, DemoExport::Reduced] {
                if ui.add_enabled(!self.busy && mode.available(info), egui::Button::new(i18n::tr(mode.title())))
                    .on_hover_text(i18n::tr(mode.hint())).clicked()
                {
                    demo = Some(mode);
                }
            }
            close = ui.button(crate::gui::i18n::tr("Close")).clicked();
        });
        self.selection = (!close).then_some(s);
        if let Some(i) = jump {
            self.cursor = i;
            self.playing = false;
            self.held = None;
        }
        if save || link_code || demo.is_some() {
            self.playing = false;
            self.held = None;
            let (first, last) = (tick(s.lo), tick(s.hi));
            let prefix = match demo {
                Some(DemoExport::Standard) => "demo",
                Some(DemoExport::Reduced) => "reduced-demo",
                None if link_code => "linked-selection",
                None => "selection",
            };
            let ext = if demo.is_some() { castle_telemetry_studio::demo::EXTENSION } else { info.recording_extension() };
            let name = format!("{prefix}-c{}-{first}-{last}.{ext}", self.context);
            let title = if link_code { "Save with linked code…" }
                else { demo.map_or("Save selection as a new recording", DemoExport::title) };
            if let Some(mut path) = (if demo.is_some() { crate::gui::dialogs::Operation::SelectionDemo } else { crate::gui::dialogs::Operation::Selection }).dialog(None)
                .set_title(crate::gui::i18n::tr(title))
                .set_file_name(name)
                .add_filter(crate::gui::i18n::tr("Telemetry"), &[ext])
                .save_file()
            {
                if path.extension().is_none() {
                    path.set_extension(ext);
                }
                if let Some(mode) = demo {
                    self.work(Work::Demo { out: path, range: Some((self.context, first, last)), mode });
                } else {
                    self.work(Work::Selection { context: self.context, first, last, out: path, link_code: link_code.then_some(self.mod_choice) });
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inclusive_and_draggable_together() {
        let mut s = Selection {
            lo: 1,
            hi: 8,
            drag: None,
        };
        assert_eq!(s.set(Side::Left, 20), 8);
        assert_eq!(s.hi - s.lo + 1, 1);
        assert_eq!(s.choose(59., 60., 60.), Side::Left);
        assert_eq!(s.choose(61., 60., 60.), Side::Right);
        let r = Rect::from_min_size(Pos2::new(30., 20.), Vec2::new(913., 18.));
        for n in [1, 2, 61, 1000, 100000] {
            for i in [0, n / 2, n - 1] {
                assert_eq!(snap(r, n, tick_center(r, i, n)), i);
            }
        }
        let info = Info {
            ticks: [10, 11, 20]
                .into_iter()
                .map(|tick| session::Tick {
                    tick,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        assert_eq!(nearest(&[0, 1, 2], &info, 17), 2);
    }
}
