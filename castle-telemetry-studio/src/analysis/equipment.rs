//! Per-life observations of f_WeaponStats. Never use a sprite frame, the
//! appearance property, or a later tick-end assignment as evidence for a hit.
use super::{Pool, id, pool};
use crate::{
    artwork::rules::{FIELDS, Stats, level::Write},
    reference::Baseline,
    slots::{Role, Slot},
};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    #[default]
    Missing,
    Call,
    Activation,
    Trace,
    Selection,
    Conflict,
}
impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::Missing => "No assignment",
            Self::Call => "f_WeaponStats",
            Self::Activation => "Activation call",
            Self::Trace => "Recorder trace",
            Self::Selection => "Selection baseline",
            Self::Conflict => "Conflicting evidence",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Assignment {
    pub applied: Option<u32>,
    pub assigned_at: Option<u64>,
    pub source: Source,
}
fn number(x: f64) -> Option<u32> {
    (x >= 0. && x <= i32::MAX as f64 && x.fract() == 0.).then_some(x as u32)
}
impl Assignment {
    fn conflict() -> Self {
        Self {
            source: Source::Conflict,
            ..Default::default()
        }
    }
    fn recorded(self, v: &Value, tick: u64, hit: bool) -> Self {
        let (a, b) = if hit {
            ("attacker_stats_id", "attacker_stats_tick")
        } else {
            ("weapon_stats_id", "weapon_stats_tick")
        };
        if v.get(a).is_none() && v.get(b).is_none() {
            return self;
        }
        let (Some(n), Some(at)) = (v[a].as_f64().and_then(number), v[b].as_u64()) else {
            return Self::conflict();
        };
        if at == 0 || at > tick {
            return Self::conflict();
        }
        if self.assigned_at.is_some_and(|t| t >= at) {
            return if self.applied == Some(n) && self.assigned_at == Some(at) {
                self
            } else {
                Self::conflict()
            };
        }
        // If an earlier conflict has no date, only a fresh call may clear it.
        if self.source == Source::Conflict {
            return self;
        }
        Self {
            applied: Some(n),
            assigned_at: Some(at),
            source: Source::Trace,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Observation {
    pub role: Role,
    pub slot: u64,
    pub uid: u64,
    pub display: Option<u32>,
    pub last_draw_frame: Option<u32>,
    #[serde(flatten)]
    pub assignment: Assignment,
    pub observed: [Option<f64>; 8],
}
#[derive(Debug, Clone, Serialize)]
pub struct Span {
    pub scene: String,
    pub start: u64,
    pub end: u64,
    #[serde(flatten)]
    pub sample: Observation,
}
#[derive(Default, Clone, Debug)]
pub struct Equipment(BTreeMap<(u32, u64), Vec<Span>>);
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Matched,
    Different,
    Partial,
    Unassigned,
    NoRule,
    Conflict,
}
impl Verdict {
    pub fn label(self) -> &'static str {
        match self {
            Self::Matched => "Match",
            Self::Different => "Stat difference",
            Self::Partial => "Partial data",
            Self::Unassigned => "No applied ID",
            Self::NoRule => "No rule",
            Self::Conflict => "ID conflict",
        }
    }
}
#[derive(Debug, Clone, Serialize)]
pub struct Row {
    #[serde(flatten)]
    pub span: Span,
    pub verdict: Verdict,
    pub display_differs: bool,
    pub expected: Option<Stats>,
    pub differences: Vec<&'static str>,
    pub script_matches: Vec<Write>,
}
impl Span {
    pub fn compare(&self, model: Baseline<'_>) -> Row {
        let s = &self.sample;
        let applied = s.assignment.applied;
        let expected = applied.and_then(|id| model.stats()?.get(&id).copied());
        let mut differences = vec![];
        let verdict = if let Some(stats) = expected {
            let mut n = 0;
            for (i, (a, b)) in stats.into_iter().zip(s.observed).enumerate() {
                if let (Some(a), Some(b)) = (a, b) {
                    n += 1;
                    if f64::from(a) != b {
                        differences.push(FIELDS[i]);
                    }
                }
            }
            if !differences.is_empty() {
                Verdict::Different
            } else if n == FIELDS.len() {
                Verdict::Matched
            } else {
                Verdict::Partial
            }
        } else if s.assignment.source == Source::Conflict {
            Verdict::Conflict
        } else if applied.is_none() {
            Verdict::Unassigned
        } else {
            Verdict::NoRule
        };
        let display_differs = matches!((s.display,applied),(Some(a),Some(b)) if a!=b);
        let script_matches = if display_differs || !differences.is_empty() {
            model
                .level_writes(&self.scene)
                .iter()
                .filter(|w| {
                    if w.field == "weapon" {
                        return display_differs && s.display == u32::try_from(w.value).ok();
                    }
                    differences.contains(&w.field.as_str())
                        && FIELDS
                            .iter()
                            .position(|k| *k == w.field)
                            .is_some_and(|i| s.observed[i] == Some(f64::from(w.value)))
                })
                .cloned()
                .collect()
        } else {
            vec![]
        };
        Row {
            script_matches,
            span: self.clone(),
            verdict,
            display_differs,
            expected,
            differences,
        }
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub fields: [&'static str; 8],
    pub actors: usize,
    pub matched: usize,
    pub different: usize,
    pub incomplete: usize,
    pub id_conflicts: usize,
    pub display_differences: usize,
    pub rows: Vec<Row>,
}
impl Equipment {
    fn append(&mut self, ctx: u32, tick: u64, scene: &str, sample: Observation) {
        let v = self.0.entry((ctx, sample.uid)).or_default();
        if let Some(last) = v.last_mut()
            && last.end.checked_add(1) == Some(tick)
            && last.scene == scene
            && last.sample == sample
        {
            last.end = tick;
        } else {
            v.push(Span {
                scene: scene.into(),
                start: tick,
                end: tick,
                sample,
            })
        }
    }
    pub fn at(&self, ctx: u32, tick: u64, uid: u64) -> Option<&Span> {
        let v = self.0.get(&(ctx, uid))?;
        v.get(v.partition_point(|s| s.end < tick))
            .filter(|s| s.start <= tick)
    }
    // Preserve a prior argument when cutting a derived recording. The
    // header carries evidence only, never synthetic calls or RNG events.
    pub(crate) fn baseline(&self, ctx: u32, first: u64) -> Vec<Value> {
        let mut result = vec![];
        for (&(_, uid), _) in self.0.range((ctx, 0)..=(ctx, u64::MAX)) {
            let Some(span) = self.at(ctx, first, uid) else {
                continue;
            };
            let prior = first
                .checked_sub(1)
                .and_then(|t| self.at(ctx, t, uid))
                .filter(|s| {
                    s.scene == span.scene
                        && s.sample.role == span.sample.role
                        && s.sample.slot == span.sample.slot
                });
            let mut a = prior.map(|s| s.sample.assignment).unwrap_or_default();
            if a.applied.is_none()
                && matches!(
                    span.sample.assignment.source,
                    Source::Activation | Source::Selection | Source::Trace
                )
            {
                a = span.sample.assignment;
            }
            if let (Some(n), Some(t)) = (a.applied, a.assigned_at)
                && t <= first
            {
                result.push(serde_json::json!({"uid":uid,"id":n,"tick":t}));
            }
        }
        result
    }
    pub fn report(&self, ctx: u32, lo: u64, hi: u64, model: Baseline<'_>) -> Report {
        let mut r = Report {
            fields: FIELDS,
            actors: 0,
            matched: 0,
            different: 0,
            incomplete: 0,
            id_conflicts: 0,
            display_differences: 0,
            rows: vec![],
        };
        if lo > hi {
            return r;
        }
        for (_, spans) in self.0.range((ctx, 0)..=(ctx, u64::MAX)) {
            let first = spans.partition_point(|s| s.end < lo);
            let mut counted = false;
            for s in spans[first..].iter().take_while(|s| s.start <= hi) {
                if !counted {
                    r.actors += 1;
                    counted = true;
                }
                let mut row = s.compare(model);
                row.span.start = lo.max(s.start);
                row.span.end = hi.min(s.end);
                match row.verdict {
                    Verdict::Matched => r.matched += 1,
                    Verdict::Different => r.different += 1,
                    Verdict::Conflict => r.id_conflicts += 1,
                    _ => r.incomplete += 1,
                }
                r.display_differences += row.display_differs as usize;
                r.rows.push(row);
            }
        }
        r.rows.sort_unstable_by_key(|r| {
            let s = &r.span.sample;
            (r.span.start, s.role, s.slot, s.uid)
        });
        r
    }
}

#[derive(Clone, Copy)]
struct Seen {
    slot: Slot,
    key: Option<Pool>,
    active: Option<bool>,
    assignment: Assignment,
}
#[derive(Default)]
pub(super) struct Scan {
    scene: String,
    seeds: BTreeMap<u64, Assignment>,
    first: Option<u64>,
    prev: BTreeMap<u64, Seen>,
    calls: BTreeMap<u64, (Option<Pool>, Assignment)>,
    current: BTreeMap<u64, Option<(Seen, Option<Observation>)>>,
}
impl Scan {
    pub(super) fn seed(&mut self, v: &Value) {
        self.first = v["first"].as_u64();
        let Some(first) = self.first else { return };
        if let Some(seeds) = v["equipment"].as_array() {
            for row in seeds {
                let uid = id(&row["uid"]);
                let Some(t) = row["tick"].as_u64().filter(|&x| x <= first) else {
                    continue;
                };
                let Some(n) = row["id"].as_f64().and_then(number) else {
                    continue;
                };
                if uid != 0 {
                    self.seeds
                        .entry(uid)
                        .and_modify(|a| *a = Assignment::conflict())
                        .or_insert(Assignment {
                            applied: Some(n),
                            assigned_at: Some(t),
                            source: Source::Selection,
                        });
                }
            }
        }
    }
    pub(super) fn call(&mut self, v: &Value, tick: u64) {
        let a = &v["args"][0];
        let b = &v["args"][1];
        let uid = id(&a["uid"]);
        if uid == 0 {
            return;
        }
        let valid = |x: &Value| x.get("status").is_none_or(|s| s == "ok");
        let n = if valid(a) && valid(b) && id(&v["flags"]) & 1 == 0 {
            b["value"].as_f64().and_then(number)
        } else {
            None
        };
        let src = if n.is_some() {
            Source::Call
        } else {
            Source::Conflict
        };
        self.calls.insert(
            uid,
            (
                pool(a),
                Assignment {
                    applied: n,
                    assigned_at: Some(tick),
                    source: src,
                },
            ),
        );
    }
    pub(super) fn damage(&self, v: &Value, tick: u64, adjacent: bool) -> Option<u32> {
        let uid = id(&v["attacker_uid"]);
        if uid == 0 {
            return None;
        }
        let prior = if self.first == Some(tick) {
            self.seeds
                .get(&uid)
                .copied()
                .filter(|a| a.assigned_at.is_some_and(|at| at < tick))
        } else if adjacent {
            self.prev.get(&uid).map(|s| s.assignment)
        } else {
            None
        };
        let known = self
            .calls
            .get(&uid)
            .map(|c| c.1)
            .or(prior)
            .unwrap_or_default();
        known.recorded(v, tick, true).applied
    }
    pub(super) fn current_id(&self, uid: u64) -> Option<u32> {
        self.current.get(&uid)?.as_ref()?.0.assignment.applied
    }
    pub(super) fn sample(
        &mut self,
        slot: Slot,
        tick: u64,
        v: &Value,
        read: impl Fn(&str) -> Option<f64>,
        adjacent: bool,
    ) {
        let uid = id(&v["uid"]);
        if uid == 0 {
            return;
        }
        if let Some(row) = self.current.get_mut(&uid) {
            *row = None;
            return;
        }
        let active = read("active").map(|n| n != 0.);
        let key = pool(v);
        let same = |s: &Seen| s.slot == slot && s.key == key;
        let mut assignment = if self.first == Some(tick) {
            self.seeds.get(&uid).copied().unwrap_or_default()
        } else if adjacent {
            self.prev
                .get(&uid)
                .filter(|s| same(s))
                .map(|s| s.assignment)
                .unwrap_or_default()
        } else {
            Assignment::default()
        };
        if let Some(&(k, a)) = self.calls.get(&uid) {
            assignment = if k.is_some() && key.is_some() && k != key {
                Assignment::conflict()
            } else {
                a
            };
        } else if adjacent && active == Some(true) && key.is_some_and(|k| k.1 != 0) {
            // In older recordings, activation changed the UID after initialisation.
            // The old *assignment* is never transferred. Only a fresh, ordered
            // call on this very allocation, during this tick, can be linked.
            let mut init = self.calls.iter().filter(|(other, (k, _))| {
                *k == key
                    && self
                        .prev
                        .get(other)
                        .is_some_and(|s| same(s) && s.active == Some(false))
            });
            if let Some((_, (_, a))) = init.next() {
                assignment = if init.next().is_none() && a.source == Source::Call {
                    Assignment {
                        source: Source::Activation,
                        ..*a
                    }
                } else {
                    Assignment::conflict()
                };
            }
        }
        assignment = assignment.recorded(v, tick, false);
        let seen = Seen {
            slot,
            key,
            active,
            assignment,
        };
        let sample = if active == Some(false) {
            None
        } else {
            let display = read("weapon").and_then(number);
            let observed = FIELDS.map(read);
            (display.is_some()
                || assignment.source != Source::Missing
                || observed.iter().any(Option::is_some))
            .then_some(Observation {
                role: slot.role,
                slot: slot.number,
                uid,
                display,
                last_draw_frame: v["weapon_draw_frame"]
                    .as_u64()
                    .and_then(|v| u32::try_from(v).ok()),
                assignment,
                observed,
            })
        };
        self.current.insert(uid, Some((seen, sample)));
    }
    pub(super) fn finish(
        &mut self,
        out: &mut Equipment,
        ctx: u32,
        tick: u64,
        cut: bool,
        scene: &str,
        gap: bool,
    ) {
        // scene_id often increments after a level becomes ready. The same
        // UID, slot, allocation and name across consecutive ticks are stronger
        // evidence of continuity than the loading-status change.
        let gap = if scene.is_empty() || self.scene.is_empty() {
            gap
        } else {
            self.scene != scene
        };
        if self.scene != scene {
            self.scene.clear();
            self.scene.push_str(scene);
        }
        self.first = None;
        self.seeds.clear();
        self.calls.clear();
        self.prev.clear();
        for (uid, row) in std::mem::take(&mut self.current) {
            let Some((mut seen, mut sample)) = row else {
                continue;
            };
            if cut {
                continue;
            }
            if gap
                && (seen.assignment.source == Source::Activation
                    || seen.assignment.assigned_at.is_some_and(|t| t < tick)
                        && seen.assignment.source != Source::Trace)
            {
                seen.assignment = Assignment::default();
                if let Some(row) = &mut sample {
                    row.assignment = seen.assignment
                }
            }
            self.prev.insert(uid, seen);
            if let Some(row) = sample {
                out.append(ctx, tick, scene, row);
            }
        }
    }
}

#[cfg(test)]
#[path = "equipment_tests.rs"]
mod tests;
