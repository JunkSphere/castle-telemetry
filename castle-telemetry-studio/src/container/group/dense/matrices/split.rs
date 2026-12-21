//! Version 5 separates the matrix table from its reference stream. The
//! table follows first appearance, so the first use of a rank implicitly
//! assigns its record. This keeps related transforms together even when
//! they have different frequencies. Keep the remaining group tails verbatim.
use super::{Entry, Header, Parts, WIDTH, WINDOW, collect, number, parse, put, restore,
    size, take, visit};
use super::super::{blocks, sorted};
use anyhow::{Context, Result, ensure};
use std::cmp::Reverse;

const MAX_CODES: usize = 12 << 20;
const ESCAPE: usize = 128 + 127 * 256;
const LANES: [(usize, usize); 3] = [(6, 14), (14, 30), (30, WIDTH)];

// The symbol stream stays in order. Its histogram supplies a stable
// permutation of all other fields, with no transmitted index.
fn order(symbols: &[u8]) -> Vec<usize> {
    let mut next = vec![0usize; 1 << 16];
    let ids = symbols.chunks_exact(2).map(|s| usize::from(u16::from_le_bytes([s[0], s[1]])));
    for id in ids.clone() { next[id] += 1; }
    let mut offset = 0;
    for n in &mut next {
        let count = *n;
        *n = offset;
        offset += count;
    }
    let mut permutation = vec![0; offset];
    for (i, id) in ids.enumerate() {
        permutation[next[id]] = i;
        next[id] += 1;
    }
    permutation
}

