//! A view has one owner. Panels share the current document, tick and selection.
//! Until the first explicit assignment, honour the existing automatic layout.
use super::{App, Sidebar, dropdown, egui, i18n::tr};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub(super) enum View {
    Positions, Entities, Calls, Rng, Session, Unscoped, Inputs, Sounds,
    Display, Inspect, Raw, Art, Live,
}

use View::*;

pub(super) const TABS: [View; 8] = [
    Positions, Entities, Calls, Rng, Session, Unscoped, Inputs, Sounds,
];
const ALL: [View; 13] = [
    Positions, Entities, Calls, Rng, Session, Unscoped, Inputs, Sounds,
    Display, Inspect, Raw, Art, Live,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Side { Left, Right }

impl Side {
    fn label(self) -> &'static str {
        tr(match self { Self::Left => "Left", Self::Right => "Right" })
    }
}

pub(super) type Pair = [Option<View>; 2];
pub(super) type Routes = BTreeMap<View, Side>;

impl View {
    pub(super) fn label(self) -> &'static str {
        tr(match self {
            Positions => "Positions", Entities => "Entities", Calls => "AS calls",
            Rng => "RNG", Session => "Session", Unscoped => "Unscoped / stats",
            Inputs => "Inputs", Sounds => "Sounds", Display => "Display",
            Inspect => "Inspect", Raw => "Raw fields", Art => "Art library", Live => "Live values",
        })
    }

    fn tab(self) -> Option<usize> {
        TABS.iter().position(|&v| v == self)
    }

    fn sidebar(self) -> Option<Sidebar> {
        match self {
            Display => Some(Sidebar::Display), Inspect => Some(Sidebar::Inspect),
            Raw => Some(Sidebar::Raw), _ => None,
        }
    }

    fn preferred(self, swap: bool) -> Side {
        if matches!(self, Positions | Display | Inspect | Raw) ^ swap { Side::Left } else { Side::Right }
    }
}

impl App {
    fn visible_sides(&self) -> Pair {
        if let Some(pair) = self.sides { return pair; }
        let mut pair = [None; 2];
        if self.settings.ui.sidebar {
            pair[self.settings.ui.swap as usize] = Some(match self.sidebar {
                Sidebar::Display => Display, Sidebar::Inspect => Inspect, Sidebar::Raw => Raw,
            });
        }
        if self.tab == 0 {
            if self.world.open { pair[(!self.settings.ui.swap) as usize] = Some(Art); }
            else if self.live_visible() { pair[1].get_or_insert(Live); }
        }
        pair
    }

    pub(super) fn showing(&self, view: View) -> bool {
        if self.fullscreen.playback() { return view == Positions; }
        if view.tab() == Some(self.tab) { return true; }
        if let Some(pair) = self.sides { return pair.contains(&Some(view)); }
        match view {
            Art => self.tab == 0 && self.world.open,
            Live => self.tab == 0 && self.live_visible(),
            _ => self.settings.ui.sidebar && view.sidebar() == Some(self.sidebar),
        }
    }

    pub(super) fn unscoped_only(&self) -> bool {
        self.tab == 5 && self.sides.is_none_or(|pair| {
            pair.into_iter().flatten().all(|v| matches!(v, Session | Display | Raw))
        })
    }

    // A profile can come from a different document with a different centre tab.
    pub(super) fn set_sides(&mut self, mut pair: Pair) {
        if pair[0] == pair[1] { pair[1] = None; }
        if pair.contains(&Some(TABS[self.tab])) {
            self.tab = TABS.iter().position(|&v| !pair.contains(&Some(v))).unwrap_or(0);
        }
        self.sides = Some(pair);
        self.settings.ui.sides = self.sides;
        self.world.open = pair.contains(&Some(Art));
    }

    pub(super) fn assign(&mut self, side: Side, view: View) {
        let mut pair = self.visible_sides();
        let i = side as usize;
        let old = pair[i];
        if old == Some(view) {
            pair[i] = None;
        } else {
            if pair[1 - i] == Some(view) { pair[1 - i] = old; }
            pair[i] = Some(view);
            if view.tab() == Some(self.tab) && let Some(tab) = old.and_then(View::tab) {
                self.tab = tab;
            }
        }
        self.set_sides(pair);
    }

