//! A member can start partway through a colour page. Separate the exact
//! leading fragment before coding the remaining changes by gap and colour.
//! The decoder uses stored lengths and never needs to guess that boundary.
use super::super::{COLUMNS, COMPRESSED_BLOCK, LIMIT, MEMBERS, artopt, take};
use super::{number, put};
use anyhow::{Result, ensure};
use std::collections::HashMap;

const WIDTH: usize = 16;
const PALETTE: usize = 1 << 16;
const MAX_GAP: usize = COMPRESSED_BLOCK / 88;

fn layout(mut dir: &[u8], count: usize, expected: usize) -> Result<Vec<(bool, usize)>> {
    ensure!((2..=MEMBERS).contains(&count) && expected <= LIMIT, "Invalid tint group");
    let modes = take(&mut dir, count + 1)?;
    let mut rows = Vec::with_capacity(count);
    let mut left = expected;
    for &flags in &modes[1..] {
        for i in 1..=COLUMNS {
            let len = number(&mut dir)?;
            if i == 6 {
                ensure!(len <= COMPRESSED_BLOCK && len <= left, "Invalid tint slot");
                rows.push((flags & artopt::TINT != 0, len));
                left -= len;
            }
        }
    }
    ensure!(dir.is_empty() && left == 0, "Incorrect tint directory");
    Ok(rows)
}

fn section<'a>(src: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = number(src)?;
    take(src, n)
}

fn valid(mut body: &[u8]) -> Result<()> {
    while !body.is_empty() {
        let code = number(&mut body)?;
        ensure!(code / 3 <= MAX_GAP, "Unsupported tint gap");
        if code % 3 == 1 { take(&mut body, WIDTH)?; }
    }
    Ok(())
}

// A page contains at most 28 nodes. Each explicit index is followed by
// one colour unless its high bit denotes a missing sample. If no complete
// suffix is recognised, pass the entire payload through literally.
fn fragment(body: &[u8]) -> usize {
    let mut rest = body;
    let mut next = 0;
    let mut budget = (29 * body.len()).min(COMPRESSED_BLOCK);
    while !rest.is_empty() && rest.len() <= budget {
        budget -= rest.len();
        if valid(rest).is_ok() { return body.len() - rest.len(); }
        let tag = rest[0];
        let index = tag & 127;
        if !(next..28).contains(&index) { break; }
        next = index + 1;
        if take(&mut rest, if tag < 128 { 1 + WIDTH } else { 1 }).is_err() { break; }
    }
    body.len()
}

pub(super) fn encode(mut src: &[u8], dir: &[u8], count: usize) -> Result<Vec<u8>> {
    let rows = layout(dir, count, src.len())?;
    let [mut meta, mut table, mut gaps, mut keys, mut raw]: [Vec<u8>; 5] = Default::default();
    let mut known = HashMap::new();
    for (tinted, len) in rows {
        let mut slot = take(&mut src, len)?;
        if !tinted {
            raw.extend_from_slice(slot);
            continue;
        }
        let mut body = section(&mut slot)?;
        ensure!(!slot.is_empty() && slot.iter().all(|&b| b == 0), "Invalid tint padding");
        let prefix = fragment(body);
        put(&mut meta, body.len() as u64);
        put(&mut meta, prefix as u64);
        raw.extend_from_slice(take(&mut body, prefix)?);
        while !body.is_empty() {
            let code = number(&mut body)?;
            put(&mut gaps, (code / 3) as u64);
            let key = if code % 3 == 1 {
                let record = take(&mut body, WIDTH)?;
                let id = known.len();
                let index = *known.entry(record).or_insert_with(|| {
                    table.extend_from_slice(record);
                    id
                });
                ensure!(index < PALETTE, "Too many tint colours");
                index + 2
            } else { code % 3 / 2 };
            put(&mut keys, key as u64);
        }
        ensure!(meta.len() + table.len() + gaps.len() + keys.len() + raw.len() <= LIMIT,
            "Oversized tint streams");
    }
    let len = meta.len() + table.len() + gaps.len() + keys.len() + raw.len();
    ensure!(len + 16 <= LIMIT, "Oversized tint filter");
    let mut out = Vec::with_capacity(len + 16);
    for column in [&meta, &table, &gaps, &keys] {
        put(&mut out, column.len() as u64);
        out.extend_from_slice(column);
    }
    out.extend_from_slice(&raw);
    Ok(out)
}

