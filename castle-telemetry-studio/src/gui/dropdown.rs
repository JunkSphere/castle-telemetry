//! A keyboard cursor for an open choice list. The highlighted row is
//! independent of the applied value and never enters settings or Undo.
use super::egui;

#[derive(Clone, Copy, Default)]
struct Position {
    pass: u64,
    index: usize,
    count: usize,
    follow_pointer: bool,
    focus: Option<egui::Id>,
}

pub(super) struct Cursor {
    ctx: egui::Context,
    id: egui::Id,
    pos: Position,
    opening: bool,
    reveal: bool,
    navigated: bool,
    enter: bool,
    pointer_menu: bool,
}

enum Mode {
    Choices,
    Commands,
    Controls,
}

impl Cursor {
    // Construct inside the popup so different windows, nested lists and
    // different ComboBoxes in the same window each have their own cursor.
    pub(super) fn new(ui: &egui::Ui) -> Self {
        Self::begin(ui, Mode::Choices)
    }

    // egui uses the same popup kind for menus and combo boxes. Only the
    // latter start with a keyboard cursor on the currently applied value.
    pub(super) fn menu(ui: &egui::Ui) -> Self {
        Self::begin(ui, Mode::Commands)
    }

    // Menus with native controls (checkboxes, submenu buttons, etc.) use
    // egui's own Enter handling on the row we focus.
    pub(super) fn controls(ui: &egui::Ui) -> Self {
        Self::begin(ui, Mode::Controls)
    }

    fn begin(ui: &egui::Ui, mode: Mode) -> Self {
        let ctx = ui.ctx();
        let id = ui.make_persistent_id("dropdown-cursor");
        let pass = ctx.cumulative_pass_nr();
        let previous = ctx.data(|d| d.get_temp::<Position>(id))
            .filter(|p| pass.saturating_sub(p.pass) <= 1 && p.count != 0);
        let mut index = previous.map_or(0, |p| p.index);
        // Menus have a keyboard starting position, but opening them with
        // the mouse should leave highlighting to egui's normal hover.
        let menu = !matches!(mode, Mode::Choices);
        let handle_enter = !matches!(mode, Mode::Controls);
        // Keep the keyboard cursor through stationary repaints, including
        // while scrolling to a row. New pointer input hands control back.
        let mut follow_pointer = ui.input(|i| match previous {
            None => menu && !i.key_pressed(egui::Key::Enter) && !i.key_pressed(egui::Key::Space),
            Some(old) => old.follow_pointer || i.events.iter().any(|e| match e {
                egui::Event::PointerMoved(_) | egui::Event::MouseWheel { .. } => true,
                egui::Event::PointerButton { .. } => menu,
                _ => false,
            }),
        });
        let mut reveal = previous.is_none();
        let mut navigated = false;
        let mut enter = false;
        // A child popup (e.g. View → Presets) owns the keys while focused.
        let nested = ui.memory(|m| m.focused())
            .and_then(|id| ctx.read_response(id))
            .is_some_and(|r| r.layer_id.order == egui::Order::Foreground
                && r.layer_id != ui.layer_id());
        if let Some(old) = previous
            && ui.is_enabled() && !nested && !ctx.text_edit_focused()
        {
            ui.input_mut(|input| {
                if !input.focused { return; }
                input.events.retain(|event| {
                    let egui::Event::Key { key, modifiers, pressed: true, repeat, .. } = event else {
                        return true;
                    };
                    if *modifiers != egui::Modifiers::NONE { return true; }
                    match key {
                        egui::Key::ArrowUp if !enter => {
                            index = index.saturating_sub(1);
                            navigated = true;
                        }
                        egui::Key::ArrowDown if !enter => {
                            index = (index + 1).min(old.count - 1);
                            navigated = true;
                        }
                        egui::Key::Enter if handle_enter && (!menu || !follow_pointer || navigated) => {
                            enter |= !repeat;
                        }
                        egui::Key::ArrowUp | egui::Key::ArrowDown => {}
                        _ => return true,
                    }
                    reveal = true;
                    false
                });
            });
            // egui queues spatial navigation before the popup consumes its
            // events. Don't move focus a second time after revealing a row.
            if navigated {
                ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            }
        }
        if navigated || enter { follow_pointer = false; }
        let pointer_menu = menu && follow_pointer;
        let mut focus = previous.and_then(|p| p.focus);
        // Release only this cursor's focus before the row widgets paint.
        if pointer_menu && let Some(row) = focus.take() {
            ui.memory_mut(|m| m.surrender_focus(row));
        }
        Self {
            ctx: ctx.clone(), id, pos: Position { pass, index, count: 0, follow_pointer, focus },
            opening: previous.is_none(), reveal, navigated, enter, pointer_menu,
        }
    }

