//! Only test a roll linked to the corresponding damage call. A critical
//! displayed on screen is supporting evidence, never another trial.
use super::{Hit, Score, num};
use crate::rng::Record;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default)]
pub(super) struct Index(
    BTreeMap<(u32, u64, u64), Candidate>,
    // Nonpositive or malformed bounds are not trials. Retain them for the
    // case where an applied weapon should have supplied a positive bound.
    BTreeMap<(u32, u64, usize, u32), usize>,
);
#[derive(Clone, Debug)]
struct Candidate {
    weapon: Option<u32>,
    slot: usize,
    bound: Option<u32>,
    shown: Option<bool>,
    first: bool,
    outcome: Option<bool>,
    snapshot: bool,
    zero: bool,
}
#[derive(Default, Debug, Serialize)]
pub struct Summary {
    pub rolls: usize,
    pub crits: usize,
    pub shown: usize,
    pub on_zero: usize,
    pub unverified: usize,
    pub missing_reference: usize,
    pub conflicts: usize,
    pub unknown_weapon: usize,
    pub first_conflict: Option<u64>,
    pub snapshots: usize,
    pub chances: BTreeMap<u32, usize>,
    pub expected: f64,
    pub interval: Option<[usize; 2]>,
    pub p_value: Option<f64>,
}

pub(super) fn denominator(x: f64) -> Option<u32> {
    (x >= 1. && x <= f64::from(i32::MAX) && x.fract() == 0.).then_some(x as u32)
}
pub(super) fn melee(v: &Value) -> bool {
    let Some(args) = v["args"].as_array() else {
        return false;
    };
    match args.get(2) {
        None => v["argc"].as_u64().is_some_and(|n| n <= 2),
        Some(a) => a["type"] == 2147483648u64 || num(a).is_some_and(|n| n <= 0.),
    }
}
impl Index {
    pub(super) fn add(&mut self, key: (u32, u64, u64), slot: usize, s: &Score, h: &Hit) {
        if !h.melee || h.ambiguous || key.2 == 0 {
            return;
        }
        // A missing call argument may use the player's sampled bound only
        // if no equipment switch separates that sample from this hit.
        let snapshot = h.bound.is_none() && s.uid == h.source && s.applied_at_sample == h.weapon;
        let bound = if snapshot {
            s.critical
        } else {
            h.bound.and_then(denominator)
        };
        if bound.is_none()
            && h.bound.is_some()
            && h.shown_crit != Some(true)
            && h.source == s.uid
            && s.uid != 0
            && let Some(weapon) = h.weapon
        {
            *self.1.entry((key.0, key.1, slot, weapon)).or_default() += 1;
        }
        if bound.is_some() || h.shown_crit == Some(true) {
            self.0.insert(
                key,
                Candidate {
                    weapon: if h.source == s.uid && s.uid != 0 {
                        h.weapon
                    } else {
                        None
                    },
                    slot,
                    bound,
                    shown: h.shown_crit,
                    first: false,
                    outcome: None,
                    snapshot,
                    zero: h.hp == Some(0.),
                },
            );
        }
    }
    fn observe(&mut self, r: &Record) {
        if r.kind != 5 {
            return;
        }
        let parent = u64::from(r.d[16]) | u64::from(r.d[17]) << 32;
        if parent == 0 {
            return;
        }
        let Some(hit) = self.0.get_mut(&(r.context, r.tick, parent)) else {
            return;
        };
        if hit.first {
            return;
        }
        // Vanilla rolls for weapon magic *after* crit, sometimes with an
        // identical bound. Never search ahead for a more convenient roll.
        hit.first = true;
        if r.flags & 33 != 33 || hit.bound != Some(r.d[7]) {
            return;
        }
        let result = match r.d[5] {
            4 => r.d[6],
            16 => {
                let f = f32::from_bits(r.d[6]);
                if !f.is_finite() || f.fract() != 0. || f < 0. {
                    return;
                }
                f as u32
            }
            _ => return,
        };
        let crit = result == 0;
        if result < r.d[7] && hit.shown.is_none_or(|seen| crit == seen) {
            hit.outcome = Some(crit);
        }
    }
    pub(super) fn visit(
        &self,
        ctx: u32,
        lo: u64,
        hi: u64,
        mut visit: impl FnMut(super::script::Input<'_>) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        for (&(_, tick, call), h) in self.0.range((ctx, lo, 0)..=(ctx, hi, u64::MAX)) {
            visit(super::script::Input {
                tick,
                slot: h.slot as u64,
                uid: 0,
                reset: false,
                note: "",
                read: &|k| match k {
                    "weapon" => h.weapon.map(f64::from),
                    "critical" => h.outcome.map(|v| v as u8 as f64),
                    "bound" => h.bound.map(f64::from),
                    "shown" => h.shown.map(|v| v as u8 as f64),
                    "zero_hp" => Some(h.zero as u8 as f64),
                    "snapshot" => Some(h.snapshot as u8 as f64),
                    "call_id" => Some(call as f64),
                    _ => None,
                },
            })?;
        }
        Ok(())
    }
    #[cfg(test)]
    pub(super) fn report(&self, ctx: u32, start: u64, end: u64, slot: usize) -> Summary {
        self.filtered(ctx, start, end, slot, None)
    }
    pub(super) fn filtered(
        &self,
        ctx: u32,
        start: u64,
        end: u64,
        slot: usize,
        check: Option<Option<&BTreeMap<u32, u32>>>,
    ) -> Summary {
        let (mut missing_reference, mut conflicts, mut unknown_weapon, mut first_conflict) =
            (0, 0, 0, None);

        if start <= end
            && let Some(Some(table)) = check
        {
            for (&(_, t, player, id), &n) in self
                .1
                .range((ctx, start, 0, 0)..=(ctx, end, usize::MAX, u32::MAX))
            {
                if player == slot && table.get(&id).is_some_and(|b| *b > 0) {
                    first_conflict.get_or_insert(t);
                    conflicts += n;
                }
            }
        }
        let program = &*super::script::CRITICAL;
        let mut run = program.start();
        let _ = self.visit(ctx, start, end, |row| {
            if row.slot == slot as u64 {
                let mut allowed = true;
                if let Some(table) = check {
                    let reference =
                        table.and_then(|v| (row.read)("weapon").and_then(|n| v.get(&(n as u32))));
                    if let Some(n) = reference {
                        if *n == 0 || Some(*n as f64) != (row.read)("bound") {
                            conflicts += 1;
                            first_conflict =
                                Some(first_conflict.map_or(row.tick, |t| t.min(row.tick)));
                            allowed = false;
                        }
                    } else {
                        if table.is_some() {
                            unknown_weapon += 1;
                        } else {
                            missing_reference += 1;
                        }
                        allowed = false;
                    }
                }
                program.eval(&mut run, false, |key| {
                    if !allowed && key == "critical" {
                        None
                    } else {
                        (row.read)(key)
                    }
                });
            }
            Ok(())
        });
        let metric = |name| program.value(&run, name).unwrap_or_default() as usize;
        let mut r = Summary {
            missing_reference,
            conflicts,
            unknown_weapon,
            first_conflict,
            shown: metric("displayed"),
            on_zero: metric("on_zero"),
            unverified: metric("unverified"),
            snapshots: metric("snapshots"),
            ..run.trial
        };
        r.finish();
        r
    }
}
impl super::Index {
    pub(crate) fn observe_roll(&mut self, r: &Record) {
        self.rolls.observe(r)
    }
}

