use super::*;
use castle_telemetry_studio::rng::coherence::{Coherence, Range, Report};

#[derive(Default)]
pub(super) struct Check {
    cache: Option<(Range, Report)>,
    selected: Option<usize>,
}
impl Check {
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        data: &Coherence,
        range: Range,
    ) -> Option<(u32, u64, u64)> {
        if self.cache.as_ref().is_none_or(|(r, _)| *r != range) {
            self.cache = Some((range, data.report(range)));
            self.selected = None;
        }
        let report = &self.cache.as_ref()?.1;
        let c = report.counts;
        let mut jump = None;
        let color = match report.status {
            "Coherent" => Color32::from_rgb(38, 154, 105),
            "Mismatch" => Color32::from_rgb(222, 80, 65),
            _ => ui.visuals().warn_fg_color,
        };
        let summary = format!(
            "{}   ·   {} mismatches   ·   {} coverage issues",
            report.status, report.mismatches, report.incomplete
        );
        ui.colored_label(color, egui::RichText::new(&summary).strong().size(16.));
        let metrics = [
            (
                "Native draws verified",
                format!("{} / {}", c.verified_draws, c.draws),
            ),
            ("Draws traced to a recorded seed", c.from_seed.to_string()),
            (
                "Draws based on a snapshot",
                c.verified_draws.saturating_sub(c.from_seed).to_string(),
            ),
            (
                "random(n) results verified",
                format!("{} / {}", c.verified_calls, c.calls),
            ),
            ("Verified calls with no draw", c.no_draw.to_string()),
            ("Full state comparisons", c.checkpoints.to_string()),
            ("Tick indices checked", c.boundaries.to_string()),
            ("Reseeds seen", c.seeds.to_string()),
        ];
        egui::Grid::new("coherence_summary")
            .striped(true)
            .show(ui, |ui| {
                for (label, value) in &metrics {
                    ui.label(*label);
                    ui.monospace(value);
                    ui.end_row();
                }
            });
        if report.outside > 0 {
            ui.weak(format!(
                "{} findings in other ticks or contexts. Select Entire recording to see them.",
                report.outside
            ));
        }
        ui.label(crate::gui::i18n::tr("This checks the game’s Mersenne Twister (MT19937) sequence. A match cannot prove a run was unmodified."));
        ui.small(crate::gui::i18n::tr("Seeds, reseeds and initial snapshots are starting assumptions. Coherence tests what follows them. It cannot establish the original seed or whether the script requested the right bound."));
        ui.collapsing(crate::gui::i18n::tr("What is checked?"),|ui|{
            ui.label(crate::gui::i18n::tr("Studio follows the shared Mersenne Twister generator in stream order across all contexts. It compares outputs and tick indices to the seeded or checkpointed state, then compares all 624 words at the next checkpoint."));
            ui.label(crate::gui::i18n::tr("For a known bound above one, Studio pairs the call with its native draw and checks the masked remainder. Undefined, zero and one return zero without a draw. String conversion and gaps are marked incomplete."));
            ui.label(crate::gui::i18n::tr("Ranges include both endpoints. A range filters the results after the full pass. Unscoped findings are shown as coverage warnings in a range. Missing evidence does not prove a mismatch."));
        });
        if ui.button(crate::gui::i18n::tr("Copy report")).clicked() {
            use std::fmt::Write;
            let scope = range.map_or("Entire recording".to_owned(), |(c, l, h)| {
                format!("Context {c}, ticks {l}–{h}")
            });
            let mut text = format!("{scope}\n{summary}\n");
            for (k, v) in &metrics {
                let _ = writeln!(text, "{k}\t{v}");
            }
            text.push_str("Context\tTick\tSequence\tCall\tFinding\tDetails\n");
            for &i in &report.rows {
                let f = &data.issues[i];
                let loc =
                    f.at.map_or_else(|| "global\t".into(), |(c, t)| format!("{c}\t{t}"));
                let _ = writeln!(
                    text,
                    "{loc}\t{}\t{}\t{}\t{}",
                    f.sequence,
                    f.call,
                    if f.mismatch { "Mismatch" } else { "Incomplete" },
                    f.reason
                );
            }
            ui.ctx().copy_text(text)
        }
        if !report.rows.is_empty() {
            ui.separator();
            ui.small(crate::gui::i18n::tr("Select a tick to inspect the RNG record. Hover for details."));
            let focus = "rng-coherence-findings";
            let mut area = egui::ScrollArea::vertical().max_height(260.);
            let step = list_focus::step(ui.ctx(), focus);
            if let Some(mut selected) = self.selected && step != 0 {
                let mut remaining = step.unsigned_abs();
                while let Some(i) = selected.checked_add_signed(step.signum()).filter(|&i| i < report.rows.len()) {
                    selected = i;
                    let f = &data.issues[report.rows[i]];
                    if let Some((c, t)) = f.at {
                        self.selected = Some(i);
                        jump = Some((c,t,f.sequence));
                        remaining -= 1;
                        if remaining == 0 { break; }
                    }
                }
                if let Some(i) = self.selected {
                    area = area.vertical_scroll_offset((i as f32 * (24. + ui.spacing().item_spacing.y) - 90.).max(0.));
                }
            }
            area.show_rows(
                ui,
                24.,
                report.rows.len(),
                |ui, rows| {
                    for row in rows {
                        let f = &data.issues[report.rows[row]];
                        let mut label = f.at.map_or_else(
                            || "Global".to_string(),
                            |(c, t)| format!("C{c} · tick {t}"),
                        );
                        label.push_str(&format!(
                            " · #{}   {}   {}",
                            f.sequence,
                            if f.mismatch { "Mismatch" } else { "Incomplete" },
                            f.reason
                        ));
                        if ui
                            .add_enabled(f.at.is_some(), egui::Button::selectable(self.selected == Some(row), &label).truncate())
                            .on_hover_text(&label)
                            .clicked()
                            && let Some((c, t)) = f.at
                        {
                            list_focus::claim(ui.ctx(), focus);
                            self.selected = Some(row);
                            jump = Some((c, t, f.sequence));
                        }
                    }
                },
            );
        }
        jump
    }
}