    /// Read after registering the rows so a later hover replaces an earlier cursor.
    pub(super) fn highlighted(&self) -> usize {
        self.pos.index
    }

    pub(super) fn navigated(&self) -> bool {
        self.navigated
    }

    pub(super) fn preset(&mut self, ui: &egui::Ui, r: &egui::Response, selected: bool) -> bool {
        // Use this pass's clipped bounds as rows slide beneath the pointer.
        // Hover alone must not request scrolling or preview a palette.
        if self.pos.follow_pointer && r.enabled() && ui.rect_contains_pointer(r.rect) {
            self.pos.index = self.pos.count;
        }
        // egui also synthesises clicks for Space on a focused button.
        self.register(ui, r, selected, r.clicked_by(egui::PointerButton::Primary), false)
    }

    /// Register each enabled choice in display order. Call this in its own
    /// ScrollArea so egui reveals the row even when the whole list is clipped.
    pub(super) fn activate(&mut self, ui: &egui::Ui, r: &egui::Response, selected: bool) -> bool {
        self.register(ui, r, selected, r.clicked(), true)
    }

    fn register(&mut self, ui: &egui::Ui, r: &egui::Response, selected: bool, clicked: bool, draw: bool) -> bool {
        if !r.enabled() { return false; }
        let index = self.pos.count;
        self.pos.count += 1;
        let clicked = clicked && !self.enter;
        if clicked || (self.opening && selected) {
            self.pos.index = index;
            self.reveal = true;
        }
        if self.pos.index != index { return false; }
        if self.pointer_menu {
            if self.opening && selected { r.scroll_to_me(None); }
            return clicked;
        }
        if self.reveal {
            r.request_focus();
            self.pos.focus = Some(r.id);
            r.scroll_to_me(None);
        }
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, egui::EventFilter {
            vertical_arrows: true, ..Default::default()
        }));
        if draw && !selected && !self.opening {
            ui.painter().rect_stroke(
                r.rect, 3., ui.visuals().selection.stroke, egui::StrokeKind::Inside,
            );
        }
        clicked || self.enter
    }

    pub(super) fn control(&mut self, ui: &egui::Ui, r: &egui::Response) {
        self.activate(ui, r, false);
    }

    pub(super) fn select_value<T: PartialEq>(
        &mut self, ui: &mut egui::Ui, value: &mut T, option: T, text: impl Into<egui::WidgetText>,
    ) -> bool {
        let selected = *value == option;
        let r = ui.selectable_label(selected, text);
        if self.activate(ui, &r, selected) {
            ui.close();
            if !selected {
                *value = option;
                return true;
            }
        }
        false
    }

    pub(super) fn checkbox(
        &mut self, ui: &mut egui::Ui, value: &mut bool, text: impl Into<egui::WidgetText>,
    ) -> egui::Response {
        let mut r = ui.checkbox(value, text);
        if self.activate(ui, &r, false) && !r.clicked() {
            *value = !*value;
            r.mark_changed();
        }
        r
    }
}

