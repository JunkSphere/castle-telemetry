//! Replace the per-chunk attribute clocks with one range code per group.
//! Keep the exact stamps, including repeats, wrapping and backward steps.
//! Only the prediction history crosses chunks. The original clock codes
//! are reconstructed with the same model and boundaries used by writes.rs.
mod sync;

use super::{FIELDS, LIMIT, MEMBERS, number, take};
use crate::container::{delta::put, range, writes};
use anyhow::{Context, Result, ensure};
use std::collections::HashMap;

const CHUNKS: usize = MEMBERS.div_ceil(8);
const MAX_ROWS: usize = 65_536;
const MAX_BITS: usize = 1 << 20; // Per chunk, before range coding.
const SLOTS: usize = 1 << 19;

fn part<'a>(src: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = number(src)?;
    take(src, n)
}

#[derive(Clone, Copy, Default)]
struct Counts {
    key: u32,
    total: u16,
    ones: u16,
}

struct Model {
    counts: Vec<Counts>,
    actor: u64,
    names: [u32; 2],
    previous: u64,
}

impl Model {
    fn new() -> Self {
        Self { counts: vec![Counts::default(); SLOTS], actor: 0, names: [0; 2], previous: 0 }
    }

    fn step(&mut self, gap: usize, order: u64, actor: u64, name: u32, value: u64,
        budget: &mut usize, mut apply: impl FnMut(u32, u32) -> Result<u32>) -> Result<u64>
    {
        let first = order == 1;
        let kind = if first { 0 } else if gap > 1 { 1 } else if actor == self.actor { 2 } else { 3 };
        let pair = name * 256 + self.names[0];
        // General timing, page/actor transitions, the current name, then
        // progressively more specific neighbourhood and tick contexts.
        let contexts = [
            0,
            1 + kind,
            0x1000 + name * 4 + kind,
            0x10000 + (if first { name } else { pair + 256 }) * 4 + kind,
            0x0400_0000 + pair * 256 + self.names[1],
            0x0c00_0000 + pair * 128 + self.previous.min(127) as u32,
            0x1000_0000 + pair * 256 + (order & 255) as u32,
        ];
        let weights = [1, 4, 4, 8, 12, 12, 12];
        let n = if first { 4 } else { contexts.len() };
        self.names = [name, self.names[0]];
        self.actor = actor;
        let mut bit = |id: u32, expected: u32| -> Result<u32> {
            ensure!(*budget > 0, "Write clock work limit exceeded");
            *budget -= 1;
            let mut prior = 32768;
            let mut slots = [0; 7];
            for i in 0..n {
                let mut key = id.wrapping_mul(0x3c8b_fbb3) ^ contexts[i].wrapping_mul(0x9e37_79b1);
                key ^= key >> 20;
                slots[i] = key as usize & (SLOTS - 1);
                let stats = &mut self.counts[slots[i]];
                if stats.key != key { *stats = Counts { key, ..Default::default() }; }
                prior = (u32::from(stats.ones) * 65536 + prior * weights[i])
                    / (u32::from(stats.total) + weights[i]);
            }
            let b = apply(prior.clamp(1, 65535), expected)?;
            for &index in &slots[..n] {
                let stats = &mut self.counts[index];
                stats.total += 1;
                stats.ones += b as u16;
                if stats.total >= 1024 {
                    stats.total >>= 1;
                    stats.ones >>= 1;
                }
            }
            Ok(b)
        };
        let expected = 64 - value.leading_zeros();
        let mut width = 0;
        while bit(width, u32::from(width < expected))? != 0 {
            ensure!(width < 64, "Invalid dense write clock width");
            width += 1;
        }
        let mut prefix = u64::from(width != 0);
        for i in (0..width.saturating_sub(1)).rev() {
            let id = 128 + width * 256 + if prefix < 192 { prefix as u32 } else { 192 + i };
            prefix = (prefix << 1) | u64::from(bit(id, ((value >> i) & 1) as u32)?);
        }
        self.previous = prefix;
        Ok(prefix)
    }
}

struct TimedWrite {
    gap: usize,
    order: u64,
    actor: u64,
    name: u32,
    next: u32,
    last: u64,
}

enum Predictor<'a> {
    Original(Model),
    Sync(sync::Model<'a>),
}

impl Predictor<'_> {
    fn step(&mut self, row: TimedWrite, value: u64, budget: &mut usize,
        apply: impl FnMut(u32, u32) -> Result<u32>) -> Result<u64>
    {
        match self {
            Self::Original(model) => model.step(row.gap, row.order, row.actor, row.name,
                value, budget, apply),
            Self::Sync(model) => model.step(row, value, budget, apply),
        }
    }
}

