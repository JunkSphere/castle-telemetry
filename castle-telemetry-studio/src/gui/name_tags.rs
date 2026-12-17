//! The level-start arrow and both copies of its text belong to the player's
//! movie. Hide the whole clip and remember the slot across scene changes.
use super::*;
use super::library::Check;

#[derive(Default)]
pub(super) struct NameTags {
    at: Option<(u32, u64)>,
    placements: Vec<(u64, std::ops::Range<usize>)>,
    slots: BTreeSet<u64>,
    hidden: BTreeSet<u64>,
    disabled: bool,
    pub(super) selected: Option<u64>,
}

// The player's overlay swaps clips as it changes frames. Check both authored
// depths and the name/shadow fields, never a symbol number or the user's name.
pub(super) fn verified(w: &World, tree: &Tree, tag: &Node) -> bool {
    let Some(overlay) = tag.parent.and_then(|i| tree.nodes.get(i)) else { return false };
    let matches = |p: &artwork::Placement, n: &Node| {
        p.id == n.symbol && i32::from(p.depth) - 16384 == n.depth
    };
    if overlay.parent != Some(0)
        || tree.nodes[0].frame == 0 || overlay.frame == 0
        || !w.stage.get(usize::from(tree.nodes[0].frame.saturating_sub(1)))
            .is_some_and(|page| page.iter().any(|p| p.name == "overlay" && matches(p, overlay)))
    {
        return false;
    }
    let Some(child) = w.clips.get(&overlay.symbol)
        .and_then(|pages| pages.get(usize::from(overlay.frame - 1)))
        .and_then(|page| page.iter().find(|p| matches(p, tag)))
    else { return false };
    if child.name == "itemselect" {
        return false;
    }
    if child.name == "nameoverlay" {
        return true;
    }
    // The arrow may outlast the text on the current frame. Identify its
    // clip from the authored timeline so the whole animation stays hidden.
    w.clips.get(&tag.symbol).is_some_and(|pages| pages.iter().any(|page| {
        page.iter()
            .filter(|p| w.captions.get(&p.id).is_some_and(|field| field.align == 2))
            .nth(1)
            .is_some()
    }))
}

impl NameTags {
    pub(super) fn begin(&mut self, d: &Detail) {
        self.at = Some((d.context, d.tick));
        self.placements.clear();
    }

    pub(super) fn observe(&mut self, slot: u64) {
        if slot != 0 {
            self.slots.insert(slot);
        }
    }

    pub(super) fn register(&mut self, slot: u64, tree: &Tree, base: usize, i: usize) -> bool {
        self.observe(slot);
        if self.disabled || self.hidden.contains(&slot) {
            return false;
        }
        let n = &tree.nodes[i];
        let children = tree.nodes[i + 1..].iter().take_while(|c| c.level > n.level).count();
        if slot != 0 {
            self.placements.push((slot, base + i..base + i + children + 1));
        }
        true
    }

    pub(super) fn is_empty(&self) -> bool {
        self.placements.is_empty()
    }

    pub(super) fn pick(&self, index: usize) -> Option<u64> {
        self.placements.iter().find(|(_, range)| range.contains(&index)).map(|&(slot, _)| slot)
    }

    pub(super) fn reset(&mut self) {
        self.hidden.clear();
        self.disabled = false;
    }

