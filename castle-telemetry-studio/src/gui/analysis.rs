use super::*;
mod combined;
use castle_telemetry_studio::analysis::{Instance, NAME, Report};
fn critical_hits(ui: &mut egui::Ui, ctx: u32, report: &Report, model: bool, coherent: bool, no_rng: bool) {
    if ui.add_enabled(!report.players.is_empty(), egui::Button::new(crate::gui::i18n::tr("Copy table")))
        .on_hover_text(crate::gui::i18n::tr("Copy this session’s critical hits and RNG checks to the clipboard."))
        .clicked()
    {
        ui.ctx().copy_text(combined::copy_critical(report, ctx, model && coherent));
    }
    if !model {
        ui.label(crate::gui::i18n::tr("Recorded crit indicators only. No recognised damage rule and weapon table for this source."));
    } else if no_rng {
        ui.label(crate::gui::i18n::tr("This Demo contains no RNG data. Chance checks and RNG coherence are unavailable."));
    } else if !coherent {
        ui.label(crate::gui::i18n::tr("Chance test unavailable. Check RNG coherence for this range."));
    } else {
        ui.small(crate::gui::i18n::tr("Studio checks the applied weapon at damage dispatch against f_WeaponStats. Appearance alone cannot qualify a roll. See Analysis → Weapon stats for details."));
    }
    ui.label(crate::gui::i18n::tr("Counts include melee events at 0 HP."));
    if report.gaps > 0 {
        ui.colored_label(
            Color32::LIGHT_RED,
            format!("{} incomplete samples excluded", report.gaps),
        );
    }
    if report.players.is_empty() {
        ui.label(crate::gui::i18n::tr("No player samples in this range."));
    }
    for p in &report.players {
        let c = &p.critical;
        ui.separator();
        if !model || !coherent {
            ui.strong(format!(
                "P{}   ·   {} recorded crit indicators",
                p.slot, c.shown
            ));
            continue;
        }
        if c.conflicts > 0 {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!(
                    "{} weapon chance conflicts excluded. First at tick {}.",
                    c.conflicts,
                    c.first_conflict.unwrap_or_default()
                ),
            );
        }
        if c.unknown_weapon > 0 {
            ui.weak(format!(
                "{} calls lack a matched applied weapon.",
                c.unknown_weapon
            ));
        }
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!(
                "P{}   ·   {} crits from {} rolls",
                p.slot, c.crits, c.rolls
            ));
            if let (Some([lo, hi]), Some(prob)) = (c.interval, c.p_value) {
                let (text, color) = if prob < 0.05 {
                    if c.crits as f64 > c.expected {
                        ("Unusually high", Color32::LIGHT_RED)
                    } else {
                        ("Unusually low", Color32::LIGHT_RED)
                    }
                } else {
                    ("Consistent with chance", Color32::LIGHT_GREEN)
                };
                ui.colored_label(color, text);
                let test = if c.chances.len() == 1 {
                    "Binomial"
                } else {
                    "Poisson binomial"
                };
                ui.label(format!(
                    "Expected {}   ·   95% range {lo}–{hi}   ·   {test} p = {prob}",
                    c.expected
                ));
            } else {
                ui.label(crate::gui::i18n::tr("No verified rolls. No test performed."));
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (b, n) in &c.chances {
                ui.monospace(format!("{n} × 1 in {b}"));
            }
            ui.label(format!(
                "{} crits at 0 HP   ·   {} reported by the game",
                c.on_zero, c.shown
            ));
        });
        if c.snapshots > 0 {
            ui.weak(format!(
                "{} rolls used the player’s tick snapshot for weapon chance.",
                c.snapshots
            ));
        }
        if c.unverified > 0 {
            ui.weak(format!("{} possible calls excluded (no matching roll, early exit or conflicting evidence).",c.unverified));
        }
    }
    ui.separator();
    if !model || !coherent {
        return;
    }
    ui.small(crate::gui::i18n::tr("Under the supported rule a zero on the first matched melee roll is a crit. The editable example works with raw recorded fields and does not apply this panel’s reference checks."));
    ui.small(crate::gui::i18n::tr("Two-sided test at 5%, assuming independent rolls. The range covers the middle 95% of counts. Repeatedly searching ranges can turn up unusual results by chance."));
}
#[derive(Default, Clone, Copy, PartialEq)]
enum Kind {
    #[default]
    Combat,
    Crit,
    Gear,
    Zero,
    Items,
    Carry,
    Rng,
}
impl Kind {
    fn title(self) -> &'static str {
        match self {
            Self::Gear => "Weapon stats",
            Self::Crit => "Critical hits",
            Self::Combat => "Damage, DPS and healing",
            Self::Zero => castle_telemetry_studio::analysis::script::OVERJUGGLE,
            Self::Carry => NAME,
            Self::Items => "Item drops",
            Self::Rng => "RNG coherence",
        }
    }
}
#[test]
fn overjuggle_opens_the_existing_zero_hp_report_and_preset() {
    use castle_telemetry_studio::analysis::script;
    assert_eq!(Kind::Zero.title(), "Overjuggle");
    assert!(script::PRESETS.contains(&(Kind::Zero.title(), script::ZERO)));
}

