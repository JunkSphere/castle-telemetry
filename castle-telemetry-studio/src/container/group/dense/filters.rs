//! Keep group boundaries while exposing related fields to one compressor.
//! Predictions have separate histories for each original group.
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
    if dir[0] & 2 == 0 && let Some(coded) = qpc::encode(&cols[1], &rows)
        && coded.len() <= cols[1].len()
    {
        ensure!(qpc::decode(&coded, &rows)? == cols[1], "Invalid clock prediction");
        cols[1] = coded;
        dir[0] |= 2;
    }
    if dir[0] & 8 == 0 && let Some(coded) = refs::encode(&cols[7], &lengths) {
        ensure!(refs::decode(&coded, &lengths)? == cols[7], "Invalid reference prediction");
        cols[7] = coded;
        dir[0] |= 8;
    }
    let old = cols.pop().context("Missing Log text")?;
    let rotated = dir[0] & 4 != 0;
    let text = if let Some(bytes) = density::regroup(&old, count, limit, rotated)? {
        bytes
    } else if rotated {
        old
    } else {
        let (bytes, mode) = density::text(&old, count, limit)?.context("No text transform")?;
        ensure!(mode == 4, "Untransposed text");
        bytes
    };
    dir[0] |= 4;
    cols[0] = dir;
    split_text(&text, count, &mut cols)?;
    ensure!(cols.iter().map(Vec::len).sum::<usize>() <= LIMIT, "Oversized Log group");
    Ok(cols)
}

const OPTIONAL: [usize; 9] = [4, 5, 6, 8, 12, 23, 37, 41, 42];
const ATTR: u64 = 1 << 22;

pub(super) fn encode(src: &[u8], count: usize) -> Result<(Layout, Vec<Vec<u8>>)> {
    let mut cols = prepare(src, count)?;
    let original = std::array::from_fn(|i| cols[i].len());
    let mut flags = 0u64;
    let mut check = crc32fast::Hasher::new();
    for col in &cols { check.update(col); }
    if attributes::transform(&mut cols, false).is_ok() { flags |= ATTR; }
    for i in OPTIONAL {
        let result = match i {
            4 | 5 | 6 | 8 => drawing::encode(i, &cols[i], &cols[0], &cols[7], count),
            37 | 41 => decimal::encode(&cols[i - 1], &cols[i]),
            _ => text::encode(i, &cols[i]),
        };
        if let Ok(data) = result {
            cols[i] = data;
            flags |= 1 << i;
        }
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
    for i in OPTIONAL {
        if flags & (1 << i) != 0 {
            cols[i] = match i {
                4 | 5 | 6 | 8 => drawing::decode(i, &cols[i], original[i], &cols[0], &cols[7], count)?,
                37 | 41 => decimal::decode(&cols[i - 1], &cols[i], original[i])?,
                _ => text::decode(i, &cols[i], original[i])?,
            };
        }
    }
    if flags & ATTR != 0 { attributes::transform(&mut cols, true)?; }
    ensure!(cols.iter().map(Vec::len).eq(original), "Wrong decoded Log column lengths");
    let tail = cols.split_off(10);
    let mut text = Vec::with_capacity(tail.iter().map(Vec::len).sum());
    for part in tail { text.extend_from_slice(&part); }
    cols.push(text);
    Ok(cols)
}

impl Layout {
    pub(super) fn validate(&self) -> Result<()> {
        let allowed = OPTIONAL.iter().fold(ATTR, |acc, &i| acc | (1 << i));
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
