//! Reversible prefilters for the drawing columns. The ordinary group directory
//! still describes the expanded slots. Only the encoder needs column 7 to
//! locate the boundary between matrices and cookie deltas in each member.
use super::super::{COLUMNS, COMPRESSED_BLOCK, DIRECTORY, LIMIT, MEMBERS, adaptive, artopt, refs, take};
use crate::container::delta::{get, put};
use anyhow::{Result, ensure};
use std::{collections::HashMap, io::Write};

const MATRIX: usize = 38;
const TINT: usize = 16;
const MAX_ENTRIES: usize = 1 << 18;

#[derive(Default)]
struct Slot {
    flags: u8,
    len: usize,
    refs: usize,
}

fn layout(index: usize, mut dir: &[u8], count: usize, expected: usize) -> Result<Vec<Slot>> {
    ensure!(matches!(index, 4 | 5 | 6 | 8) && expected <= LIMIT
        && (1..=MEMBERS).contains(&count) && dir.len() <= DIRECTORY + count + 1,
        "Invalid drawing column");
    let modes = take(&mut dir, count + 1)?;
    let mut rows = Vec::with_capacity(count);
    let mut total = 0;
    for &flags in &modes[1..] {
        let mut slot = Slot { flags, ..Default::default() };
        let mut size = 0;
        for i in 1..=COLUMNS {
            let mut n = usize::try_from(get(&mut dir)?)?;
            if i == COLUMNS { n >>= 1; }
            ensure!(n <= COMPRESSED_BLOCK - size, "Oversized drawing member");
            size += n;
            if i == index { slot.len = n; }
            if i == 7 { slot.refs = n; }
        }
        total += size;
        rows.push(slot);
    }
    ensure!(dir.is_empty() && total <= LIMIT && rows.iter().map(|s| s.len).sum::<usize>() == expected,
        "Inconsistent drawing directory");
    Ok(rows)
}

fn section<'a>(src: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = usize::try_from(get(src)?)?;
    take(src, n)
}

// artopt slots have a canonical length prefix and at least one pad byte.
fn unpad(mut src: &[u8]) -> Result<&[u8]> {
    let body = section(&mut src)?;
    ensure!(!src.is_empty() && src.iter().all(|&b| b == 0), "Invalid drawing padding");
    Ok(body)
}

fn masks(mut src: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    while let Some(i) = memchr::memchr(0, src) {
        out.extend_from_slice(&src[..=i]);
        let n = src[i..].iter().take_while(|&&b| b == 0).count();
        put(&mut out, n as u64);
        ensure!(out.len() <= LIMIT, "Oversized mask stream");
        src = &src[i + n..];
    }
    ensure!(src.len() <= LIMIT - out.len(), "Oversized mask stream");
    out.extend_from_slice(src);
    Ok(out)
}

fn restore_masks(mut src: &[u8], mut dst: &mut [u8]) -> Result<()> {
    while let Some(i) = memchr::memchr(0, src) {
        dst.write_all(&src[..i])?;
        src = &src[i + 1..];
        let n = usize::try_from(get(&mut src)?)?;
        ensure!(n > 0 && n <= dst.len(), "Invalid empty mask run");
        dst = &mut dst[n..]; // The entire output starts zeroed.
    }
    ensure!(dst.len() == src.len(), "Incorrect mask length");
    dst.copy_from_slice(src);
    Ok(())
}

// Intern whole records, including the original bits of every float. The
// dictionary is in first-use order and keys are independent of HashMap order.
#[derive(Default)]
struct Table<'a> {
    known: HashMap<&'a [u8], usize>,
    entries: Vec<u8>,
    keys: Vec<u8>,
    meta: Vec<u8>,
    tail: Vec<u8>,
}

impl<'a> Table<'a> {
    fn add(&mut self, record: &'a [u8]) -> Result<()> {
        let next = self.known.len();
        let id = self.known.entry(record).or_insert_with(|| {
            self.entries.extend_from_slice(record);
            next
        });
        ensure!(*id < MAX_ENTRIES, "Too many drawing dictionary entries");
        put(&mut self.keys, *id as u64);
        Ok(())
    }

    fn finish(self) -> Result<Vec<u8>> {
        let n = self.entries.len() + self.keys.len() + self.meta.len() + self.tail.len();
        ensure!(n + 12 <= LIMIT, "Oversized drawing table");
        let mut out = Vec::with_capacity(n + 12);
        for bytes in [&self.entries, &self.keys, &self.meta] {
            put(&mut out, bytes.len() as u64);
            out.extend_from_slice(bytes);
        }
        out.extend_from_slice(&self.tail);
        Ok(out)
    }
}

