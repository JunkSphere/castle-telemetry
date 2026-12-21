//! Optional second pass over a single group's drawing tables. No predictor
//! state crosses a group boundary. All deltas use wrapping integer bits.
use super::super::{COMPRESSED_BLOCK, LIMIT, MEMBERS, take};
use crate::container::delta::{get, put};
use anyhow::{Context, Result, bail, ensure};
use std::{cmp::Reverse, collections::HashMap};

const MATRIX: usize = 38;
const MAX_ENTRIES: usize = 1 << 18;
const MAX_KEYS: usize = 1 << 20; // Larger groups can retain the ordinary table.
const SLOTS: usize = 1 << 16;

fn section<'a>(src: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = usize::try_from(get(src)?)?;
    take(src, n)
}

fn append(out: &mut Vec<u8>, data: &[u8]) {
    put(out, data.len() as u64);
    out.extend_from_slice(data);
}

fn zig(n: u32) -> u64 {
    u64::from((n << 1) ^ 0u32.wrapping_sub(n >> 31))
}

fn unzig(n: u64) -> Result<u32> {
    let n = u32::try_from(n)?;
    Ok((n >> 1) ^ 0u32.wrapping_sub(n & 1))
}

// A clip often follows the same clip in a neighbouring drawing. Predict
// its rank from the preceding cookie and the new symbol. A miss is either
// an explicit first appearance or a delta from the previous rank.
fn matrices(mut src: &[u8], inverse: bool) -> Result<Vec<u8>> {
    let entries = section(&mut src)?;
    let mut keys = section(&mut src)?;
    let meta = section(&mut src)?;
    let mut cookies = if inverse { section(&mut src)? } else { std::mem::take(&mut src) };
    ensure!(entries.len() % MATRIX == 0 && entries.len() / MATRIX <= MAX_ENTRIES
        && !meta.is_empty() && meta.len() <= 3 * MEMBERS, "Invalid graphics table");
    let mut rows = Vec::new();
    let mut counts = meta;
    let mut total = 0;
    while !counts.is_empty() {
        let n = usize::try_from(get(&mut counts)?)?;
        ensure!(rows.len() < MEMBERS && n <= COMPRESSED_BLOCK / MATRIX && n <= MAX_KEYS - total,
            "Oversized matrix row");
        total += n;
        rows.push(n);
    }
    ensure!((total..=3 * total).contains(&keys.len()) && entries.len() / MATRIX <= total
        && cookies.len() <= 5 * total && src.len() <= 5 * total, "Invalid graphics streams");

    let mut next = 0usize;
    let mut predictors = vec![u32::MAX; SLOTS];
    let mut ranks: HashMap<u32, u32> = HashMap::new();
    let mut seen: Vec<u32> = Vec::new();
    let mut maximum = 0u32;
    let (mut ids, mut codes, mut fresh) = (Vec::new(), Vec::new(), Vec::new());
    for count in rows {
        let (mut previous, mut rank) = (0u32, 0u32);
        for _ in 0..count {
            // The ordinary matrix table is in first-use order, so its
            // next new key need not appear explicitly in this stream.
            let tag = usize::try_from(get(&mut keys)?)?;
            let id = if !inverse { tag } else if tag == 0 { next } else { tag - 1 };
            ensure!(id < entries.len() / MATRIX && id <= next && (!inverse || tag == 0 || id < next),
                "Invalid matrix reference");
            put(&mut ids, if inverse { id as u64 } else if id == next { 0 } else { id as u64 + 1 });
            if id == next { next += 1; }
            let record = &entries[id * MATRIX..(id + 1) * MATRIX];
            if record[12] & 1 == 0 { continue; }
            let symbol = u16::from_le_bytes([record[0], record[1]]);
            let slot = (previous.wrapping_mul(0x9e37_79b1) >> 16) as usize ^ usize::from(symbol);
            let value = get(&mut cookies)?;
            let life = if inverse {
                rank = match value {
                    0 => predictors[slot],
                    1 => {
                        let life = maximum.wrapping_add(unzig(get(&mut src)?)?);
                        seen.push(life);
                        (seen.len() - 1) as u32
                    }
                    _ => rank.wrapping_add(unzig(value - 2)?),
                };
                let life = *seen.get(rank as usize).context("Invalid clip rank")?;
                put(&mut codes, zig(life.wrapping_sub(previous)));
                life
            } else {
                let life = previous.wrapping_add(unzig(value)?);
                if let Some(&id) = ranks.get(&life) {
                    put(&mut codes, if predictors[slot] == id { 0 } else { 2 + zig(id.wrapping_sub(rank)) });
                    rank = id;
                } else {
                    rank = ranks.len() as u32;
                    ranks.insert(life, rank);
                    put(&mut codes, 1);
                    put(&mut fresh, zig(life.wrapping_sub(maximum)));
                }
                life
            };
            predictors[slot] = rank;
            previous = life;
            maximum = maximum.max(life);
        }
    }
    ensure!(keys.is_empty() && cookies.is_empty() && src.is_empty() && next == entries.len() / MATRIX,
        "Extra graphics data");
    let mut out = Vec::new();
    append(&mut out, entries);
    append(&mut out, &ids);
    append(&mut out, meta);
    if inverse {
        out.extend_from_slice(&codes);
    } else {
        append(&mut out, &codes);
        out.extend_from_slice(&fresh);
    }
    Ok(out)
}

