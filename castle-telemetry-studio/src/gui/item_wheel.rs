//! The game's item selector belongs to a player movie. Keep its transform
//! and draw order with the player, but expose its controls in the HUD tab.
use super::*;
use library::Check;

struct Wheel {
    slot: u64,
    key: u64,
    symbol: u16,
    frame: u16,
    total: u16,
    nodes: std::ops::Range<usize>,
}

#[derive(Default)]
pub(super) struct Wheels {
    at: Option<(u32, u64)>,
    current: Vec<Wheel>,
    pub(super) selected: Option<u64>,
    hidden: BTreeSet<u64>,
    disabled: bool,
}

// Require the two authored placements in the verified player dictionary.
// Other movies can use the same IDs and the overlay also holds player names.
pub(super) fn verified(w: &World, tree: &Tree, wheel: &Node) -> bool {
    let Some(overlay) = wheel.parent.and_then(|i| tree.nodes.get(i)) else { return false };
    let matches = |p: &artwork::Placement, n: &Node, label: &str| {
        p.name == label && p.id == n.symbol && i32::from(p.depth) - 16384 == n.depth
    };
    overlay.parent == Some(0)
        && w.stage.get(usize::from(tree.nodes[0].frame.saturating_sub(1)))
            .is_some_and(|page| page.iter().any(|p| matches(p, overlay, "overlay")))
        && w.clips.get(&overlay.symbol)
            .and_then(|frames| frames.get(usize::from(overlay.frame.saturating_sub(1))))
            .is_some_and(|page| page.iter().any(|p| matches(p, wheel, "itemselect")))
}

impl Wheels {
    pub(super) fn begin(&mut self, d: &Detail) {
        self.at = Some((d.context, d.tick));
        self.current.clear();
    }

    pub(super) fn register(&mut self, slot: u64, tree: &Tree, base: usize, i: usize) -> bool {
        let n = &tree.nodes[i];
        let children = tree.nodes[i + 1..].iter().take_while(|c| c.level > n.level).count();
        self.current.push(Wheel {
            slot, key: n.key, symbol: n.symbol, frame: n.frame, total: n.total,
            nodes: base + i..base + i + children + 1,
        });
        !self.disabled && !self.hidden.contains(&n.key)
    }

    pub(super) fn reset(&mut self) {
        self.hidden.clear();
        self.disabled = false;
    }

    pub(super) fn disabled_keys(&self) -> impl Iterator<Item = Check> + '_ {
        self.disabled.then_some(Check::ItemWheels).into_iter()
            .chain(self.hidden.iter().copied().map(Check::Wheel))
    }

    pub(super) fn controls(
        &mut self,
        ui: &mut egui::Ui,
        at: (u32, u64),
        filter: &visibility_filter::Filter<Check>,
    ) {
        let current = self.at == Some(at);
        if (!current || self.current.is_empty()) && self.hidden.is_empty() && !self.disabled {
            return;
        }
        let wheels: Vec<_> = self.current.iter()
            .filter(|wheel| current && filter.includes(&Check::Wheel(wheel.key)))
            .collect();
        if current && self.selected.is_some_and(|k| !filter.includes(&Check::Wheel(k))) {
            ui.weak(crate::gui::i18n::tr("Selected wheel is filtered out. Press Show all to reveal it."));
        }
        if filter.includes(&Check::ItemWheels) {
            let mut show = !self.disabled;
            if ui.checkbox(&mut show, crate::gui::i18n::tr("Item wheels")).on_hover_text(
                crate::gui::i18n::tr("Control all recorded item wheels. Each wheel keeps its own checkbox and filter state.")
            ).changed() {
                self.disabled = !show;
                if !wheels.iter().any(|wheel| self.selected == Some(wheel.key)) {
                    self.selected = wheels.first().map(|wheel| wheel.key);
                }
                list_focus::claim(ui.ctx(), "item-wheels");
            }
        } else if wheels.is_empty() {
            return;
        }
        let selected = wheels.iter().position(|wheel| self.selected == Some(wheel.key));
        if let Some(next) = list_focus::moved(ui.ctx(), "item-wheels", selected, wheels.len()) {
            self.selected = Some(wheels[next].key);
        }
        for wheel in wheels {
            ui.push_id(wheel.key, |ui| {
                let row = ui.horizontal(|ui| {
                    let mut visible = !self.hidden.contains(&wheel.key);
                    let changed = ui.checkbox(&mut visible, "")
                        .on_hover_text(crate::gui::i18n::tr("Show this item wheel when Item wheels is enabled."))
                        .changed();
                    if changed {
                        if visible { self.hidden.remove(&wheel.key); }
                        else { self.hidden.insert(wheel.key); }
                    }
                    let title = format!("P{} · Item wheel #{} · {}/{}",
                        wheel.slot, wheel.symbol, wheel.frame, wheel.total);
                    let response = ui.add(egui::Button::selectable(self.selected == Some(wheel.key), title).truncate());
                    if response.clicked() || changed {
                        self.selected = Some(wheel.key);
                        list_focus::claim(ui.ctx(), "item-wheels");
                    }
                });
                row.response.container_context_menu(|ui| {
                    if dropdown::Cursor::new(ui).checkbox(ui, &mut self.disabled, crate::gui::i18n::tr("Disable all of this type")).changed() {
                        ui.close();
                    }
                });
            });
        }
        ui.separator();
    }
}