#[derive(Default)]
pub(super) struct Window {
    kind: Kind,
    reference: castle_telemetry_studio::reference::Select,
    open: bool,
    confirmed: bool,
    spawned_only: bool,
    handoff_filter: Option<(scope::Choice, bool, bool)>,
    selected_handoff: Option<usize>,
    reports: BTreeMap<u32, SessionReport>,
    drops: DropFilter,
    coherence: coherence::Check,
}
#[derive(Default)]
struct SessionReport {
    cache: Option<(u64, u64, Report, bool)>,
    items: DropView,
    gear: equipment::Panel,
}
// Tables and clipboard output must agree, including sub-unit damage and coordinates.
fn display(n: Option<f64>) -> String {
    n.map_or_else(|| "—".to_owned(), |x| x.to_string())
}

#[test]
fn display_preserves_recorded_precision_and_missing_values() {
    for n in [0., -0., 0.000001234567891, -3135.073486328125, 90. / 7.] {
        assert_eq!(display(Some(n)).parse::<f64>().unwrap().to_bits(), n.to_bits());
    }
    assert_eq!(display(None), "—");
}

fn combat(ui: &mut egui::Ui, ctx: u32, r: &Report, zero: bool, direct: bool) {
    let mut grid = vec![
        if zero {
            vec!["Player", "At 0 HP", "0 → 0 ticks", "Raw dealt"]
        } else {
            vec![
                "Player",
                "Raw dealt",
                "HP removed",
                "DPS",
                "Received",
                "HP gained",
                "HP lost",
                "Heal calls",
            ]
        }
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>(),
    ];
    for p in &r.players {
        let mut row = vec![format!("P{}", p.slot)];
        if zero {
            row.extend([p.zero, p.bracket, p.dealt].map(display))
        } else {
            row.extend(
                [
                    p.dealt,
                    p.effective,
                    p.dps,
                    p.received,
                    p.gain,
                    p.loss,
                    p.heals,
                ]
                .map(display),
            )
        }
        grid.push(row)
    }
    ui.horizontal_wrapped(|ui| {
        ui.strong(format!("{} s   ·   30 Hz", r.seconds));
        if ui.add_enabled(!r.players.is_empty(), egui::Button::new(crate::gui::i18n::tr("Copy table"))).clicked() {
            ui.ctx().copy_text(
                grid.iter()
                    .enumerate().map(|(i, r)| format!("{}\t{}", if i == 0 { "Context".into() } else { ctx.to_string() }, r.join("\t")))
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
        }
    });
    egui::ScrollArea::horizontal().show(ui, |ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        egui::Grid::new("combat-results")
            .striped(true)
            .spacing([15., 7.])
            .show(ui, |ui| {
                for (i, row) in grid.iter().enumerate() {
                    for cell in row {
                        if i == 0 {
                            ui.strong(crate::gui::i18n::tr(cell));
                        } else {
                            ui.monospace(cell);
                        }
                    }
                    ui.end_row();
                }
            });
    });
    if r.players.is_empty() {
        ui.label(crate::gui::i18n::tr("No usable player readings in this interval."));
    }
    if zero {
        if direct {
            ui.label(crate::gui::i18n::tr("At 0 HP uses matched damage numbers for enemies already at zero before the hit. It excludes the finishing hit."));
        } else {
            ui.label(crate::gui::i18n::tr("This recording has no pre-hit measurement. The 0 → 0 column is an estimate."));
        }
        ui.weak(crate::gui::i18n::tr("0 → 0 ticks counts credited damage when all traced targets were at zero in both adjacent snapshots. Mixed ticks are excluded."));
    } else {
        ui.label(crate::gui::i18n::tr("DPS divides enemy HP removed by the full selected time. Finishing hits count up to the HP left. Hits at zero count for nothing."));
        ui.weak(crate::gui::i18n::tr("Raw dealt includes excess damage. HP gained and lost are changes in player health between ticks."));
        if r.players.iter().any(|p| p.number_hits > 0) {
            ui.weak(crate::gui::i18n::tr("Where post-hit HP was unavailable, Studio capped the recorded damage number at the enemy’s pre-hit HP."));
        }
        if r.players.iter().any(|p| p.unmeasured_hits > 0) {
            ui.colored_label(Color32::LIGHT_YELLOW,crate::gui::i18n::tr("Some calls lacked a confirmed target or damage measurement. See Measurement coverage."));
        }
    }
    ui.collapsing(crate::gui::i18n::tr("Measurement coverage"), |ui| {
        ui.label(format!(
            "{} partial samples. A dash means unavailable.",
            r.gaps
        ));
        for p in &r.players {
            ui.label(format!(
                "P{}   {} samples   ·   {} dealt   ·   {} received   ·   {} HP changes",
                p.slot, p.samples, p.counter_samples, p.received_samples, p.hp_samples
            ));
            ui.weak(format!(
                "P{}   {} HP comparisons   ·   {} capped numbers   ·   {} unmatched calls",
                p.slot, p.measured_hits, p.number_hits, p.unmeasured_hits
            ));
        }
        ui.weak(crate::gui::i18n::tr("Counter resets, missing actors and custom scripts can reduce coverage."));
    });
}
type Jump = (u32, u64, u64, u64);
#[derive(Clone, Copy)]
struct MatchRow<'a> {
    event: &'a Instance,
    first: u64,
    last: u64,
}
impl Window {
    fn sync_handoff_filter(&mut self, choice: scope::Choice) {
        // A graph can also change the shared range. A row number from the
        // previous result set may now point to a different actor.
        let filter = (choice, self.spawned_only, self.confirmed);
        if self.handoff_filter != Some(filter) {
            self.selected_handoff = None;
            self.handoff_filter = Some(filter);
        }
    }

