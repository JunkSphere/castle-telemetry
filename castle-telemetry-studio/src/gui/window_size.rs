//! Independent window IDs retain the user's normal dimensions when leaving the expanded view.
use super::*;
fn key(name: &str) -> egui::Id {
    egui::Id::unique(("large_dialog", name))
}
pub(super) fn large(ctx: &egui::Context, name: &str) -> bool {
    ctx.data(|d| d.get_temp::<bool>(key(name)).unwrap_or(false))
}
pub(super) fn fit<'a>(
    ctx: &egui::Context,
    name: &str,
    window: egui::Window<'a>,
) -> egui::Window<'a> {
    let window = window.collapsible(false);
    if !large(ctx, name) {
        return window;
    }
    let mut bounds = ctx.content_rect().shrink(7.);
    // The egui size request applies to the window body, excluding chrome.
    bounds.max.x -= 16.;
    bounds.max.y -= 47.;
    window
        .id(key(name).with("expanded"))
        .fixed_rect(bounds)
        .movable(false)
}
pub(super) fn button(ui: &mut egui::Ui, name: &str) {
    let active = large(ui.ctx(), name);
    if ui
        .button(if active { "Restore window size" } else { "Maximise window" })
        .on_hover_text(if active {
            "Return this window to its previous size. Your settings stay unchanged."
        } else {
            "Use the whole Studio window"
        })
        .clicked()
    {
        ui.ctx().data_mut(|d| d.insert_temp(key(name), !active));
        ui.ctx().request_repaint();
    }
}
