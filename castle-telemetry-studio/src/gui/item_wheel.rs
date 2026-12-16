//! The game's item selector belongs to a player movie. Keep its transform
//! and draw order with the player, but expose its controls in the HUD tab.
use super::*;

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

    pub(super) fn controls(&mut self, ui: &mut egui::Ui, d: &Detail) {
        let current = self.at == Some((d.context, d.tick));
        if (!current || self.current.is_empty()) && self.hidden.is_empty() && !self.disabled {
            return;
        }
        let mut show = !self.disabled;
        if ui.checkbox(&mut show, "Item wheels").on_hover_text(
            "Show all recorded item wheels, keeping individual visibility choices."
        ).changed() {
            self.disabled = !show;
        }
        if current {
            let selected = self.current.iter().position(|wheel| self.selected == Some(wheel.key));
            if let Some(next) = list_focus::moved(ui.ctx(), "item-wheels", selected, self.current.len()) {
                self.selected = Some(self.current[next].key);
            }
            for wheel in &self.current {
                ui.push_id(wheel.key, |ui| {
                    let row = ui.horizontal(|ui| {
                        let mut visible = !self.hidden.contains(&wheel.key);
                        if ui.checkbox(&mut visible, "").on_hover_text("Show this item wheel").changed() {
                            if visible { self.hidden.remove(&wheel.key); }
                            else { self.hidden.insert(wheel.key); }
                        }
                        let title = format!("P{} · Item wheel #{} · {}/{}",
                            wheel.slot, wheel.symbol, wheel.frame, wheel.total);
                        let response = ui.add(egui::Button::selectable(self.selected == Some(wheel.key), title).truncate());
                        if response.clicked() {
                            self.selected = Some(wheel.key);
                            list_focus::claim(ui.ctx(), "item-wheels");
                        }
                    });
                    row.response.container_context_menu(|ui| {
                        if ui.checkbox(&mut self.disabled, "Disable all of this type").changed() {
                            ui.close();
                        }
                    });
                });
            }
        }
        ui.separator();
    }
}

impl Browser {
    // Called in actual paint order only on clicks. A later opaque pixel
    // replaces the candidate, including when it belongs to other artwork.
    pub(in crate::gui) fn wheel_hit(
        &self, hit: &mut Option<u64>, item: &Paint<'_>, player: bool,
        p: &egui::Painter, pos: Pos2, view: &impl Fn(f64, f64) -> Pos2,
    ) {
        if self.wheels.current.is_empty() || (!player && hit.is_none()) { return; }
        let i = match item {
            Paint::Art(layer) if layer.hit(pos, view) => layer.placement,
            Paint::Text(line) if line.hit(p, pos, view) => line.placement,
            _ => return,
        };
        *hit = self.wheels.current.iter()
            .find(|wheel| player && wheel.nodes.contains(&i))
            .map(|wheel| wheel.key);
    }

    pub(in crate::gui) fn reveal_wheel(&mut self, key: u64) {
        self.wheels.selected = Some(key);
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
            browser.wheel_hit(&mut hit, &Paint::Art(layer), true, ui.painter(), pos, &view);
            assert_eq!(hit, None);
            layer.tile.alpha = vec![255; pixels].into();
            browser.wheel_hit(&mut hit, &Paint::Art(layer), true, ui.painter(), pos, &view);
            assert_eq!(hit, Some(3));
            browser.reveal_wheel(hit.unwrap());
            assert!(browser.open && browser.hud_tab && !browser.pause_selected);
            browser.wheel_hit(&mut hit, &Paint::Art(layer), false, ui.painter(), pos, &view);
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
