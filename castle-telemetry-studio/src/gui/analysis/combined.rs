//! A slot belongs to one gameplay session. Combine measured quantities,
//! never player identities, per-player rates or significance tests.
use super::*;
use castle_telemetry_studio::analysis::Player;

#[derive(Default)]
struct Totals {
    seconds: Option<f64>,
    sessions: usize,
    verified_sessions: usize,
    gaps: usize,
    unmatched: u64,
    columns: Vec<(&'static str, String)>,
}

fn totals(reports: &[(&Report, bool)], zero: bool, crit: bool) -> Totals {
    let mut result = Totals::default();
    let mut seconds = 0.;
    let mut known_time = true;
    for &(report, verified) in reports {
        seconds += report.seconds;
        known_time &= report.seconds.is_finite() && report.seconds > 0.;
        result.gaps += report.gaps;
        if !report.players.is_empty() {
            result.sessions += 1;
            result.verified_sessions += usize::from(verified);
        }
    }
    result.seconds = (known_time && seconds.is_finite() && seconds > 0.).then_some(seconds);
    if result.sessions == 0 {
        return result;
    }

    if crit {
        let (mut shown, mut rolls, mut hits, mut at_zero) = (0, 0, 0, 0);
        for &(report, verified) in reports {
            for player in &report.players {
                let c = &player.critical;
                shown += c.shown;
                if verified {
                    rolls += c.rolls;
                    hits += c.crits;
                    at_zero += c.on_zero;
                }
            }
        }
        let checked = |n: usize| {
            if result.verified_sessions == 0 { "—".into() } else { n.to_string() }
        };
        result.columns = vec![
            ("Recorded indicators", shown.to_string()),
            ("Verified rolls", checked(rolls)),
            ("Verified crits", checked(hits)),
            ("Verified crits at 0 HP", checked(at_zero)),
        ];
        return result;
    }

    let players = || reports.iter().flat_map(|(r, _)| r.players.iter());
    result.unmatched = players().map(|p| p.unmeasured_hits).sum();
    // Preserve a measured zero. A missing reading in a different row makes
    // the sum a subtotal, even if that player used the same slot number.
    let measure = |field: fn(&Player) -> Option<f64>, hits: bool| {
        let mut partial = result.sessions != reports.len() || (hits && result.unmatched > 0);
        let mut sum: Option<f64> = None;
        for p in players() {
            if let Some(n) = field(p).filter(|x| x.is_finite()) {
                *sum.get_or_insert(0.) += n;
            } else {
                partial = true;
            }
        }
        (sum.filter(|n| n.is_finite()), partial)
    };
    let show = |(value, partial): (Option<f64>, bool)| {
        let mut text = display(value);
        if partial && value.is_some() {
            text.push('*');
        }
        text
    };
    let raw = show(measure(|p| p.dealt, false));
    result.columns = if zero {
        vec![
            ("At 0 HP", show(measure(|p| p.zero, true))),
            ("0 → 0 ticks", show(measure(|p| p.bracket, false))),
            ("Raw dealt", raw),
        ]
    } else {
        let effective = measure(|p| p.effective, true);
        let dps = effective.0.zip(result.seconds)
            .filter(|_| !effective.1)
            .map(|(hp, duration)| hp / duration)
            .filter(|d| d.is_finite());
        vec![
            ("Raw dealt", raw),
            ("HP removed", show(effective)),
            ("DPS", display(dps)),
            ("Received", show(measure(|p| p.received, false))),
            ("HP gained", show(measure(|p| p.gain, false))),
            ("HP lost", show(measure(|p| p.loss, false))),
            ("Heal calls", show(measure(|p| p.heals, false))),
        ]
    };
    result
}

pub(super) fn combat_totals(
    ui: &mut egui::Ui,
    reports: &[(&Report, bool)],
    zero: bool,
    crit: bool,
) {
    if reports.len() < 2 {
        return;
    }
    let t = totals(reports, zero, crit);
    ui.horizontal_wrapped(|ui| {
        ui.strong(format!("All players  ·  {} s", display(t.seconds)));
        if !t.columns.is_empty() && ui.button(crate::gui::i18n::tr("Copy totals")).clicked() {
            let mut headers = vec!["Sessions", "With player samples", "Seconds", "Incomplete samples"];
            let mut values = vec![reports.len().to_string(), t.sessions.to_string(), display(t.seconds), t.gaps.to_string()];
            if crit {
                headers.push("Sessions checked");
                values.push(t.verified_sessions.to_string());
            } else {
                headers.push("Unmatched calls");
                values.push(t.unmatched.to_string());
            }
            for (label, text) in &t.columns {
                headers.push(*label);
                values.push(text.clone());
            }
            ui.ctx().copy_text(format!("{}\n{}", headers.join("\t"), values.join("\t")));
        }
    });
    if t.sessions == 0 {
        ui.label(crate::gui::i18n::tr("No usable player readings in these sessions."));
        return;
    }
    egui::ScrollArea::horizontal().id_salt("all-combat-totals").show(ui, |ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        egui::Grid::new("all-combat-values").spacing([15., 5.]).show(ui, |ui| {
            for (label, _) in &t.columns { ui.strong(crate::gui::i18n::tr(label)); }
            ui.end_row();
            for (_, value) in &t.columns { ui.monospace(value); }
            ui.end_row();
        });
    });
    if crit {
        ui.weak(format!(
            "Indicators include every session with samples. Verified counts cover {} of {} sessions with matching rules and coherent RNG. Chance tests are shown separately per player and session.",
            t.verified_sessions, reports.len()
        ));
    } else if !zero {
        ui.weak(crate::gui::i18n::tr("DPS uses all players’ HP removed and counts each session’s duration once. A dash means the measurement is unavailable."));
    }
    if t.columns.iter().any(|(_, text)| text.ends_with('*')) {
        ui.weak(crate::gui::i18n::tr("* Measured subtotal. Some player readings or hit measurements are unavailable."));
    }
    if t.sessions < reports.len() || t.gaps > 0 || t.unmatched > 0 {
        let mut notes = vec!["Partial coverage".to_owned()];
        if t.sessions < reports.len() {
            notes.push(format!("{} sessions without player samples", reports.len() - t.sessions));
        }
        if t.gaps > 0 { notes.push(format!("{} incomplete samples", t.gaps)); }
        if t.unmatched > 0 { notes.push(format!("{} unmatched calls", t.unmatched)); }
        ui.colored_label(ui.visuals().warn_fg_color, notes.join("  ·  "));
    }
    ui.separator();
}