fn matrices(mut src: &[u8], rows: &[Slot], packed: bool, codes: &[u8]) -> Result<Vec<u8>> {
    let decoded;
    let mut codes = if packed {
        let sizes: Vec<_> = rows.iter().map(|s| s.refs).collect();
        decoded = refs::decode(codes, &sizes)?;
        decoded.as_slice()
    } else { codes };
    let mut table = Table::default();
    for row in rows {
        let mut commands = take(&mut codes, row.refs)?;
        let mut n = 0;
        if row.flags & adaptive::DRAW != 0 {
            while !commands.is_empty() {
                if get(&mut commands)? == 1 { n += 1; }
            }
        }
        ensure!(n <= row.len / MATRIX, "Short matrix column");
        put(&mut table.meta, n as u64);
        for record in take(&mut src, n * MATRIX)?.chunks_exact(MATRIX) {
            table.add(record)?;
        }
        table.tail.extend_from_slice(take(&mut src, row.len - n * MATRIX)?);
    }
    ensure!(codes.is_empty(), "Trailing drawing references");
    table.finish()
}

// A member can begin with an opaque colour-page fragment. If the payload
// cannot be split into complete gap/colour tuples, store it unpadded as-is.
fn tint_records(mut src: &[u8]) -> Result<()> {
    while !src.is_empty() {
        if get(&mut src)? % 3 == 1 { take(&mut src, TINT)?; }
    }
    Ok(())
}

fn tints(mut src: &[u8], rows: &[Slot]) -> Result<Vec<u8>> {
    let mut table = Table::default();
    for row in rows {
        let bytes = take(&mut src, row.len)?;
        if row.flags & artopt::TINT == 0 {
            table.tail.extend_from_slice(bytes);
            continue;
        }
        let mut body = unpad(bytes)?;
        let palette = tint_records(body).is_ok();
        put(&mut table.meta, body.len() as u64);
        table.meta.push(u8::from(palette));
        if !palette {
            table.tail.extend_from_slice(body);
            continue;
        }
        while !body.is_empty() {
            let gap = get(&mut body)?;
            put(&mut table.meta, gap);
            if gap % 3 == 1 { table.add(take(&mut body, TINT)?)?; }
        }
    }
    table.finish()
}

pub(super) fn encode(index: usize, mut src: &[u8], dir: &[u8], codes: &[u8], count: usize) -> Result<Vec<u8>> {
    let rows = layout(index, dir, count, src.len())?;
    match index {
        4 => {
            let mut out = Vec::new();
            for row in rows {
                let bytes = take(&mut src, row.len)?;
                if row.flags & artopt::DEPTH != 0 {
                    let body = unpad(bytes)?;
                    put(&mut out, body.len() as u64);
                    out.extend_from_slice(body);
                } else {
                    out.extend_from_slice(bytes);
                }
            }
            Ok(out)
        }
        5 => matrices(src, &rows, dir[0] & 8 != 0, codes),
        6 => tints(src, &rows),
        8 => masks(src),
        _ => anyhow::bail!("Unknown drawing column"),
    }
}

// Copy a canonical integer verbatim into the bounded destination.
fn integer(src: &mut &[u8], dst: &mut &mut [u8]) -> Result<u64> {
    let before = *src;
    let n = get(src)?;
    dst.write_all(&before[..before.len() - src.len()])?;
    Ok(n)
}