    // Explicit tab buttons bring the view back to the centre, while links
    // and keyboard shortcuts reuse its current position when already visible.
    pub(super) fn centre_tab(&mut self, tab: usize) {
        if let Some(mut pair) = self.sides {
            for slot in &mut pair {
                if *slot == Some(TABS[tab]) { *slot = None; }
            }
            self.set_sides(pair);
        }
        self.tab = tab;
    }

    pub(super) fn reveal(&mut self, view: View) {
        self.route_view(view, false);
    }

    pub(super) fn reveal_pick(&mut self, view: View) {
        self.route_view(view, true);
    }

    fn route_view(&mut self, view: View, from_pick: bool) {
        let route = self.settings.ui.panel_routes.get(&view).copied();
        if self.sides.is_some() && self.showing(view) { return; }
        if self.sides.is_none() && route.is_none() {
            if let Some(tab) = view.tab() { self.tab = tab; }
            else if let Some(bar) = view.sidebar() {
                self.sidebar = bar;
                self.settings.ui.sidebar = true;
            }
            else {
                self.tab = 0;
                if view == Art { self.world.open = true; }
                if view == Live { self.live.mode = Some(true); }
            }
            return;
        }
        if self.showing(view) && view != Art { return; }
        // A successful artwork pick opens the browser before routing it.
        if self.sides.is_none() && view == Art { self.world.open = false; }
        let mut side = route.unwrap_or_else(|| view.preferred(self.settings.ui.swap));
        // Keep the scene and its table together on an actor click. When the
        // other side is also part of the pair, highlight in place.
        if route.is_none() && from_pick {
            let pair = self.visible_sides();
            let keep = |v| v == Some(Positions) || (v == Some(Entities) && self.showing(Positions));
            let target = pair[side as usize];
            let other = pair[1 - side as usize];
            let replace_controls = target.and_then(View::tab).is_some()
                && (other.is_none() || other.and_then(View::sidebar).is_some());
            if keep(target) || replace_controls {
                if keep(other) {
                    self.world.open = pair.contains(&Some(Art));
                    return;
                }
                side = if side == Side::Left { Side::Right } else { Side::Left };
            }
        }
        self.assign(side, view);
    }

    pub(super) fn toggle_panel(&mut self, view: View) {
        if let Some(pair) = self.sides
            && let Some(i) = pair.iter().position(|&v| v == Some(view))
        {
            self.assign(if i == 0 { Side::Left } else { Side::Right }, view);
        } else if self.sides.is_none() && self.showing(view) {
            match view {
                Art => self.world.open = false,
                Live => self.live.mode = Some(false),
                _ => self.settings.ui.sidebar = false,
            }
        } else {
            self.reveal(view);
        }
    }

    // Both menus list the same views. The opposite panel's row is a swap,
    // so opening it never discards the current panel or duplicates a view.
    fn views_menu(&mut self, ui: &mut egui::Ui, side: Side, title: &str) {
        let pair = self.visible_sides();
        let current = pair[side as usize];
        let opposite = pair[1 - side as usize];
        egui::ComboBox::from_id_salt(("side-views", side as usize))
            .selected_text(title).width(78.).height(360.)
            .show_ui(ui, |ui| {
                ui.set_min_width(170.);
                let mut nav = dropdown::Cursor::new(ui);
                for view in ALL {
                    let active = current == Some(view);
                    let swap = opposite == Some(view);
                    let mut row = ui.add(egui::Button::selectable(active, view.label())
                        .min_size(egui::vec2(ui.available_width(), 20.)));
                    if swap {
                        // Draw the swap icon even when a language font lacks U+21C4.
                        let centre = row.rect.right_center() - egui::vec2(13., 0.);
                        let stroke = ui.style().interact(&row).fg_stroke;
                        for sign in [-1., 1.] {
                            let tail = centre - egui::vec2(6., 2.5) * sign;
                            ui.painter().arrow(tail, egui::vec2(12. * sign, 0.), stroke);
                        }
                        row = row.on_hover_text(tr("Swap left and right panels"));
                    }
                    if nav.activate(ui, &row, active) {
                        if !active { self.assign(side, view); }
                        ui.ctx().request_repaint();
                        ui.close();
                    }
                }
            });
    }

    pub(super) fn closed_panel_menus(&mut self, ui: &mut egui::Ui) {
        for side in [Side::Left, Side::Right] {
            if self.visible_sides()[side as usize].is_none() {
                self.views_menu(ui, side, side.label());
            }
        }
    }

