//! Reset one control in place. Never round-trip the rest of the profile
//! through JSON (per-recording choices aren't part of a shared profile).
use super::*;

pub(super) fn settings() -> &'static Settings {
    static FRESH: std::sync::LazyLock<Settings> = std::sync::LazyLock::new(Settings::default);
    &FRESH
}

pub(super) fn button(ui: &mut egui::Ui, changed: bool, hint: impl Into<egui::WidgetText>) -> bool {
    let hint = hint.into();
    ui.add_enabled(changed, egui::Button::new(crate::gui::i18n::tr("Default")).small())
        .on_hover_text(hint.clone())
        .on_disabled_hover_text(hint)
        .clicked()
}

// The bundled fonts do not all have a reset arrow. Use the same readable
// label as Settings, but only allocate the button on changed checklist rows.
pub(super) fn compact(ui: &mut egui::Ui, changed: bool, hint: impl Into<egui::WidgetText>) -> bool {
    changed && button(ui, true, hint)
}

pub(super) fn compact_space(ui: &egui::Ui) -> f32 {
    let text = ui.painter().layout_no_wrap(
        crate::gui::i18n::tr("Default").into(), egui::TextStyle::Small.resolve(ui.style()), ui.visuals().text_color(),
    );
    text.size().x.ceil() + 2. * ui.spacing().button_padding.x + ui.spacing().item_spacing.x
}

fn description(default: bool) -> &'static str {
    crate::gui::i18n::tr(if default { "Default · On" } else { "Default · Off" })
}

pub(super) fn checkbox(
    ui: &mut egui::Ui, value: &mut bool, default: bool, label: &str,
) -> egui::Response {
    ui.horizontal_wrapped(|ui| {
        let mut response = ui.checkbox(value, label);
        if button(ui, *value != default, description(default)) {
            *value = default;
            response.mark_changed();
        }
        response
    }).inner
}

pub(super) fn compact_checkbox(
    ui: &mut egui::Ui, value: &mut bool, default: bool, label: &str,
) -> egui::Response {
    ui.horizontal(|ui| {
        let changed = *value != default;
        let reserve = if changed { compact_space(ui) } else { 0. };
        let mut response = ui.scope(|ui| {
            ui.set_max_width((ui.available_width() - reserve).max(20.));
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            ui.checkbox(value, label)
        }).inner.on_hover_text(label);
        if compact(ui, changed, description(default)) {
            *value = default;
            response.mark_changed();
        }
        response
    }).inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changed_screen_shake_has_a_readable_reset_in_a_narrow_checklist() {
        let ctx = egui::Context::default();
        let default = settings().screen_shake;
        let mut value = !default;
        let frame = |value: &mut bool, events| {
            let mut out = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                ui.set_width(165.);
                compact_checkbox(ui, value, default, "Screen shake");
            });
            out.textures_delta.clear();
            out.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text() == "Default" => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
        };
        let pos = frame(&mut value, vec![]).expect("Default button");
        for pressed in [true, false] {
            frame(&mut value, vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        assert_eq!(value, default);
        assert!(frame(&mut value, vec![]).is_none());
    }
}