pub(super) fn decode(
    index: usize, mut src: &[u8], expected: usize, dir: &[u8], _codes: &[u8], count: usize,
) -> Result<Vec<u8>> {
    ensure!(src.len() <= LIMIT, "Oversized drawing stream");
    let rows = layout(index, dir, count, expected)?;
    let width = if index == 5 { MATRIX } else { TINT };
    let (entries, mut keys, mut meta) = if matches!(index, 5 | 6) {
        let bytes = section(&mut src)?;
        ensure!(bytes.len() <= expected && bytes.len() % width == 0 && bytes.len() / width <= MAX_ENTRIES,
            "Invalid drawing dictionary");
        (bytes, section(&mut src)?, section(&mut src)?)
    } else { (&[][..], &[][..], &[][..]) };
    let mut out = vec![0; expected];
    if index == 8 {
        restore_masks(src, &mut out)?;
        return Ok(out);
    }
    let mut used = 0;
    let mut entry = |dst: &mut &mut [u8]| -> Result<()> {
        let id = usize::try_from(get(&mut keys)?)?;
        ensure!(id <= used && id < entries.len() / width, "Invalid drawing dictionary key");
        used = used.max(id + 1);
        dst.write_all(&entries[id * width..(id + 1) * width])?;
        Ok(())
    };
    let mut at = 0;
    for row in rows {
        let mut dst = &mut out[at..at + row.len];
        at += row.len;
        match index {
            4 if row.flags & artopt::DEPTH != 0 => {
                let n = usize::try_from(integer(&mut src, &mut dst)?)?;
                ensure!(n < dst.len(), "Invalid depth payload length");
                dst.write_all(take(&mut src, n)?)?;
            }
            5 => {
                let n = usize::try_from(get(&mut meta)?)?;
                ensure!(n <= row.len / MATRIX, "Invalid matrix count");
                for _ in 0..n { entry(&mut dst)?; }
                dst.copy_from_slice(take(&mut src, row.len - n * MATRIX)?);
            }
            6 if row.flags & artopt::TINT != 0 => {
                let n = usize::try_from(integer(&mut meta, &mut dst)?)?;
                ensure!(n < dst.len(), "Invalid tint payload length");
                let mut body = &mut dst[..n];
                match take(&mut meta, 1)?[0] {
                    0 => body.copy_from_slice(take(&mut src, n)?),
                    1 => while !body.is_empty() {
                        if integer(&mut meta, &mut body)? % 3 == 1 { entry(&mut body)?; }
                    },
                    _ => anyhow::bail!("Unknown tint encoding"),
                }
            }
            _ => dst.copy_from_slice(take(&mut src, row.len)?),
        }
    }
    ensure!(keys.is_empty() && meta.is_empty() && src.is_empty() && used * width == entries.len(),
        "Unused drawing data");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directory(index: usize, mode: u8, rows: &[(u8, usize, usize)]) -> Vec<u8> {
        let mut dir = vec![mode];
        dir.extend(rows.iter().map(|r| r.0));
        for &(_, n, codes) in rows {
            for i in 1..=COLUMNS {
                let len = if i == index { n } else if i == 7 { codes } else { 0 };
                put(&mut dir, len as u64);
            }
        }
        dir
    }

    fn round_trip(index: usize, src: &[u8], dir: &[u8], codes: &[u8], count: usize) -> Result<Vec<u8>> {
        let packed = encode(index, src, dir, codes, count)?;
        let restore = |data: &[u8]| decode(index, data, src.len(), dir, &[], count);
        assert_eq!(restore(&packed)?, src);
        for i in 0..packed.len() {
            assert!(restore(&packed[..i]).is_err());
        }
        assert!(restore(&[&packed[..], &[42]].concat()).is_err());
        assert!(decode(index, &packed, src.len() + 1, dir, &[], count).is_err());
        Ok(packed)
    }

    #[test]
    fn matrix_records_and_cookie_tails_survive_member_boundaries() -> Result<()> {
        let mut src = vec![0xff; 3 * MATRIX];
        src.extend_from_slice(&[0, 129, 1, 5]);
        src.extend_from_slice(&[0xff; MATRIX]);
        src.push(42);
        let rows = [(adaptive::DRAW, 3 * MATRIX + 4, 5), (adaptive::DRAW, MATRIX + 1, 3)];
        let codes = [1, 1, 1, 0, 0, 1, 0, 0];
        let packed_refs = refs::encode(&codes, &[5, 3]).unwrap();
        let dir = directory(5, 8, &rows);
        let mut packed = round_trip(5, &src, &dir, &packed_refs, 2)?;
        assert_eq!(packed, encode(5, &src, &directory(5, 0, &rows), &codes, 2)?);
        assert_eq!(packed[0] as usize, MATRIX);
        packed[MATRIX + 2] = 1;
        assert!(decode(5, &packed, src.len(), &dir, &[], 2).is_err());
        assert!(encode(5, &src, &dir, &[], 2).is_err());
        Ok(())
    }

    #[test]
    fn mixed_depth_and_colour_slots_keep_padding_and_opaque_fragments() -> Result<()> {
        let depth = [7, 8, 2, 0xff, 0, 0, 0, 0];
        let dir = directory(4, 0, &[(0, 2, 0), (artopt::DEPTH, 6, 0)]);
        assert_eq!(round_trip(4, &depth, &dir, &[], 2)?, &depth[..5]);
        let mut bad = depth;
        bad[7] = 1;
        assert!(encode(4, &bad, &dir, &[], 2).is_err());
        let dir = directory(6, 0, &[(artopt::TINT, 64, 0), (artopt::TINT, 5, 0), (0, 2, 0)]);
        let mut src = vec![35, 1];
        src.extend_from_slice(&[9; TINT]);
        src.extend_from_slice(&[130, 1]);
        src.extend_from_slice(&[9; TINT]);
        src.resize(64, 0);
        src.extend_from_slice(&[2, 1, 42, 0, 0, 3, 4]);
        let packed = round_trip(6, &src, &dir, &[], 3)?;
        assert_eq!(packed[0] as usize, TINT);
        Ok(())
    }

    #[test]
    fn mask_runs_and_nested_lengths_are_bounded() -> Result<()> {
        let mut masks = vec![0; 500];
        masks[24..27].copy_from_slice(&[128, 2, 4]);
        let dir = directory(8, 0, &[(0, 200, 0), (0, 300, 0)]);
        round_trip(8, &masks, &dir, &[], 2)?;
        for bad in [&[0, 0][..], &[0, 0xff, 0x7f], &[0, 0x81, 0]] {
            assert!(decode(8, bad, 500, &dir, &[], 2).is_err());
        }
        assert!(decode(8, &[], LIMIT + 1, &dir, &[], 2).is_err());
        assert!(decode(8, &[], 0, &[], &[], usize::MAX).is_err());
        let dir = directory(6, 0, &[(artopt::TINT, 10, 0), (0, 0, 0)]);
        for bad in [&[0, 0, 3, 1, 1, 1][..], &[0, 0, 2, 10, 0], &[0xff; 10]] {
            assert!(decode(6, bad, 10, &dir, &[], 2).is_err());
        }
        Ok(())
    }
}
