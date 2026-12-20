//! Flag 32 interleaves whole motion chains for at most eight neighbours.
//! The directory retains the original member lengths. Sorting changes no
//! bytes, only the order of ranges inside the mask and patch columns.
use super::{COMPRESSED_BLOCK, Row, adaptive::{DRAW, PAIRED}};
use crate::container::{delta::get, motion};
use anyhow::{Result, ensure};
use std::ops::Range;

pub(super) const FLAG: u8 = 32;
pub(super) const CHUNK: usize = 8;
const NODES: usize = COMPRESSED_BLOCK / 88;

pub(super) fn validate_flags(flags: &[u8]) -> Result<()> {
    for group in flags.chunks(CHUNK) {
        if group.iter().any(|&f| f & FLAG != 0) {
            let required = FLAG | DRAW | PAIRED;
            ensure!(group.len() >= 2 && group.iter().all(|&f| f & required == required),
                "Incomplete Demo motion chunk");
        }
    }
    Ok(())
}

pub(super) fn span(rows: &[Row], col: usize) -> Range<usize> {
    rows[0].parts[col].start..rows[rows.len() - 1].parts[col].end
}

// Recover the same stable ordering used by motion.rs without expanding
// any node matrices or allocating the individual changes for a whole chunk.
fn chains(literal: &[u8], refs: &[u8]) -> Result<Vec<(u16, u32, usize, usize)>> {
    ensure!(!refs.is_empty() && refs.len() <= NODES * 3, "Invalid motion chunk references");
    let count = refs.iter().filter(|&&x| x < 128).count();
    ensure!((1..=NODES).contains(&count), "Too many motion chunk nodes");
    let (lengths, _) = motion::chains(count, refs)?;
    let middle = lengths.len() * 38;
    ensure!(middle <= literal.len(), "Short motion chunk literals");
    let (rows, mut cookies) = literal.split_at(middle);
    let mut last = 0u32;
    let mut keys = Vec::new();
    for (id, (row, n)) in rows.as_chunks::<38>().0.iter().zip(lengths).enumerate() {
        let life = if row[12] & 1 != 0 {
            last = last.wrapping_add(motion::read_delta(&mut cookies)?);
            last
        } else { 0 };
        if n > 0 { keys.push((u16::from_le_bytes([row[0], row[1]]), life, id, n)); }
    }
    ensure!(cookies.is_empty() && !keys.is_empty(), "Invalid motion chunk cookies or chains");
    keys.sort_unstable();
    Ok(keys)
}

#[derive(Clone, Default)]
struct Span {
    masks: Range<usize>,
    patches: Range<usize>,
}

pub(super) fn reorder(
    rows: &[Row], literals: &[u8], refs: &[u8], masks: &[u8], patches: &[u8], inverse: bool,
) -> Result<[Vec<u8>; 2]> {
    ensure!((2..=CHUNK).contains(&rows.len()), "Invalid motion chunk length");
    let mut keys = Vec::new();
    let mut ends = Vec::new();
    for row in rows {
        let lit = &literals[row.parts[4].clone()];
        let codes = &refs[row.parts[6].clone()];
        keys.extend(chains(lit, codes)?);
        ends.push(keys.len());
    }
    // Break ties with the original ordinal, i.e. member then local chain.
    let mut order: Vec<_> = (0..keys.len()).collect();
    order.sort_unstable_by_key(|&i| (keys[i].0, keys[i].1, i));
    let mut parts = vec![Span::default(); keys.len()];
    let mut m = masks;
    let mut p = patches;
    for i in 0..keys.len() {
        let id = if inverse { order[i] } else { i };
        let first = masks.len() - m.len();
        let start = patches.len() - p.len();
        for _ in 0..keys[id].3 {
            let mask = get(&mut m)?;
            ensure!(mask < 512, "Invalid motion chunk mask");
            for _ in 0..mask.count_ones() { u32::try_from(get(&mut p)?)?; }
        }
        parts[id] = Span {
            masks: first..masks.len() - m.len(),
            patches: start..patches.len() - p.len(),
        };
    }
    ensure!(m.is_empty() && p.is_empty(), "Trailing motion chunk data");
    let mut start = 0;
    for (row, end) in rows.iter().zip(ends) {
        let entries = &parts[start..end];
        ensure!(entries.iter().map(|part| part.masks.len()).sum::<usize>() == row.parts[7].len()
            && entries.iter().map(|part| part.patches.len()).sum::<usize>() == row.parts[8].len(),
            "Inconsistent motion chunk member lengths");
        start = end;
    }
    let mut bits = Vec::with_capacity(masks.len());
    let mut data = Vec::with_capacity(patches.len());
    for i in 0..keys.len() {
        let part = &parts[if inverse { i } else { order[i] }];
        bits.extend_from_slice(&masks[part.masks.clone()]);
        data.extend_from_slice(&patches[part.patches.clone()]);
    }
    Ok([bits, data])
}