pub(super) fn copy_critical(report: &Report, ctx: u32, verified: bool) -> String {
    const HEADERS: [&str; 20] = [
        "Context", "Start tick", "End tick", "Player", "Recorded indicators",
        "Rules and RNG verified", "Verified rolls", "Verified crits", "Verified crits at 0 HP",
        "Expected crits", "95% low", "95% high", "Two-sided p-value", "Chance groups",
        "Snapshot rolls", "Unverified calls", "Weapon conflicts", "First conflict tick",
        "Unknown weapon", "Incomplete samples",
    ];
    let mut text = HEADERS.join("\t");
    for p in &report.players {
        let c = &p.critical;
        let mut row = vec![
            ctx.to_string(), report.start.to_string(), report.end.to_string(),
            format!("P{}", p.slot), c.shown.to_string(), verified.to_string(),
        ];
        if verified {
            let tested = c.rolls > 0;
            let interval = c.interval.filter(|_| tested);
            row.extend([
                c.rolls.to_string(), c.crits.to_string(), c.on_zero.to_string(),
                (tested && c.expected.is_finite()).then(|| c.expected.to_string()).unwrap_or_default(),
                interval.map(|v| v[0].to_string()).unwrap_or_default(),
                interval.map(|v| v[1].to_string()).unwrap_or_default(),
                c.p_value.filter(|p| tested && (0.0..=1.0).contains(p))
                    .map(|v| v.to_string()).unwrap_or_default(),
                c.chances.iter().map(|(bound, n)| format!("{n} × 1 in {bound}")).collect::<Vec<_>>().join(", "),
                c.snapshots.to_string(), c.unverified.to_string(), c.conflicts.to_string(),
                c.first_conflict.map(|t| t.to_string()).unwrap_or_default(), c.unknown_weapon.to_string(),
            ]);
        } else {
            row.resize(HEADERS.len() - 1, String::new());
        }
        row.push(report.gaps.to_string());
        text.push('\n');
        text.push_str(&row.join("\t"));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(seconds: f64, players: Vec<Player>) -> Report {
        Report { start: 100, end: 129, seconds, players, ..Default::default() }
    }

    fn player(slot: usize, effective: Option<f64>) -> Player {
        Player { slot, samples: 2, effective, dps: Some(999.), ..Default::default() }
    }

    fn value<'a>(summary: &'a Totals, name: &str) -> &'a str {
        &summary.columns.iter().find(|(label, _)| *label == name).unwrap().1
    }

    #[test]
    fn combined_dps_counts_multiplayer_time_once_and_keeps_zero_measures_separate() {
        let mut p = player(1, Some(20.));
        p.zero = Some(5.);
        p.bracket = Some(8.);
        let mut ally = player(2, Some(40.));
        ally.zero = Some(0.);
        ally.bracket = Some(2.);
        let mut next = player(1, Some(30.));
        next.zero = Some(1.);
        next.bracket = Some(0.);
        let first = report(2., vec![p, ally]);
        let second = report(4., vec![next]);
        let reports = [(&first, false), (&second, false)];
        let combat = totals(&reports, false, false);
        assert_eq!(combat.seconds, Some(6.));
        assert_eq!(value(&combat, "HP removed"), "90");
        assert_eq!(value(&combat, "DPS"), "15");
        assert_eq!(value(&combat, "Received"), "—");
        let zero = totals(&reports, true, false);
        assert_eq!(value(&zero, "At 0 HP"), "6");
        assert_eq!(value(&zero, "0 → 0 ticks"), "10");
    }

    #[test]
    fn missing_readings_are_subtotals_and_never_create_a_rate() {
        let first = report(1., vec![player(1, Some(0.))]);
        let mut second = report(1., vec![player(1, None)]);
        let combine = |b: &Report| totals(&[(&first, false), (b, false)], false, false);
        assert_eq!(value(&combine(&second), "HP removed"), "0*");
        assert_eq!(value(&combine(&second), "DPS"), "—");
        second.players[0].effective = Some(24.);
        second.players[0].unmeasured_hits = 1;
        assert_eq!(value(&combine(&second), "HP removed"), "24*");
        assert_eq!(value(&combine(&second), "DPS"), "—");
        second.players[0].unmeasured_hits = 0;
        second.seconds = 0.;
        assert_eq!(value(&combine(&second), "DPS"), "—");
        assert_eq!(value(&combine(&report(1., vec![])), "DPS"), "—");
    }

    #[test]
    fn combined_crits_keep_recorded_and_verified_counts_distinct() {
        let mut p = player(1, None);
        p.critical.shown = 3;
        p.critical.rolls = 20;
        p.critical.crits = 2;
        p.critical.on_zero = 1;
        p.critical.chances.insert(10, 20);
        p.critical.expected = 2.;
        p.critical.interval = Some([0, 5]);
        p.critical.p_value = Some(0.123456789);
        let first = report(1., vec![p]);
        let mut unchecked = player(1, None);
        unchecked.critical.shown = 7;
        unchecked.critical.crits = 7;
        unchecked.critical.rolls = 100;
        let second = report(2., vec![unchecked]);
        let t = totals(&[(&first, true), (&second, false)], false, true);
        assert_eq!(t.verified_sessions, 1);
        assert_eq!(value(&t, "Recorded indicators"), "10");
        assert_eq!(value(&t, "Verified rolls"), "20");
        assert_eq!(value(&t, "Verified crits"), "2");
        assert_eq!(value(&t, "Verified crits at 0 HP"), "1");
        assert!(!t.columns.iter().any(|(label, _)| label.contains("p-value")));
        let checked = copy_critical(&first, 10, true);
        let row: Vec<_> = checked.lines().nth(1).unwrap().split('\t').collect();
        assert_eq!(row.len(), checked.lines().next().unwrap().split('\t').count());
        assert_eq!(&row[..9], &["10", "100", "129", "P1", "3", "true", "20", "2", "1"]);
        assert_eq!(row[12], "0.123456789");
        let unchecked = copy_critical(&second, 12, false);
        let row: Vec<_> = unchecked.lines().nth(1).unwrap().split('\t').collect();
        assert_eq!(row.len(), 20);
        assert_eq!(row[4], "7");
        assert!(row[6..19].iter().all(|v| v.is_empty()));
        let no_rolls = copy_critical(&report(1., vec![player(1, None)]), 14, true);
        let row: Vec<_> = no_rolls.lines().nth(1).unwrap().split('\t').collect();
        assert_eq!(row[6], "0");
        assert!(row[9..13].iter().all(|v| v.is_empty()));
    }
}