fn transcode(columns: &[Vec<u8>], input: Option<(&[u8], usize)>,
    anchors: Option<&[(u8, usize)]>) -> Result<Vec<u8>>
{
    ensure!(columns.len() == FIELDS && columns[14..=19].iter().all(|v| v.len() <= LIMIT),
        "Invalid write clock columns");
    let mut gaps = columns[14].as_slice();
    let mut orders = columns[15].as_slice();
    let mut clocks = columns[16].as_slice();
    let mut actors = columns[17].as_slice();
    let mut names = columns[18].as_slice();
    let mut ids = columns[19].as_slice();
    ensure!(!ids.is_empty(), "Missing write clock data");
    let mut reader = match input {
        Some((bytes, size)) => {
            ensure!(bytes.len() <= LIMIT && size <= LIMIT, "Oversized write clock");
            Some(range::Decoder::new(bytes)?)
        }
        None => None,
    };
    let mut writer = range::Encoder::default();
    let mut out = Vec::new();
    let mut model = match anchors {
        Some(rows) => Predictor::Sync(sync::Model::new(&columns[1], rows)?),
        None => Predictor::Original(Model::new()),
    };
    let mut shared = HashMap::new();
    let mut last = 0u64;
    let mut chunks = 0;
    while !ids.is_empty() {
        chunks += 1;
        ensure!(chunks <= CHUNKS, "Too many write clock chunks");
        let mut gap = part(&mut gaps)?;
        let mut order = part(&mut orders)?;
        let mut actor = part(&mut actors)?;
        let mut dictionary = part(&mut names)?;
        let mut id = part(&mut ids)?;
        ensure!(!id.is_empty() && id.len() <= MAX_ROWS * 2, "Invalid write name column");
        // IDs are assigned in encounter order, independently of hash seed.
        // A chunk has at most 4096 names and there are at most eight chunks.
        let mut keys = Vec::new();
        for name in writes::dictionary(&mut dictionary)? {
            let next = shared.len() as u32;
            keys.push(*shared.entry(name).or_insert(next));
        }
        let mut old_reader = if reader.is_none() {
            Some(range::Decoder::new(part(&mut clocks)?)?)
        } else { None };
        let mut old_writer = range::Encoder::default();
        let mut old = writes::Clock::new();
        let (mut position, mut uid, mut stamp) = (0u64, 0u64, 0u64);
        let mut rows = 0;
        let mut budget = MAX_BITS;
        while !id.is_empty() {
            rows += 1;
            ensure!(rows <= MAX_ROWS, "Too many timed writes");
            let index = number(&mut id)?;
            let &key = keys.get(index).context("Unknown timed write name")?;
            let distance = number(&mut gap)?;
            position = position.wrapping_add(writes::step(&mut order)?);
            uid = uid.wrapping_add(writes::step(&mut actor)?);
            let next = if anchors.is_some() && !id.is_empty() {
                let mut lookahead = id;
                *keys.get(number(&mut lookahead)?).context("Unknown next write name")?
            } else { 0 };
            let row = TimedWrite { gap: distance, order: position, actor: uid, name: key, next, last };
            if let Some(dec) = &mut reader {
                let delta = model.step(row, 0, &mut budget,
                    |p, _| dec.bit(p))?;
                let current = last.wrapping_add(delta);
                old.step(position, index, current.wrapping_sub(stamp),
                    |p, b| { old_writer.bit(p, b); Ok(b) })?;
                stamp = current;
            } else {
                let dec = old_reader.as_mut().context("Missing write clock reader")?;
                stamp = stamp.wrapping_add(old.step(position, index, 0, |p, _| dec.bit(p))?);
                model.step(row, stamp.wrapping_sub(last), &mut budget,
                    |p, b| { writer.bit(p, b); Ok(b) })?;
            }
            last = stamp;
        }
        ensure!(gap.is_empty() && order.is_empty() && actor.is_empty(), "Extra timed write entries");
        if let Some(dec) = old_reader {
            dec.finish()?;
        } else if let Some((_, size)) = input {
            let part = old_writer.finish();
            put(&mut out, part.len() as u64);
            ensure!(out.len() + part.len() <= size, "Oversized restored write clock");
            out.extend_from_slice(&part);
        }
    }
    ensure!(gaps.is_empty() && orders.is_empty() && actors.is_empty() && names.is_empty(),
        "Extra write clock chunks");
    if let Predictor::Sync(model) = model { model.finish()?; }
    if let Some(dec) = reader {
        dec.finish()?;
        ensure!(input.is_some_and(|(_, size)| size == out.len()), "Wrong write clock length");
        Ok(out)
    } else {
        ensure!(clocks.is_empty(), "Unused write clocks");
        Ok(writer.finish())
    }
}

pub(super) fn encode(columns: &[Vec<u8>]) -> Result<Vec<u8>> {
    transcode(columns, None, None)
}

pub(super) fn decode(columns: &[Vec<u8>], input: &[u8], size: usize) -> Result<Vec<u8>> {
    transcode(columns, Some((input, size)), None)
}

