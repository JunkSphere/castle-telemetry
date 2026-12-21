//! Compact location index for the two streams. A typical non-gameplay tick
//! has one JSON line and two consecutive RNG records. Both fit inline.
//! Disjoint ranges and runs above MAX_FRAME use a shared overflow vector.
use super::{Location, Tick};
use crate::container::MAX_FRAME;
use anyhow::{Context, Result, ensure};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Copy, Debug, Default)]
pub struct Span {
    pub(super) offset: u64,
    pub(super) length: u32,
    // One-based pointer to the previous run in the same stream and tick.
    prior: u32,
}

impl Span {
    fn append(&mut self, loc: Location, extra: &mut Vec<Span>) -> Result<()> {
        if self.length == 0 {
            self.offset = loc.offset;
            self.length = loc.length;
        } else if self.offset + u64::from(self.length) == loc.offset
            && self.length + loc.length <= MAX_FRAME as u32
        {
            self.length += loc.length;
        } else {
            push(extra, *self)?;
            *self = Self {
                offset: loc.offset,
                length: loc.length,
                prior: u32::try_from(extra.len())?,
            };
        }
        Ok(())
    }

    pub(super) fn runs(self, extra: &[Span], remaining: &mut usize) -> Result<Vec<Span>> {
        let mut runs = Vec::new();
        self.runs_into(extra, remaining, &mut runs)?;
        Ok(runs)
    }

    pub(super) fn runs_into(
        mut self, extra: &[Span], remaining: &mut usize, runs: &mut Vec<Span>,
    ) -> Result<()> {
        runs.clear();
        while self.length != 0 {
            *remaining = remaining
                .checked_sub(self.length as usize)
                .context("Tick ranges overflow address space")?;
            runs.try_reserve(1)
                .context("Insufficient memory for tick ranges")?;
            runs.push(self);
            if self.prior == 0 {
                break;
            }
            self = extra[self.prior as usize - 1];
        }
        runs.reverse();
        Ok(())
    }

    pub(super) fn contains(&self, loc: Location) -> bool {
        self.offset <= loc.offset
            && loc.offset + u64::from(loc.length) <= self.offset + u64::from(self.length)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub scene: String,
    pub scene_id: u64,
    pub flags: u64,
    pub insane_mode: Option<bool>,
}

#[derive(Clone, Debug, Default)]
pub struct Locations {
    pub(super) json: Span,
    pub(super) rng: Span,
}

#[derive(Default)]
struct Track {
    // Offsets into Builder::ticks. Only entries appended in increasing tick
    // order go here. Interleaving different contexts needs no special case.
    ordered: Vec<u32>,
    cursor: usize,
    late: BTreeMap<u64, u32>,
    last_snapshot: Option<Arc<Snapshot>>,
}

impl Track {
    fn locate(&mut self, rows: &[Tick], tick: u64) -> Option<usize> {
        let at = |pos: &u32| rows[*pos as usize].tick;
        if self.ordered.last().is_none_or(|last| at(last) < tick) {
            return None;
        }
        // Most lookups are for another record in this tick, or the next
        // tick in the same context when the RNG stream catches up.
        if at(&self.ordered[self.cursor]) != tick {
            if self
                .ordered
                .get(self.cursor + 1)
                .is_some_and(|i| at(i) == tick)
            {
                self.cursor += 1;
            } else if let Ok(i) = self.ordered.binary_search_by_key(&tick, at) {
                self.cursor = i;
            } else {
                return self.late.get(&tick).map(|&i| i as usize);
            }
        }
        Some(self.ordered[self.cursor] as usize)
    }
}

// Grow on demand. A long session has no cumulative index byte quota.
fn push<T>(v: &mut Vec<T>, item: T) -> Result<()> {
    if v.len() == v.capacity() {
        v.try_reserve_exact((v.len() / 2).clamp(8, 524_288))
            .context("Insufficient memory for the timeline index")?;
    }
    v.push(item);
    Ok(())
}
#[derive(Default)]
pub(super) struct Builder {
    ticks: Vec<Tick>,
    tracks: BTreeMap<u32, Track>,
    extra: Vec<Span>,
}

impl Builder {
    pub(super) fn push_global<T>(&mut self, v: &mut Vec<T>, item: T) -> Result<()> {
        push(v, item)
    }

    fn index(&mut self, context: u32, tick: u64, qpc: u64) -> Result<usize> {
        let track = match self.tracks.entry(context) {
            std::collections::btree_map::Entry::Vacant(entry) => entry.insert(Track::default()),
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
        };
        if let Some(i) = track.locate(&self.ticks, tick) {
            return Ok(i);
        }
        let i = self.ticks.len();
        let pos = u32::try_from(i)?;
        if track
            .ordered
            .last()
            .is_none_or(|&p| self.ticks[p as usize].tick < tick)
        {
            track.cursor = track.ordered.len();
            push(&mut track.ordered, pos)?;
        } else {
            // A legacy log can have holes, out-of-order events or RNG-only
            // ticks. A sparse side table avoids shifting the ordered rows.

            track.late.insert(tick, pos);
        }
        push(
            &mut self.ticks,
            Tick {
                context,
                tick,
                qpc,
                ..Default::default()
            },
        )?;
        Ok(i)
    }

