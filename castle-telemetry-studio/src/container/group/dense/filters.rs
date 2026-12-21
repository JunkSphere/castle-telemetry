//! Keep group boundaries while exposing related fields to one compressor.
//! Predictions have separate histories for each original group.
use super::{depth, gaps, mixed, tempo, tints, write_fields};
use super::{clock, coordinates, graphics, literals, patches, ranks, write_clock};
use super::{Layout, FIELDS, MEMBERS, LIMIT, number, take, attributes, drawing, decimal, text};
use super::super::{artopt, density, refs, Cache, COLUMNS, DIRECTORY, section};
use crate::container::{LoadControl, qpc};
use anyhow::{Context, Result, ensure};

fn split_text(mut input: &[u8], members: usize, columns: &mut Vec<Vec<u8>>) -> Result<()> {
    let chunks = members.div_ceil(8);
    let start = input;
    number(&mut input)?;
    ensure!(take(&mut input, 1)? == [1], "Expected transposed Log text");
    for _ in 0..chunks * 2 { number(&mut input)?; }
    columns.push(start[..start.len() - input.len()].to_vec());
    for _ in 0..32 {
        let start = input;
        for _ in 0..chunks {
            let n = number(&mut input)?;
            take(&mut input, n)?;
        }
        columns.push(start[..start.len() - input.len()].to_vec());
    }
    ensure!(input.is_empty(), "Extra transposed text");
    Ok(())
}

// A group may mix chunks with and without attribute writes, or use
// the older 21-column rotation. Keep its text section intact in slot 10
// in either case. Joining the tail restores exactly the original section.
fn prepare_text(old: Vec<u8>, count: usize, limit: usize, mode: &mut u8,
                cols: &mut Vec<Vec<u8>>) -> Result<()> {
    let rotated = *mode & 4 != 0;
    let mut candidate = density::regroup(&old, count, limit, rotated)?;
    let mut old = old;
    if !rotated && candidate.is_none() && let Some((bytes, flag)) = density::text(&old, count, limit)? {
        if flag == 4 { candidate = Some(bytes); } else { old = bytes; }
    }
    if let Some(bytes) = candidate.as_deref().or_else(|| rotated.then_some(old.as_slice())) {
        let mut input = bytes;
        number(&mut input)?;
        let variant = take(&mut input, 1)?[0];
        ensure!(variant <= 1, "Unknown text layout");
        if variant == 1 {
            split_text(bytes, count, cols)?;
            *mode |= 4;
            return Ok(());
        }
    }
    cols.push(old);
    cols.resize_with(FIELDS, Vec::new);
    Ok(())
}

// Reuse the verified codec-6 predictors directly. There is no intermediate
// high-level Zstandard compression of the same data here.
fn prepare(mut src: &[u8], count: usize) -> Result<Vec<Vec<u8>>> {
    let data = src;
    let mut dir = section(&mut src, DIRECTORY + count + 1)?;
    let (rows, lengths, limit) = density::layout(&dir, count)?;
    ensure!(dir[0] & 1 != 0, "Missing text chunks");
    let mut cols = vec![Vec::new()];
    let mut remaining = LIMIT;
    for _ in 1..=COLUMNS {
        let part = section(&mut src, remaining)?;
        remaining -= part.len();
        cols.push(part);
    }
    ensure!(src.is_empty(), "Extra Log sections");
    if dir[1..=count].iter().all(|&n| n & (artopt::DEPTH | artopt::TINT) == 0) {
        let mut cache = Cache::parse(data, 0, count, &LoadControl::default(), 6)?;
        artopt::predict(&mut cache, &mut dir)?;
        for i in [4, 6] { cols[i] = std::mem::take(&mut cache.columns[i-1]); }
    }
    // Header literals and both clock models need the original four lanes.
    if dir[0] & 2 != 0 {
        cols[1] = qpc::decode(&cols[1], &rows)?;
        dir[0] &= !2;
    }
    if dir[0] & 8 == 0 && let Some(coded) = refs::encode(&cols[7], &lengths) {
        ensure!(refs::decode(&coded, &lengths)? == cols[7], "Invalid reference prediction");
        cols[7] = coded;
        dir[0] |= 8;
    }
    let old = cols.pop().context("Missing Log text")?;
    prepare_text(old, count, limit, &mut dir[0], &mut cols)?;
    cols[0] = dir;
    ensure!(cols.iter().map(Vec::len).sum::<usize>() <= LIMIT, "Oversized Log group");
    Ok(cols)
}