    fn match_row<'a>(&self, event: &'a Instance, context: u32, scope: scope::Choice) -> Option<MatchRow<'a>> {
        if self.confirmed && !event.verified {
            return None;
        }
        let (first, last) = if scope.all {
            (event.start, event.end)
        } else {
            event.active_ticks(context, scope.start, scope.end, self.spawned_only)?
        };
        Some(MatchRow { event, first, last })
    }
}
fn row(ui: &mut egui::Ui, entry: MatchRow<'_>, jump: &mut Option<Jump>) {
    let e = entry.event;
    ui.horizontal(|ui| {
        if e.verified {
            ui.colored_label(Color32::from_rgb(95, 214, 168), crate::gui::i18n::tr("Observed"));
        } else {
            ui.colored_label(Color32::from_rgb(251, 195, 105), crate::gui::i18n::tr("Candidate"));
        }
        ui.strong(format!(
            "E{} #{}  →  E{} #{}",
            e.source_slot, e.source_uid, e.slot, e.uid
        ));
        ui.label(format!(
            "{}  ·  {}  ·  Chain {}",
            e.scene,
            e.origin_role(),
            e.generation
        ));
    });
    ui.horizontal(|ui| {
        for (label, t, slot, uid) in [
            ("Walk", e.moved, e.origin_slot, e.origin_uid),
            ("Spawn", e.start, e.slot, e.uid),
            ("Last", e.end, e.slot, e.uid),
        ] {
            if ui.small_button(format!("{label} {t}")).clicked() {
                *jump = Some((e.context, t, slot, uid))
            }
        }
        if let Some(t) = e.stop {
            if ui.small_button(format!("{} {t}", e.reason)).clicked() {
                *jump = Some((e.context, t, e.slot, e.uid))
            }
        } else {
            ui.weak(e.reason);
        }
    });
    ui.horizontal(|ui| {
        if (entry.first, entry.last) != (e.start, e.end) {
            let label = if entry.first == entry.last {
                format!("In range {}", entry.first)
            } else {
                format!("In range {} – {}", entry.first, entry.last)
            };
            if ui
                .small_button(label)
                .on_hover_text(crate::gui::i18n::tr("Go to the first matching tick inside the selection."))
                .clicked()
            {
                *jump = Some((e.context, entry.first, e.slot, e.uid));
            }
        }
        ui.monospace(format!(
            "Death / exit {}   ·   X {}   Y {}   ·   Context {}",
            e.death, e.direction[0], e.direction[1], e.context
        ));
    });
    ui.separator();
}
fn table(rows: &[MatchRow<'_>]) -> String {
    use std::fmt::Write;
    let mut s="Context\tScene\tScene ID\tSource slot\tSource UID\tOriginal UID\tRole\tWalk\tDeath or exit\tSlot\tUID\tSpawn\tLast\tStop\tReason\tGeneration\tSpeed X\tSpeed Y\tObserved\tFirst in range\tLast in range\n".to_string();
    for entry in rows {
        let e = entry.event;
        let _ = writeln!(
            s,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            e.context,
            e.scene.replace(['\t', '\n', '\r'], " "),
            e.visit,
            e.source_slot,
            e.source_uid,
            e.origin_uid,
            e.origin_role(),
            e.moved,
            e.death,
            e.slot,
            e.uid,
            e.start,
            e.end,
            e.stop.map_or(String::new(), |t| t.to_string()),
            e.reason,
            e.generation,
            e.direction[0],
            e.direction[1],
            e.verified,
            entry.first,
            entry.last
        );
    }
    s
}
impl App {
    pub(super) fn open_analysis(&mut self, key: &str) {
        let kind = match key {
            "gear" => Kind::Gear,
            "crits" => Kind::Crit,
            "rng-coherence" => Kind::Rng,
            "damage" => Kind::Combat,
            "zero" => Kind::Zero,
            "items" => Kind::Items,
            "carry" => Kind::Carry,
            _ => return,
        };
        if kind == Kind::Rng && self.info.as_ref().is_some_and(|i| i.demo_without_rng()) { return; }
        if !self.indices.is_empty() {
            self.activate_analysis(kind);
        }
    }
    fn activate_analysis(&mut self, kind: Kind) {
        self.analysis = Window { kind, open: true, ..Default::default() };
    }
    pub(super) fn analysis_menu(&mut self, ui: &mut egui::Ui) {
        super::navigation::toolbar_menu(ui, crate::gui::i18n::tr("Analysis"), |ui| {
            let mut nav = dropdown::Cursor::menu(ui);
            for (title, code) in [("Graphs…", false), ("Custom analysis…", true)] {
                let row = ui.add_enabled(!self.indices.is_empty(), egui::Button::new(crate::gui::i18n::tr(title)));
                if nav.activate(ui, &row, false) {
                    self.open_graph(code);
                    ui.close();
                }
            }
            ui.separator();
            for kind in [
                Kind::Combat,
                Kind::Zero,
                Kind::Crit,
                Kind::Gear,
                Kind::Rng,
                Kind::Items,
                Kind::Carry,
            ] {
                if kind == Kind::Rng && self.info.as_ref().is_some_and(|i| i.demo_without_rng()) { continue; }
                let row = ui.add_enabled(!self.indices.is_empty(), egui::Button::new(crate::gui::i18n::tr(kind.title())));
                if nav.activate(ui, &row, false) {
                    self.activate_analysis(kind);
                    ui.close();
                }
            }
        });
    }
    // Report jumps can cross gameplay sessions or enter an auxiliary
    // timeline. The same report, its filters and full scope stay open.
    pub(super) fn change_report_context(&mut self, c: u32) {
        let report = std::mem::take(&mut self.analysis);
        let graphs = std::mem::take(&mut self.graphs);
        let choice = self.analysis_scope;
        self.select_context(c);
        self.analysis = report;
        self.graphs = graphs;
        self.analysis_scope = choice;
    }
    pub(super) fn analysis_window(&mut self, ui: &mut egui::Ui) {
        if !self.analysis.open || self.indices.is_empty() {
            return;
        }
        let Some(info) = &self.info else { return };
        let ctx = self.context;
        let mut jump = None;
        let mut gear_role = None;
        let at = |i: usize| info.ticks[self.indices[i]].tick;
        let s = &mut self.analysis;
        let mut open = true;
        if self.mod_choice != s.reference {
            s.reports.clear();
            s.reference = self.mod_choice;
        }
        let baseline = info.references.resolve(self.mod_choice);
        let a = &info.analysis;
        let choice = &mut self.analysis_scope;
        let title = crate::gui::i18n::tr(s.kind.title());
        let mut show_code = false;
        let mut rng_jump = None;
        let body = |ui: &mut egui::Ui| {
            if matches!(s.kind, Kind::Gear | Kind::Crit | Kind::Items) {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(baseline.label());
                    ui.weak(if baseline.embedded {
                        "Script supplied by recording"
                    } else if baseline.pack.is_none() {
                        "Recorded fields and events only"
                    } else {
                        "Assumed mod rules · recorded state can be incomplete"
                    });
                });
            }
            choice.show(ui, info, &self.indices, &self.scenes, ctx, self.cursor);
            if !choice.valid_bounds() { return; }
            if s.kind == Kind::Carry && (!choice.all || a.role_evidence) {
                ui.horizontal_wrapped(|ui| {
                    if !choice.all {
                        ui.radio_value(&mut s.spawned_only, false, crate::gui::i18n::tr("Active in range"))
                            .on_hover_text(crate::gui::i18n::tr("Include a strafer already affected on the first selected tick."));
                        ui.radio_value(&mut s.spawned_only, true, crate::gui::i18n::tr("Spawned in range"))
                            .on_hover_text(crate::gui::i18n::tr("Only count a replacement if it first spawned inside the selected ticks."));
                    }
                    if a.role_evidence {
                        ui.checkbox(&mut s.confirmed, crate::gui::i18n::tr("Observed only"));
                    }
                });
            }
            ui.separator();
            if s.kind == Kind::Rng {
                let range = (!choice.all).then_some((ctx, choice.start, choice.end));
                rng_jump = s.coherence.show(ui, &info.coherence, range);
                return;
            }
            if s.kind != Kind::Gear && ui.small_button(crate::gui::i18n::tr("Show / edit code"))
                .on_hover_text(crate::gui::i18n::tr("Open an editable example for the same selection. Examples use recorded fields and may omit built-in reference checks."))
                .clicked() { show_code = true; }
            if a.limited {
                ui.colored_label(Color32::YELLOW, crate::gui::i18n::tr("Coverage limit reached. Results may be incomplete."));
            }
            if s.kind != Kind::Carry {
                let kind = s.kind;
                let mut ranges = choice.ranges(info, ctx);
                // Exclude empty contexts without assuming that every game
                // sample lives in the recording's preferred context.
                if kind == Kind::Gear { super::mods::weapon_notice(ui, &info.references); }
                if kind == Kind::Items { s.drops.controls(ui); }
                let mut gear = equipment::Totals::default();
                let (mut count, mut total, mut fresh) = (0, 0, 0);
                let rules = baseline.critical();
                ranges.retain(|&(c, lo, hi)| {
                    if choice.all && scope::pause_only(info, c) { return false; }
                    let result = s.reports.entry(c).or_default();
                    match kind {
                        Kind::Gear => {
                            if let Some(t) = result.gear.prepare((c,lo,hi), &a.equipment, baseline) {
                                gear += t;
                                true
                            } else { false }
                        }
                        Kind::Items => {
                            let d = &mut result.items;
                            d.prepare(&a.drops, c, lo, hi, baseline.vanilla(), &s.drops);
                            total += d.report.rows.len();
                            count += d.shown.len();
                            fresh += d.shown.iter().filter(|&&i| d.report.rows[i].first >= lo).count();
                            !d.report.rows.is_empty() || d.report.incomplete != 0 || d.report.hud_copies != 0
                        }
                        _ => {
                            if result.cache.as_ref().is_none_or(|(l,h,_,_)| (*l,*h) != (lo,hi)) {
                                let coherent = kind == Kind::Crit && rules.is_some()
                                    && info.coherence.report(Some((c,lo,hi))).status == "Coherent";
                                let report = a.checked_report(c,lo,hi,rules.filter(|_| coherent));
                                result.cache = Some((lo,hi,report,coherent));
                            }
                            let report = &result.cache.as_ref().unwrap().2;
                            !report.players.is_empty() || report.gaps != 0
                        }
                    }
                });
                if ranges.is_empty() {
                    ui.label(match kind {
                        Kind::Items => "No matching item observations.",
                        Kind::Gear => "No recorded weapon intervals in this selection.",
                        _ => "No player samples in this selection.",
                    });
                    return;
                }
                if ranges.len() > 1 {
                    ui.strong(format!("Combined totals · {} sessions", ranges.len()));
                    match kind {
                        Kind::Items => {
                            ui.label(format!("{count} of {total} drops   ·   {fresh} first seen   ·   {} already present",count-fresh));
                        }
                        Kind::Gear => {
                            ui.label(format!("{} actors   ·   {} of {} intervals   ·   {} matches   ·   {} stat differences   ·   {} incomplete   ·   {} conflicts   ·   {} with different IDs",
                                gear.actors,gear.intervals,gear.total,gear.matched,gear.different,gear.incomplete,gear.id_conflicts,gear.display_differences));
                        }
                        _ => {
                            let reports: Vec<_> = ranges.iter().filter_map(|(c,_,_)| {
                                let (_,_,r,ok) = s.reports[c].cache.as_ref()?;
                                Some((r,*ok))
                            }).collect();
                            combined::combat_totals(ui, &reports, kind == Kind::Zero, kind == Kind::Crit);
                        }
                    }
                }
                for &(c,lo,hi) in &ranges {
                    let result = s.reports.get_mut(&c).unwrap();
                    ui.push_id(("analysis-session", c), |ui| {
                        if ranges.len() > 1 || c != ctx {
                            ui.separator();
                            ui.strong(format!("Gameplay {c}   ·   ticks {lo}–{hi}"));
                        }
                        match kind {
                            Kind::Gear => {
                                let cursor = if ctx == c { at(self.cursor) } else { lo };
                                if let Some((role, tick, slot, uid)) =
                                    result.gear.show(ui, (c,lo,hi), cursor, &a.equipment, baseline)
                                {
                                    gear_role = Some(role);
                                    jump = Some((c,tick,slot,uid));
                                }
                            }
                            Kind::Items => result.items.show(ui, c, lo, &mut jump),
                            _ => {
                                let (_,_,r,verified) = result.cache.as_ref().unwrap();
                                if kind == Kind::Crit {
                                    critical_hits(ui, c, r, rules.is_some(), *verified, info.demo_without_rng());
                                } else {
                                    combat(ui, c, r, kind == Kind::Zero, a.combat);
                                }
                            }
                        }
                    });
                }
                return;
            }
            s.sync_handoff_filter(*choice);
            let rows: Vec<_> = a
                .instances
                .iter()
                .filter_map(|e| s.match_row(e, ctx, *choice))
                .collect();
            let seen = rows.iter().filter(|r| r.event.verified).count();
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!(
                    "{seen} observed   ·   {} candidates",
                    rows.len() - seen
                ));
                if ui
                    .add_enabled(!rows.is_empty(), egui::Button::new(crate::gui::i18n::tr("Copy table")))
                    .clicked()
                {
                    ui.ctx().copy_text(table(&rows));
                }
            });
            if choice.all {
                let mut counts = BTreeMap::<u32, (usize,usize)>::new();
                for r in &rows {
                    let pair = counts.entry(r.event.context).or_default();
                    pair.0 += usize::from(r.event.verified);
                    pair.1 += usize::from(!r.event.verified);
                }
                if counts.len() > 1 {
                    for (c,(seen, other)) in counts {
                        ui.label(format!("Gameplay {c}   ·   {seen} observed   ·   {other} candidates"));
                    }
                }
            }
            if !a.role_evidence {
                ui.weak(crate::gui::i18n::tr("Earlier recording. Movement and slot state match, but an unseen reset between occupants is possible."));
            }
            if rows.is_empty() {
                ui.label(if !choice.all && !a.has_roles(ctx) {
                    "No usable role fields in this context."
                } else {
                    "No matching handoffs in the selection."
                });
            }
            ui.collapsing(crate::gui::i18n::tr("How matches are checked"), |ui| {
                ui.label(crate::gui::i18n::tr("A chaser or assist must move in that role, then die with wander active. A new strafer must inherit the direction on the same pooled object. The event continues until wander clears. Each qualifying successor has a separate row."));
                ui.weak(crate::gui::i18n::tr("Walk goes to the original movement. Spawn selects the strafer. Last shows the final matching tick. In range jumps to the first selected tick of a partial match. Evidence buttons can jump outside the range. A scene change or recording gap can end observation."));
            });
            let mut area = egui::ScrollArea::both();
            let focus = "carry-results";
            if let Some(i) = list_focus::moved(ui.ctx(), focus, s.selected_handoff, rows.len()) {
                s.selected_handoff = Some(i);
                area = area.vertical_scroll_offset((i as f32 * (80. + ui.spacing().item_spacing.y) - 110.).max(0.));
                let e = rows[i];
                jump = Some((e.event.context, e.first, e.event.slot, e.event.uid));
            }
            area.id_salt("carry-results")
                .auto_shrink([false, false])
                .max_height(400.)
                .show_rows(ui, 80., rows.len(), |ui, range| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    for i in range {
                        let current = rows[i];
                        let response = ui.push_id(i, |ui| row(ui, current, &mut jump)).response;
                        if response.contains_pointer() && ui.input(|i| i.pointer.primary_clicked()) {
                            s.selected_handoff = Some(i);
                            list_focus::claim(ui.ctx(), focus);
                            jump.get_or_insert((current.event.context, current.first, current.event.slot, current.event.uid));
                        }
                        if s.selected_handoff == Some(i) {
                            ui.painter().rect_stroke(response.rect, 3., ui.visuals().selection.stroke, egui::StrokeKind::Inside);
                        }
                    }
                });
        };
        let window = egui::Window::new(title).open(&mut open);
        let window = if title == Kind::Gear.title() {
            window.default_size([740., 745.]).vscroll(true)
        } else {
            window.default_width(650.).vscroll(true)
        };
        window.min_width(350.).collapsible(false).resizable(true).show(ui.ctx(), body);
        if show_code {
            use castle_telemetry_studio::analysis::script;
            let src = match s.kind {
                Kind::Combat => script::DAMAGE,
                Kind::Zero => script::ZERO,
                Kind::Crit => script::CRITS,
                Kind::Items => script::ITEMS,
                Kind::Rng | Kind::Gear => return,
                Kind::Carry => script::CARRY,
            };
            self.graphs.set(src, true, *choice, info, ctx);
            open = false;
        }
        self.analysis.open = open;
        if let Some((context, t, seq)) = rng_jump {
            if context != self.context {
                self.change_report_context(context);
            }
            if let Some(info) = &self.info
                && let Ok(i) = self
                    .indices
                    .binary_search_by_key(&t, |i| info.ticks[*i].tick)
            {
                self.playing = false;
                self.held = None;
                self.requested = None;
                self.cursor = i;
                self.reveal(panels::View::Rng);
                self.event_search[3].clear();
                self.random.focus(context, t, seq);
            }
        }
        if let Some((context, t, slot, uid)) = jump {
            if context != self.context {
                self.change_report_context(context);
            }
            if let Some(info) = &self.info
                && let Ok(i) = self
                    .indices
                    .binary_search_by_key(&t, |i| info.ticks[*i].tick)
            {
                self.cursor = i;
                self.requested = None;
                self.held = None;
                self.playing = false;
                self.reveal(panels::View::Positions);
                self.selected = Some(Identity::Tracked { context, uid });
                self.selected_slot = Some(Slot {
                    context,
                    role: if let Some(role) = gear_role {
                        role
                    } else if self.analysis.kind == Kind::Items {
                        castle_telemetry_studio::slots::Role::Drop
                    } else {
                        castle_telemetry_studio::slots::Role::Enemy
                    },
                    number: slot,
                });
                self.reference = None;
                self.requested_reference = None;
                self.reveal(panels::View::Inspect);
            }
        }
    }
}