// Codes 1..63 are short runs of unchanged nodes. Zero introduces a long
// run, and the remaining codes rank the nonzero masks by frequency.
fn masks(mut src: &[u8]) -> Result<Vec<u8>> {
    let mut counts = [0u32; 512];
    let mut cursor = src;
    let mut remaining = LIMIT;
    while !cursor.is_empty() {
        let mask = usize::try_from(get(&mut cursor)?)?;
        ensure!(mask < counts.len(), "Invalid motion mask");
        counts[mask] += 1;
        let n = if mask == 0 { usize::try_from(get(&mut cursor)?)? } else { 1 };
        ensure!(n > 0 && n <= remaining, "Invalid mask run");
        remaining -= n;
    }
    let mut palette: Vec<_> = (1..512).filter(|&i| counts[i] != 0).collect();
    palette.sort_unstable_by_key(|&i| (Reverse(counts[i]), i));
    let mut codes = [0u64; 512];
    let mut out = Vec::new();
    for (id, mask) in palette.into_iter().enumerate() {
        put(&mut out, mask as u64);
        codes[mask] = 64 + id as u64;
    }
    put(&mut out, 0);
    while !src.is_empty() {
        ensure!(out.len() <= LIMIT - 5, "Oversized mask stream");
        let mask = get(&mut src)? as usize;
        if mask == 0 {
            let n = get(&mut src)?;
            if n >= 64 { out.push(0); }
            put(&mut out, n);
        } else {
            put(&mut out, codes[mask]);
        }
    }
    Ok(out)
}

fn restore_masks(mut src: &[u8], expected: usize) -> Result<Vec<u8>> {
    let mut palette = Vec::new();
    let mut seen = [false; 512];
    loop {
        let mask = usize::try_from(get(&mut src)?)?;
        if mask == 0 { break; }
        ensure!(mask < seen.len() && !seen[mask], "Invalid mask palette");
        seen[mask] = true;
        palette.push(mask as u64);
    }
    ensure!(expected <= 2 * src.len(), "Oversized mask output");
    let mut out = Vec::with_capacity(expected);
    let mut remaining = LIMIT;
    while !src.is_empty() {
        let code = usize::try_from(get(&mut src)?)?;
        let n = if code < 64 {
            let n = if code == 0 { usize::try_from(get(&mut src)?)? } else { code };
            ensure!(n <= remaining && (code != 0 || n >= 64), "Invalid long mask run");
            let width = (usize::BITS - n.leading_zeros()).div_ceil(7) as usize;
            ensure!(1 + width <= expected - out.len(), "Oversized mask run");
            out.push(0);
            put(&mut out, n as u64);
            n
        } else {
            let mask = *palette.get(code - 64).context("Missing mask code")?;
            ensure!(1 + usize::from(mask >= 128) <= expected - out.len(), "Oversized mask literal");
            put(&mut out, mask);
            1
        };
        ensure!(n <= remaining, "Oversized motion masks");
        remaining -= n;
    }
    Ok(out)
}