pub(super) fn decode(mut src: &[u8], expected: usize, dir: &[u8], count: usize) -> Result<Vec<u8>> {
    ensure!(src.len() <= LIMIT, "Oversized tint input");
    let rows = layout(dir, count, expected)?;
    let mut meta = section(&mut src)?;
    let table = section(&mut src)?;
    let mut gaps = section(&mut src)?;
    let mut keys = section(&mut src)?;
    ensure!(table.len() % WIDTH == 0 && table.len() <= PALETTE * WIDTH && table.len() <= expected,
        "Invalid tint palette");
    let mut out = Vec::with_capacity(expected);
    let mut used = 0;
    for (tinted, len) in rows {
        let end = out.len() + len;
        if !tinted {
            out.extend_from_slice(take(&mut src, len)?);
            continue;
        }
        let n = number(&mut meta)?;
        let prefix = number(&mut meta)?;
        ensure!(prefix <= n && n < len, "Invalid tint prefix");
        put(&mut out, n as u64);
        let stop = out.len() + n;
        ensure!(stop < end, "Missing tint padding");
        out.extend_from_slice(take(&mut src, prefix)?);
        while out.len() < stop {
            let gap = number(&mut gaps)?;
            let key = number(&mut keys)?;
            ensure!(gap <= MAX_GAP && key <= used + 2, "Invalid tint code");
            let code = gap * 3 + match key { 0 => 0, 1 => 2, _ => 1 };
            let width = (usize::BITS - code.leading_zeros()).max(1).div_ceil(7) as usize;
            ensure!(width <= stop - out.len(), "Truncated tint code");
            put(&mut out, code as u64);
            if key >= 2 {
                let at = (key - 2) * WIDTH;
                ensure!(at < table.len() && WIDTH <= stop - out.len(), "Invalid tint entry");
                out.extend_from_slice(&table[at..at + WIDTH]);
                used = used.max(key - 1);
            }
        }
        out.resize(end, 0);
    }
    ensure!(meta.is_empty() && gaps.is_empty() && keys.is_empty() && src.is_empty()
        && used * WIDTH == table.len(), "Unused tint data");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directory() -> Vec<u8> {
        let mut dir = vec![0, artopt::TINT, 0, artopt::TINT, artopt::TINT];
        for len in [64, 4, 4, 6] { dir.extend([0, 0, 0, 0, 0, len, 0, 0, 0, 0]); }
        dir
    }

    #[test]
    fn a_partial_colour_page_can_precede_repeated_tints() -> Result<()> {
        let dir = directory();
        let mut src = vec![37, 128, 1];
        src.extend([0xff; WIDTH]);
        src.extend([4]);
        src.extend([0xff; WIDTH]);
        src.extend([0, 2]);
        assert_eq!(src.len(), 38);
        assert_eq!(fragment(&src[1..]), 1);
        src.resize(64, 0);
        src.extend([3, 2, 0, 1, 0, 0, 0, 0, 2, 1, 7, 0, 0, 0]);
        let packed = encode(&src, &dir, 4)?;
        assert_eq!(decode(&packed, src.len(), &dir, 4)?, src);
        for i in 0..packed.len() {
            assert!(decode(&packed[..i], src.len(), &dir, 4).is_err());
        }
        let mut data = packed.as_slice();
        section(&mut data)?;
        assert_eq!(section(&mut data)?.len(), WIDTH);
        section(&mut data)?;
        let offset = packed.len() - data.len() + 1;
        let mut bad = packed;
        bad[offset] = 3;
        assert!(decode(&bad, src.len(), &dir, 4).is_err());
        Ok(())
    }

    #[test]
    fn rejects_bad_padding_lengths_and_trailing_data() -> Result<()> {
        let dir = directory();
        let mut raw = [0; 78];
        let mut packed = encode(&raw, &dir, 4)?;
        assert_eq!(decode(&packed, raw.len(), &dir, 4)?, raw);
        packed.push(0);
        assert!(decode(&packed, raw.len(), &dir, 4).is_err());
        raw[60] = 1;
        assert!(encode(&raw, &dir, 4).is_err());
        assert!(decode(&[0; 4], usize::MAX, &dir, 4).is_err());
        assert!(decode(&[0xff; 10], raw.len(), &dir, 4).is_err());
        Ok(())
    }
}
