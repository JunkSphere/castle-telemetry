use super::{Slot, egui, list_focus};
use castle_telemetry_studio::{
    analysis::equipment::{Equipment, Report, Row, Source, Verdict},
    artwork::rules::FIELDS,
    reference::Baseline,
    slots::Role,
};
use std::{collections::HashSet, fmt::Write};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Totals {
    pub(super) actors: usize,
    pub(super) intervals: usize,
    pub(super) total: usize,
    pub(super) matched: usize,
    pub(super) different: usize,
    pub(super) incomplete: usize,
    pub(super) id_conflicts: usize,
    pub(super) display_differences: usize,
}
impl std::ops::AddAssign for Totals {
    fn add_assign(&mut self, rhs: Self) {
        self.actors += rhs.actors;
        self.intervals += rhs.intervals;
        self.total += rhs.total;
        self.matched += rhs.matched;
        self.different += rhs.different;
        self.incomplete += rhs.incomplete;
        self.id_conflicts += rhs.id_conflicts;
        self.display_differences += rhs.display_differences;
    }
}
fn totals(rows: &[Row], shown: &[usize]) -> Totals {
    let mut actors = HashSet::new();
    let mut counts = Totals {
        intervals: shown.len(),
        total: rows.len(),
        ..Default::default()
    };
    for &i in shown {
        let row = &rows[i];
        // Each panel covers one context. A UID can span several intervals.
        actors.insert(row.span.sample.uid);
        match row.verdict {
            Verdict::Matched => counts.matched += 1,
            Verdict::Different => counts.different += 1,
            Verdict::Conflict => counts.id_conflicts += 1,
            Verdict::Partial | Verdict::Unassigned | Verdict::NoRule => counts.incomplete += 1,
        }
        counts.display_differences += row.display_differs as usize;
    }
    counts.actors = actors.len();
    counts
}

