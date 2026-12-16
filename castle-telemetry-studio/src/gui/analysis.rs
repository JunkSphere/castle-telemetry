use super::*;
use castle_telemetry_studio::analysis::{Instance, NAME, Report};
fn critical_hits(ui: &mut egui::Ui, report: &Report, model: bool, coherent: bool) {
    if !model {
        ui.label("Recorded crit indicators only. No recognised damage rule and weapon table for this source.");
    } else if !coherent {
        ui.label("Chance test unavailable. Check RNG coherence for this range.");
    } else {
        ui.small("Studio checks the applied weapon at damage dispatch against f_WeaponStats. Appearance alone cannot qualify a roll. See Analysis → Weapon stats for details.");
    }
    ui.label("Counts include melee events at 0 HP.");
    if report.gaps > 0 {
        ui.colored_label(
            Color32::LIGHT_RED,
            format!("{} incomplete samples excluded", report.gaps),
        );
    }
    if report.players.is_empty() {
        ui.label("No player samples in this range.");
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
                let val = if prob < 0.0001 {
                    "< 0.0001".to_owned()
                } else {
                    format!("= {prob:.4}")
                };
                ui.label(format!(
                    "Expected {:.2}   ·   95% range {lo}–{hi}   ·   {test} p {val}",
                    c.expected
                ));
            } else {
                ui.label("No verified rolls. No test performed.");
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
    ui.small("Under the supported rule a zero on the first matched melee roll is a crit. The editable example works with raw recorded fields and does not apply this panel’s reference checks.");
    ui.small("Two-sided test at 5%, assuming independent rolls. The range covers the middle 95% of counts. Repeatedly searching ranges can turn up unusual results by chance.");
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
            Self::Zero => "Damage at 0 HP",
            Self::Carry => NAME,
            Self::Items => "Item drops",
            Self::Rng => "RNG coherence",
        }
    }
}
#[derive(Default)]
pub(super) struct Window {
    kind: Kind,
    reference: castle_telemetry_studio::reference::Select,
    open: bool,
    all: bool,
    confirmed: bool,
    spawned_only: bool,
    start: u64,
    end: u64,
    cache: Option<(u32, u64, u64, Report)>,
    items: DropView,
    gear: equipment::Panel,
    coherent: bool,
    coherence: coherence::Check,
}
fn display(n: Option<f64>) -> String {
    n.map_or_else(
        || "—".to_owned(),
        |x| {
            if x.fract() == 0. {
                format!("{x:.0}")
            } else {
                format!("{x:.2}")
            }
        },
    )
}
fn combat(ui: &mut egui::Ui, r: &Report, zero: bool, direct: bool) {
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
        ui.strong(format!("{:.2} s   ·   30 Hz", r.seconds));
        if ui.button("Copy table").clicked() {
            ui.ctx().copy_text(
                grid.iter()
                    .map(|r| r.join("\t"))
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
        }
    });
    egui::ScrollArea::horizontal().show(ui, |ui| {
        egui::Grid::new("combat-results")
            .striped(true)
            .spacing([15., 7.])
            .show(ui, |ui| {
                for (i, row) in grid.iter().enumerate() {
                    for cell in row {
                        if i == 0 {
                            ui.strong(cell);
                        } else {
                            ui.monospace(cell);
                        }
                    }
                    ui.end_row();
                }
            });
    });
    if r.players.is_empty() {
        ui.label("No usable player readings in this interval.");
    }
    if zero {
        if direct {
            ui.label("At 0 HP uses matched damage numbers for enemies already at zero before the hit. It excludes the finishing hit.");
        } else {
            ui.label("This recording has no pre-hit measurement. The 0 → 0 column is an estimate.");
        }
        ui.weak("0 → 0 ticks counts credited damage when all traced targets were at zero in both adjacent snapshots. Mixed ticks are excluded.");
    } else {
        ui.label("DPS divides enemy HP removed by the full selected time. Finishing hits count up to the HP left. Hits at zero count for nothing.");
        ui.weak("Raw dealt includes excess damage. HP gained and lost are changes in player health between ticks.");
        if r.players.iter().any(|p| p.number_hits > 0) {
            ui.weak("Where post-hit HP was unavailable, Studio capped the recorded damage number at the enemy’s pre-hit HP.");
        }
        if r.players.iter().any(|p| p.unmeasured_hits > 0) {
            ui.colored_label(Color32::LIGHT_YELLOW,"Some calls lacked a confirmed target or damage measurement. See Measurement coverage.");
        }
    }
    ui.collapsing("Measurement coverage", |ui| {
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
        ui.weak("Counter resets, missing actors and custom scripts can reduce coverage.");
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
    fn match_row<'a>(&self, event: &'a Instance, context: u32) -> Option<MatchRow<'a>> {
        if self.confirmed && !event.verified {
            return None;
        }
        let (first, last) = if self.all {
            (event.start, event.end)
        } else {
            event.active_ticks(context, self.start, self.end, self.spawned_only)?
        };
        Some(MatchRow { event, first, last })
    }
}
fn row(ui: &mut egui::Ui, entry: MatchRow<'_>, jump: &mut Option<Jump>) {
    let e = entry.event;
    ui.horizontal(|ui| {
        if e.verified {
            ui.colored_label(Color32::from_rgb(95, 214, 168), "Observed");
        } else {
            ui.colored_label(Color32::from_rgb(251, 195, 105), "Candidate");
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
                .on_hover_text("Go to the first matching tick inside the selection.")
                .clicked()
            {
                *jump = Some((e.context, entry.first, e.slot, e.uid));
            }
        }
        ui.monospace(format!(
            "Death / exit {}   ·   X {:.4}   Y {:.4}   ·   Context {}",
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
        if !self.indices.is_empty() {
            self.activate_analysis(kind);
        }
    }
    fn activate_analysis(&mut self, kind: Kind) {
        let info = self.info.as_ref().unwrap();
        let s = self
            .scenes
            .iter()
            .find(|s| s.start <= self.cursor && self.cursor < s.end);
        let at = |i: usize| info.ticks[self.indices[i]].tick;
        self.analysis = Window {
            kind,
            open: true,
            all: matches!(kind, Kind::Carry | Kind::Rng),
            start: at(s.map_or(0, |s| s.start)),
            end: at(s.map_or(self.indices.len() - 1, |s| s.end - 1)),
            ..Default::default()
        };
    }
    pub(super) fn analysis_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Analysis", |ui| {
            for (title, code) in [("Graphs…", false), ("Custom analysis…", true)] {
                if ui
                    .add_enabled(!self.indices.is_empty(), egui::Button::new(title))
                    .clicked()
                {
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
                if ui
                    .add_enabled(!self.indices.is_empty(), egui::Button::new(kind.title()))
                    .clicked()
                {
                    self.activate_analysis(kind);
                    ui.close();
                }
            }
        });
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
            s.cache = None;
            s.items.at = None;
            s.gear.range = None;
            s.reference = self.mod_choice;
        }
        let baseline = info.references.resolve(self.mod_choice);
        let a = &info.analysis;
        let scene = self
            .scenes
            .iter()
            .find(|v| v.start <= self.cursor && self.cursor < v.end);
        let title = s.kind.title();
        let mut show_code = false;
        let mut rng_jump = None;
        let mut body = |ui: &mut egui::Ui| {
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
            if matches!(s.kind, Kind::Carry | Kind::Rng) {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut s.all, true, "Entire recording");
                    ui.selectable_value(&mut s.all, false, "Tick range");
                    if ui.button("Current scene").clicked()
                        && let Some(v) = scene
                    {
                        s.all = false;
                        (s.start, s.end) = (at(v.start), at(v.end - 1));
                    }
                    if !s.all {
                        ui.weak(format!("Context {ctx}"));
                    }
                });
            }
            if !s.all {
                ui.horizontal_wrapped(|ui| {
                    let current = self
                        .scenes
                        .iter()
                        .find(|v| at(v.start) == s.start && at(v.end - 1) == s.end);
                    egui::ComboBox::from_id_salt("analysis-visit")
                        .selected_text(current.map_or("Custom range", |v| v.name.as_str()))
                        .show_ui(ui, |ui| {
                            for v in &self.scenes {
                                let span = (at(v.start), at(v.end - 1));
                                if ui
                                    .selectable_label(
                                        (s.start, s.end) == span,
                                        format!("{}   {} – {}", v.name, span.0, span.1),
                                    )
                                    .clicked()
                                {
                                    (s.start, s.end) = span;
                                }
                            }
                        });
                    if !matches!(s.kind, Kind::Carry | Kind::Rng)
                        && ui.button("Current scene").clicked()
                        && let Some(v) = scene
                    {
                        (s.start, s.end) = (at(v.start), at(v.end - 1));
                    }
                    if ui.button("Whole context").clicked() {
                        (s.start, s.end) = (at(0), at(self.indices.len() - 1));
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    let range = at(0)..=at(self.indices.len() - 1);
                    ui.label("From");
                    ui.add(egui::DragValue::new(&mut s.start).range(range.clone()));
                    if ui.small_button("Start here").clicked() {
                        s.start = at(self.cursor);
                    }
                    ui.label("To");
                    ui.add(egui::DragValue::new(&mut s.end).range(range));
                    if ui.small_button("End here").clicked() {
                        s.end = at(self.cursor);
                    }
                    ui.weak("Inclusive");
                });
                if s.start > s.end {
                    ui.label("The start must be at or before the end.");
                    return;
                }
                if s.kind == Kind::Carry {
                    ui.horizontal_wrapped(|ui| {
                        ui.radio_value(&mut s.spawned_only, false, "Active in range")
                            .on_hover_text("Include a strafer already affected on the first selected tick.");
                        ui.radio_value(&mut s.spawned_only, true, "Spawned in range")
                            .on_hover_text("Only count a replacement if it first spawned inside the selected ticks.");
                    });
                }
            }
            ui.separator();
            if s.kind == Kind::Gear {
                super::mods::weapon_notice(ui, &info.references);
                let range = if s.all {
                    (ctx, at(0), at(self.indices.len() - 1))
                } else {
                    (ctx, s.start, s.end)
                };
                if a.limited {
                    ui.weak("Some samples are incomplete and have been excluded.");
                }
                if let Some((role, tick, slot, uid)) =
                    s.gear
                        .show(ui, range, at(self.cursor), &a.equipment, baseline)
                {
                    gear_role = Some(role);
                    jump = Some((ctx, tick, slot, uid));
                }
                return;
            }
            if s.kind == Kind::Rng {
                let scope = (!s.all).then_some((ctx, s.start, s.end));
                rng_jump = s.coherence.show(ui, &info.coherence, scope);
                return;
            }
            if ui.small_button("Show / edit code").on_hover_text("Run an editable copy of this preset in the current context. The original stays unchanged.").clicked(){show_code=true;}
            if a.limited {
                ui.colored_label(
                    Color32::YELLOW,
                    "Coverage limit reached. Results may be incomplete.",
                );
            }
            if s.kind == Kind::Items {
                s.items.show(
                    ui,
                    &a.drops,
                    ctx,
                    s.start,
                    s.end,
                    &mut jump,
                    baseline.vanilla(),
                );
                return;
            }
            if s.kind != Kind::Carry {
                if s.cache
                    .as_ref()
                    .is_none_or(|(c, l, h, _)| (*c, *l, *h) != (ctx, s.start, s.end))
                {
                    let rules = baseline.critical();
                    let rng = rules.is_some()
                        && info.coherence.report(Some((ctx, s.start, s.end))).status == "Coherent";
                    s.coherent = rng;
                    s.cache = Some((
                        ctx,
                        s.start,
                        s.end,
                        a.checked_report(ctx, s.start, s.end, rules.filter(|_| rng)),
                    ));
                }
                if s.kind == Kind::Crit {
                    critical_hits(
                        ui,
                        &s.cache.as_ref().unwrap().3,
                        baseline.critical().is_some(),
                        s.coherent,
                    );
                    return;
                }
                combat(
                    ui,
                    &s.cache.as_ref().unwrap().3,
                    s.kind == Kind::Zero,
                    a.combat,
                );
                return;
            }
            let rows: Vec<_> = a
                .instances
                .iter()
                .filter_map(|e| s.match_row(e, ctx))
                .collect();
            let seen = rows.iter().filter(|r| r.event.verified).count();
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!(
                    "{seen} observed   ·   {} candidates",
                    rows.len() - seen
                ));
                if a.role_evidence {
                    ui.checkbox(&mut s.confirmed, "Observed only");
                }
                if ui
                    .add_enabled(!rows.is_empty(), egui::Button::new("Copy table"))
                    .clicked()
                {
                    ui.ctx().copy_text(table(&rows));
                }
            });
            if !a.role_evidence {
                ui.weak("Earlier recording. Movement and slot state match, but an unseen reset between occupants is possible.");
            }
            if rows.is_empty() {
                ui.label(if !s.all && !a.has_roles(ctx) {
                    "No usable role fields in this context."
                } else {
                    "No matching handoffs in the selection."
                });
            }
            ui.collapsing("How matches are checked", |ui| {
                ui.label("A chaser or assist must move in that role, then die with wander active. A new strafer must inherit the direction on the same pooled object. The event continues until wander clears. Each qualifying successor has a separate row.");
                ui.weak("Walk goes to the original movement. Spawn selects the strafer. Last shows the final matching tick. In range jumps to the first selected tick of a partial match. Evidence buttons can jump outside the range. A scene change or recording gap can end observation.");
            });
            egui::ScrollArea::both()
                .id_salt("carry-results")
                .auto_shrink([false, false])
                .max_height(400.)
                .show_rows(ui, 80., rows.len(), |ui, range| {
                    for i in range {
                        ui.push_id(i, |ui| row(ui, rows[i], &mut jump));
                    }
                });
        };
        let window = egui::Window::new(title).open(&mut open);
        let window = if title == Kind::Gear.title() {
            window.default_size([740., 745.]).vscroll(true)
        } else {
            window.default_width(650.)
        };
        super::window_size::fit(ui.ctx(),"analysis", window.min_width(350.).resizable(true)).show(ui.ctx(), |ui| {
            super::window_size::button(ui,"analysis");
            body(ui)
        });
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
            let (lo, hi) = if s.all {
                (at(0), at(self.indices.len() - 1))
            } else {
                (s.start, s.end)
            };
            self.graphs.set(src, true, lo, hi, info, ctx);
            open = false;
        }
        self.analysis.open = open;
        if let Some((context, t, seq)) = rng_jump {
            if context != self.context {
                self.select_context(context)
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
                self.tab = 3;
                self.event_search.clear();
                self.random.focus(context, t, seq);
            }
        }
        if let Some((context, t, slot, uid)) = jump {
            if context != self.context {
                self.select_context(context);
                self.analysis = Window {
                    kind: Kind::Carry,
                    open: true,
                    all: true,
                    start: self.info.as_ref().unwrap().ticks[self.indices[0]].tick,
                    end: self.info.as_ref().unwrap().ticks[*self.indices.last().unwrap()].tick,
                    ..Default::default()
                };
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
                self.tab = 0;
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
                self.sidebar = Sidebar::Inspect;
            }
        }
    }
}

