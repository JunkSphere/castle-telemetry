use super::{Slot, egui};
use castle_telemetry_studio::{
    analysis::equipment::{Equipment, Report, Row, Source, Verdict},
    artwork::rules::FIELDS,
    reference::Baseline,
    slots::Role,
};
use std::fmt::Write;

#[derive(Default)]
pub(super) struct Panel {
    pub(super) range: Option<(u32, u64, u64)>,
    data: Option<Report>,
    selected: Option<usize>,
    mode: u8,
    query: String,
    prev_filter: Option<(u8, String)>,
    shown: Vec<usize>,
}
fn value<T: ToString>(n: Option<T>) -> String {
    n.map_or_else(|| "—".into(), |x| x.to_string())
}
fn actor(r: &Row) -> String {
    let s = &r.span.sample;
    format!(
        "{} #{}",
        Slot {
            context: 0,
            role: s.role,
            number: s.slot
        }
        .label(),
        s.uid
    )
}
fn name(k: &str) -> &str {
    k.strip_prefix("weapon_").unwrap_or(k)
}
fn difference(r: &Row) -> bool {
    matches!(r.verdict, Verdict::Different | Verdict::Conflict)
}
fn summary(r: &Row) -> String {
    let s = &r.span.sample;
    format!(
        "{}   {}–{}   Display {}  Applied {}   {}{}   {}",
        actor(r),
        r.span.start,
        r.span.end,
        value(s.display),
        value(s.assignment.applied),
        r.verdict.label(),
        if r.display_differs {
            " · IDs differ"
        } else {
            ""
        },
        r.span.scene
    )
}
fn copy<'a>(rows: impl Iterator<Item = &'a Row>) -> String {
    let mut t = String::from(
        "Actor\tUID\tFirst\tLast\tDisplay\tApplied\tAssignment tick\tSource\tResult\tLast draw frame\tDifferent IDs\tScene",
    );
    for k in FIELDS {
        let _ = write!(t, "\t{k}\t{k} expected");
    }
    for row in rows {
        let r = row;
        let s = &r.span.sample;
        let _ = write!(
            t,
            "\n{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            Slot {
                context: 0,
                role: s.role,
                number: s.slot
            }
            .label(),
            s.uid,
            r.span.start,
            r.span.end,
            value(s.display),
            value(s.assignment.applied),
            value(s.assignment.assigned_at),
            s.assignment.source.label(),
            r.verdict.label()
        );
        // Only simple identifiers go directly to a spreadsheet.
        let scene = r.span.scene.replace(['\t', '\n', '\r'], " ");
        let prefix = if scene.starts_with(|c: char| !c.is_ascii_alphanumeric()) {
            "'"
        } else {
            ""
        };
        let _ = write!(
            t,
            "\t{}\t{}\t{}{}",
            value(s.last_draw_frame),
            r.display_differs,
            prefix,
            scene
        );
        for (i, n) in s.observed.iter().enumerate() {
            let _ = write!(
                t,
                "\t{}\t{}",
                value(*n),
                value(r.expected.and_then(|a| a[i]))
            );
        }
    }
    t
}
pub(super) fn details(ui: &mut egui::Ui, r: &Row) {
    let a = r.span.sample.assignment;
    ui.horizontal_wrapped(|ui| {
        let verdict = ui.strong(r.verdict.label());
        if r.verdict == Verdict::NoRule {
            verdict.on_hover_text("The selected reference has no comparison row for this applied weapon ID. The Recorded column still shows the observed stats. This does not indicate a mismatch.");
        }
        ui.label(a.source.label());
        if let Some(t) = a.assigned_at {
            ui.weak(format!("Tick {t}"));
        }
    });
    if let Some(frame) = r.span.sample.last_draw_frame {
        ui.small(format!("Last recorded draw frame {frame}")).on_hover_text("The last frame selected by f_Weapon. A hidden weapon or repaint can differ from the weapon field.");
    }
    if r.display_differs {
        ui.small("The displayed item differs from the stat source. Props and costumes can use this intentionally.");
    }
    match a.source {
        Source::Activation => {
            ui.small("The call preceded activation on this tick. Studio matched the inactive slot, object and allocation cookie to the new ID.");
        }
        Source::Conflict => {
            ui.small(
                "A missing argument, incompatible trace or invalid timestamp prevents attribution.",
            );
        }
        _ => {}
    }
    if !r.script_matches.is_empty() {
        ui.small(format!(
            "{} · Matching assignments in the level script",
            r.span.scene
        ));
        for w in &r.script_matches {
            let path = if w.function.is_empty() {
                format!("Symbol {} · frame {}", w.symbol, w.frame)
            } else {
                format!("{}()", w.function)
            };
            ui.monospace(format!("{path}   {} = {}", w.field, w.value));
        }
        ui.weak(
            "These values occur in the script. A match alone cannot establish which branch ran.",
        );
    }
    egui::Grid::new("weapon-table")
        .striped(true)
        .min_col_width(32.)
        .show(ui, |ui| {
            ui.strong("Stat");
            ui.strong("Recorded");
            ui.strong("Base");
            ui.end_row();
            for (i, k) in FIELDS.iter().enumerate() {
                let warn = r.differences.contains(k);
                let ink = if warn {
                    ui.visuals().warn_fg_color
                } else {
                    ui.visuals().text_color()
                };
                ui.colored_label(ink, name(k)).on_hover_text(*k);
                ui.colored_label(ink, value(r.span.sample.observed[i]));
                ui.colored_label(ink, value(r.expected.and_then(|stats| stats[i])));
                ui.end_row();
            }
        });
}
impl Panel {
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        range: (u32, u64, u64),
        cursor: u64,
        index: &Equipment,
        model: Baseline<'_>,
    ) -> Option<(Role, u64, u64, u64)> {
        let (ctx, lo, hi) = range;
        if self.range != Some(range) {
            self.range = Some(range);
            self.data = Some(index.report(ctx, lo, hi, model));
            self.prev_filter = None;
            self.selected = None;
        }
        let data = self.data.as_ref()?;
        ui.small("Display is the actor’s weapon field. Applied is the ID passed to f_WeaponStats. Base values come from the selected MAIN. Level scripts can change them later.");
        if model.stats().is_none() {
            ui.weak("No recognised weapon table for this source. The recorded IDs and stats are still available.");
        }
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!(
                "{} actors   ·   {} intervals",
                data.actors,
                data.rows.len()
            ));
            ui.label(format!(
                "{} matches   ·   {} stat differences   ·   {} incomplete   ·   {} conflicts",
                data.matched, data.different, data.incomplete, data.id_conflicts
            ));
            ui.label(format!(
                "{} intervals with different IDs",
                data.display_differences
            ));
        });
        ui.horizontal_wrapped(|ui| {
            for (i, s) in [
                "All",
                "Stat differences",
                "Incomplete",
                "Players",
                "Enemies",
                "Allies",
                "Different IDs",
            ]
            .iter()
            .enumerate()
            {
                ui.selectable_value(&mut self.mode, i as u8, *s);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .desired_width(208.)
                    .hint_text("Slot, tick, scene, stat or function"),
            );
            if ui.small_button("Clear").clicked() {
                self.query.clear();
            }
        });
        if self
            .prev_filter
            .as_ref()
            .is_none_or(|(m, q)| *m != self.mode || q != &self.query)
        {
            let query = self.query.trim().to_lowercase();
            let tick = query.parse::<u64>().ok();
            self.shown = data
                .rows
                .iter()
                .enumerate()
                .filter(|(_, r)| {
                    let role = r.span.sample.role;
                    let include = match self.mode {
                        1 => difference(r),
                        2 => matches!(
                            r.verdict,
                            Verdict::Unassigned | Verdict::NoRule | Verdict::Partial
                        ),
                        3 => role == Role::Player,
                        4 => role == Role::Enemy,
                        5 => role == Role::Ally,
                        6 => r.display_differs,
                        _ => true,
                    };
                    include
                        && (query.is_empty()
                            || r.script_matches
                                .iter()
                                .any(|w| w.function.to_lowercase().contains(&query))
                            || tick.is_some_and(|t| (r.span.start..=r.span.end).contains(&t))
                            || summary(r).to_lowercase().contains(&query)
                            || r.differences.iter().any(|k| k.contains(&query)))
                })
                .map(|(i, _)| i)
                .collect();
            self.selected = self
                .shown
                .iter()
                .copied()
                .filter(|&i| {
                    let r = &data.rows[i];
                    (r.span.start..=r.span.end).contains(&cursor)
                })
                .min_by_key(|&i| {
                    let r = &data.rows[i];
                    (r.span.start != cursor, !difference(r), !r.display_differs)
                })
                .or_else(|| self.shown.first().copied());
            self.prev_filter = Some((self.mode, self.query.clone()));
        }
        ui.horizontal_wrapped(|ui| {
            ui.weak(format!("{} intervals shown", self.shown.len()));
            if ui
                .small_button("Copy table")
                .on_hover_text(
                    "Copy the filtered rows with recorded and expected values for a spreadsheet",
                )
                .clicked()
            {
                ui.ctx()
                    .copy_text(copy(self.shown.iter().map(|i| &data.rows[*i])));
            }
        });
        let mut jump = None;
        if self.shown.is_empty() {
            ui.weak("No samples match this range and filter.");
            return None;
        }
        egui::ScrollArea::vertical()
            .id_salt("gear-list")
            .max_height(181.)
            .auto_shrink([false, true])
            .show_rows(
                ui,
                ui.spacing().interact_size.y,
                self.shown.len(),
                |ui, vis| {
                    for &i in &self.shown[vis] {
                        let row = &data.rows[i];
                        let mut label = egui::RichText::new(summary(row)).monospace();
                        if difference(row) {
                            label = label.color(ui.visuals().warn_fg_color);
                        }
                        let response = ui
                            .add(
                                egui::Button::selectable(self.selected == Some(i), label)
                                    .truncate(),
                            )
                            .on_hover_text(summary(row));
                        if response.clicked() {
                            self.selected = Some(i);
                        }
                        if response.double_clicked() {
                            let s = &row.span.sample;
                            jump = Some((s.role, row.span.start, s.slot, s.uid));
                        }
                    }
                },
            );
        if let Some(row) = self.selected.and_then(|i| data.rows.get(i)) {
            ui.separator();
            let s = &row.span.sample;
            ui.horizontal_wrapped(|ui| {
                ui.strong(actor(row));
                for (label, tick) in [("First", row.span.start), ("Last", row.span.end)] {
                    if ui
                        .button(format!("{label} · {tick}"))
                        .on_hover_text("Pause and inspect this actor at the selected tick")
                        .clicked()
                    {
                        jump = Some((s.role, tick, s.slot, s.uid));
                    }
                }
                ui.label(format!(
                    "Display {}    Applied {}",
                    value(s.display),
                    value(s.assignment.applied)
                ));
            });
            details(ui, row);
        }
        jump
    }
}