#[test]
fn handoff_selection_follows_the_filter_and_shared_range() {
    let mut window = Window::default();
    let mut choice = scope::Choice::default();
    choice.all = false;
    choice.end = 99;
    window.sync_handoff_filter(choice);
    window.selected_handoff = Some(2);
    window.sync_handoff_filter(choice);
    assert_eq!(window.selected_handoff, Some(2));
    window.spawned_only = true;
    window.sync_handoff_filter(choice);
    assert!(window.selected_handoff.is_none());
    window.selected_handoff = Some(1);
    window.confirmed = true;
    window.sync_handoff_filter(choice);
    assert!(window.selected_handoff.is_none());
    window.selected_handoff = Some(0);
    choice.start = 12;
    window.sync_handoff_filter(choice);
    assert!(window.selected_handoff.is_none());
}

use castle_telemetry_studio::analysis::items;
#[derive(Default)]
struct DropFilter {
    first_only: bool,
    query: String,
}
impl DropFilter {
    fn controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut self.first_only, false, crate::gui::i18n::tr("Present in range"));
            ui.radio_value(&mut self.first_only, true, crate::gui::i18n::tr("First seen in range"));
            ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text(crate::gui::i18n::tr("Item, source, scene or UID"))
                    .desired_width(190.),
            );
            if ui.small_button(crate::gui::i18n::tr("Clear")).clicked() {
                self.query.clear()
            }
        });
    }
}
#[derive(Default)]
struct DropView {
    at: Option<(u32,u64,u64)>,
    filter: Option<(bool, String)>,
    report: items::Report,
    shown: Vec<usize>,
    selection: Option<usize>,
}
impl DropView {
    fn prepare(&mut self, index: &items::Drops, ctx: u32, lo: u64, hi: u64,
               vanilla: bool, filter: &DropFilter) {
        let at = (ctx, lo, hi);
        if self.at != Some(at) {
            self.report = index.with_reference(ctx, lo, hi, false, vanilla);
            self.at = Some(at);
            self.filter = None;
        }
        let key = (filter.first_only, filter.query.trim().to_lowercase());
        if self.filter.as_ref() == Some(&key) { return; }
        self.shown = self.report.rows.iter().enumerate().filter_map(|(i,row)| {
            if key.0 && row.first < lo { return None; }
            if !key.1.is_empty() && !format!("{} {} {} {} {} {}", row.name, row.scene,
                row.uid, row.origin, row.selection, row.evidence.callers.join(" "))
                .to_lowercase().contains(&key.1) { return None; }
            Some(i)
        }).collect();
        self.selection = None;
        self.filter = Some(key);
    }
    fn show(&mut self, ui: &mut egui::Ui, ctx: u32, lo: u64, jump: &mut Option<Jump>) {
        let r = &self.report;
        let mut items = BTreeMap::new();
        let mut sources = BTreeMap::new();
        let mut found = Vec::new();
        let mut new = 0;
        for &i in &self.shown {
            let row = &r.rows[i];
            new += usize::from(row.first >= lo);
            *items.entry(&row.name).or_insert(0usize) += 1;
            *sources.entry(row.origin).or_insert(0usize) += 1;
            found.push(row);
        }
        ui.horizontal_wrapped(|ui|{
            ui.strong(format!("{} of {} drops   ·   {new} first seen   ·   {} already present",found.len(),r.rows.len(),found.len()-new));
            if ui.add_enabled(!found.is_empty(),egui::Button::new(crate::gui::i18n::tr("Copy table"))).clicked(){
                use std::fmt::Write;
                let mut table=String::from("Context\tScene\tFirst seen\tLast seen\tIn range from\tIn range to\tUID\tSlot\tItem\tSource\tSelection\tActor UID\tFirst X\tFirst Y\tCalls (nearest first)\n");
                let safe=|s:&str|{let mut text=s.replace(['\t','\r','\n']," ");if text.trim_start().starts_with(['=','+','-','@']){text.insert(0,'\'')}text};
                for d in &found{
                    let _=writeln!(table,"{ctx}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",safe(&d.scene),d.first,d.last,d.from,d.to,d.uid,d.slot,d.name,d.origin,d.selection,d.evidence.actor.map_or(String::new(),|v|v.to_string()),display(d.x),display(d.y),safe(&d.evidence.callers.join(" → ")));
                }
                ui.ctx().copy_text(table);
            }
        });
        if !r.vanilla {
            ui.weak(crate::gui::i18n::tr("Using recorded item numbers and caller names. No vanilla item table applied."));
        }
        if r.incomplete > 0 {
            ui.colored_label(
                Color32::YELLOW,
                format!(
                    "{} ticks have incomplete capture or identity evidence.",
                    r.incomplete
                ),
            );
        }
        ui.weak(format!("One entry per recorded item life. {} HUD copies excluded. First and last observations do not prove a pickup.",r.hud_copies));
        if found.is_empty() {
            ui.label(crate::gui::i18n::tr("No matching item observations."));
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for (source, count) in sources {
                ui.label(format!("{source} × {count}"));
            }
        });
        ui.collapsing(crate::gui::i18n::tr("Totals by item"), |ui| {
            ui.horizontal_wrapped(|ui| {
                for (key, count) in items {
                    ui.monospace(format!("{key} × {count}"));
                }
            });
        });
        ui.weak(crate::gui::i18n::tr("Select a tick to inspect the drop. Source comes from the checkout call chain. Unknown means the log lacks that evidence."));
        ui.separator();
        let focus = ("drop-results", ctx);
        let mut area = egui::ScrollArea::both();
        if let Some(i) = list_focus::moved(ui.ctx(), focus, self.selection, found.len()) {
            self.selection = Some(i);
            area = area.vertical_scroll_offset((i as f32 * (64. + ui.spacing().item_spacing.y) - 100.).max(0.));
            let d = found[i];
            *jump = Some((ctx, d.from, d.slot, d.uid));
        }
        area.id_salt("drop-results")
            .max_height(360.)
            .auto_shrink([false, false])
            .show_rows(ui, 64., found.len(), |ui, range| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                for i in range {
                    let d = found[i];
                    let response = ui.push_id(i, |ui| {
                        ui.horizontal(|ui| {
                            if ui.small_button(d.from.to_string()).clicked() {
                                *jump = Some((ctx, d.from, d.slot, d.uid))
                            }
                            if d.to > d.from && ui.small_button(format!("→ {}", d.to)).clicked() {
                                *jump = Some((ctx, d.to, d.slot, d.uid))
                            }
                            ui.strong(&d.name);
                            ui.label(format!(
                                "{}   #{}   slot {}{}",
                                d.scene, d.uid, d.slot,
                                if d.first < lo { "   already present" } else { "" }
                            ));
                        });
                        let path = d.evidence.callers.join(" → ");
                        let actor = d.evidence.actor.map_or(String::new(), |n| format!(" #{n}"));
                        let desc = format!(
                            "{}{actor}   ·   {}   ·   first XY  {}, {}   {}",
                            d.origin,
                            d.selection,
                            display(d.x),
                            display(d.y),
                            path
                        );
                        ui.label(desc)
                            .on_hover_text(format!(
                                "Observed {}–{}\n{}{}",
                                d.first,
                                d.last,
                                path,
                                if d.evidence.partial {
                                    "\nIncomplete caller chain"
                                } else {
                                    ""
                                }
                            ));
                        ui.separator();
                    }).response;
                    if response.contains_pointer() && ui.input(|i| i.pointer.primary_clicked()) {
                        self.selection = Some(i);
                        list_focus::claim(ui.ctx(), focus);
                        jump.get_or_insert((ctx, d.from, d.slot, d.uid));
                    }
                    if self.selection == Some(i) {
                        ui.painter().rect_stroke(response.rect, 3., ui.visuals().selection.stroke, egui::StrokeKind::Inside);
                    }
                }
            });
    }
}