#[derive(Default)]
pub(super) struct Panel {
    pub(super) range: Option<(u32, u64, u64)>,
    data: Option<Report>,
    selected: Option<usize>,
    mode: u8,
    query: String,
    prev_filter: Option<(u8, String)>,
    shown: Vec<usize>,
    totals: Totals,
    list_window: Option<(f32, f32)>,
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
fn copy<'a>(context: u32, rows: impl Iterator<Item = &'a Row>) -> String {
    let mut t = String::from(
        "Context\tActor\tUID\tFirst\tLast\tDisplay\tApplied\tAssignment tick\tSource\tResult\tLast draw frame\tDifferent IDs\tScene",
    );
    for k in FIELDS {
        let _ = write!(t, "\t{k}\t{k} expected");
    }
    for row in rows {
        let r = row;
        let s = &r.span.sample;
        let _ = write!(
            t,
            "\n{context}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            Slot {
                context,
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
    super::playback_row(ui, "equipment-source", |ui| {
        let verdict = ui.strong(r.verdict.label());
        if r.verdict == Verdict::NoRule {
            verdict.on_hover_text(crate::gui::i18n::tr("The selected reference has no comparison row for this applied weapon ID. The Recorded column still shows the observed stats. This does not indicate a mismatch."));
        }
        ui.label(a.source.label());
        if let Some(t) = a.assigned_at {
            ui.weak(format!("Tick {t}"));
        }
    });
    if let Some(frame) = r.span.sample.last_draw_frame {
        ui.small(format!("Last recorded draw frame {frame}")).on_hover_text(crate::gui::i18n::tr("The last frame selected by f_Weapon. A hidden weapon or repaint can differ from the weapon field."));
    }
    if r.display_differs {
        ui.small(crate::gui::i18n::tr("The displayed item differs from the stat source. Props and costumes can use this intentionally."));
    }
    match a.source {
        Source::Activation => {
            ui.small(crate::gui::i18n::tr("The call preceded activation on this tick. Studio matched the inactive slot, object and allocation cookie to the new ID."));
        }
        Source::Conflict => {
            ui.small(
                crate::gui::i18n::tr("A missing argument, incompatible trace or invalid timestamp prevents attribution."),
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
            crate::gui::i18n::tr("These values occur in the script. A match alone cannot establish which branch ran."),
        );
    }
    // Inspect shares this grid with the report. Allow the recorded float to
    // grow without wrapping a stat or shifting Base on every change of tick.
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let recorded_width = super::attributes::numeric_width(ui, font);
    egui::ScrollArea::horizontal().id_salt("weapon-values").show(ui, |ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        egui::Grid::new("weapon-table")
            .striped(true)
            .min_col_width(32.)
            .show(ui, |ui| {
                ui.strong(crate::gui::i18n::tr("Stat"));
                ui.add_sized(
                    [recorded_width, 0.],
                    egui::Label::new(egui::RichText::new(crate::gui::i18n::tr("Recorded")).strong()),
                );
                ui.strong(crate::gui::i18n::tr("Base"));
                ui.end_row();
                for (i, k) in FIELDS.iter().enumerate() {
                    let warn = r.differences.contains(k);
                    let ink = if warn {
                        ui.visuals().warn_fg_color
                    } else {
                        ui.visuals().text_color()
                    };
                    ui.colored_label(ink, name(k)).on_hover_text(*k);
                    for text in [
                        value(r.span.sample.observed[i]),
                        value(r.expected.and_then(|stats| stats[i])),
                    ] {
                        ui.add(egui::Label::new(egui::RichText::new(text).monospace().color(ink)));
                    }
                    ui.end_row();
                }
            });
    });
}
impl Panel {
    pub(super) fn prepare(
        &mut self,
        range: (u32, u64, u64),
        index: &Equipment,
        model: Baseline<'_>,
    ) -> Option<Totals> {
        let (ctx, lo, hi) = range;
        if self.range != Some(range) {
            self.range = Some(range);
            self.data = Some(index.report(ctx, lo, hi, model));
            self.prev_filter = None;
            self.selected = None;
        }
        self.update_filter();
        // Keep the controls accessible when the filter excludes every interval.
        (self.totals.total > 0).then_some(self.totals)
    }
    fn update_filter(&mut self) {
        let Some(data) = &self.data else { return };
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
            self.totals = totals(&data.rows, &self.shown);
            self.selected = None;
            self.prev_filter = Some((self.mode, self.query.clone()));
        }
    }
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        range: (u32, u64, u64),
        cursor: u64,
        index: &Equipment,
        model: Baseline<'_>,
    ) -> Option<(Role, u64, u64, u64)> {
        ui.small(crate::gui::i18n::tr("Display is the actor’s weapon field. Applied is the ID passed to f_WeaponStats. Base values come from the selected MAIN. Level scripts can change them later."));
        if model.stats().is_none() {
            ui.weak(crate::gui::i18n::tr("No recognised weapon table for this source. The recorded IDs and stats are still available."));
        }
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
                    .hint_text(crate::gui::i18n::tr("Slot, tick, scene, stat or function")),
            );
            if ui.small_button(crate::gui::i18n::tr("Clear")).clicked() {
                self.query.clear();
            }
        });
        let previous = self.totals;
        let counts = self.prepare(range, index, model).unwrap_or_default();
        if counts != previous {
            // The combined summary is drawn before the context panels.
            ui.ctx().request_repaint();
        }
        let data = self.data.as_ref()?;
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!(
                "{} of {} intervals shown   ·   {} actors",
                counts.intervals, counts.total, counts.actors
            ));
            if ui
                .add_enabled(!self.shown.is_empty(), egui::Button::new(crate::gui::i18n::tr("Copy table")).small())
                .on_hover_text(
                    crate::gui::i18n::tr("Copy the filtered rows with recorded and expected values for a spreadsheet"),
                )
                .clicked()
            {
                ui.ctx()
                    .copy_text(copy(range.0, self.shown.iter().map(|i| &data.rows[*i])));
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(format!(
                "{} matches   ·   {} stat differences   ·   {} incomplete   ·   {} conflicts",
                counts.matched, counts.different, counts.incomplete, counts.id_conflicts
            ));
            ui.label(format!(
                "{} intervals with different IDs",
                counts.display_differences
            ));
        });
        let mut jump = None;
        if self.shown.is_empty() {
            ui.weak(crate::gui::i18n::tr("No samples match this range and filter."));
            return None;
        }
        let initial = self.selected.is_none();
        if initial {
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
        }
        let id = ("weapon-stats", range.0);
        let current = self.selected.and_then(|i| self.shown.binary_search(&i).ok());
        let moved = list_focus::moved(ui.ctx(), id, current, self.shown.len());
        if let Some(next) = moved {
            self.selected = Some(self.shown[next]);
        }
        let height = ui.spacing().interact_size.y;
        let mut scroll = egui::ScrollArea::both()
            .id_salt(id)
            .max_height(181.)
            .auto_shrink([false, true]);
        if let Some(next) = moved.or(current.filter(|_| initial)) {
            let pitch = height + ui.spacing().item_spacing.y;
            let top = next as f32 * pitch;
            let (offset, window) = self.list_window.unwrap_or((0., 181.));
            scroll =
                scroll.vertical_scroll_offset(offset.min(top).max(top + pitch - window.max(pitch)));
        }
        let area = scroll.show_rows(ui, height, self.shown.len(), |ui, vis| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            for &i in &self.shown[vis] {
                let row = &data.rows[i];
                let mut label = egui::RichText::new(summary(row)).monospace();
                if difference(row) {
                    label = label.color(ui.visuals().warn_fg_color);
                }
                let response = ui
                    .add(egui::Button::selectable(self.selected == Some(i), label))
                    .on_hover_text(summary(row));
                if response.clicked() {
                    list_focus::claim(ui.ctx(), id);
                    self.selected = Some(i);
                }
                if response.double_clicked() {
                    let s = &row.span.sample;
                    jump = Some((s.role, row.span.start, s.slot, s.uid));
                }
            }
        });
        self.list_window = Some((area.state.clamped_offset().y, area.inner_rect.height()));
        if let Some(row) = self.selected.and_then(|i| data.rows.get(i)) {
            ui.separator();
            let s = &row.span.sample;
            ui.horizontal_wrapped(|ui| {
                ui.strong(actor(row));
                for (label, tick) in [("First", row.span.start), ("Last", row.span.end)] {
                    if ui
                        .button(format!("{label} · {tick}"))
                        .on_hover_text(crate::gui::i18n::tr("Pause and inspect this actor at the selected tick"))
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

#[cfg(test)]
mod tests {
    use super::*;
    use castle_telemetry_studio::analysis::equipment::{Observation, Span};

    fn row(uid: u64, tick: u64, verdict: Verdict, different_ids: bool) -> Row {
        let span = Span {
            scene: "level4".into(),
            start: tick,
            end: tick,
            sample: Observation {
                role: Role::Player,
                slot: 1,
                uid,
                display: None,
                last_draw_frame: None,
                assignment: Default::default(),
                observed: [None; 8],
            },
        };
        Row {
            verdict,
            display_differs: different_ids,
            ..span.compare(Baseline::default())
        }
    }

    #[test]
    fn filtered_totals_count_distinct_actors_and_visible_verdicts_only() {
        let index = Equipment::default();
        let model = Baseline::default();
        let range = (10, 1, 6);
        let mut panel = Panel::default();
        assert!(panel.prepare(range, &index, model).is_none());
        panel.prev_filter = None;
        panel.data.as_mut().unwrap().rows = vec![
            row(7, 1, Verdict::Matched, false),
            row(7, 2, Verdict::Different, true),
            row(7, 3, Verdict::Conflict, false),
            row(8, 4, Verdict::Unassigned, false),
            row(8, 5, Verdict::NoRule, true),
            row(8, 6, Verdict::Partial, false),
        ];
        panel.update_filter();
        assert_eq!(
            panel.totals,
            Totals {
                actors: 2,
                intervals: 6,
                total: 6,
                matched: 1,
                different: 1,
                incomplete: 3,
                id_conflicts: 1,
                display_differences: 2,
            }
        );
        panel.mode = 1;
        panel.update_filter();
        assert_eq!(panel.shown, [1, 2]);
        assert_eq!(
            panel.totals,
            Totals {
                actors: 1,
                intervals: 2,
                total: 6,
                different: 1,
                id_conflicts: 1,
                display_differences: 1,
                ..Default::default()
            }
        );
        panel.query = "conflict".into();
        panel.update_filter();
        assert_eq!(panel.shown, [2]);
        assert_eq!(panel.totals.different, 0);
        assert_eq!(panel.totals.id_conflicts, 1);
        panel.mode = 2;
        panel.update_filter();
        assert!(panel.shown.is_empty());
        let counts = panel.prepare(range, &index, model).unwrap();
        assert_eq!(counts.total, 6);
        assert_eq!(counts.intervals, 0);
        assert_eq!(counts.actors, 0);
        assert!(panel.prepare((11, 1, 6), &index, model).is_none());
    }

    #[test]
    fn arrow_keys_select_visible_intervals_without_seeking() {
        let ctx = egui::Context::default();
        let index = Equipment::default();
        let model = Baseline::default();
        let range = (10, 1, 3);
        let mut report = index.report(10, 1, 3, model);
        report.rows = vec![
            row(7, 1, Verdict::Different, false),
            row(7, 2, Verdict::Matched, false),
            row(7, 3, Verdict::Conflict, false),
        ];
        let mut panel = Panel {
            range: Some(range),
            data: Some(report),
            mode: 1,
            ..Default::default()
        };
        for (key, selected) in [
            (None, 0),
            (Some(egui::Key::ArrowDown), 2),
            (Some(egui::Key::ArrowUp), 0),
        ] {
            let events = key
                .map(|key| egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                })
                .into_iter()
                .collect();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800., 800.),
                )),
                focused: true,
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                if key.is_none() {
                    list_focus::claim(ui.ctx(), ("weapon-stats", range.0));
                }
                assert!(panel.show(ui, range, 1, &index, model).is_none());
            });
            out.textures_delta.clear();
            assert_eq!(panel.selected, Some(selected));
        }
    }

    #[test]
    fn totals_count_reused_uids_separately_across_contexts() {
        let first = [row(7, 1, Verdict::Different, false)];
        let second = [
            row(7, 1, Verdict::Conflict, true),
            row(7, 2, Verdict::Matched, false),
        ];
        let mut combined = totals(&first, &[0]);
        combined += totals(&second, &[0]);
        assert_eq!(combined.actors, 2);
        assert_eq!((combined.intervals, combined.total), (2, 3));
        assert_eq!(combined.different, 1);
        assert_eq!(combined.id_conflicts, 1);
        assert_eq!(combined.display_differences, 1);
        assert_eq!(combined.matched, 0);
    }

    #[test]
    fn copied_intervals_have_context_and_aligned_columns() {
        let rows = [row(7, 1, Verdict::Matched, false)];
        let text = copy(10, rows.iter());
        let mut lines = text.lines();
        let header = lines.next().unwrap();
        let row = lines.next().unwrap();
        assert!(header.starts_with("Context\tActor\tUID\tFirst\tLast\t"));
        assert!(row.starts_with("10\tP1\t7\t1\t1\t"));
        assert_eq!(header.split('\t').count(), row.split('\t').count());
    }
}