    pub(super) fn disabled_keys(&self) -> impl Iterator<Item = Check> + '_ {
        self.disabled.then_some(Check::NameTags).into_iter()
            .chain(self.hidden.iter().copied().map(Check::NameTag))
    }

    pub(super) fn controls(
        &mut self, ui: &mut egui::Ui, at: (u32, u64), filter: &visibility_filter::Filter<Check>,
    ) {
        const ID: &str = "player-name-tags";
        if self.selected.is_some_and(|slot| !filter.includes(&Check::NameTag(slot))) {
            ui.weak(crate::gui::i18n::tr("Selected name tag is filtered out. Press Show all to reveal it."));
        }
        let slots: Vec<_> = self.slots.iter().copied()
            .filter(|&slot| filter.includes(&Check::NameTag(slot)))
            .collect();
        if filter.includes(&Check::NameTags) {
            let mut enabled = !self.disabled;
            if ui.checkbox(&mut enabled, crate::gui::i18n::tr("Player name tags")).on_hover_text(
                crate::gui::i18n::tr("Show the game's level-start names, shadows and arrows. Individual choices are kept.")
            ).changed() {
                self.disabled = !enabled;
                if self.selected.is_none_or(|slot| !slots.contains(&slot)) {
                    self.selected = slots.first().copied();
                }
                list_focus::claim(ui.ctx(), ID);
            }
        } else if slots.is_empty() {
            return;
        }
        let selected = slots.iter().position(|&slot| self.selected == Some(slot));
        if let Some(i) = list_focus::moved(ui.ctx(), ID, selected, slots.len()) {
            self.selected = Some(slots[i]);
        }
        for slot in slots {
            ui.push_id((ID, slot), |ui| {
                let row = ui.horizontal(|ui| {
                    let mut visible = !self.hidden.contains(&slot);
                    let changed = ui.checkbox(&mut visible, "")
                        .on_hover_text(crate::gui::i18n::tr("Show this player's level-start name and arrow across scenes."))
                        .changed();
                    if changed {
                        if visible { self.hidden.remove(&slot); }
                        else { self.hidden.insert(slot); }
                    }
                    let active = self.at == Some(at) && self.placements.iter().any(|p| p.0 == slot);
                    let title = format!("P{slot} · Name tag");
                    let response = ui.add(egui::Button::selectable(self.selected == Some(slot), title).truncate())
                        .on_hover_text(if active { "On this tick" } else { "Applies whenever the name tag appears." });
                    if response.clicked() || changed {
                        self.selected = Some(slot);
                        list_focus::claim(ui.ctx(), ID);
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
    pub(in crate::gui) fn reveal_name_tag(&mut self, slot: u64) {
        self.name_tags.selected = Some(slot);
        self.wheels.selected = None;
        self.open = true;
        self.sound_tab = false;
        self.hud_tab = true;
        self.pause_selected = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (World, Tree) {
        let placement = |id, depth, label: &str| -> artwork::Placement {
            serde_json::from_value(serde_json::json!({
                "id": id, "depth": depth, "name": label, "mask": 0,
                "transform": [1, 0, 0, 1, 0, 0],
                "tint": {"multiplier": [1, 1, 1, 1], "offset": [0, 0, 0, 0]}
            })).unwrap()
        };
        let mut w = World::default();
        w.stage.push(vec![placement(435, 98, "overlay")]);
        w.clips.insert(435, vec![vec![placement(369, 1, "nameoverlay")]]);
        w.clips.insert(369, vec![vec![
            placement(361, 1, ""), placement(366, 3, ""), placement(367, 4, ""),
        ]]);
        w.shapes.insert(361, serde_json::from_value(serde_json::json!({
            "tag": 2, "bounds": [0, 0, 400, 200],
            "data": "r0100000000001015400001e064384c8e09c3873800"
        })).unwrap());
        for id in [366, 367] {
            w.captions.insert(id, artwork::FieldLabel {
                text: String::new(), origin: [0., 0.], height: 16., align: 2,
                colour: if id == 366 { [0, 0, 0, 255] } else { [255; 4] },
            });
        }
        let node = |parent, symbol, depth, level, clip, key| Node {
            parent, symbol, depth: depth - 16384, level, key, life: key as u32,
            frame: if clip { 1 } else { 0 }, total: if clip { 1 } else { 0 },
            clip, own_visible: true, visible: true, matrix: [1., 0., 0., 1., 60., 20.],
            game: false, live_colour: None, colour_sampled: false, order: 0,
        };
        let tree = Tree {
            nodes: vec![
                node(None, 0, 0, 0, true, 1),
                node(Some(0), 435, 98, 1, true, 2),
                node(Some(1), 369, 1, 2, true, 3),
                node(Some(2), 361, 1, 3, false, 4),
                node(Some(2), 366, 3, 3, false, 5),
                node(Some(2), 367, 4, 3, false, 6),
            ],
            ..Default::default()
        };
        (w, tree)
    }

    #[test]
    fn both_name_fields_and_arrow_are_one_player_control() {
        let (w, tree) = fixture();
        let movies = BTreeMap::from([("@player".to_string(), w)]);
        let ctx = egui::Context::default();
        let mut b = Browser::default();
        let rows = [4, 5].map(|i| serde_json::json!({
            "event":"display_text","tree":"display_tree","node":i,"native_text":"Player (1)"
        }));
        let draw = |b: &mut Browser, slot: u64| {
            b.name_tags.placements.clear();
            let mut settings = Settings::default();
            settings.hide_labels = true;
            settings.hud = false;
            let mut layers = vec![];
            let mut lines = screens::captions(&rows, &tree, "display_tree", None);
            let mut output = vec![];
            let mut text = screens::MovieText::Player {
                slot, lines: &mut lines, output: &mut output,
            };
            assert!(b.movie_layers(&ctx, &tree, 0, &movies, &settings,
                &mut layers, 0, false, Some("@player"), Some(&mut text)));
            (layers, output)
        };
        let (mut layers, output) = draw(&mut b, 1);
        assert_eq!((layers.len(), output.len()), (1, 2));
        assert_eq!(b.name_tags.pick(1), None);
        assert!(output.iter().all(|line| b.name_tags.pick(line.placement) == Some(1)));
        let mut result = ctx.run_ui(egui::RawInput::default(), |ui| {
            let view = |x: f64, y: f64| Pos2::new(x as f32, y as f32);
            let layer = &mut layers[0];
            let pos = layer.bounds(&view).center();
            layer.tile.alpha = vec![255; layer.tile.alpha.len()].into();
            let mut hit = None;
            b.player_overlay_hit(&mut hit, &Paint::Art(layer), true, ui.painter(), pos, &view);
            assert_eq!(hit, Some((false, 1)));
            b.reveal_wheel(3);
            b.reveal_name_tag(1);
            assert!(b.hud_tab && b.open && !b.pause_selected && b.wheels.selected.is_none());
            assert_eq!(b.name_tags.selected, Some(1));
            b.player_overlay_hit(&mut hit, &Paint::Art(layer), false, ui.painter(), pos, &view);
            assert_eq!(hit, None);
        });
        result.textures_delta.clear();
        b.name_tags.hidden.insert(1);
        let (layers, lines) = draw(&mut b, 1);
        assert!(layers.is_empty() && lines.is_empty());
        assert_eq!(draw(&mut b, 2).1.len(), 2);
        b.name_tags.disabled = true;
        assert!(draw(&mut b, 2).0.is_empty());
        b.enter_scene("another");
        b.name_tags.disabled = false;
        assert!(draw(&mut b, 1).1.is_empty());
        assert_eq!(draw(&mut b, 2).0.len(), 1);
        assert_eq!(b.name_tags.disabled_keys().collect::<Vec<_>>(), [Check::NameTag(1)]);
        b.name_tags.reset();
        assert_eq!(draw(&mut b, 1).1.len(), 2);
    }

    #[test]
    fn wheel_or_unrelated_same_symbol_is_never_a_name_tag() {
        let (mut w, mut tree) = fixture();
        let tag = &tree.nodes[2];
        assert!(verified(&w, &tree, tag));
        w.clips.get_mut(&435).unwrap()[0][0].name.clear();
        assert!(verified(&w, &tree, tag));
        w.clips.get_mut(&435).unwrap()[0][0].name = "itemselect".into();
        assert!(!verified(&w, &tree, tag));
        assert!(item_wheel::verified(&w, &tree, tag));
        w.clips.get_mut(&435).unwrap()[0][0].name = "nameoverlay".into();
        tree.nodes[2].depth += 1;
        assert!(!verified(&w, &tree, &tree.nodes[2]));
        tree.nodes[2].depth -= 1;
        w.stage[0][0].name = "stats".into();
        assert!(!verified(&w, &tree, &tree.nodes[2]));
    }

    #[test]
    fn arrows_move_between_visible_name_tags_only() {
        let ctx = egui::Context::default();
        let mut tags = NameTags::default();
        for slot in [1, 2, 3] {
            tags.observe(slot);
        }
        tags.hidden.insert(2);
        tags.selected = Some(1);
        let mut filter = visibility_filter::Filter::default();
        filter.capture(true, tags.disabled_keys());
        tags.hidden.clear();
        list_focus::claim(&ctx, "player-name-tags");
        let mut out = ctx.run_ui(egui::RawInput {
            focused: true,
            events: vec![egui::Event::Key {
                key: egui::Key::ArrowDown,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        }, |ui| tags.controls(ui, (10, 1), &filter));
        out.textures_delta.clear();
        assert_eq!(tags.selected, Some(3));
    }
}