// Starting at the mode avoids underflow of (1-p)^n on long sessions.
// Compute both tails by adjacent probability ratios, then normalise.
fn pmf(n: usize, bound: u32) -> Vec<f64> {
    let m = (n + 1).checked_div(bound as usize).unwrap().min(n);
    let mut v = vec![0.; n + 1];
    v[m] = 1.;
    let odds = f64::from(bound - 1);
    if bound != 1 {
        for k in (1..=m).rev() {
            v[k - 1] = v[k] * ((k as f64 * odds) / (n - k + 1) as f64);
        }
        for k in m..n {
            v[k + 1] = v[k] * ((n - k) as f64 / ((k + 1) as f64 * odds));
        }
    }
    let z = v.iter().sum::<f64>();
    for x in &mut v {
        *x /= z;
    }
    v
}
fn distribution(groups: &BTreeMap<u32, usize>) -> Vec<f64> {
    let mut out = vec![1.];
    for (&bound, &n) in groups {
        let v = pmf(n, bound);
        if out.len() == 1 {
            out = v;
            continue;
        }
        let mut temp = vec![0.; out.len() + n];
        let lo = v.iter().position(|x| *x > 0.).unwrap();
        let hi = v.iter().rposition(|x| *x > 0.).unwrap();
        for (i, x) in out.iter().enumerate().filter(|(_, x)| **x > 0.) {
            for (elem, p) in temp[i + lo..=i + hi].iter_mut().zip(&v[lo..=hi]) {
                *elem += x * p;
            }
        }
        out = temp;
    }
    out
}
impl Summary {
    pub(super) fn finish(&mut self) {
        if self.rolls == 0 {
            return;
        }
        self.expected = self
            .chances
            .iter()
            .map(|(&b, &n)| n as f64 / f64::from(b))
            .sum();
        let dist = distribution(&self.chances);
        let quantile = |p: f64| {
            let mut sum = 0.;
            dist.iter()
                .position(|&q| {
                    sum += q;
                    sum >= p
                })
                .unwrap_or(self.rolls)
        };
        self.interval = Some([quantile(0.025), quantile(0.975)]);
        // Two-sided probability ordering, including equally probable counts.
        let limit = dist[self.crits] * (1. + 1e-10);
        self.p_value = Some(
            dist.iter()
                .copied()
                .filter(|q| *q <= limit)
                .sum::<f64>()
                .min(1.),
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_session() {
        let mut r = Summary {
            chances: BTreeMap::from([(50, 487)]),
            crits: 7,
            rolls: 487,
            ..Default::default()
        };
        r.finish();
        assert_eq!(r.interval, Some([4, 16]));
        assert!((r.expected - 9.74).abs() < 1e-10);
        assert!((r.p_value.unwrap() - 0.5145249191298109).abs() < 1e-10);
    }
    #[test]
    fn mixed_and_long() {
        let p = distribution(&BTreeMap::from([(1, 1), (2, 1), (4, 1)]));
        for (q, x) in p.iter().zip([0., 0.375, 0.5, 0.125]) {
            assert!((q - x).abs() < 1e-12);
        }
        assert!((pmf(500000, 12).iter().sum::<f64>() - 1.).abs() < 1e-10);
        assert_eq!(Summary::default().p_value, None);
    }
    #[test]
    fn reference_rejects_a_consistent_but_false_hidden_chance() {
        let mut map = Index::default();
        map.0.insert(
            (1, 7, 1),
            Candidate {
                weapon: Some(25),
                slot: 1,
                bound: Some(2),
                shown: Some(true),
                first: true,
                outcome: Some(true),
                snapshot: false,
                zero: false,
            },
        );
        let check = |bound| map.filtered(1, 1, 9, 1, Some(Some(&BTreeMap::from([(25, bound)]))));
        assert_eq!(check(2).rolls, 1);
        let wrong = check(100);
        assert_eq!(
            (
                wrong.rolls,
                wrong.conflicts,
                wrong.first_conflict,
                wrong.shown
            ),
            (0, 1, Some(7), 1)
        );
        assert!(wrong.p_value.is_none());
        assert_eq!(map.filtered(1, 1, 9, 1, Some(None)).rolls, 0);
    }
    #[test]
    fn later_equipment_cannot_supply_a_missing_bound() {
        let mut i = Index::default();
        let s = Score {
            uid: 9,
            applied_at_sample: Some(99),
            critical: Some(100),
            ..Default::default()
        };
        i.add(
            (2, 10, 1),
            1,
            &s,
            &Hit {
                source: 9,
                weapon: Some(25),
                melee: true,
                ..Default::default()
            },
        );
        assert!(i.0.is_empty());
    }
    #[test]
    fn zero_report_cannot_hide_positive_rule() {
        let mut i = Index::default();
        let s = Score {
            uid: 9,
            ..Default::default()
        };
        i.add(
            (2, 10, 1),
            1,
            &s,
            &Hit {
                source: 9,
                weapon: Some(25),
                melee: true,
                bound: Some(0.),
                ..Default::default()
            },
        );
        let check = |n| i.filtered(2, 10, 10, 1, Some(Some(&BTreeMap::from([(25, n)]))));
        assert_eq!(check(0).conflicts, 0);
        assert_eq!(check(100).conflicts, 1);
        assert_eq!(check(100).rolls, 0);
    }
    #[test]
    fn linked_first_draw_only() {
        let mut i = Index::default();
        let s = Score {
            uid: 1,
            critical: Some(2),
            ..Default::default()
        };
        let h = Hit {
            source: 1,
            melee: true,
            hp: Some(0.),
            bound: Some(4.),
            ..Default::default()
        };
        let mut r = Record::parse(&[0; 128]).unwrap();
        r.kind = 5;
        r.flags = 57;
        r.context = 3;
        r.tick = 100;
        r.d[5] = 4;
        r.d[7] = 4;
        for id in 1..=3 {
            i.add((3, 100, id), 1, &s, &h);
            r.d[16] = id as u32;
            r.d[6] = u32::from(id != 2);
            r.d[7] = if id == 3 { 7 } else { 4 };
            i.observe(&r);
            r.d[7] = 4;
            r.d[6] = 0;
            i.observe(&r);
        }
        let v = i.report(3, 100, 100, 1);
        assert_eq!((v.crits, v.rolls, v.unverified, v.on_zero), (1, 2, 1, 1));
        assert_eq!(i.report(3, 101, 101, 1).rolls, 0);
    }
}