    pub(super) fn panel_header(&mut self, ui: &mut egui::Ui, side: Side, view: View) {
        ui.horizontal_wrapped(|ui| {
            self.views_menu(ui, side, tr("Views"));
            ui.strong(view.label());
            if ui.small_button("×").on_hover_text(tr("Close")).clicked() {
                self.toggle_panel(view);
            }
        });
        ui.separator();
    }

    pub(super) fn default_header(&mut self, ui: &mut egui::Ui, side: Side) {
        if let Some(view) = self.visible_sides()[side as usize] {
            self.panel_header(ui, side, view);
        }
    }

    pub(super) fn panel_preferences(&mut self, ui: &mut egui::Ui) {
        ui.collapsing(tr("Panels"), |ui| {
            ui.label(tr("Where to open a view when following a link"));
            let routes = &mut self.settings.ui.panel_routes;
            egui::Grid::new("panel-defaults").striped(true).show(ui, |ui| {
                for view in ALL {
                    ui.label(view.label());
                    let mut route = routes.get(&view).copied();
                    ui.selectable_value(&mut route, None, tr("Auto"));
                    for side in [Side::Left, Side::Right] {
                        ui.selectable_value(&mut route, Some(side), side.label());
                    }
                    if let Some(side) = route { routes.insert(view, side); }
                    else { routes.remove(&view); }
                    ui.end_row();
                }
            });
        });
    }

    pub(super) fn workspace(&mut self, ui: &mut egui::Ui) {
        if self.info.is_none() || self.caching_art {
            egui::CentralPanel::default().show(ui, |ui| self.home(ui));
            return;
        }
        let Some(pair) = self.sides else {
            if self.settings.ui.sidebar {
                (if self.settings.ui.swap { egui::Panel::right("display-reverse") }
                    else { egui::Panel::left("display") })
                    .default_size(260.).min_size(205.).resizable(true)
                    .show(ui, |ui| self.checklist(ui));
            }
            let art = self.art_panel(ui);
            self.live_panel(ui);
            egui::CentralPanel::default().show(ui, |ui| self.inspector(ui));
            if let Some(mut panel) = art {
                let side = if self.settings.ui.swap { Side::Left } else { Side::Right };
                self.default_header(&mut panel, side);
                self.art_contents(&mut panel);
            }
            return;
        };

        // Reserve both sides before painting. Long values must not change the
        // dragged width. Draw art last so it sees the current frame's samples.
        let mut panels = Vec::new();
        for (i, view) in pair.into_iter().enumerate() {
            let Some(view) = view else { continue };
            let remaining = if i == 0 && pair[1].is_some() { 3. } else { 2. };
            let width = ui.available_width();
            let min = (width / remaining).clamp(48., 205.);
            let max = (width - (remaining - 1.) * min).max(min);
            let initial = match view {
                Display | Inspect | Raw => 260.,
                Art => self.settings.ui.art_width,
                _ => width / remaining,
            };
            let side = if i == 0 { egui::Panel::left("assigned-left") }
                else { egui::Panel::right("assigned-right") };
            let panel = side.resizable(true).default_size(initial.clamp(min, max))
                .size_range(min..=max).show(ui, |parent| {
                    let area = parent.available_rect_before_wrap();
                    parent.expand_to_include_rect(area);
                    let mut child = parent.new_child(egui::UiBuilder::new().max_rect(area));
                    child.shrink_clip_rect(area);
                    child
                });
            panels.push((i, view, panel.inner));
        }
        egui::CentralPanel::default().show(ui, |ui| self.inspector(ui));
        panels.sort_by_key(|(_, view, _)| *view == Art);
        for (i, view, mut panel) in panels {
            if self.sides.is_none_or(|s| s[i] != Some(view)) { continue; }
            panel.push_id(view, |ui| {
                self.panel_header(ui, if i == 0 { Side::Left } else { Side::Right }, view);
                if self.sides.is_none_or(|s| s[i] != Some(view)) { return; }
                if let Some(tab) = view.tab() { self.tab_contents(ui, tab); }
                else if let Some(bar) = view.sidebar() { self.checklist_contents(ui, bar); }
                else if view == Live { self.live_contents(ui); }
                else { self.art_contents(ui); }
            });
        }
    }
}
