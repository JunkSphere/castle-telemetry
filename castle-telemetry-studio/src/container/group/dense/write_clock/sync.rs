//! Version 5 timing predictor. The recorder usually emits a QPC event just
//! after a full write page, and another just before the next tick's writes.
//! Use these as predictions only. Irregular pages, backwards times and wraps
//! are still expressible as exact 64-bit residuals.
use super::{Counts, MEMBERS, SLOTS, TimedWrite, part};
use super::super::mix::{LOG, squash};
use crate::container::{COMPRESSED_BLOCK, delta::get};
use anyhow::{Context, Result, ensure};

// Read the four QPC lanes in one pass without allocating per-event storage.
// Only forward events that advance the group's high water mark are anchors.
struct Anchors<'a> {
    members: std::vec::IntoIter<[&'a [u8]; 4]>,
    tags: &'a [u8],
    low: &'a [u8],
    high: &'a [u8],
    back: &'a [u8],
    peak: u64,
    current: Option<u64>,
    first: bool,
}

impl<'a> Anchors<'a> {
    fn new(mut input: &'a [u8], rows: &[(u8, usize)]) -> Result<Self> {
        ensure!((2..=MEMBERS).contains(&rows.len()), "Invalid write anchor group");
        let mut members = Vec::with_capacity(rows.len());
        for &(flags, n) in rows {
            ensure!(flags & 1 != 0 && (4..=COMPRESSED_BLOCK).contains(&n), "Invalid write anchor member");
            let mut row = super::take(&mut input, n)?;
            members.push([part(&mut row)?, part(&mut row)?, part(&mut row)?, part(&mut row)?]);
            ensure!(row.is_empty(), "Trailing write anchor data");
        }
        ensure!(input.is_empty(), "Extra write anchor members");
        Ok(Self {
            members: members.into_iter(), tags: &[], low: &[], high: &[], back: &[],
            peak: 0, current: None, first: true,
        })
    }

    fn advance(&mut self) -> Result<()> {
        loop {
            while let Some((&tag, rest)) = self.tags.split_first() {
                self.tags = rest;
                match tag {
                    0..=15 => continue,
                    16 => {
                        let (&byte, rest) = self.low.split_first().context("Missing write anchor step")?;
                        self.low = rest;
                        let mut step = u64::from(byte & 127);
                        if byte >= 128 {
                            let upper = get(&mut self.high)?;
                            ensure!(upper > 0 && upper <= u64::MAX >> 7, "Invalid write anchor step");
                            step |= upper << 7;
                        }
                        self.peak = self.peak.checked_add(step).context("Write anchor overflow")?;
                        if self.current.is_none_or(|prev| self.peak > prev) {
                            self.current = Some(self.peak);
                            return Ok(());
                        }
                    }
                    17 => {
                        let distance = get(&mut self.back)?;
                        ensure!(distance != 0 && distance <= self.peak, "Invalid backward write anchor");
                    }
                    _ => anyhow::bail!("Unknown write anchor tag"),
                }
            }
            ensure!(self.low.is_empty() && self.high.is_empty() && self.back.is_empty(),
                "Unused write anchor bytes");
            let Some([tags, low, high, back]) = self.members.next() else {
                self.current = None;
                return Ok(());
            };
            self.tags = tags;
            self.low = low;
            self.high = high;
            self.back = back;
            self.peak = 0;
        }
    }

    fn distance(&mut self, last: u64, first_in_tick: bool) -> Result<u32> {
        if self.first {
            self.first = false;
            self.advance()?;
            return Ok(0);
        }
        // Skip nearby events from the preceding tick on a typical 10 MHz
        // capture. A different clock frequency only changes the residual.
        let target = last.saturating_add(if first_in_tick { 100_000 } else { 1 });
        while self.current.is_some_and(|value| value < target) {
            self.advance()?;
        }
        Ok(self.current.unwrap_or(last).saturating_sub(last).min(u64::from(u32::MAX)) as u32)
    }
}

const K: usize = 13;
type Weights = [i32; K];

pub(super) struct Model<'a> {
    anchors: Anchors<'a>,
    counts: Vec<Counts>,
    kind: [Weights; 5],
    node: Vec<Weights>,
    name: Vec<Weights>,
    order: Vec<Weights>,
    actor: u64,
    names: [u32; 2],
    previous: u64,
}

