//! A reference changes analysis only. Rendering always resolves exact pages.
use super::*;
use castle_telemetry_studio::reference::{Choices, Select};

fn weapon_note(detected: &str) -> Option<&'static str> {
    let name = detected.split_whitespace().next()?;
    name.eq_ignore_ascii_case("BossR").then_some(
        "Studio can’t determine every expected BossR stat from the weapon ID alone. See the Recorded column in Analysis → Weapon stats for the values captured in this log.",
    )
}

pub(super) fn weapon_notice(ui: &mut egui::Ui, refs: &Choices) {
    // Selecting a different reference for comparison doesn't change the log.
    if let Some(note) = weapon_note(refs.resolve(Select::Auto).label()) {
        let text = egui::RichText::new(note).color(ui.visuals().warn_fg_color);
        ui.add(egui::Label::new(text).wrap());
    }
}

impl App {
    pub(super) fn mod_menu(&mut self, ui: &mut egui::Ui) {
        let Some(info) = self.info.as_ref() else {
            return;
        };
        let refs = &info.references;
        let base = refs.resolve(self.mod_choice);
        let current = if self.mod_choice == Select::Auto {
            format!("Mod · {} (auto)", base.label())
        } else {
            format!("Mod · {}", base.label())
        };
        super::navigation::toolbar_menu(ui, "Mod",|ui|{
            ui.set_max_width(408.);
            ui.strong("Analysis reference");ui.label(&current);
            // Auto sits above the scrolling packs, but they form a single list.
            let mut nav = dropdown::Cursor::new(ui);
            let mut option = |ui: &mut egui::Ui, choice: Select, label: &str| {
                let selected = self.mod_choice == choice;
                let row = ui.selectable_label(selected, label);
                if nav.activate(ui, &row, selected) {
                    self.mod_choice = choice;
                    ui.close();
                }
            };
            option(ui, Select::Auto, crate::gui::i18n::tr("Auto-detect mod"));
            ui.small(&refs.reason);
            weapon_notice(ui, refs);
            ui.separator();
            egui::ScrollArea::vertical().max_height(232.).show(ui,|ui|{
                let mut packs: Vec<_> = refs.packs.iter().collect();
                packs.sort_by_cached_key(|p| super::navigation::pack_menu_key(p.id, &p.label));
                for p in packs {
                    let details=if p.has_profile {format!("{} / {} levels   ·   {} other files",p.levels,refs.levels,p.other)}else{"Artwork only".to_owned()};
                    ui.horizontal_wrapped(|ui|{
                        option(ui, Select::Installed(p.id), &p.label);
                        ui.weak(details);
                    });
                }
                if refs.embedded.is_some() {
                    option(ui, Select::Embedded, crate::gui::i18n::tr("Embedded MAIN (from log)"));
                }
                option(ui, Select::Recorded, crate::gui::i18n::tr("Recorded only"));
            });
            ui.separator();
            let base=refs.resolve(self.mod_choice);
            ui.strong(format!("Using {}",base.label()));
            if let Some(candidate)=base.pack{
                if !candidate.changed.is_empty() {
                    ui.label(format!("Different or unknown files · {}",candidate.changed.join(", ")));
                    ui.small("Practice changes can keep the same baseline. The selected rules are an assumption.");
                }
                if !candidate.has_profile {ui.small("This older pack has no level hashes or rules. Analysis uses the recorded events.");}
            }
            if base.embedded{ui.small("This code came from the log. Its identity cannot be independently confirmed here.");}
            if refs.archive_issue{ui.small("The MAIN archive has no readable supported rule set.");}
            if let Some(r)=base.rules{
                ui.label(format!("{} inspected functions   ·   {} weapon entries",r.functions.len(),r.weapons.len()));
                ui.small(if base.critical().is_some() {"Critical chance can be checked against the weapon table."}else{"No supported crit rule. Only reported crits are listed."});
                if let Some(script)=refs.embedded.as_ref().filter(|_|base.pack.is_some()){
                    ui.collapsing("Compare archived functions",|ui|{
                        for (name,h) in &r.functions{
                            let note=match script.functions.get(name){None=>"unavailable",Some(v)if v==h=>"matches",_=>"differs"};
                            ui.label(format!("{name}   ·   {note}"));
                        }
                    });
                }
            }
            ui.small("This choice applies to this recording. Changing packs never replaces recorded events, pictures or sounds.");
        }).on_hover_text(&current);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bossr_weapon_note_is_scoped_to_the_detected_mod() {
        let note = weapon_note("BossR 2.0").unwrap();
        assert!(note.contains("weapon ID") && note.contains("Recorded"));
        assert_eq!(weapon_note("bossr"), Some(note));
        for other in [
            "Vanilla 3.3", "Refracted 1.2.4", "BossRush", "Embedded MAIN", "Recorded only", "",
        ] {
            assert_eq!(weapon_note(other), None);
        }
    }
}