// A seek restores only the aligned chunk containing the requested row.
// Keep the restored ranges in place and never repeat work on a revisit.
pub(super) fn restore(rows: &mut [Row], columns: &mut [Vec<u8>], index: usize) -> Result<()> {
    let first = index / CHUNK * CHUNK;
    let end = (first + CHUNK).min(rows.len());
    let chunk = &mut rows[first..end];
    let masks = span(chunk, 7);
    let patches = span(chunk, 8);
    let [bits, data] = reorder(chunk, &columns[4], &columns[6],
        &columns[7][masks.clone()], &columns[8][patches.clone()], true)?;
    columns[7][masks].copy_from_slice(&bits);
    columns[8][patches].copy_from_slice(&data);
    for row in chunk { row.flags &= !FLAG; }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example(pairs: usize) -> (Vec<Row>, Vec<Vec<u8>>) {
        let mut rows = Vec::new();
        let mut columns = vec![Vec::new(); 10];
        for i in 0..pairs * 2 {
            // The references read A B A B A, so the per-member order
            // contains two changes to the first symbol, then one to B.
            let mut row = Row { flags: FLAG | DRAW | PAIRED, ..Default::default() };
            let mut literal = [0u8; 77];
            literal[0] = 1;
            literal[38] = if i % 2 == 0 { 2 } else { 1 };
            literal[38 + 12] = 1;
            literal[76] = 2;
            let (bits, data): (&[u8], &[u8]) = if i % 2 == 0 {
                (&[1, 2, 129, 2], &[11, 12, 13, 14])
            } else {
                (&[0, 4, 8], &[15, 16])
            };
            for (j, bytes) in [(4, &literal[..]), (6, &[1, 1, 4, 0, 0][..]), (7, bits), (8, data)] {
                let start = columns[j].len();
                columns[j].extend_from_slice(bytes);
                row.parts[j] = start..columns[j].len();
            }
            rows.push(row);
        }
        (rows, columns)
    }

    #[test]
    fn exact_wire_and_seeking_into_partial_chunk() -> Result<()> {
        let (mut rows, mut cols) = example(5);
        let original = cols.clone();
        for chunk in rows.chunks(CHUNK) {
            let m = span(chunk, 7);
            let p = span(chunk, 8);
            let [bits, data] = reorder(chunk, &cols[4], &cols[6],
                &cols[7][m.clone()], &cols[8][p.clone()], false)?;
            if chunk.len() == 2 {
                assert_eq!(bits, [1, 2, 0, 4, 8, 129, 2]);
                assert_eq!(data, [11, 12, 15, 16, 13, 14]);
            }
            cols[7][m].copy_from_slice(&bits);
            cols[8][p].copy_from_slice(&data);
        }
        restore(&mut rows, &mut cols, 9)?;
        assert!(rows.iter().take(8).all(|r| r.flags & FLAG != 0));
        assert!(rows.iter().skip(8).all(|r| r.flags == (DRAW | PAIRED)));
        restore(&mut rows, &mut cols, 2)?;
        assert_eq!(cols, original);
        Ok(())
    }

    #[test]
    fn rejects_invalid_modes_lengths_and_patch_data() {
        let mode = FLAG | DRAW | PAIRED;
        assert!(validate_flags(&[mode; 10]).is_ok());
        assert!(validate_flags(&[mode; 9]).is_err());
        assert!(validate_flags(&[mode, DRAW | PAIRED]).is_err());
        assert!(validate_flags(&[FLAG | DRAW; 2]).is_err());
        assert!(validate_flags(&[DRAW, DRAW | PAIRED]).is_ok());
        let (rows, cols) = example(1);
        let check = |rows: &[Row], m: &[u8], p: &[u8]| {
            reorder(rows, &cols[4], &cols[6], m, p, false)
        };
        assert!(check(&rows, &[128, 4], &cols[8]).is_err());
        assert!(check(&rows, &cols[7], &[255, 255, 255, 255, 16]).is_err());
        assert!(check(&rows, &cols[7], &cols[8][1..]).is_err());
        let mut extra = cols[7].clone();
        extra.push(0);
        assert!(check(&rows, &extra, &cols[8]).is_err());
        let mut bad = rows.clone();
        bad[0].parts[8].end -= 1;
        bad[1].parts[8].start -= 1;
        assert!(check(&bad, &cols[7], &cols[8]).is_err());
        assert!(chains(&cols[4], &[]).is_err());
        assert!(chains(&cols[4], &[0]).is_err());
        assert!(chains(&cols[4], &[1; NODES + 1]).is_err());
    }
}