fn write_table(out: &mut Vec<u8>, entries: &[Entry<'_>]) -> Result<()> {
    let start = out.len();
    for e in entries { out.extend_from_slice(&e.data[..2]); }
    let ids = order(&out[start..]);
    let mut last = None;
    let mut depth = 0;
    for &i in &ids {
        let record = entries[i].data;
        if last != Some(&record[..2]) { depth = 0; }
        let value = u32::from_le_bytes(record[2..6].try_into()?);
        out.extend_from_slice(&value.wrapping_sub(depth).to_le_bytes());
        last = Some(&record[..2]);
        depth = value;
    }
    for (a, b) in LANES {
        for &i in &ids { out.extend_from_slice(&entries[i].data[a..b]); }
    }
    Ok(())
}

fn read_table(mut src: &[u8]) -> Result<Vec<u8>> {
    let mut out = vec![0; src.len()];
    let symbols = take(&mut src, out.len() / WIDTH * 2)?;
    let ids = order(symbols);
    let mut last = None;
    let mut depth = 0u32;
    for &i in &ids {
        let symbol = &symbols[i * 2..i * 2 + 2];
        if last != Some(symbol) { depth = 0; }
        depth = depth.wrapping_add(u32::from_le_bytes(take(&mut src, 4)?.try_into()?));
        out[i * WIDTH..i * WIDTH + 2].copy_from_slice(symbol);
        out[i * WIDTH + 2..i * WIDTH + 6].copy_from_slice(&depth.to_le_bytes());
        last = Some(symbol);
    }
    for (a, b) in LANES {
        for &i in &ids {
            out[i * WIDTH + a..i * WIDTH + b].copy_from_slice(take(&mut src, b - a)?);
        }
    }
    ensure!(src.is_empty(), "Misaligned matrix table");
    Ok(out)
}

fn write_code(out: &mut Vec<u8>, value: usize) {
    if value < 128 {
        out.push(value as u8);
    } else if value < ESCAPE {
        out.push(128 + ((value - 128) >> 8) as u8);
        out.push((value - 128) as u8);
    } else {
        out.push(255);
        put(out, (value - ESCAPE) as u64);
    }
}

fn read_code(src: &mut &[u8]) -> Result<usize> {
    let prefix = usize::from(take(src, 1)?[0]);
    match prefix {
        0..=127 => Ok(prefix),
        255 => ESCAPE.checked_add(number(src)?).context("Oversized matrix distance"),
        _ => Ok(128 + (prefix - 128) * 256 + usize::from(take(src, 1)?[0])),
    }
}

fn split(data: &[u8], lengths: &[usize]) -> Result<(Vec<u8>, Vec<u8>)> {
    let Parts { header: mut out, mut entries, groups } = collect(5, data, lengths)?;
    let mut ranks: Vec<_> = (0..entries.len()).filter(|&i| entries[i].uses > 2).collect();
    ranks.sort_unstable_by_key(|&i| (Reverse(entries[i].uses), i));
    let common = ranks.len();
    for (rank, i) in ranks.into_iter().enumerate() { entries[i].code = rank + 1; }
    put(&mut out, common as u64);
    put(&mut out, entries.len() as u64);
    write_table(&mut out, &entries)?;
    let mut codes = Vec::new();
    let mut rare = 0;
    for (keys, ids, tail) in groups {
        // Once or twice per window, record zero then the distance in
        // rare references alone. Common ranks do not advance this clock.
        visit(keys, &ids, |id| {
            let e = &mut entries[id];
            let value = if e.uses > 2 { e.code } else {
                rare += 1;
                let previous = std::mem::replace(&mut e.code, rare);
                if previous == 0 { 0 } else { common + rare - previous }
            };
            write_code(&mut codes, value);
        })?;
        ensure!(codes.len() <= MAX_CODES, "Too many matrix codes");
        ensure!(tail.len() <= WINDOW - out.len(), "Oversized split matrix tail");
        out.extend_from_slice(tail);
    }
    Ok((out, codes))
}

fn join(data: &[u8], mut codes: &[u8], lengths: &[usize], total: usize) -> Result<Vec<u8>> {
    let Header { layouts, common, table, codes: extra, tails } = parse(data, lengths, total)?;
    ensure!(extra.is_empty(), "Unexpected matrix table bytes");
    let table = read_table(table)?;
    let count = table.len() / WIDTH;
    let mut ranks = vec![None; common];
    let mut rare: Vec<Option<usize>> = Vec::new();
    let mut next = 0;
    let mut first = 0;
    let out = restore(total, layouts, &table, tails, || {
        let value = read_code(&mut codes)?;
        if value > common {
            let i = rare.len().checked_sub(value - common).context("Forward matrix distance")?;
            let id = Option::take(&mut rare[i]).context("Repeated matrix distance")?;
            rare.push(None);
            return Ok(id);
        }
        if value != 0 && let Some(id) = ranks[value - 1] { return Ok(id); }
        let id = next;
        next += 1;
        if value == 0 {
            first += 1;
            ensure!(first <= count - common, "Excess rare matrices");
            rare.push(Some(id));
        } else {
            ranks[value - 1] = Some(id);
        }
        Ok(id)
    })?;
    ensure!(codes.is_empty() && next == count, "Extra split matrix data");
    Ok(out)
}

pub(in super::super) fn pack(data: &[u8], lengths: &[usize]) -> Result<Vec<u8>> {
    let (table, codes) = split(data, lengths)?;
    let mut out = Vec::new();
    put(&mut out, table.len() as u64);
    out.extend_from_slice(&blocks::pack(&table, 5)?);
    let encoded = sorted::encode(&codes)?;
    ensure!(encoded.len() < codes.len(), "Incompressible matrix references");
    put(&mut out, codes.len() as u64);
    put(&mut out, encoded.len() as u64);
    out.extend_from_slice(&encoded);
    Ok(out)
}

pub(in super::super) fn unpack(src: &mut &[u8], lengths: &[usize]) -> Result<Vec<u8>> {
    let total = size(5, lengths)?;
    let n = number(src)?;
    ensure!(n <= total + 10, "Oversized split matrix table");
    let table = blocks::unpack(src, n, None)?;
    let raw = number(src)?;
    let len = number(src)?;
    ensure!(len < raw && raw <= MAX_CODES && raw <= total * 4, "Invalid matrix stream size");
    let codes = sorted::decode(take(src, len)?, raw)?;
    join(&table, &codes, lengths, total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(entries: &[(u16, u32)], keys: &[u8], tail: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        put(&mut out, 100);
        put(&mut out, (entries.len() * WIDTH) as u64);
        for &(symbol, depth) in entries {
            out.extend_from_slice(&symbol.to_le_bytes());
            out.extend_from_slice(&depth.to_le_bytes());
            for i in 6..WIDTH { out.push((depth as u8).wrapping_add(i as u8)); }
        }
        put(&mut out, keys.len() as u64);
        out.extend_from_slice(keys);
        out.extend_from_slice(tail);
        out
    }

    #[test]
    fn shared_symbols_depth_wrap_and_rare_distances() -> Result<()> {
        let a = (256, u32::MAX);
        let b = (7, 8);
        let c = (256, 0);
        let d = (1, 10);
        let first = group(&[a, b, c, d], &[0, 0, 1, 0, 0, 1, 4], &[5, 8]);
        let last = group(&[d, a, b], &[0, 0, 0, 1, 1, 1, 1], &[3]);
        let lengths = [first.len(), last.len()];
        let data = [first, last].concat();
        let (table, codes) = split(&data, &lengths)?;
        assert_eq!(join(&table, &codes, &lengths, data.len())?, data);
        for i in 0..codes.len() {
            assert!(join(&table, &codes[..i], &lengths, data.len()).is_err());
        }
        let mut invalid = codes;
        invalid[0] = 3;
        assert!(join(&table, &invalid, &lengths, data.len()).is_err());
        Ok(())
    }

    #[test]
    fn escaped_codes_and_invalid_repeats() -> Result<()> {
        for value in [0, 127, 128, 383, 384, ESCAPE - 1, ESCAPE, 1 << 20] {
            let mut buf = Vec::new();
            write_code(&mut buf, value);
            let mut src = buf.as_slice();
            assert_eq!(read_code(&mut src)?, value);
            assert!(src.is_empty());
            buf.pop();
            assert!(read_code(&mut buf.as_slice()).is_err());
        }
        let data = group(&[(7, 1), (8, 2)], &[0, 0, 1, 2], &[]);
        let lengths = [data.len()];
        let (table, codes) = split(&data, &lengths)?;
        assert_eq!(codes, [0, 0, 2, 2]);
        assert!(join(&table, &[0, 0, 2, 3], &lengths, data.len()).is_err());
        assert!(join(&table, &[0, 0, 2, 1], &lengths, data.len()).is_err());
        Ok(())
    }

    #[test]
    fn framed_split_round_trip_and_size_checks() -> Result<()> {
        let mut keys = vec![0, 0, 0];
        keys.extend([1, 2, 3, 2].repeat(4096));
        let raw = group(&[(3, 7), (2, 9), (3, 8)], &keys, &[7; 250]);
        let lengths = [raw.len()];
        let mut packed = pack(&raw, &lengths)?;
        let mut src = packed.as_slice();
        assert_eq!(unpack(&mut src, &lengths)?, raw);
        assert!(src.is_empty());
        packed.pop();
        assert!(unpack(&mut packed.as_slice(), &lengths).is_err());
        assert!(unpack(&mut packed.as_slice(), &[3]).is_err());
        let mut invalid = vec![0, 0];
        put(&mut invalid, (MAX_CODES + 1) as u64);
        invalid.push(1);
        assert!(unpack(&mut invalid.as_slice(), &lengths).is_err());
        Ok(())
    }
}