pub(super) fn encode(index: usize, data: &[u8]) -> Result<Vec<u8>> {
    ensure!((1..=LIMIT).contains(&data.len()), "Invalid graphics column");
    let body = match index {
        5 => matrices(data, false)?,
        8 => masks(data)?,
        _ => bail!("Unsupported graphics column"),
    };
    ensure!(body.len() + 4 <= LIMIT, "Oversized graphics filter");
    let mut out = Vec::with_capacity(body.len() + 4);
    put(&mut out, data.len() as u64);
    out.extend_from_slice(&body);
    Ok(out)
}

pub(super) fn decode(index: usize, mut data: &[u8]) -> Result<Vec<u8>> {
    ensure!(data.len() <= LIMIT, "Oversized graphics input");
    let expected = usize::try_from(get(&mut data)?)?;
    ensure!((1..=LIMIT).contains(&expected), "Invalid graphics length");
    let out = match index {
        5 => matrices(data, true)?,
        8 => restore_masks(data, expected)?,
        _ => bail!("Unsupported graphics column"),
    };
    ensure!(out.len() == expected, "Incorrect graphics length");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(index: usize, raw: &[u8]) -> Result<Vec<u8>> {
        let filtered = encode(index, raw)?;
        assert_eq!(decode(index, &filtered)?, raw);
        for end in 0..filtered.len() {
            assert!(decode(index, &filtered[..end]).is_err());
        }
        let mut longer = filtered.clone();
        longer.push(1);
        assert!(decode(index, &longer).is_err());
        Ok(filtered)
    }

    #[test]
    fn new_matrices_and_clip_predictions_restart_at_each_member() -> Result<()> {
        let mut entries = [0; 3 * MATRIX];
        entries[12] = 1;
        entries[MATRIX] = 1;
        entries[2 * MATRIX] = 2;
        entries[2 * MATRIX + 12] = 1;
        let mut raw = Vec::new();
        append(&mut raw, &entries);
        append(&mut raw, &[0, 1, 2, 0, 2, 0, 1, 2, 0]);
        append(&mut raw, &[5, 0, 4]);
        for row in [&[u32::MAX, 7, 8, 7][..], &[u32::MAX, 7, 0]] {
            let mut last = 0;
            for &life in row {
                put(&mut raw, zig(life.wrapping_sub(last)));
                last = life;
            }
        }
        let mut filtered = check(5, &raw)?;
        let mut input = &filtered[..];
        get(&mut input)?;
        section(&mut input)?;
        assert_eq!(section(&mut input)?, [0, 0, 0, 1, 3, 1, 2, 3, 1]);
        section(&mut input)?;
        let before = input.len();
        let codes = section(&mut input)?;
        assert!(codes.contains(&0));
        let pos = filtered.len() - before + 1;
        filtered[pos] = 0;
        assert!(decode(5, &filtered).is_err());
        raw.pop();
        assert!(encode(5, &raw).is_err());
        Ok(())
    }

    #[test]
    fn inline_and_long_runs_keep_their_exact_masks() -> Result<()> {
        let mut raw = vec![0, 1, 0, 63, 0, 64, 0, 128, 1];
        for i in 1..512 { put(&mut raw, i); }
        raw.extend_from_slice(&[1, 1, 2, 2, 1]);
        check(8, &raw)?;
        for bad in [&[1, 1, 1, 0, 64][..], &[1, 0, 64], &[2, 0, 0, 2], &[1, 0, 7]] {
            assert!(decode(8, bad).is_err());
        }
        assert!(encode(8, &[0, 0]).is_err());
        assert!(encode(8, &[128, 4]).is_err());
        Ok(())
    }

    #[test]
    fn rejects_invalid_nested_lengths_and_keys() {
        let mut bad = Vec::new();
        put(&mut bad, LIMIT as u64 + 1);
        assert!(decode(5, &bad).is_err());
        let mut raw = Vec::new();
        append(&mut raw, &[0; MATRIX]);
        append(&mut raw, &[1]);
        append(&mut raw, &[1]);
        assert!(encode(5, &raw).is_err());
        let mut raw = vec![0, 0, 10];
        put(&mut raw, u64::MAX);
        assert!(encode(5, &raw).is_err());
    }
}