const OPTIONAL: [usize; 9] = [4, 5, 6, 8, 12, 23, 37, 41, 42];
const ATTR: u64 = 1 << 22;
const CLOCK: u64 = 1 << 1;
const WRITE: u64 = 1 << 16;
const COORD: u64 = 1 << 43;
const PAIR: u64 = (1 << 37) | (1 << 41);
const MODES: [(usize, u64); 4] = [(23, 1 << 44), (42, 1 << 45), (5, 1 << 46), (8, 1 << 47)];
pub(super) const V2: u64 = CLOCK | WRITE | COORD | (15 << 44);

const EXTRA_23: u64 = 1 << 48;
const EXTRA_42: u64 = 1 << 49;
const RANK: u64 = 1 << 7;
const PATCH: u64 = 1 << 50;
const DRAW_PAIR: u64 = (1 << 8) | (1 << 9);
pub(super) const V3: u64 = RANK | EXTRA_23 | EXTRA_42 | PATCH | (1 << 9);

const ENTITIES: u64 = 1 << 51;
const TEMPO: u64 = 1 << 52;
const TINTS: u64 = 1 << 53;
const DEPTH: u64 = 1 << 54;
const PRECISION: u64 = (1 << 36) | (1 << 40);
const MIXED: u64 = 1 << 10;
const GAP: u64 = 1 << 11;
const WRITES: u64 = (1 << 14) | (1 << 15) | (1 << 17) | (1 << 20) | (1 << 21);
pub(super) const V4: u64 = MIXED | PRECISION | ENTITIES | TEMPO | TINTS | DEPTH | GAP | WRITES;

const SYNC: u64 = 1 << 55;
const MOTION: u64 = 1 << 56;
const TIMED: u64 = 1 << 57;
const ADAPTIVE: u64 = 1 << 58;
pub(super) const V5: u64 = SYNC | MOTION | TIMED | ADAPTIVE;

fn extra(index: usize) -> u64 {
    match index { 23 => EXTRA_23, 42 => EXTRA_42, _ => 0 }
}

fn mode(index: usize) -> u64 {
    MODES.iter().find(|&&(i, _)| index == i).map_or(0, |&(_, bit)| bit)
}

