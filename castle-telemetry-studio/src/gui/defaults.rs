//! Reset one control in place. Never round-trip the rest of the profile
//! through JSON (per-recording choices aren't part of a shared profile).
use super::*;

pub(super) fn settings() -> &'static Settings {
    static FRESH: std::sync::LazyLock<Settings> = std::sync::LazyLock::new(Settings::default);
    &FRESH
}

pub(super) fn button(ui: &mut egui::Ui, changed: bool, hint: impl Into<egui::WidgetText>) -> bool {
    let hint = hint.into();
    ui.add_enabled(changed, egui::Button::new("Default").small())
        .on_hover_text(hint.clone())
        .on_disabled_hover_text(hint)
        .clicked()
}

// Leave room for the name in narrow checklists. Unchanged rows need no icon.
pub(super) fn compact(ui: &mut egui::Ui, changed: bool, hint: impl Into<egui::WidgetText>) -> bool {
    changed && ui.small_button("↺").on_hover_ui(|ui| {
        ui.strong("Default");
        ui.label(hint);
    }).clicked()
}

fn description(default: bool) -> &'static str {
    if default { "Default · On" } else { "Default · Off" }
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
        let reserve = if changed { 24. + ui.spacing().item_spacing.x } else { 0. };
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