impl Browser {
    // Called in actual paint order only on clicks. A later opaque pixel
    // replaces the candidate, including when it belongs to other artwork.
    pub(in crate::gui) fn player_overlay_hit(
        &self, hit: &mut Option<(bool, u64)>, item: &Paint<'_>, player: bool,
        p: &egui::Painter, pos: Pos2, view: &impl Fn(f64, f64) -> Pos2,
    ) {
        if (self.wheels.current.is_empty() && self.name_tags.is_empty()) || (!player && hit.is_none()) {
            return;
        }
        let i = match item {
            Paint::Art(layer) if layer.hit(pos, view) => layer.placement,
            Paint::Text(line) if line.hit(p, pos, view) => line.placement,
            _ => return,
        };
        *hit = if player {
            self.wheels.current.iter()
                .find(|wheel| wheel.nodes.contains(&i))
                .map(|wheel| (true, wheel.key))
                .or_else(|| self.name_tags.pick(i).map(|key| (false, key)))
        } else {
            None
        };
    }

    pub(in crate::gui) fn reveal_wheel(&mut self, key: u64) {
        self.wheels.selected = Some(key);
        self.name_tags.selected = None;
        self.open = true;
        self.sound_tab = false;
        self.hud_tab = true;
        self.pause_selected = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_master_and_individual_checkboxes_have_independent_filter_keys() {
        let mut wheels = Wheels::default();
        wheels.hidden.insert(4);
        let mut filter = visibility_filter::Filter::default();
        filter.capture(false, wheels.disabled_keys());
        wheels.reset();
        wheels.disabled = true;
        assert!(filter.includes(&Check::Wheel(4)));
        assert!(!filter.includes(&Check::ItemWheels));
        assert!(!filter.includes(&Check::NameTag(4)));
        filter.capture(false, wheels.disabled_keys());
        assert!(!filter.includes(&Check::Wheel(4)));
        assert!(filter.includes(&Check::ItemWheels));
    }

    #[test]
    fn player_wheel_selection_uses_opaque_pixels_and_separate_placement_visibility() {
        let place = |id, depth, label: &str| -> artwork::Placement {
            serde_json::from_value(serde_json::json!({
                "id":id, "depth":depth, "name":label, "mask":0,
                "transform":[1,0,0,1,0,0],
                "tint":{"multiplier":[1,1,1,1],"offset":[0,0,0,0]}
            })).unwrap()
        };
        let mut movie = World::default();
        movie.stage.push(vec![place(435, 98, "overlay")]);
        movie.clips.insert(435, vec![vec![place(434, 1, "itemselect")]]);
        movie.clips.insert(434, vec![vec![place(370, 1, "")]]);
        movie.shapes.insert(370, serde_json::from_value(serde_json::json!({
            "tag":2, "bounds":[0,0,400,200], "data":"r0100000000001015400001e064384c8e09c3873800"
        })).unwrap());
        let movies = BTreeMap::from([("@player".to_string(), movie)]);
        let node = |parent, symbol, depth, level, key| Node {
            parent, symbol, depth: depth - 16384, level, key, life: key as u32,
            frame: 1, total: 1, clip: symbol != 370, own_visible: true, visible: true,
            matrix: [0.75, 0., 0., 0.75, 30., 20.], game: false,
            live_colour: None, colour_sampled: false, order: 0,
        };
        let mut tree = Tree {
            nodes: vec![
                node(None, 0, 0, 0, 1), node(Some(0), 435, 98, 1, 2),
                node(Some(1), 434, 1, 2, 3), node(Some(2), 370, 1, 3, 4),
            ], ..Default::default()
        };
        let ctx = egui::Context::default();
        let mut browser = Browser::default();
        let draw = |b: &mut Browser, tree: &Tree| {
            b.wheels.current.clear();
            let mut layers = vec![];
            let mut lines = BTreeMap::new();
            let mut output = vec![];
            let mut fields = screens::MovieText::Player { slot: 1, lines: &mut lines, output: &mut output };
            assert!(b.movie_layers(&ctx, tree, 0, &movies, &Settings::default(),
                &mut layers, 0, false, Some("@player"), Some(&mut fields)));
            layers
        };
        let mut layers = draw(&mut browser, &tree);
        assert_eq!(layers.len(), 1);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let view = |x: f64, y: f64| Pos2::new(x as f32, y as f32);
            let layer = &mut layers[0];
            let pos = layer.bounds(&view).center();
            let mut hit = None;
            let pixels = layer.tile.alpha.len();
            layer.tile.alpha = vec![0; pixels].into();
            browser.player_overlay_hit(&mut hit, &Paint::Art(layer), true, ui.painter(), pos, &view);
            assert_eq!(hit, None);
            layer.tile.alpha = vec![255; pixels].into();
            browser.player_overlay_hit(&mut hit, &Paint::Art(layer), true, ui.painter(), pos, &view);
            assert_eq!(hit, Some((true, 3)));
            browser.reveal_wheel(hit.unwrap().1);
            assert!(browser.open && browser.hud_tab && !browser.pause_selected);
            browser.player_overlay_hit(&mut hit, &Paint::Art(layer), false, ui.painter(), pos, &view);
            assert_eq!(hit, None);
        });
        out.textures_delta.clear();
        browser.wheels.hidden.insert(3);
        assert!(draw(&mut browser, &tree).is_empty());
        tree.nodes[2].key = 30;
        assert_eq!(draw(&mut browser, &tree).len(), 1);
        browser.wheels.disabled = true;
        assert!(draw(&mut browser, &tree).is_empty());
        browser.wheels.disabled = false;
        tree.nodes[2].key = 3;
        assert!(draw(&mut browser, &tree).is_empty());
        browser.wheels.reset();
        assert_eq!(draw(&mut browser, &tree).len(), 1);
        tree.nodes[2].depth += 1;
        assert!(!verified(&movies["@player"], &tree, &tree.nodes[2]));
    }
}
