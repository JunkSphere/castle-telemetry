//! Compact index of observed slot occupants. A gap is never filled in using
//! the preceding sample. Only runs of confirmed UIDs can be compared.
use crate::session::{Detail, Location, Session};
use anyhow::{Result, ensure};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[derive(serde::Serialize)]
#[serde(rename_all="lowercase")]
pub enum Role {
    Enemy,
    Player,
    Ally,
    Animal,
    Drop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Slot {
    pub context: u32,
    pub role: Role,
    pub number: u64,
}

impl Slot {
    pub fn from_record(context: u32, record: &Value) -> Option<Self> {
        let role = match record["role"].as_str()? {
            "enemy" => Role::Enemy,
            "player" => Role::Player,
            "ally" => Role::Ally,
            "animal" => Role::Animal,
            // These occupy the same fxN pool. Following FX slots must cross a role change.
            "drop" | "projectile" | "splash" | "boomerang_trail" | "explosion" | "magic_jump"
            | "impact" | "fx" | "dust" | "aura" => Role::Drop,
            _ => return None,
        };
        Some(Self {
            context,
            role,
            number: record["slot"].as_u64()?,
        })
    }

    pub fn label(self) -> String {
        let prefix = match self.role {
            Role::Enemy => "E",
            Role::Player => "P",
            Role::Ally => "A",
            Role::Animal => "Orb",
            Role::Drop => "FX",
        };
        format!("{prefix}{}", self.number)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Occupant {
    pub uid: u64,
    pub first: u64,
    pub last: u64,
    location: Location,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Neighbors {
    pub previous: Option<Occupant>,
    pub current: Option<Occupant>,
    pub next: Option<Occupant>,
}

#[derive(Default, Debug, Clone)]
pub struct History {
    // None marks out-of-order or duplicate slot samples in a recording.
    slots: BTreeMap<Slot, Option<Vec<Occupant>>>,
}

impl History {
    pub(crate) fn observe(&mut self, context: u32, tick: u64, record: &Value, location: Location) {
        let Some(key) = Slot::from_record(context, record) else {
            return;
        };
        let entry = self.slots.entry(key).or_insert_with(|| Some(Vec::new()));
        let Some(history) = entry else { return };
        let uid = record["uid"].as_u64().unwrap_or_default();
        if let Some(tail) = history.last_mut() {
            if tick <= tail.last {
                *entry = None;
                return;
            }
            if tail.uid == uid {
                tail.last = tick;
                tail.location = location;
                return;
            }
        }
        history.push(Occupant {
            uid,
            first: tick,
            last: tick,
            location,
        });
    }

    /// Resolve using the sampled UID as well as the tick. A UID of zero
    /// breaks the chain, so anonymous samples never share metadata.
    pub fn neighbors(&self, key: Slot, tick: u64, uid: Option<u64>) -> Neighbors {
        let Some(Some(history)) = self.slots.get(&key) else {
            return Neighbors::default();
        };
        let i = history.partition_point(|run| run.last < tick);
        let at = history.get(i).filter(|run| run.first <= tick);
        if at.map(|run| run.uid) != uid {
            return Neighbors::default();
        }
        let known = |run: &&Occupant| run.uid != 0;
        Neighbors {
            previous: i
                .checked_sub(1)
                .and_then(|p| history.get(p))
                .filter(known)
                .copied(),
            current: at.filter(known).copied(),
            next: history
                .get(i + usize::from(at.is_some()))
                .filter(known)
                .copied(),
        }
    }
}

impl Session {
    /// Read just the previous entity and its own historical metadata. Never
    /// mix the previous occupant's values into the current tick's records.
    pub fn slot_sample(&mut self, key: Slot, run: Occupant) -> Result<Detail> {
        let mut records = Vec::with_capacity(4);
        let mut bytes = 0;
        let mut read = |loc: Location| -> Result<Value> {
            bytes += u64::from(loc.length);
            ensure!(bytes <= 16 * 1024 * 1024, "Slot reference exceeds 16 MiB");
            Ok(serde_json::from_slice(&self.container.read_stream(
                0,
                loc.offset,
                loc.length as usize,
            )?)?)
        };
        let mut entity = read(run.location)?;
        let mut budget = 16 * 1024 * 1024;
        self.info.attributes.expand(&mut entity, &mut budget)?;
        ensure!(
            entity["event"] == "entity"
                && entity["uid"] == run.uid
                && run.uid != 0
                && entity["tick"] == run.last
                && entity["context"] == key.context
                && Slot::from_record(key.context, &entity) == Some(key),
            "Slot reference does not match the recording"
        );
        records.push(entity);
        for part in 0..3 {
            if let Some(history) = self.info.entity_metadata.get(&(key.context, run.uid, part)) {
                let end = history.partition_point(|(tick, _)| *tick <= run.last);
                if end > 0 {
                    records.push(read(history[end - 1].1)?);
                }
            }
        }
        // The target can only be resolved against the previous tick's peers.
        if key.role == Role::Enemy
            && records[0]["properties"].get("prey").is_some()
            && let Ok(idx) = self
                .info
                .ticks
                .binary_search_by_key(&(key.context, run.last), |t| (t.context, t.tick))
            && let Some(sample) = self.detail(idx)?.records.into_iter().find(|v| {
                v["event"] == "entity"
                    && v["uid"] == run.uid
                    && Slot::from_record(key.context, v) == Some(key)
            })
        {
            records[0] = sample;
        }
        Ok(Detail {
            context: key.context,
            tick: run.last,
            records,
            rng: vec![],
            state: None,
            state_phase: String::new(),
        })
    }
}
