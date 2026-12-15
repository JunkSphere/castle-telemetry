//! Item checkout lifetimes. In particular a fly-to-HUD copy is a different
//! FX checkout, not evidence of a second item or proof of who collected it.
use super::*;
const MAIN: &str = "94f390e083bf4a188d41bd7b59030ee99e51129e192ef3ba17952b46dfc14f96";
const FX: &str = "d1e32c584d7b06103da83e1d194989d8cfdf3a8f08dd4e2cceccc837ae529e1f";
#[derive(Default, Debug, Clone, Serialize)]
pub struct Source {
    pub callers: Vec<String>,
    pub actor: Option<u64>,
    pub assigned_item: Option<u64>,
    pub assigned_weapon: Option<u64>,
    pub checkout: Option<u64>,
    pub partial: bool,
}
#[derive(Debug, Clone)]
struct Sample {
    uid: u64,
    slot: u64,
    pool: Option<Pool>,
    item: Option<u64>,
    variant: Option<u64>,
    x: Option<f64>,
    y: Option<f64>,
    fly: bool,
}
fn positive(v: &Value, k: &str) -> Option<u64> {
    let cell = &v["properties"][k];
    let n = num(cell)?;
    (cell["status"] == "ok" && n > 0. && n <= u32::MAX as f64 && n.fract() == 0.)
        .then_some(n as u64)
}
impl Sample {
    fn read(v: &Value) -> Self {
        let item = positive(v, "item_type");
        let variant = match item {
            Some(9 | 15) => positive(v, "gem_type"),
            Some(10 | 14) => positive(v, "weapon_type"),
            _ => None,
        };
        Self {
            uid: id(&v["uid"]),
            slot: id(&v["slot"]),
            pool: pool(v),
            item,
            variant,
            x: num(&v["properties"]["x"]),
            y: num(&v["properties"]["y"]),
            fly: v["frame"] == 53
                && v["frames"] == 227
                && v["body_frame"] == 379
                && v["body_frames"] == 456,
        }
    }
}
#[derive(Debug, Clone)]
struct Life {
    first: u64,
    last: u64,
    scene: String,
    sample: Sample,
    source: Source,
}
#[derive(Default, Debug, Clone)]
struct Data {
    rows: Vec<Life>,
    warnings: BTreeSet<u64>,
}
#[derive(Default, Debug, Clone)]
pub struct Drops {
    data: BTreeMap<u32, Data>,
    main: Option<bool>,
    fx: Option<bool>,
}
#[derive(Default)]
struct State {
    tick: Option<u64>,
    items: Vec<Sample>,
    pending: BTreeMap<(u64, u64, Pool), Source>,
    by_uid: BTreeMap<u64, usize>,
    visit: Option<u64>,
}
#[derive(Default)]
pub(super) struct Scan(BTreeMap<u32, State>);
impl Scan {
    pub(super) fn add(&mut self, out: &mut Drops, event: &str, v: &Value) {
        if event == "actor_source" {
            let (slot, hash) = match v["pak"].as_str() {
                Some("main") => (&mut out.main, MAIN),
                Some("fx") => (&mut out.fx, FX),
                _ => return,
            };
            *slot = Some(slot.unwrap_or(true) && v["sha256"] == hash);
            return;
        }
        if event != "tick_end"
            && event != "drop_origin"
            && !(event == "entity" && v["role"] == "drop")
        {
            return;
        }
        let (Some(ctx), Some(tick)) = (
            v["context"].as_u64().and_then(|x| u32::try_from(x).ok()),
            v["tick"].as_u64(),
        ) else {
            return;
        };
        let h = self.0.entry(ctx).or_default();
        if h.tick != Some(tick) {
            h.items.clear();
            h.pending.clear();
            h.tick = Some(tick);
        }
        if event == "drop_origin" {
            let (Some(o), Some(made)) = (pool(v), v["checkout_tick"].as_u64()) else {
                return;
            };
            if made > tick || tick - made > 1 {
                return;
            }
            let callers = v["callers"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            h.pending.insert(
                (id(&v["uid"]), id(&v["slot"]), o),
                Source {
                    callers,
                    actor: v["source_uid"].as_u64().filter(|x| *x > 0),
                    checkout: Some(made),
                    assigned_item: v["assigned_item"].as_u64(),
                    assigned_weapon: v["assigned_weapon"].as_u64(),
                    partial: id(&v["flags"]) != 0,
                },
            );
            return;
        }
        if event == "entity" {
            h.items.push(Sample::read(v));
            return;
        }
        let data = out.data.entry(ctx).or_default();
        if id(&v["flags"]) & (32 | 128 | 512) != 0 {
            data.warnings.insert(tick);
        }
        if h.visit != v["scene_id"].as_u64() {
            h.by_uid.clear();
            h.visit = v["scene_id"].as_u64();
        }
        for item in h.items.drain(..) {
            if item.uid == 0 || item.slot == 0 {
                data.warnings.insert(tick);
                continue;
            }
            if let Some(&idx) = h.by_uid.get(&item.uid) {
                let old = &mut data.rows[idx];
                if old.sample.pool == item.pool
                    && old.sample.slot == item.slot
                    && old.last <= tick
                    && tick - old.last <= 1
                {
                    old.last = tick;
                    if old.sample.item.is_none() {
                        old.sample.item = item.item
                    }
                    if old.sample.item == item.item && old.sample.variant.is_none() {
                        old.sample.variant = item.variant
                    }
                    continue;
                }
                data.warnings.insert(tick);
            }
            let source = item
                .pool
                .and_then(|o| h.pending.remove(&(item.uid, item.slot, o)))
                .unwrap_or_default();
            h.by_uid.insert(item.uid, data.rows.len());
            data.rows.push(Life {
                first: tick,
                last: tick,
                source,
                sample: item,
                scene: v["scene"].as_str().unwrap_or("—").into(),
            });
        }
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Entry {
    pub scene: String,
    pub first: u64,
    pub last: u64,
    pub from: u64,
    pub to: u64,
    pub slot: u64,
    pub uid: u64,
    pub item: Option<u64>,
    pub variant: Option<u64>,
    pub name: String,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub origin: &'static str,
    pub selection: &'static str,
    pub evidence: Source,
}
#[derive(Clone, Debug, Serialize, Default)]
pub struct Report {
    pub rows: Vec<Entry>,
    pub hud_copies: usize,
    pub incomplete: usize,
    pub vanilla: bool,
}
fn label(item: &Sample, vanilla: bool) -> String {
    let family = if vanilla {
        match item.item {
            Some(2..=7 | 15..=28) => "Food",
            Some(8 | 13) => "Gold",
            Some(9) if item.variant == Some(12) => "Coin",
            Some(9) => "Gem / gold",
            Some(10 | 14) => "Weapon",
            Some(12) => "Sandwich",
            Some(30) => "Potion",
            _ => "Item",
        }
    } else {
        "Item"
    };
    let mut key = match item.item {
        Some(i) => format!("{family} {i}"),
        None => "Unknown item".to_owned(),
    };
    if let Some(n) = item.variant {
        key.push_str(&format!(" / {n}"))
    }
    key
}
fn explain(source: &Source, item: Option<u64>, vanilla: bool) -> (&'static str, &'static str) {
    let mut origin = "Unknown";
    let mut selection = "Unknown";
    for call in &source.callers {
        let s = call.as_str();
        let k = match s {
            "f_EnemyDie" | "f_BeefyEnemyDie" | "f_EnemyDieStay" | "f_ImpStealDeath" => "Enemy",
            "f_ChestOpen" => "Chest",
            "f_RandomTreeItem" => "Tree",
            "f_HitGeneral" | "f_HitBarrel" | "f_HitRoundTable" | "f_PunchHit" => "Breakable / hit",
            "f_AnimalGrabSecretItem" | "f_AnimalGrabFruit" | "f_WhaleTimer" => "Animal orb",
            "f_GetWeapon" => "Weapon swap",
            "f_LevelItems" => "Level script",
            "f_GoldDrop" => "Gold burst",
            _ => "Unknown",
        };
        if origin == "Unknown" && k != "Unknown" {
            origin = k;
        }
        if vanilla {
            match s {
                "f_RandomTreeItem" | "f_RandomGoldSpawn" | "f_RandomItemSpawn"
                | "f_AnimalGrabFruit" | "f_GoldDrop" => selection = "Random item",
                "f_ItemSpawn" if selection == "Unknown" => {
                    selection = if item == Some(9) {
                        "Type supplied, variant may change"
                    } else {
                        "Type supplied"
                    }
                }
                _ => (),
            }
        }
    }
    if vanilla
        && !source.partial
        && source.callers.first().is_some_and(|c| c == "f_ItemSpawn")
        && let Some(parent) = source.callers.get(1)
    {
        match (
            parent.as_str(),
            source.assigned_item,
            source.assigned_weapon,
            item,
        ) {
            ("f_EnemyDie", _, Some(1..), Some(10)) => selection = "Assigned weapon",
            ("f_EnemyDie", Some(0), Some(0), Some(10 | 9)) => selection = "Random drop",
            ("f_EnemyDie", Some(0), Some(0), Some(11)) => selection = "Scripted unlock",
            ("f_HitBarrel", Some(0), _, Some(2..=6)) => selection = "Random item",
            (
                "f_EnemyDie" | "f_ChestOpen" | "f_HitBarrel" | "f_HitRoundTable" | "f_HitGeneral",
                Some(n),
                _,
                Some(i),
            ) if n > 0 && i == n => selection = "Assigned item",
            _ => (),
        }
    }
    if origin == "Unknown" && selection == "Random item" {
        origin = "Random helper"
    }
    if origin == "Unknown" && !source.callers.is_empty() {
        origin = "Other call"
    }
    (origin, selection)
}
impl Drops {
    pub fn report(&self, ctx: u32, lo: u64, hi: u64, first_only: bool) -> Report {
        self.with_reference(ctx, lo, hi, first_only, self.main == Some(true))
    }
    pub fn with_reference(
        &self,
        ctx: u32,
        lo: u64,
        hi: u64,
        first_only: bool,
        vanilla: bool,
    ) -> Report {
        let mut r = Report {
            vanilla,
            ..Default::default()
        };
        if lo > hi {
            return r;
        }
        let Some(data) = self.data.get(&ctx) else {
            return r;
        };
        r.incomplete = data.warnings.range(lo..=hi).count();
        for life in &data.rows {
            if life.last < lo || life.first > hi || (first_only && life.first < lo) {
                continue;
            }
            let sample = &life.sample;
            let hud = (self.fx == Some(true) && sample.fly)
                || (r.vanilla
                    && life
                        .source
                        .callers
                        .first()
                        .is_some_and(|s| s == "f_GetPickup"));
            let program = &*super::script::DROP;
            let mut run = program.start();
            program.eval(&mut run, false, |key| match key {
                "hud_copy" => Some(hud as u8 as f64),
                "source_uid" => life.source.actor.map(|v| v as f64),
                "item" => sample.item.map(|v| v as f64),
                _ => None,
            });
            if !run.accepted {
                r.hud_copies += 1;
                continue;
            }
            let (origin, selection) = explain(&life.source, sample.item, r.vanilla);
            r.rows.push(Entry {
                scene: life.scene.clone(),
                first: life.first,
                last: life.last,
                from: life.first.max(lo),
                to: life.last.min(hi),
                slot: sample.slot,
                uid: sample.uid,
                item: sample.item,
                variant: sample.variant,
                name: label(sample, r.vanilla),
                x: sample.x,
                y: sample.y,
                origin,
                selection,
                evidence: life.source.clone(),
            });
        }
        r
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn distinguishes_assignment_from_an_enemy_roll() {
        let mut s = Source {
            callers: vec!["f_ItemSpawn".into(), "f_EnemyDie".into()],
            assigned_item: Some(0),
            assigned_weapon: Some(0),
            ..Default::default()
        };
        assert_eq!(explain(&s, Some(9), true), ("Enemy", "Random drop"));
        s.assigned_item = Some(9);
        assert_eq!(explain(&s, Some(9), true), ("Enemy", "Assigned item"));
        assert_eq!(explain(&s, Some(9), false).1, "Unknown");
        s.partial = true;
        assert_ne!(explain(&s, Some(9), true).1, "Assigned item");
    }
    #[test]
    fn visits_reused_slots_boundaries_and_sources() {
        let mut scan = Scan::default();
        let mut out = Drops::default();
        for (k, h) in [("main", MAIN), ("fx", FX)] {
            scan.add(&mut out, "actor_source", &json!({"pak":k,"sha256":h}));
        }
        for (t, uid, body) in [(6, 11, 80), (7, 11, 81), (8, 12, 1), (9, 13, 379)] {
            if t == 8 {
                scan.add(&mut out,"drop_origin",&json!({"context":3,"tick":t,"uid":uid,"slot":9,"object":"0xff","allocation_cookie":6,"checkout_tick":t,"source_uid":44,"callers":["f_RandomGoldSpawn","f_ChestOpen"]}));
            }
            scan.add(&mut out,"entity",&json!({"role":"drop","context":3,"tick":t,"uid":uid,"slot":9,"object":"0xff","allocation_cookie":6,"frame":53,"frames":227,"body_frame":body,"body_frames":456,"properties":{"item_type":{"status":"ok","value":9},"gem_type":{"status":"ok","value":12}}}));
            scan.add(
                &mut out,
                "tick_end",
                &json!({"context":3,"tick":t,"scene":"test","scene_id":4}),
            );
        }
        let r = out.report(3, 7, 9, false);
        assert_eq!(r.rows.len(), 2);
        assert_eq!(r.hud_copies, 1);
        assert_eq!(r.rows[0].first, 6);
        assert_eq!(r.rows[0].from, 7);
        assert_eq!(r.rows[0].origin, "Unknown");
        assert_eq!(r.rows[1].name, "Coin 9 / 12");
        assert_eq!(r.rows[1].origin, "Chest");
        assert_eq!(r.rows[1].selection, "Random item");
        assert_eq!(out.report(3, 7, 8, true).rows.len(), 1);
        assert!(out.report(4, 6, 9, false).rows.is_empty());
        assert!(out.report(3, 8, 7, false).rows.is_empty());
        assert_eq!(out.report(3, 8, 8, true).rows.len(), 1);
        let (kind, how) = explain(
            &Source {
                callers: vec!["f_ItemSpawn".into(), "f_EnemyDie".into()],
                ..Default::default()
            },
            Some(9),
            true,
        );
        assert_eq!(kind, "Enemy");
        assert_ne!(how, "Random item");
    }
}