    pub(super) fn json(
        &mut self,
        context: u32,
        tick: u64,
        loc: Location,
        snapshot: Option<(&str, u64, u64, Option<bool>)>,
    ) -> Result<&mut Tick> {
        let i = self.index(context, tick, 0)?;
        if let Some((scene, id, flags, mode)) = snapshot {
            self.ticks[i].snapshot = Some(self.snapshot(context, scene, id, flags, mode)?);
        }
        let row = &mut self.ticks[i];
        row.locations.json.append(loc, &mut self.extra)?;
        Ok(row)
    }

    pub(super) fn rng(&mut self, context: u32, tick: u64, qpc: u64, offset: u64) -> Result<()> {
        let i = self.index(context, tick, qpc)?;
        self.ticks[i].locations.rng.append(
            Location {
                offset,
                length: 128,
            },
            &mut self.extra,
        )
    }

    fn snapshot(
        &mut self,
        context: u32,
        scene: &str,
        scene_id: u64,
        flags: u64,
        insane_mode: Option<bool>,
    ) -> Result<Arc<Snapshot>> {
        ensure!(scene.len() <= 1024, "Scene name exceeds display limit");
        let previous = &mut self
            .tracks
            .get_mut(&context)
            .context("Missing tick context")?
            .last_snapshot;
        if let Some(p) = previous
            && p.scene == scene
            && p.scene_id == scene_id
            && p.flags == flags
            && p.insane_mode == insane_mode
        {
            return Ok(p.clone());
        }
        let value = Arc::new(Snapshot {
            scene: scene.into(),
            scene_id,
            flags,
            insane_mode,
        });
        *previous = Some(value.clone());
        Ok(value)
    }

    pub(super) fn finish(mut self) -> (Vec<Tick>, Vec<Span>, Vec<u32>) {
        let contexts = self.tracks.into_keys().collect();
        self.ticks
            .sort_unstable_by_key(|row| (row.context, row.tick));
        (self.ticks, self.extra, contexts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growable_storage_and_checked_seek_limits() {
        let mut rows = Vec::new();
        for i in 0..10000 {
            push(&mut rows, i).unwrap();
        }
        assert_eq!(rows[9999], 9999);
        let mut remaining = 64 * MAX_FRAME;
        let span = Span {
            offset: 0,
            length: MAX_FRAME as u32,
            prior: 0,
        };
        for _ in 0..64 {
            assert_eq!(span.runs(&[], &mut remaining).unwrap().len(), 1);
        }
        assert_eq!(remaining, 0);
        assert!(span.runs(&[], &mut remaining).is_err());
    }

    #[test]
    fn difficulty_changes_do_not_split_scenes_or_leak_to_missing_ticks() {
        let mut index = Builder::default();
        let modes = [Some(true), Some(true), Some(false), None, Some(true)];
        for (i, mode) in modes.into_iter().enumerate() {
            let loc = Location {
                offset: (i * 50) as u64,
                length: 50,
            };
            index
                .json(10, i as u64 + 1, loc, Some(("map", 2, 0, mode)))
                .unwrap();
        }
        let (rows, _, _) = index.finish();
        assert_eq!(
            rows.iter().map(|r| r.insane_mode()).collect::<Vec<_>>(),
            modes
        );
        assert!(Arc::ptr_eq(
            rows[0].snapshot.as_ref().unwrap(),
            rows[1].snapshot.as_ref().unwrap()
        ));
        assert_eq!(crate::scenes::spans(&rows, &[0, 1, 2, 3, 4]).len(), 1);
    }

    #[test]
    fn large_offsets_and_tick_ids_are_not_truncated() {
        let offset = 1_u64 << 34;
        let mut index = Builder::default();
        let loc = Location { offset, length: 97 };
        index
            .json(u32::MAX, u64::MAX, loc, Some(("map", 7, 1, None)))
            .unwrap();
        index.rng(u32::MAX, u64::MAX, 777, offset + 128).unwrap();
        index.rng(u32::MAX, u64::MAX, 888, offset + 256).unwrap();
        let (rows, extra, contexts) = index.finish();
        assert_eq!(contexts, [u32::MAX]);
        assert_eq!(rows.len(), 1);
        assert!(extra.is_empty());
        let row = &rows[0];
        assert_eq!(row.tick, u64::MAX);
        assert!(row.locations.json.contains(loc));
        assert_eq!(row.locations.rng.offset, offset + 128);
        assert_eq!(row.locations.rng.length, 256);
        assert_eq!(row.qpc, 0); // A JSON tick keeps its own timestamp.
    }
}
