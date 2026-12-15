//! Analysis uses recorded events, per-context identity lifetimes, and adjacent samples only.
pub mod crit;
pub mod equipment;
pub mod items;
pub mod script;
use crate::attributes;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
pub const NAME: &str = "kill cactus finger grope";
pub(crate) const KEYS: &[&str] = &[
    "weapon_critical",
    "weapon_strength",
    "weapon_defense",
    "weapon_magic",
    "weapon_agility",
    "weapon_magic_type",
    "weapon_magic_chance",
    "weapon_level",
    "weapon",
    "wander",
    "priority",
    "temp_speed_x",
    "temp_speed_y",
    "prev_x",
    "prev_y",
    "chases",
    "skiptarget",
    "walking",
    "standing",
    "jumping",
    "frozen",
    "busy",
    "dashing",
    "thrown",
    "damageDealt",
    "damageTaken",
    "x",
    "y",
    "health",
    "body_y",
    "active",
];
type Pool = (u32, u32);
type Vec2 = [f64; 2];
pub(crate) fn num(c: &Value) -> Option<f64> {
    let v = c.get("value").unwrap_or(c);
    v.as_f64()
        .or_else(|| v.as_bool().map(|b| b as u8 as f64))
        .filter(|x| x.is_finite())
}
fn id(c: &Value) -> u64 {
    c.as_u64().unwrap_or(0)
}
fn pool(v: &Value) -> Option<Pool> {
    let key = u32::from_str_radix(v["object"].as_str()?.strip_prefix("0x")?, 16).ok()?;
    let cookie = u32::try_from(v["allocation_cookie"].as_u64()?).ok()?;
    (key != 0).then_some((key, cookie))
}
fn speed(x: Option<f64>, y: Option<f64>) -> Option<Vec2> {
    let (x, y) = (x?, y?);
    (x.abs() + y.abs() > 0.001 && x.abs().max(y.abs()) < 1.0e6).then_some([x, y])
}
#[derive(Debug, Clone, Serialize)]
pub struct Instance {
    pub context: u32,
    pub scene: String,
    pub visit: u64,
    pub origin_slot: u64,
    pub origin_uid: u64,
    pub source_slot: u64,
    pub source_uid: u64,
    pub slot: u64,
    pub uid: u64,
    pub role: u32,
    pub generation: u32,
    pub moved: u64,
    pub death: u64,
    pub start: u64,
    pub end: u64,
    pub stop: Option<u64>,
    pub reason: &'static str,
    pub direction: Vec2,
    pub verified: bool,
}
impl Instance {
    /// Ticks where the replacement actually had the inherited direction. The
    /// clear/exit sample is separate. Never cut off the evidence before lo.
    pub fn active_ticks(
        &self,
        ctx: u32,
        lo: u64,
        hi: u64,
        spawned_only: bool,
    ) -> Option<(u64, u64)> {
        let first = self.start.max(lo);
        let last = self.end.min(hi);
        (self.context == ctx && first <= last && (!spawned_only || self.start >= lo))
            .then_some((first, last))
    }
    pub fn origin_role(&self) -> &'static str {
        match self.role {
            1 => "Chaser",
            2 => "Primary assist",
            3 => "Secondary assist",
            _ => "Unknown",
        }
    }
}
#[derive(Debug, Clone, Default)]
pub struct Index {
    pub drops: items::Drops,
    pub equipment: equipment::Equipment,
    rolls: crit::Index,
    pub instances: Vec<Instance>,
    pub role_evidence: bool,
    pub combat: bool,
    pub limited: bool,
    contexts: BTreeMap<u32, Totals>,
}
#[derive(Default, Debug, Clone)]
struct Totals {
    transfers: Vec<script::Transfer>,
    impacts: Vec<script::Impact>,
    rows: [Vec<Delta>; 4],
    gaps: Vec<u64>,
    roles: bool,
}
#[derive(Default, Debug, Clone, Copy)]
struct Delta {
    tick: u64,
    uid: u64,
    health: Option<f64>,
    reset: bool,
    dealt: Option<f64>,
    effective: Option<f64>,
    measured_hits: u32,
    number_hits: u32,
    unmeasured_hits: u32,
    received: Option<f64>,
    hp: Option<f64>,
    bracket: Option<f64>,
    zero: Option<f64>,
    heals: Option<f64>,
    shown: Option<f64>,
}
#[derive(Default, Serialize, Debug)]
pub struct Player {
    pub critical: crit::Summary,
    pub slot: usize,
    pub samples: usize,
    pub dealt: Option<f64>,
    /// Attributed enemy HP removed, excluding overkill and hits at zero.
    pub effective: Option<f64>,
    pub dps: Option<f64>,
    pub measured_hits: u64,
    pub number_hits: u64,
    pub unmeasured_hits: u64,
    pub received: Option<f64>,
    pub gain: Option<f64>,
    pub loss: Option<f64>,
    pub bracket: Option<f64>,
    pub zero: Option<f64>,
    pub heals: Option<f64>,
    pub shown: Option<f64>,
    pub counter_samples: usize,
    pub hp_samples: usize,
    pub received_samples: usize,
}
#[derive(Default, Serialize, Debug)]
pub struct Report {
    pub start: u64,
    pub end: u64,
    pub seconds: f64,
    pub gaps: usize,
    pub players: Vec<Player>,
}
fn add(dst: &mut Option<f64>, val: Option<f64>) {
    if let Some(x) = val {
        *dst.get_or_insert(0.) += x
    }
}
impl Index {
    pub fn has_roles(&self, ctx: u32) -> bool {
        self.contexts.get(&ctx).is_some_and(|x| x.roles)
    }
    pub fn matches(&self, ctx: u32, lo: u64, hi: u64) -> impl Iterator<Item = &Instance> {
        self.instances
            .iter()
            .filter(move |e| e.active_ticks(ctx, lo, hi, false).is_some())
    }
    pub fn report(&self, ctx: u32, start: u64, end: u64) -> Report {
        self.run_report(ctx, start, end, None)
    }
    pub fn checked_report(
        &self,
        ctx: u32,
        start: u64,
        end: u64,
        weapons: Option<&BTreeMap<u32, u32>>,
    ) -> Report {
        self.run_report(ctx, start, end, Some(weapons))
    }
    // Outer None serves the raw script API. A checked report without a known
    // rule never falls back to the recorded hidden chance.
    fn run_report(
        &self,
        ctx: u32,
        start: u64,
        end: u64,
        check: Option<Option<&BTreeMap<u32, u32>>>,
    ) -> Report {
        let seconds = (end.saturating_sub(start) as f64 + 1.) / 30.;
        let mut r = Report {
            start,
            end,
            seconds,
            ..Default::default()
        };
        let Some(c) = self.contexts.get(&ctx) else {
            return r;
        };
        if end < start {
            return r;
        }
        r.gaps = c
            .gaps
            .iter()
            .filter(|&&t| (start..=end).contains(&t))
            .count();
        let (combat, zero) = (&*script::COMBAT, &*script::DEAD);
        for (slot, rows) in c.rows.iter().enumerate() {
            let (mut stats, mut dead) = (combat.start(), zero.start());
            let mut p = Player {
                critical: self.rolls.filtered(ctx, start, end, slot + 1, check),
                slot: slot + 1,
                ..Default::default()
            };
            for d in &rows
                [rows.partition_point(|d| d.tick < start)..rows.partition_point(|d| d.tick <= end)]
            {
                p.samples += 1;
                p.counter_samples += d.dealt.is_some() as usize;
                p.received_samples += d.received.is_some() as usize;
                p.hp_samples += d.hp.is_some() as usize;
                combat.eval(&mut stats, d.reset, |key| {
                    if key == "duration" {
                        Some(seconds)
                    } else {
                        d.for_tick(key, self.combat || !c.impacts.is_empty())
                    }
                });
                zero.eval(&mut dead, d.reset, |key| d.field(key));
                p.measured_hits += u64::from(d.measured_hits);
                p.number_hits += u64::from(d.number_hits);
                p.unmeasured_hits += u64::from(d.unmeasured_hits);
                add(&mut p.shown, d.shown);
                add(&mut p.bracket, d.bracket);
            }
            // A one-tick excerpt has a real player sample, even though
            // there is no preceding HP delta. Leave missing totals unknown.
            if p.samples > 0 {
                p.dealt = combat.value(&stats, "credited").or(p.shown);
                p.effective = combat.value(&stats, "damage");
                p.received = combat.value(&stats, "taken");
                p.gain = combat.value(&stats, "gained");
                p.loss = combat.value(&stats, "lost");
                p.heals = combat.value(&stats, "healing");
                p.zero = zero.value(&dead, "on_zero");
                p.bracket = zero.value(&dead, "bracketed");
                if p.effective.is_none() && p.dealt == Some(0.) && p.unmeasured_hits == 0 {
                    p.effective = Some(0.);
                }
                // Raw credit includes overkill and hits on defeated targets.
                // Never substitute that counter for missing damage evidence.
                p.dps = combat
                    .value(&stats, "dps")
                    .or_else(|| p.effective.map(|x| x / seconds));
                r.players.push(p)
            }
        }
        r
    }
}
#[derive(Clone, Copy, Default)]
struct State {
    wander: Option<bool>,
    rank: u32,
    dir: Option<Vec2>,
}
impl State {
    fn from_data(v: &Value) -> Option<Self> {
        let a = v.as_array()?;
        if a.len() != 4 {
            return None;
        }
        Some(Self {
            wander: Some(num(&a[0])? != 0.),
            rank: num(&a[1])? as u32,
            dir: speed(num(&a[2]), num(&a[3])),
        })
    }
    fn enabled(self) -> bool {
        self.wander == Some(true) && self.dir.is_some()
    }
}
#[derive(Default, Copy, Clone)]
struct Actor {
    uid: u64,
    slot: u64,
    state: State,
    active: bool,
    hp: Option<f64>,
    normal: bool,
    pos: Option<Vec2>,
    prev: Option<Vec2>,
    walk_rank: u32,
    walking: bool,
    reset: bool,
}
impl Actor {
    fn edge(self, d: Vec2, b: Option<Vec2>) -> bool {
        let (Some([l, r]), Some([x, _]), Some([vx, vy])) = (b, self.pos, self.state.dir) else {
            return false;
        };
        l < r && vx == -d[0] && vy == d[1] && ((d[0] < 0. && x <= l) || (d[0] > 0. && x >= r))
    }
    fn moved(self, prior: Actor, bounce: bool, required: bool) -> bool {
        if self.walk_rank > 0 || required {
            return self.walk_rank == self.state.rank;
        }
        let (Some([x, y]), Some([px, py]), Some([mut vx, vy])) =
            (self.pos, prior.pos, self.state.dir)
        else {
            return false;
        };
        if bounce {
            vx = -vx;
        }
        self.walking
            && (x - px - vx).abs() < 0.025
            && (y - py - vy).abs() < 0.025
            && (x != px || y != py)
            && self
                .prev
                .is_none_or(|p| (px - p[0]).abs() < 0.025 && (py - p[1]).abs() < 0.025)
    }
}
#[derive(Clone, Copy)]
struct Proof {
    tick: u64,
    uid: u64,
    slot: u64,
    rank: u32,
    generation: u32,
    verified: bool,
}
#[derive(Default)]
struct Life {
    a: Actor,
    proof: Option<Proof>,
    event: Option<usize>,
    death: Option<(u64, u64, bool)>,
    absent: bool,
}
fn stop(out: &mut Index, l: &mut Life, tick: u64, reason: &'static str) {
    if let Some(i) = l.event.take() {
        let e = &mut out.instances[i];
        e.stop = Some(tick);
        e.reason = reason
    }
}
#[derive(Default, Clone, Copy)]
struct Score {
    applied_at_sample: Option<u32>,
    critical: Option<u32>,
    uid: u64,
    hp: Option<f64>,
    dealt: Option<f64>,
    received: Option<f64>,
}
#[derive(Default)]
struct Hit {
    weapon: Option<u32>,
    melee: bool,
    shown_crit: Option<bool>,
    bound: Option<f64>,
    target: u64,
    source: u64,
    owner: u64,
    hp: Option<f64>,
    value: Option<f64>,
    post: Option<f64>,
    ambiguous: bool,
    nested: bool,
}
impl Hit {
    fn contribute(&self, row: &mut Delta) {
        let shown = self.value.filter(|_| !self.ambiguous);
        let Some(before) = self.hp else {
            row.unmeasured_hits += 1;
            return;
        };
        add(
            &mut row.zero,
            shown.map(|n| if before == 0. { n } else { 0. }),
        );
        let amount = if before <= 0. {
            0.
        } else if let Some(after) = self.post.filter(|_| !self.nested) {
            row.measured_hits += 1;
            (before - after.max(0.)).max(0.)
        } else if let Some(value) = shown {
            // Earlier captures have a measured number but no post-call HP.
            // Each hit has its own pre-hit reading, even within one tick.
            row.number_hits += 1;
            value.min(before)
        } else {
            row.unmeasured_hits += 1;
            return;
        };
        add(&mut row.effective, Some(amount));
    }
}
#[derive(Default)]
struct Samples {
    tick: Option<u64>,
    actors: BTreeMap<Pool, Actor>,
    excluded: BTreeSet<Pool>,
    deaths: BTreeMap<u64, (u64, Option<State>)>,
    checkouts: BTreeMap<Pool, (u64, u64, Option<State>)>,
    players: [Score; 4],
    bounds: Option<Vec2>,
    hits: BTreeMap<u64, Hit>,
    heals: BTreeMap<u64, (u64, f64)>,
    restored: BTreeMap<u64, f64>,
    limited: bool,
    order: u64,
}
#[derive(Default)]
struct History {
    gear: equipment::Scan,
    prev: Option<(u64, u64)>,
    bounds: Option<Vec2>,
    lives: BTreeMap<Pool, Life>,
    players: [Score; 4],
    samples: Samples,
}
#[derive(Default)]
pub(crate) struct Collector {
    items: items::Scan,
    histories: BTreeMap<u32, History>,
}
impl Collector {
    pub(crate) fn ingest(
        &mut self,
        out: &mut Index,
        attrs: &attributes::Index,
        event: &str,
        v: &Value,
    ) {
        self.items.add(&mut out.drops, event, v);
        if event == "session" {
            let selection = &v["selection"];
            if let Some(ctx) = selection["context"]
                .as_u64()
                .and_then(|x| u32::try_from(x).ok())
            {
                self.histories.entry(ctx).or_default().gear.seed(selection);
            }
            out.role_evidence = v["role_evidence"] == true;
            out.combat = v["combat"] == true;
            return;
        }
        if !matches!(
            event,
            "tick_end" | "entity" | "call_enter" | "call_exit" | "identity" | "camera_state"
        ) {
            return;
        }
        if event == "entity" && v["role"] != "enemy" && v["role"] != "player" && v["role"] != "ally"
        {
            return;
        }
        let (Some(ctx), Some(tick)) = (v["context"].as_u64(), v["tick"].as_u64()) else {
            return;
        };
        let ctx = ctx as u32;
        let h = self.histories.entry(ctx).or_default();
        if h.samples.tick.is_some_and(|t| t != tick) {
            h.gear = equipment::Scan::default();
            h.samples = Samples::default();
            h.prev = None;
            h.players = Default::default();
            for l in h.lives.values_mut() {
                stop(out, l, tick, "Incomplete tick")
            }
            h.lives.clear()
        }
        let adjacent = h
            .prev
            .is_some_and(|(last, _)| last.checked_add(1) == Some(tick));
        let f = &mut h.samples;
        f.tick = Some(tick);
        f.order += 1;
        if event == "tick_end" {
            h.finish(out, ctx, tick, v);
            return;
        }
        if f.limited {
            return;
        }
        match event {
            "entity" => {
                let (uid, slot) = (id(&v["uid"]), id(&v["slot"]));
                let read = attrs.current(v);
                if let Some(key) = crate::slots::Slot::from_record(ctx, v) {
                    h.gear.sample(key, tick, v, &read, adjacent);
                }
                if v["role"] == "ally" {
                    return;
                }
                if v["role"] == "player" {
                    if uid > 0 && (1..=4).contains(&slot) {
                        f.players[slot as usize - 1] = Score {
                            uid,
                            hp: read("health"),
                            applied_at_sample: h.gear.current_id(uid),
                            critical: read("weapon_critical").and_then(crit::denominator),
                            dealt: read("damageDealt"),
                            received: read("damageTaken"),
                        };
                    }
                    return;
                }
                let Some(key) = pool(v) else { return };
                if uid == 0 || f.actors.contains_key(&key) || id(&v["attrs"]["flags"]) != 0 {
                    f.excluded.insert(key);
                    return;
                }
                let yes = |k| read(k).is_some_and(|x| x != 0.);
                let pair = |x, y| Some([read(x)?, read(y)?]);
                f.actors.insert(
                    key,
                    Actor {
                        uid,
                        slot,
                        hp: read("health"),
                        active: read("active") != Some(0.),
                        state: State {
                            rank: read("priority").unwrap_or_default() as u32,
                            wander: read("wander").map(|n| n != 0.),
                            dir: speed(read("temp_speed_x"), read("temp_speed_y")),
                        },
                        pos: pair("x", "y"),
                        prev: pair("prev_x", "prev_y"),
                        walk_rank: id(&v["walk_priority"]) as u32,
                        normal: yes("chases") && !yes("skiptarget"),
                        reset: v["wander_cleared"] == true,
                        walking: yes("walking")
                            && !["standing", "jumping", "frozen", "busy", "dashing", "thrown"]
                                .iter()
                                .any(|k| yes(k))
                            && read("body_y").is_none_or(|n| n.abs() < 0.05),
                    },
                );
            }
            "camera_state" => {
                let p = &v["properties"];
                if let (Some(l), Some(r)) = (num(&p["left"]), num(&p["right"])) {
                    f.bounds = Some([l, r])
                }
            }
            "identity" if v.get("checkout_state").is_some() => {
                if let Some(key) = pool(v) {
                    f.checkouts.insert(
                        key,
                        (
                            f.order,
                            id(&v["uid"]),
                            State::from_data(&v["checkout_state"]),
                        ),
                    );
                }
            }
            "call_enter" => {
                let a = &v["args"][0];
                let uid = id(&a["uid"]);
                let call = id(&v["call_id"]);
                match v["name"].as_str().unwrap_or_default() {
                    "f_EnemyDie" | "f_EnemyDieStay" | "f_BeefyEnemyDie" if uid != 0 => {
                        f.deaths
                            .entry(uid)
                            .or_insert((f.order, State::from_data(&v["death_state"])));
                    }
                    "f_WeaponStats" => h.gear.call(v, tick),
                    "f_Damage" => {
                        if let Some(parent) = f.hits.get_mut(&id(&v["parent_call_id"]))
                            && parent.target == uid
                        {
                            // The outer call's HP delta includes this inner hit.
                            parent.nested = true;
                        }
                        f.hits.insert(
                            call,
                            Hit {
                                weapon: h.gear.damage(v, tick, adjacent),
                                melee: crit::melee(v),
                                bound: num(&v["weapon_critical"]),
                                target: uid,
                                source: id(&v["attacker_uid"]),
                                owner: id(&v["owner_uid"]),
                                hp: num(&v["hp_before"]),
                                ..Default::default()
                            },
                        );
                    }
                    "f_ShowVal" => {
                        if let Some(hit) = f.hits.get_mut(&id(&v["parent_call_id"])) {
                            if hit.value.is_some() {
                                hit.ambiguous = true
                            }
                            hit.shown_crit = num(&v["args"][3]).map(|n| n != 0.);
                            hit.value = num(&v["args"][1]).filter(|n| *n >= 0.);
                        }
                    }
                    "f_Heal" if uid != 0 => {
                        if let Some(hp) = num(&v["hp_before"]) {
                            f.heals.insert(call, (uid, hp));
                        }
                    }
                    _ => (),
                }
            }
            "call_exit" => {
                if let Some(hit) = f.hits.get_mut(&id(&v["call_id"])) {
                    hit.post = num(&v["hp_after"]);
                }
                if let Some((uid, hp)) = f.heals.remove(&id(&v["call_id"]))
                    && let Some(post) = num(&v["hp_after"])
                {
                    *f.restored.entry(uid).or_default() += (post - hp).max(0.)
                }
            }
            _ => (),
        }
    }
}
impl History {
    fn finish(&mut self, out: &mut Index, ctx: u32, tick: u64, v: &Value) {
        let mut f = std::mem::take(&mut self.samples);
        let scene = id(&v["scene_id"]);
        let gap = self
            .prev
            .is_some_and(|(last, s)| last.checked_add(1) != Some(tick) || s != scene);
        let cut = f.limited || id(&v["flags"]) & (2 | 4 | 8 | 16 | 32 | 256) != 0;
        self.gear.finish(
            &mut out.equipment,
            ctx,
            tick,
            cut,
            v["scene"].as_str().unwrap_or(""),
            gap,
        );
        out.limited |= f.limited;
        if cut || gap {
            for l in self.lives.values_mut() {
                stop(out, l, tick, "Scene change or gap")
            }
            self.lives.clear();
            self.players = Default::default();
            self.bounds = None;
        }
        self.prev = Some((tick, scene));
        if cut {
            let sums = out.contexts.entry(ctx).or_default();
            sums.gaps.push(tick);
            return;
        }
        for key in &f.excluded {
            f.actors.remove(key);
            if let Some(mut l) = self.lives.remove(key) {
                stop(out, &mut l, tick, "Ambiguous sample")
            }
        }
        let sums = out.contexts.entry(ctx).or_default();
        let bracket = !f.hits.is_empty()
            && f.hits.values().all(|hit| {
                hit.target != 0
                    && f.actors.iter().any(|(k, a)| {
                        a.uid == hit.target
                            && a.hp == Some(0.)
                            && self.lives.get(k).is_some_and(|l| {
                                !l.absent && l.a.uid == a.uid && l.a.hp == Some(0.)
                            })
                    })
            });
        for (i, s) in f.players.iter().enumerate() {
            if s.uid == 0 {
                continue;
            }
            let old = self.players[i];
            let diff = |new: Option<f64>, before: Option<f64>| {
                if old.uid == s.uid {
                    Some(new? - before?)
                } else {
                    None
                }
            };
            let paid = diff(s.dealt, old.dealt).filter(|d| *d >= 0.);
            let mut row = Delta {
                tick,
                uid: s.uid,
                health: s.hp,
                reset: gap,
                dealt: paid,
                received: diff(s.received, old.received).filter(|d| *d >= 0.),
                hp: diff(s.hp, old.hp).filter(|_| old.hp.is_some_and(|n| n > 0.)),
                bracket: paid.map(|x| if bracket { x } else { 0. }),
                heals: f.restored.get(&s.uid).copied(),
                ..Default::default()
            };
            for (&call, hit) in &f.hits {
                let credit = if f.players.iter().any(|p| p.uid != 0 && p.uid == hit.source) {
                    hit.source
                } else {
                    hit.owner
                };
                if credit != s.uid {
                    continue;
                }
                out.rolls.add((ctx, tick, call), i + 1, s, hit);
                if !hit.ambiguous {
                    add(&mut row.shown, hit.value);
                }
                // The killing hit can remove the target before tick_end.
                // Only use a previously observed enemy with the same life,
                // in this same contiguous visit, never a slot successor.
                if hit.target != 0
                    && (f.actors.values().any(|a| a.uid == hit.target)
                        || self
                            .lives
                            .values()
                            .any(|last| !last.absent && last.a.uid == hit.target))
                {
                    sums.impacts.push(script::Impact {
                        tick,
                        slot: i as u64 + 1,
                        uid: s.uid,
                        target: hit.target,
                        call,
                        before: hit.hp,
                        after: hit.post.filter(|_| !hit.nested),
                        number: hit.value.filter(|_| !hit.ambiguous),
                        critical: hit.shown_crit,
                        melee: hit.melee,
                    });
                    hit.contribute(&mut row);
                } else if !f.players.iter().any(|p| p.uid != 0 && p.uid == hit.target) {
                    row.unmeasured_hits += 1;
                }
            }
            sums.rows[i].push(row);
        }
        self.players = f.players;
        sums.roles |= f
            .actors
            .values()
            .any(|a| a.state.rank != 0 && a.state.wander.is_some());
        self.lives.retain(|key, l| {
            if let Some(&(order, state)) = f.deaths.get(&l.a.uid) {
                if let Some(d) = state {
                    if !d.enabled()
                        || l.proof
                            .is_some_and(|p| p.generation == 0 && p.rank != d.rank)
                    {
                        l.proof = None
                    }
                    l.a.state = d
                } else if out.role_evidence {
                    l.proof = None
                }
                l.death = Some((tick, order, state.is_some()));
                stop(out, l, tick, "Death");
            }
            if f.actors.contains_key(key) {
                return true;
            }
            if f.checkouts.contains_key(key) {
                stop(out, l, tick, "Unobserved reuse");
                return false;
            }
            if !l.absent {
                if l.death.is_none() && (l.a.hp == Some(0.) || !l.a.active) {
                    l.death = Some((tick, 0, false))
                }
                stop(
                    out,
                    l,
                    tick,
                    if l.death.is_some() {
                        "Death / exit"
                    } else {
                        "Missing actor"
                    },
                );
                l.absent = true;
            }
            l.proof.is_some() && l.death.is_some()
        });
        let prev_bounds = std::mem::replace(&mut self.bounds, f.bounds);
        for (key, a) in f.actors {
            let mut l = Life {
                a,
                ..Default::default()
            };
            let eligible = a.normal && a.state.enabled() && !a.reset;
            if let Some(mut old) = self.lives.remove(&key) {
                let edge = old
                    .a
                    .state
                    .dir
                    .is_some_and(|d| a.edge(d, f.bounds) || a.edge(d, prev_bounds));
                let unchanged = old.a.state.dir == a.state.dir || edge;
                if old.a.uid == a.uid && !old.absent {
                    if old.death.is_some() {
                        l.death = old.death;
                        if eligible && unchanged {
                            l.proof = old.proof
                        }
                    } else if a.active && a.state.wander == Some(true) && !a.reset {
                        l.event = old.event;
                        if let Some(i) = l.event {
                            out.instances[i].end = tick
                        }
                        l.proof = old
                            .proof
                            .filter(|p| p.generation > 0 || a.normal && p.rank == a.state.rank);
                    } else {
                        stop(
                            out,
                            &mut old,
                            tick,
                            if a.reset || a.state.wander == Some(false) {
                                "Wander cleared"
                            } else if !a.active {
                                "Death / exit"
                            } else {
                                "Missing wander"
                            },
                        );
                        if !a.active && eligible && unchanged {
                            l.death = Some((tick, 0, false));
                            l.proof = old.proof
                        }
                    }
                    if l.death.is_none()
                        && l.event.is_none()
                        && eligible
                        && a.active
                        && (1..=3).contains(&a.state.rank)
                        && a.moved(old.a, edge, out.role_evidence)
                    {
                        l.proof = Some(Proof {
                            tick,
                            uid: a.uid,
                            slot: a.slot,
                            rank: a.state.rank,
                            generation: 0,
                            verified: a.walk_rank == a.state.rank,
                        })
                    }
                } else if old.a.uid != a.uid {
                    stop(out, &mut old, tick, "Replacement");
                    let death = old.death.or_else(|| {
                        (old.a.hp == Some(0.) || !old.a.active).then_some((tick, 0, false))
                    });
                    let checkout = f.checkouts.get(&key);
                    let checked = checkout.is_some_and(|&(order, uid, state)| {
                        uid == a.uid
                            && state.is_some_and(|d| d.enabled() && d.dir == old.a.state.dir)
                            && death.is_some_and(|(t, o, _)| t < tick || o < order)
                    });
                    if let (Some(mut p), Some((d, _, proved)), Some(direction)) =
                        (old.proof, death, a.state.dir)
                    {
                        let mut proof = script::Transfer {
                            tick,
                            slot: a.slot,
                            uid: a.uid,
                            source: old.a.uid,
                            rank: p.rank,
                            generation: p.generation + 1,
                            moved: p.tick,
                            death: d,
                            priority: a.state.rank,
                            wander: a.state.wander,
                            active: a.active,
                            normal: a.normal,
                            reset: a.reset,
                            same: unchanged,
                            strict: out.role_evidence,
                            checkout: checkout.is_some(),
                            checked,
                            death_seen: proved,
                            verified: p.verified && proved && checked,
                            direction,
                            event: None,
                        };
                        let mut test = script::TRANSFER.start();
                        script::TRANSFER.eval(&mut test, false, |k| proof.field(k));
                        if test.accepted {
                            proof.event = Some(out.instances.len());
                        }
                        out.contexts.entry(ctx).or_default().transfers.push(proof);
                        if test.accepted {
                            p.generation += 1;
                            p.verified &= proved && checked;
                            l.proof = Some(p);
                            l.event = Some(out.instances.len());
                            out.instances.push(Instance {
                                context: ctx,
                                scene: v["scene"]
                                    .as_str()
                                    .unwrap_or("")
                                    .chars()
                                    .take(128)
                                    .collect(),
                                visit: scene,
                                origin_slot: p.slot,
                                origin_uid: p.uid,
                                source_slot: old.a.slot,
                                source_uid: old.a.uid,
                                slot: a.slot,
                                uid: a.uid,
                                role: p.rank,
                                generation: p.generation,
                                moved: p.tick,
                                death: d,
                                start: tick,
                                end: tick,
                                stop: None,
                                reason: "End of recording",
                                direction,
                                verified: p.verified,
                            });
                        }
                    }
                } else {
                    stop(out, &mut old, tick, "Interrupted identity")
                }
            } else if a.active
                && eligible
                && (1..=3).contains(&a.state.rank)
                && a.walk_rank == a.state.rank
            {
                l.proof = Some(Proof {
                    tick,
                    uid: a.uid,
                    slot: a.slot,
                    rank: a.state.rank,
                    generation: 0,
                    verified: true,
                })
            }
            self.lives.insert(key, l);
        }
    }
}
#[cfg(test)]
mod tests;
