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
            ui.weak("Selected name tag is filtered out. Press Show all to reveal it.");
        }
        let slots: Vec<_> = self.slots.iter().copied()
            .filter(|&slot| filter.includes(&Check::NameTag(slot)))
            .collect();
        if filter.includes(&Check::NameTags) {
            let mut enabled = !self.disabled;
            if ui.checkbox(&mut enabled, "Player name tags").on_hover_text(
                "Show the game's level-start names, shadows and arrows. Individual choices are kept."
            ).changed() {
                self.disabled = !enabled;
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
                        .on_hover_text("Show this player's level-start name and arrow across scenes.")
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
                    if ui.checkbox(&mut self.disabled, "Disable all of this type").changed() {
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