pub(super) fn encode(src: &[u8], count: usize) -> Result<(Layout, Vec<Vec<u8>>)> {
    let mut cols = prepare(src, count)?;
    let (rows, _, _) = density::layout(&cols[0], count)?;
    let mut flags = 0u64;
    let mut check = crc32fast::Hasher::new();
    for col in &cols { check.update(col); }
    if mixed::split(&mut cols, count).is_ok() { flags |= MIXED; }
    let original = std::array::from_fn(|i| cols[i].len());
    if !cols[11].is_empty() {
        if let Ok(data) = gaps::encode(&cols) {
            cols[11] = data;
            flags |= GAP;
        }
        // Predict from the unmodified actor attributes and scene references.
        let compact = coordinates::encode_motion(&cols).map(|pair| (pair, MOTION))
            .or_else(|_| coordinates::encode_compact(&cols).map(|pair| (pair, 0)));
        if let Ok(((a, b), mode)) = compact {
            flags |= mode;
            cols[36].clear();
            cols[37] = a;
            cols[40].clear();
            cols[41] = b;
            flags |= COORD | PAIR | PRECISION;
        } else if let Ok((a, b)) = coordinates::encode(&cols) {
            cols[37] = a;
            cols[41] = b;
            flags |= COORD | PAIR;
        }
        if let Ok(coded) = write_clock::encode_sync(&cols, &rows) && coded.len() < cols[16].len() {
            cols[16] = coded;
            flags |= WRITE | SYNC;
        } else if let Ok(coded) = write_clock::encode(&cols) && coded.len() < cols[16].len() {
            cols[16] = coded;
            flags |= WRITE;
        }
        if attributes::transform(&mut cols, false).is_ok() { flags |= ATTR; }
    }
    if !cols[8].is_empty() && !cols[9].is_empty()
        && let Ok([runs, merged]) = patches::encode(&cols[8], &cols[9]) {
        cols[8] = runs;
        cols[9] = merged;
        flags |= PATCH | DRAW_PAIR;
    }
    // Call timing needs the gap counts, original entity ranks and header text.
    if flags & GAP != 0 && let Ok(data) = literals::encode_timed(&cols, count) {
        cols[23] = data;
        flags |= TIMED | EXTRA_23 | (1 << 23);
    }
    for i in OPTIONAL {
        if flags & (1 << i) != 0 || cols[i].is_empty() { continue; }
        if i == 6 && let Ok(data) = tints::encode(&cols[i], &cols[0], count) {
            cols[i] = data;
            flags |= TINTS | (1 << i);
            continue;
        }
        if i == 42 && let Ok(data) = literals::encode_attrs(&cols) {
            cols[i] = data;
            flags |= ENTITIES | EXTRA_42 | (1 << i);
            continue;
        }
        if extra(i) != 0 && let Ok(data) = literals::encode_extra(i, &cols, count) {
            cols[i] = data;
            flags |= extra(i) | (1 << i);
            continue;
        }
        if matches!(i, 23 | 42) && let Ok(data) = literals::encode(i, &cols, count) {
            cols[i] = data;
            flags |= mode(i) | (1 << i);
            continue;
        }
        let result = match i {
            4 | 5 | 6 | 8 => drawing::encode(i, &cols[i], &cols[0], &cols[7], count),
            37 | 41 => decimal::encode(&cols[i - 1], &cols[i]),
            _ => text::encode(i, &cols[i]),
        };
        if let Ok(mut data) = result {
            if i == 5 && flags & (1 << 4) != 0
                && let Ok(value) = depth::encode(&cols[4], &data, &cols[0], count)
            {
                cols[4] = value;
                flags |= DEPTH;
            }
            if matches!(i, 5 | 8) && let Ok(filtered) = graphics::encode(i, &data) {
                flags |= mode(i);
                data = filtered;
            }
            cols[i] = data;
            flags |= 1 << i;
        }
    }
    if let Ok(data) = ranks::encode(&cols[7], &cols[0], count) {
        cols[7] = data;
        flags |= RANK;
    }
    if let Some(coded) = tempo::encode_v5(&cols[1], &rows) && coded.len() < cols[1].len() {
        cols[1] = coded;
        flags |= CLOCK | TEMPO | ADAPTIVE;
    } else if let Some(coded) = tempo::encode(&cols[1], &rows) && coded.len() < cols[1].len() {
        cols[1] = coded;
        flags |= CLOCK | TEMPO;
    } else if let Some(coded) = clock::encode(&cols[1], &rows) && coded.len() < cols[1].len() {
        cols[1] = coded;
        flags |= CLOCK;
    }
    if flags & ATTR != 0 && write_fields::transform(&mut cols, false).is_ok() {
        flags |= WRITES;
    }
    let encoded = std::array::from_fn(|i| cols[i].len());
    let layout = Layout { count, flags, original, encoded };
    layout.validate()?;
    let restored = decode(&layout, cols.clone())?;
    let mut digest = crc32fast::Hasher::new();
    for part in &restored { digest.update(part); }
    ensure!(digest.finalize() == check.finalize(), "Log predictions failed verification");
    Ok((layout, cols))
}