use castle_telemetry_studio::analysis::items;
#[derive(Default)]
struct DropView {
    first_only: bool,
    query: String,
    at: Option<(u32, u64, u64, bool)>,
    report: items::Report,
}
impl DropView {
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        index: &items::Drops,
        ctx: u32,
        lo: u64,
        hi: u64,
        jump: &mut Option<(u32, u64, u64, u64)>,
        vanilla: bool,
    ) {
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut self.first_only, false, "Present in range");
            ui.radio_value(&mut self.first_only, true, "First seen in range");
            ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text("Item, source, scene or UID")
                    .desired_width(190.),
            );
            if ui.small_button("Clear").clicked() {
                self.query.clear()
            }
        });
        let at = (ctx, lo, hi, self.first_only);
        if self.at != Some(at) {
            self.report = index.with_reference(ctx, lo, hi, self.first_only, vanilla);
            self.at = Some(at);
        }
        let r = &self.report;
        let query = self.query.trim().to_lowercase();
        let mut items = BTreeMap::new();
        let mut sources = BTreeMap::new();
        let mut found = Vec::new();
        let mut new = 0;
        for row in &r.rows {
            if !query.is_empty()
                && !format!(
                    "{} {} {} {} {} {}",
                    row.name,
                    row.scene,
                    row.uid,
                    row.origin,
                    row.selection,
                    row.evidence.callers.join(" ")
                )
                .to_lowercase()
                .contains(&query)
            {
                continue;
            }
            new += usize::from(row.first >= lo);
            *items.entry(&row.name).or_insert(0usize) += 1;
            *sources.entry(row.origin).or_insert(0usize) += 1;
            found.push(row);
        }
        ui.horizontal_wrapped(|ui|{
            ui.strong(format!("{} drops   ·   {new} first seen   ·   {} already present",found.len(),found.len()-new));
            if ui.add_enabled(!found.is_empty(),egui::Button::new("Copy table")).clicked(){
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
            ui.weak("Using recorded item numbers and caller names. No vanilla item table applied.");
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
            ui.label("No matching item observations.");
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for (source, count) in sources {
                ui.label(format!("{source} × {count}"));
            }
        });
        ui.collapsing("Totals by item", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (key, count) in items {
                    ui.monospace(format!("{key} × {count}"));
                }
            });
        });
        ui.weak("Select a tick to inspect the drop. Source comes from the checkout call chain. Unknown means the log lacks that evidence.");
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("drop-results")
            .max_height(360.)
            .auto_shrink([false, false])
            .show_rows(ui, 64., found.len(), |ui, range| {
                for i in range {
                    let d = found[i];
                    ui.push_id(i, |ui| {
                        ui.horizontal(|ui| {
                            if ui.small_button(d.from.to_string()).clicked() {
                                *jump = Some((ctx, d.from, d.slot, d.uid))
                            }
                            if d.to > d.from && ui.small_button(format!("→ {}", d.to)).clicked() {
                                *jump = Some((ctx, d.to, d.slot, d.uid))
                            }
                            ui.strong(&d.name);
                            ui.add(
                                egui::Label::new(format!(
                                    "{}   #{}   slot {}{}",
                                    d.scene,
                                    d.uid,
                                    d.slot,
                                    if d.first < lo {
                                        "   already present"
                                    } else {
                                        ""
                                    }
                                ))
                                .truncate(),
                            );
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
                        ui.add(egui::Label::new(desc).truncate())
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
                    });
                }
            });
    }
}
