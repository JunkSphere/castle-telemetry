//! A reference changes analysis only. Rendering always resolves exact pages.
use super::*;
use castle_telemetry_studio::reference::Select;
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
        ui.menu_button("Mod",|ui|{
            ui.set_max_width(408.);
            ui.strong("Analysis reference");ui.label(&current);
            ui.selectable_value(&mut self.mod_choice,Select::Auto,"Auto-detect mod");
            ui.small(&refs.reason);
            ui.separator();
            egui::ScrollArea::vertical().max_height(232.).show(ui,|ui|{
                let mut packs: Vec<_> = refs.packs.iter().collect();
                packs.sort_by_cached_key(|p| super::navigation::pack_menu_key(p.id, &p.label));
                for p in packs {
                    let details=if p.has_profile {format!("{} / {} levels   ·   {} other files",p.levels,refs.levels,p.other)}else{"Artwork only".to_owned()};
                    ui.horizontal_wrapped(|ui|{
                        ui.selectable_value(&mut self.mod_choice,Select::Installed(p.id),&p.label);
                        ui.weak(details);
                    });
                }
                if refs.embedded.is_some(){ui.selectable_value(&mut self.mod_choice,Select::Embedded,"Embedded MAIN (from log)");}
                ui.selectable_value(&mut self.mod_choice,Select::Recorded,"Recorded only");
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
        }).response.on_hover_text(&current);
    }
}
