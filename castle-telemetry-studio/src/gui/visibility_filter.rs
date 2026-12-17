//! Keep a snapshot of checkbox states, independent of the search, category,
//! and tick. Changing checkboxes should never remove the row being edited.
use super::egui;
use std::collections::BTreeSet;

#[derive(Clone, Debug)]
pub(super) struct Filter<K> {
    enabled: Option<bool>,
    disabled: BTreeSet<K>,
}
impl<K> Default for Filter<K> {
    fn default() -> Self {
        Self {
            enabled: None,
            disabled: BTreeSet::new(),
        }
    }
}
impl<K: Ord> Filter<K> {
    pub(super) fn active(&self) -> bool {
        self.enabled.is_some()
    }

    pub(super) fn clear(&mut self) {
        self.enabled = None;
        self.disabled.clear();
    }

    pub(super) fn includes(&self, key: &K) -> bool {
        self.enabled
            .is_none_or(|enabled| self.disabled.contains(key) != enabled)
    }

    pub(super) fn capture(&mut self, enabled: bool, disabled: impl IntoIterator<Item = K>) {
        self.enabled = Some(enabled);
        self.disabled = disabled.into_iter().collect();
    }

    // Supplying an iterator keeps potentially large sets cheap to display.
    // Only iterate it on an actual click, including a click on the active mode.
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        disabled: impl IntoIterator<Item = K>,
    ) -> bool {
        let mut pressed = None;
        ui.horizontal_wrapped(|ui| {
            for (mode, title) in [
                (None, "Show all"),
                (Some(true), "Enabled only"),
                (Some(false), "Disabled only"),
            ] {
                let hint = if mode.is_none() {
                    "Clear the checkbox filter. Keep your search and other filters."
                } else {
                    "Use each row’s own checkbox. Changes stay in the list until you press a filter again. Press the selected filter to refresh."
                };
                if ui
                    .selectable_label(self.enabled == mode, crate::gui::i18n::tr(title))
                    .on_hover_text(crate::gui::i18n::tr(hint))
                    .clicked()
                {
                    pressed = Some(mode);
                }
            }
        });
        match pressed {
            Some(Some(enabled)) => self.capture(enabled, disabled),
            Some(None) => self.clear(),
            None => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_filter_refreshes_only_when_pressed_and_show_all_clears_it() {
        let ctx = egui::Context::default();
        let mut filter = Filter::<u16>::default();
        let frame = |filter: &mut Filter<u16>, disabled: &[u16], events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    filter.show(ui, disabled.iter().copied());
                },
            );
            out.textures_delta.clear();
            out
        };
        let click = |filter: &mut Filter<u16>, label: &str, disabled: &[u16]| {
            let out = frame(filter, disabled, vec![]);
            let pos = out.shapes.iter().find_map(|s| {
                let egui::Shape::Text(text) = &s.shape else { return None };
                (text.galley.text() == label).then(|| text.visual_bounding_rect().center())
            }).unwrap();
            for pressed in [true, false] {
                frame(filter, disabled, vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
        };
        assert!(!filter.active());
        click(&mut filter, "Disabled only", &[1]);
        frame(&mut filter, &[2], vec![]);
        assert!(filter.includes(&1) && !filter.includes(&2));
        click(&mut filter, "Disabled only", &[2]);
        assert!(!filter.includes(&1) && filter.includes(&2));
        click(&mut filter, "Enabled only", &[2]);
        frame(&mut filter, &[1], vec![]);
        assert!(filter.includes(&1) && !filter.includes(&2));
        click(&mut filter, "Enabled only", &[1]);
        assert!(!filter.includes(&1) && filter.includes(&2));
        click(&mut filter, "Show all", &[1]);
        assert!(!filter.active() && filter.includes(&1) && filter.includes(&2));
    }
}