impl Drop for Cursor {
    fn drop(&mut self) {
        // Live actor lists and filtered fields can shrink between frames.
        self.pos.index = self.pos.index.min(self.pos.count.saturating_sub(1));
        self.ctx.data_mut(|d| d.insert_temp(self.id, self.pos));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Key::{ArrowDown, ArrowUp, Enter};

    #[test]
    fn pointer_opened_menu_only_outlines_rows_during_keyboard_navigation() {
        use egui::{Event, Modifiers, PointerButton, Shape};
        for controls in [false, true] {
            let ctx = egui::Context::default();
            let frame = |events| {
                let mut button = egui::Rect::NOTHING;
                let mut rows = Vec::new();
                let mut chosen = None;
                let mut out = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                    egui::MenuBar::new().ui(ui, |ui| {
                        button = crate::gui::navigation::toolbar_menu(ui, "File", |ui| {
                            rows.clear();
                            let mut nav = if controls { Cursor::controls(ui) } else { Cursor::menu(ui) };
                            for i in 0..3 {
                                let r = ui.add_enabled(i != 0, egui::Button::new(format!("Item {i}")));
                                if nav.activate(ui, &r, false) { chosen = Some(i); }
                                rows.push(r);
                            }
                        }).rect;
                    });
                });
                out.textures_delta.clear();
                let outlined = rows.iter().position(|r| out.shapes.iter().any(|s| {
                    matches!(&s.shape, Shape::Rect(rect) if rect.rect == r.rect && rect.stroke.width > 0.)
                }));
                let focused = rows.iter().position(egui::Response::has_focus);
                assert_eq!(outlined, focused);
                (button.center(), rows, focused, chosen)
            };
            let pos = frame(vec![]).0;
            let click = |pressed| Event::PointerButton {
                pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
            };
            let press = |key| [true, false].map(|pressed| Event::Key {
                key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE,
            }).to_vec();
            frame(vec![Event::PointerMoved(pos), click(true)]);
            frame(vec![click(false)]);
            let (_, rows, focus, _) = frame(vec![]);
            assert_eq!(rows.len(), 3);
            assert_eq!(focus, None);
            assert_eq!(frame(press(Enter)).3, None);
            let hover = rows[2].rect.center();
            let (_, rows, focus, _) = frame(vec![Event::PointerMoved(hover)]);
            assert!(rows[2].hovered());
            assert_eq!(focus, None);
            assert_eq!(frame(press(ArrowUp)).2, Some(1));
            assert_eq!(frame(vec![]).2, Some(1));
            assert_eq!(frame(vec![Event::PointerMoved(pos)]).2, None);
            assert_eq!(frame(vec![]).2, None);
            assert_eq!(frame(press(ArrowDown)).2, Some(2));
            assert_eq!(frame(press(Enter)).3, Some(2));
        }
    }

    #[test]
    fn skips_disabled_commands_and_clamps_at_both_ends() {
        let ctx = egui::Context::default();
        let run = |keys: &[egui::Key]| {
            let mut chosen = Vec::new();
            let events = keys.iter().flat_map(|&key| {
                [true, false].map(|pressed| egui::Event::Key {
                    key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE,
                })
            }).collect();
            let mut out = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                let mut nav = Cursor::new(ui);
                for i in 0..5 {
                    let r = ui.add_enabled(i % 2 == 1, egui::Button::new(format!("Command {i}")));
                    if nav.activate(ui, &r, false) {
                        chosen.push(i);
                    }
                }
            });
            out.textures_delta.clear();
            chosen
        };
        assert!(run(&[]).is_empty());
        assert_eq!(run(&[ArrowUp, Enter]), [1]);
        assert!(run(&[ArrowDown]).is_empty());
        assert_eq!(run(&[Enter]), [3]);
        assert_eq!(run(&[ArrowDown, Enter]), [3]);
        assert_eq!(run(&[ArrowUp, Enter]), [1]);
    }
}