pub(super) fn decode(layout: &Layout, mut cols: Vec<Vec<u8>>) -> Result<Vec<Vec<u8>>> {
    layout.validate()?;
    let Layout { flags, count, original, .. } = *layout;
    ensure!(cols.len() == FIELDS, "Invalid Log column count");
    if flags & WRITES != 0 { write_fields::transform(&mut cols, true)?; }
    if flags & CLOCK != 0 {
        let (rows, _, _) = density::layout(&cols[0], count)?;
        ensure!(cols[0][0] & 2 == 0, "Nested clock prediction");
        cols[1] = if flags & ADAPTIVE != 0 {
            tempo::decode_v5(&cols[1], &rows)?
        } else if flags & TEMPO != 0 {
            tempo::decode(&cols[1], &rows)?
        } else { clock::decode(&cols[1], &rows)? };
        ensure!(cols[1].len() == original[1], "Wrong clock size");
    }
    if flags & SYNC != 0 {
        let (rows, _, _) = density::layout(&cols[0], count)?;
        cols[16] = write_clock::decode_sync(&cols, &cols[16], original[16], &rows)?;
    } else if flags & WRITE != 0 {
        cols[16] = write_clock::decode(&cols, &cols[16], original[16])?;
    }
    if flags & RANK != 0 {
        cols[7] = ranks::decode(&cols[7], &cols[0], count, original[7])?;
    }
    if flags & PATCH != 0 {
        let [masks, deltas] = patches::decode(&cols[8], &cols[9], original[8], original[9])?;
        cols[8] = masks;
        cols[9] = deltas;
    }
    if flags & mode(5) != 0 { cols[5] = graphics::decode(5, &cols[5])?; }
    if flags & DEPTH != 0 { cols[4] = depth::decode(&cols[4], &cols[5], &cols[0], count)?; }
    for i in OPTIONAL {
        if i == 6 && flags & TINTS != 0 {
            cols[i] = tints::decode(&cols[i], original[i], &cols[0], count)?;
            continue;
        }
        if i == 42 && flags & ENTITIES != 0 {
            cols[i] = literals::decode_attrs(&cols, original[i])?;
            continue;
        }
        if i == 8 && flags & PATCH != 0 || i == 23 && flags & TIMED != 0 { continue; }
        if flags & extra(i) != 0 {
            cols[i] = literals::decode_extra(i, &cols, count, original[i])?;
            continue;
        }
        if flags & COORD != 0 && matches!(i, 37 | 41) { continue; }
        if flags & (1 << i) != 0 {
            if i != 5 && flags & mode(i) != 0 {
                if matches!(i, 23 | 42) {
                    cols[i] = literals::decode(i, &cols, count, original[i])?;
                    continue;
                }
                cols[i] = graphics::decode(i, &cols[i])?;
            }
            cols[i] = match i {
                4 | 5 | 6 | 8 => drawing::decode(i, &cols[i], original[i], &cols[0], &cols[7], count)?,
                37 | 41 => decimal::decode(&cols[i - 1], &cols[i], original[i])?,
                _ => text::decode(i, &cols[i], original[i])?,
            };
        }
    }
    if flags & TIMED != 0 {
        cols[23] = literals::decode_timed(&cols, count, original[23])?;
    }
    if flags & ATTR != 0 { attributes::transform(&mut cols, true)?; }
    if flags & PRECISION != 0 {
        let sizes = [original[36], original[37], original[40], original[41]];
        let [a, b, c, d] = if flags & MOTION != 0 {
            coordinates::decode_motion(&cols, sizes)?
        } else { coordinates::decode_compact(&cols, sizes)? };
        cols[36] = a;
        cols[37] = b;
        cols[40] = c;
        cols[41] = d;
    } else if flags & COORD != 0 {
        let (a, b) = coordinates::decode(&cols, [original[37], original[41]])?;
        cols[37] = a;
        cols[41] = b;
    }
    if flags & GAP != 0 { cols[11] = gaps::decode(&cols, original[11])?; }
    ensure!(cols.iter().map(Vec::len).eq(original), "Wrong decoded Log column lengths");
    if flags & MIXED != 0 { mixed::join(&mut cols, count)?; }
    let tail = cols.split_off(10);
    let mut text = Vec::with_capacity(tail.iter().map(Vec::len).sum());
    for part in tail { text.extend_from_slice(&part); }
    cols.push(text);
    Ok(cols)
}