pub(super) fn encode_sync(columns: &[Vec<u8>], rows: &[(u8, usize)]) -> Result<Vec<u8>> {
    transcode(columns, None, Some(rows))
}

pub(super) fn decode_sync(columns: &[Vec<u8>], input: &[u8], size: usize,
    rows: &[(u8, usize)]) -> Result<Vec<u8>>
{
    transcode(columns, Some((input, size)), Some(rows))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn known_clock_stream() -> Result<()> {
        let mut model = Model::new();
        let mut budget = MAX_BITS;
        let steps = [0, 1, 2, 2, 5, 123, 456, u64::MAX, 0, 127, 80, 80, 27];
        let bytes = [
            145, 130, 50, 108, 107, 35, 219, 12, 6, 0, 0, 0, 0, 0, 225,
            181, 184, 0, 0, 0, 0, 1, 177, 45, 92, 7, 70, 216, 25, 192,
        ];
        let mut decoder = range::Decoder::new(&bytes)?;
        for (i, expected) in steps.into_iter().enumerate() {
            let gap = if i % 3 == 0 { 80 } else { 1 };
            let actual = model.step(gap, (i % 5 + 1) as u64, (i / 3) as u64, (i % 3) as u32,
                0, &mut budget, |p, _| decoder.bit(p))?;
            assert_eq!(actual, expected);
        }
        decoder.finish()
    }

    fn sample() -> Result<Vec<Vec<u8>>> {
        let mut columns = vec![Vec::new(); FIELDS];
        let mut stamp = u64::MAX - 100;
        for chunk in 0..3 {
            let mut text = Vec::new();
            for i in 0..480 {
                let name = ["x", "y", "timer"][(chunk + i) % 3];
                let order = i % 20 + 1;
                let actor = i / 8;
                stamp = stamp.wrapping_add(match i {
                    5 => u64::MAX,
                    6 => 0,
                    7 => 1 << 63,
                    _ => [17, 7, 130, 3][i % 4],
                });
                write!(text, "[{order},{stamp},{actor},\"{name}\",[16,0],[16,1]],")?;
            }
            let old = writes::encode(&text).context("Missing attribute writes")?;
            let packed = writes::repack(&old)?.context("Missing clock stream")?;
            let mut src = packed.as_slice();
            assert_eq!(number(&mut src)?, 0);
            assert_eq!(number(&mut src)?, text.len());
            for column in &mut columns[14..=22] {
                let bytes = part(&mut src)?;
                put(column, bytes.len() as u64);
                column.extend_from_slice(bytes);
            }
        }
        Ok(columns)
    }

    #[test]
    fn restores_clock_codes_across_reordered_dictionaries_and_wraps() -> Result<()> {
        let mut columns = sample()?;
        let packed = encode(&columns)?;
        let original = std::mem::replace(&mut columns[16], packed);
        assert_eq!(decode(&columns, &columns[16], original.len())?, original);
        let packed = std::mem::replace(&mut columns[16], original);
        assert_eq!(encode(&columns)?, packed);
        Ok(())
    }

    #[test]
    fn rejects_corrupt_clock_codes_and_misaligned_columns() -> Result<()> {
        let mut columns = sample()?;
        let size = columns[16].len();
        let mut packed = encode(&columns)?;
        for n in [0, 3, packed.len() - 1] {
            assert!(decode(&columns, &packed[..n], size).is_err());
        }
        for n in [0, size - 1, size + 1, usize::MAX] {
            assert!(decode(&columns, &packed, n).is_err());
        }
        packed.push(0);
        assert!(decode(&columns, &packed, size).is_err());
        assert!(encode(&columns[..19]).is_err());
        for i in 14..=19 {
            let last = columns[i].pop().unwrap();
            assert!(encode(&columns).is_err());
            columns[i].push(last);
        }
        columns[19] = vec![0xff; 12];
        assert!(encode(&columns).is_err());
        Ok(())
    }

    #[test]
    fn synchronised_clock_restores_original_bytes_and_rejects_truncation() -> Result<()> {
        let mut columns = sample()?;
        let row = [4, 16, 1, 17, 16, 2, 130, 24, 1, 1, 1, 12];
        let rows = [(1, row.len()); 2];
        columns[1] = row.repeat(2);
        let packed = encode_sync(&columns, &rows)?;
        let original = std::mem::replace(&mut columns[16], packed);
        let size = original.len();
        let bytes = columns[16].as_slice();
        assert_eq!(decode_sync(&columns, bytes, size, &rows)?, original);
        assert!(decode_sync(&columns, &bytes[..bytes.len() - 1], size, &rows).is_err());
        assert!(decode_sync(&columns, bytes, size + 1, &rows).is_err());
        assert!(decode_sync(&columns, bytes, size, &rows[..1]).is_err());
        columns[16] = original;
        columns[1].pop();
        assert!(encode_sync(&columns, &rows).is_err());
        assert!(encode_sync(&columns[..19], &rows).is_err());
        Ok(())
    }
}