impl<'a> Model<'a> {
    pub(super) fn new(input: &'a [u8], rows: &[(u8, usize)]) -> Result<Self> {
        Ok(Self {
            anchors: Anchors::new(input, rows)?,
            counts: vec![Counts::default(); SLOTS],
            kind: [[0; K]; 5],
            node: vec![[0; K]; 16 + 65],
            name: vec![[0; K]; 128],
            order: vec![[0; K]; 128],
            actor: 0, names: [0; 2], previous: 0,
        })
    }

    pub(super) fn finish(mut self) -> Result<()> {
        while self.anchors.current.is_some() { self.anchors.advance()?; }
        Ok(())
    }

    pub(super) fn step(&mut self, row: TimedWrite, value: u64, budget: &mut usize,
        mut apply: impl FnMut(u32, u32) -> Result<u32>) -> Result<u64>
    {
        let TimedWrite { gap, order, actor, name, next, last } = row;
        let first = order == 1;
        let page = order % 22 == 0;
        let distance = self.anchors.distance(last, first)?;
        let kind = if page { 4 } else if first { 0 } else if gap > 1 { 1 }
            else if actor == self.actor { 2 } else { 3 };
        let pair = name * 256 + self.names[0];
        // Combine adjacent attributes, actor, page position, and the time
        // available before the next QPC event. Only hashes may collide.
        let contexts = [
            0, 1 + kind,
            0x1000 + name * 8 + kind,
            0x10000 + (if first { name } else { pair + 256 }) * 8 + kind,
            0x0400_0000 + pair * 256 + self.names[1],
            0x0c00_0000 + pair * 128 + self.previous.min(127) as u32,
            0x1000_0000 + pair * 256 + (order & 255) as u32,
            0x2000_0000 + pair * 256 + next,
            0x3000_0000 + pair * 16 + (64 - self.previous.leading_zeros()),
            0x4000_0000u32.wrapping_add(pair.wrapping_mul(4096)).wrapping_add((actor & 4095) as u32),
            0x5000_0000 + pair * 32 + (order % 22) as u32,
            0x6000_0000 + pair * 32 + (32 - distance.leading_zeros()),
            0x7000_0000u32.wrapping_add(pair * 256).wrapping_add(distance.min(255)),
        ].map(|context| context.wrapping_mul(0x9e37_79b1));
        self.names = [name, self.names[0]];
        self.actor = actor;
        let kind = &mut self.kind[kind as usize];
        let name = &mut self.name[(name & 127) as usize];
        let order = &mut self.order[(order & 127) as usize];
        let mut bit = |id: u32, expected: u32| -> Result<u32> {
            ensure!(*budget > 0, "Write clock work limit exceeded");
            *budget -= 1;
            let node = if id < 128 { id.min(15) } else { 16 + (id - 128) / 256 };
            let node = &mut self.node[node as usize];
            let mut odds = [0; K];
            let mut slots = [0; K];
            let mut score = 0;
            let seed = id.wrapping_mul(0x3c8b_fbb3);
            for i in 0..K {
                let mut key = seed ^ contexts[i];
                key ^= key >> 20;
                slots[i] = key as usize & (SLOTS - 1);
                let stats = &mut self.counts[slots[i]];
                if stats.key != key { *stats = Counts { key, ..Default::default() }; }
                odds[i] = i32::from(LOG[stats.ones as usize] - LOG[(stats.total - stats.ones) as usize]);
                score += odds[i] * (kind[i] + node[i] + name[i] + order[i]);
            }
            let p = squash(score >> 11);
            let b = apply(p, expected)?;
            let error = b as i32 * 65536 - p as i32;
            for i in 0..K {
                let stats = &mut self.counts[slots[i]];
                stats.total += 1;
                stats.ones += b as u16;
                if stats.total == 256 {
                    stats.total >>= 1;
                    stats.ones >>= 1;
                }
                let update = (odds[i] * error + (1 << 20)) >> 21;
                for weights in [&mut *kind, &mut *node, &mut *name, &mut *order] {
                    weights[i] = (weights[i] + update).clamp(-4096, 4096);
                }
            }
            Ok(b)
        };

        let predicted = first || page;
        let value = if predicted {
            let diff = value.wrapping_sub(u64::from(distance));
            (diff << 1) ^ 0u64.wrapping_sub(diff >> 63)
        } else { value };
        // Four width bits suffice for common deltas. Width 15 escapes to
        // unary extension, followed by the low bits of the exact residual.
        let expected = 64 - value.leading_zeros();
        let mut width = 1;
        for i in (0..4).rev() {
            width = width * 2 + bit(width, (expected.min(15) >> i) & 1)?;
        }
        width -= 16;
        if width == 15 {
            while bit(16 + width, u32::from(width < expected))? != 0 {
                ensure!(width < 64, "Invalid synchronised write clock width");
                width += 1;
            }
        }
        let mut prefix = u64::from(width != 0);
        for i in (0..width.saturating_sub(1)).rev() {
            let id = 128 + width * 256 + if prefix < 192 { prefix as u32 } else { 192 + i };
            prefix = (prefix << 1) | u64::from(bit(id, ((value >> i) & 1) as u32)?);
        }
        self.previous = prefix;
        if predicted {
            let diff = (prefix >> 1) ^ 0u64.wrapping_sub(prefix & 1);
            Ok(u64::from(distance).wrapping_add(diff))
        } else {
            Ok(prefix)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container::range;

    const CLOCK: [u8; 32] = [
        5, 16, 16, 16, 16, 16, 5, 101, 27, 72, 200, 196, 2, 1, 4, 0,
        4, 16, 16, 16, 16, 4, 240, 1, 119, 248, 4, 156, 6, 155, 6, 0,
    ];
    const ROWS: [(u8, usize); 2] = [(1, 16); 2];

    // Independent encoder vector includes tick starts, full pages, repeated
    // stamps, negative deltas, and a delta requiring the full 64-bit width.
    #[test]
    fn known_synchronised_stream() -> Result<()> {
        let bytes = [
            121, 55, 114, 187, 13, 195, 139, 52, 239, 193, 220, 24, 61, 123, 133, 57,
            29, 25, 139, 220, 233, 0, 0, 0, 0, 127, 153, 48, 0, 0, 0, 0, 0, 121, 181,
            68, 45, 5, 113, 40, 14, 255, 255, 255, 255, 255, 255, 247, 45, 151, 16, 64,
        ];
        let mut decoder = range::Decoder::new(&bytes)?;
        let mut model = Model::new(&CLOCK, &ROWS)?;
        let mut budget = super::super::MAX_BITS;
        let mut last = 0u64;
        for i in 0..72u32 {
            let order = u64::from(i % 24 + 1);
            let row = TimedWrite {
                gap: if i % 23 == 0 { 12 } else { 1 },
                order, actor: u64::from(i / 7), name: i % 3, next: (i + 1) % 3, last,
            };
            let expected = match i {
                0 => 91,
                60 => u64::MAX,
                67 => 1 << 63,
                68 => 0,
                _ if order == 1 => 100_200,
                _ if order % 3 == 0 => 5,
                _ => 10,
            };
            let delta = model.step(row, 0, &mut budget, |p, _| decoder.bit(p))?;
            assert_eq!(delta, expected, "write {i}");
            last = last.wrapping_add(delta);
        }
        model.finish()?;
        decoder.finish()
    }

    #[test]
    fn rejects_bad_member_sizes_steps_and_excess_work() -> Result<()> {
        assert!(Model::new(&CLOCK, &[(1, 16); 1]).is_err());
        assert!(Model::new(&CLOCK, &[(1, usize::MAX); 2]).is_err());
        assert!(Model::new(&CLOCK, &[(0, 16); 2]).is_err());
        assert!(Model::new(&CLOCK[..31], &ROWS).is_err());
        for (i, value) in [(2, 18), (7, 255), (13, 0), (30, 200)] {
            let mut data = CLOCK;
            data[i] = value;
            let mut anchors = Anchors::new(&data, &ROWS)?;
            let result = (|| -> Result<()> {
                anchors.advance()?;
                while anchors.current.is_some() { anchors.advance()?; }
                Ok(())
            })();
            assert!(result.is_err());
        }
        let mut model = Model::new(&CLOCK, &ROWS)?;
        let row = || TimedWrite { gap: 1, order: 1, actor: 0, name: 0, next: 0, last: 0 };
        let mut budget = 0;
        assert!(model.step(row(), 0, &mut budget, |_, bit| Ok(bit)).is_err());
        budget = 100;
        assert!(model.step(row(), 0, &mut budget, |_, _| Ok(1)).is_err());
        Ok(())
    }
}