impl Layout {
    pub(super) fn validate(&self) -> Result<()> {
        ensure!(self.flags & COORD == 0 || self.flags & PAIR == PAIR, "Missing coordinate pair");
        for (i, flag) in MODES {
            ensure!(self.flags & flag == 0 || self.flags & (1 << i) != 0, "Missing predictor");
        }
        if self.flags & (PATCH | (1 << 9)) != 0 {
            ensure!(self.flags & (PATCH | DRAW_PAIR | mode(8)) == PATCH | DRAW_PAIR,
                "Invalid mask and patch pair");
        }
        for i in [23, 42] {
            ensure!(self.flags & extra(i) == 0
                || self.flags & (mode(i) | (1 << i)) == 1 << i, "Invalid row layout");
        }
        for (flag, required) in [
            (SYNC, WRITE), (MOTION, PRECISION), (TIMED, EXTRA_23 | GAP), (ADAPTIVE, TEMPO),
            (PRECISION, PRECISION | COORD), (TEMPO, CLOCK), (ENTITIES, EXTRA_42), (TINTS, 1 << 6),
            (DEPTH, (1 << 4) | (1 << 5)), (WRITES, WRITES | ATTR),
        ] {
            ensure!(self.flags & flag == 0 || self.flags & required == required,
                "Incomplete Log predictor dependencies");
        }
        let allowed = OPTIONAL.iter().fold(ATTR | V2 | V3 | V4 | V5, |acc, &i| acc | (1 << i));
        ensure!((2..=MEMBERS).contains(&self.count) && self.flags & !allowed == 0,
            "Invalid dense group flags");
        for lengths in [&self.original, &self.encoded] {
            let mut budget = LIMIT;
            for &n in lengths { budget = budget.checked_sub(n).context("Oversized dense group")?; }
            ensure!(lengths[0] <= DIRECTORY + self.count + 1, "Oversized group directory");
        }
        for i in 0..FIELDS {
            let bit = if i == 39 { 22 } else { i };
            ensure!(self.flags & (1 << bit) != 0 || self.original[i] == self.encoded[i],
                "Unexpected column size change");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_unsplit_and_older_text_sections() -> Result<()> {
        // Unencoded chunks and the plain entity rotation both bypass
        // the predictor that requires all 32 logged columns.
        let mut plain = vec![23, 0, 100];
        plain.extend([0; 21]);
        let mut mixed = vec![45, 0, 100];
        mixed.extend([0; 20]);
        mixed.extend([73, 0, 0, 100, 0, 0, 0, 11, 0, 50]);
        mixed.extend([0; 27]);
        for (initial, count, text) in [(1, 9, vec![2, 7, 2, 8]), (1, 9, mixed), (5, 2, plain)] {
            let mut columns = vec![Vec::new(); 10];
            let mut mode = initial;
            prepare_text(text.clone(), count, 1000, &mut mode, &mut columns)?;
            assert_eq!(mode, initial);
            assert_eq!(columns.len(), FIELDS);
            assert_eq!(columns[10], text);
            assert!(columns[11..].iter().all(Vec::is_empty));
        }
        Ok(())
    }
}
