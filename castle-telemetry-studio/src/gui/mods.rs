//! A reference guides analysis and opt-in code linking. Rendering always resolves exact pages.
pub(super) mod remember;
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
        let text = egui::RichText::new(i18n::tr(note)).color(ui.visuals().warn_fg_color);
        ui.add(egui::Label::new(text).wrap());
    }
}

impl App {
    pub(super) fn can_link_code(&self) -> bool {
        matches!(self.mod_choice, Select::Auto | Select::Installed(_))
    }

    pub(super) fn code_hint(&self, info: &Info) -> String {
        let label = match self.mod_choice {
            Select::Auto => i18n::tr("Auto-detect mod"),
            Select::Installed(id) => info.references.packs.iter().find(|p| p.id == id)
                .map_or(i18n::tr("Unavailable"), |p| p.label.as_str()),
            _ => return i18n::tr("Choose a pack or Auto-detect mod in the Mod menu to link code.").to_owned(),
        };
        format!("{} · {label}\n{}", i18n::tr("Mod"),
            i18n::tr("Store only verified script differences when smaller. Reading linked code requires the matching mod or Vanilla playback packs."))
    }

    pub(super) fn mod_menu(&mut self, ui: &mut egui::Ui) {
        let Some(info) = self.info.as_ref() else {
            return;
        };
        let refs = &info.references;
        let base = refs.resolve(self.mod_choice);
        let label = if base.pack.is_some() { base.label() } else { i18n::tr(base.label()) };
        let current = if self.mod_choice == Select::Auto {
            format!("{} · {label} ({})", i18n::tr("Mod"), i18n::tr("Auto"))
        } else {
            format!("{} · {label}", i18n::tr("Mod"))
        };
        super::navigation::toolbar_menu(ui, crate::gui::i18n::tr("Mod"),|ui|{
            ui.set_max_width(408.);
            ui.strong(i18n::tr("Analysis and linked code"));
            ui.label(&current);
            let remember_choice = remember::available(info);
            if remember_choice {
                ui.small(i18n::tr("Studio remembers the selected pack for Logs with the same PAK fingerprints. Auto-detect mod clears this choice."));
            }
            // Auto sits above the scrolling packs, but they form a single list.
            let mut nav = dropdown::Cursor::menu(ui);
            let mut option = |ui: &mut egui::Ui, choice: Select, label: &str| {
                let selected = self.mod_choice == choice;
                let row = ui.selectable_label(selected, label);
                if nav.activate(ui, &row, selected) {
                    self.mod_choice = choice;
                    if remember_choice && let Err(err) = remember::save(info, choice) {
                        self.status = format!("{} · {err}", i18n::tr("Could not save the mod preference."));
                        self.error = true;
                    }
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
                    let details=if p.has_profile {format!("{} / {} levels   ·   {} other files",p.levels,refs.levels,p.other)}else{i18n::tr("Artwork only").to_owned()};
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
                    ui.small(crate::gui::i18n::tr("Practice changes can keep the same baseline. The selected rules are an assumption."));
                }
                if !candidate.has_profile {ui.small(crate::gui::i18n::tr("This older pack has no level hashes or rules. Analysis uses the recorded events."));}
            }
            if base.embedded{ui.small(crate::gui::i18n::tr("This code came from the log. Its identity cannot be independently confirmed here."));}
            if refs.archive_issue{ui.small(crate::gui::i18n::tr("The MAIN archive has no readable supported rule set."));}
            if let Some(r)=base.rules{
                ui.label(format!("{} inspected functions   ·   {} weapon entries",r.functions.len(),r.weapons.len()));
                ui.small(i18n::tr(if base.critical().is_some() {"Critical chance can be checked against the weapon table."}else{"No supported crit rule. Only reported crits are listed."}));
                if let Some(script)=refs.embedded.as_ref().filter(|_|base.pack.is_some()){
                    ui.collapsing(crate::gui::i18n::tr("Compare archived functions"),|ui|{
                        for (name,h) in &r.functions{
                            let note=match script.functions.get(name){None=>"unavailable",Some(v)if v==h=>"matches",_=>"differs"};
                            ui.label(format!("{name}   ·   {note}"));
                        }
                    });
                }
            }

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
