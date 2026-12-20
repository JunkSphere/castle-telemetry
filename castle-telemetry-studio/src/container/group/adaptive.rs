//! Choose independently between the original and predicted columns for
//! each group. A candidate must round-trip and win on actual stored bytes.
use super::{Batch, COLUMNS, COMPRESSED_BLOCK, LIMIT, Row, chains, clock, section, take};
use crate::container::{ancestry, delta::{get, put}, entity, motion, timing};
use anyhow::{Context, Result, ensure};
use std::ops::Range;

pub(super) const CLOCK: u8 = 1;
pub(super) const PARENT: u8 = 2;
pub(super) const DRAW: u8 = 4;
pub(super) const PAIRED: u8 = 8;
pub(super) const COLOUR: u8 = 16;
const CHUNK: usize = 8;

// Each packet's numeric fields stay local. Entity history spans at most
// eight packets so a seek never builds the full text of the group.
#[derive(Default)]
pub(super) struct Chunks {
    items: Vec<(Range<usize>, bool)>,
    recent: Option<(usize, Vec<u8>)>,
}

impl Chunks {
    pub(super) fn read(bytes: &[u8], count: usize) -> Result<Self> {
        let mut parts = bytes;
        let mut chunks = Self::default();
        for _ in 0..count.div_ceil(CHUNK) {
            let tag = usize::try_from(get(&mut parts)?)?;
            let start = bytes.len() - parts.len();
            take(&mut parts, tag >> 1)?;
            chunks.items.push((start..bytes.len() - parts.len(), tag & 1 != 0));
        }
        ensure!(parts.is_empty(), "Extra Demo text chunks");
        Ok(chunks)
    }

    pub(super) fn member<'a>(&'a mut self, text: &'a [u8], rows: &[Row], i: usize) -> Result<&'a [u8]> {
        let k = i / CHUNK;
        let first = k * CHUNK;
        let range = &rows[first..rows.len().min(first + CHUNK)];
        let start = rows[first].parts[9].start;
        if !self.recent.as_ref().is_some_and(|(id, _)| *id == k) {
            self.recent = None;
            let (part, encoded) = &self.items[k];
            let size = range.last().context("Missing Demo text")?.parts[9].end - start;
            let data = &text[part.clone()];
            let decoded;
            let mut plain = if *encoded {
                decoded = entity::decode(data, size + CHUNK * 4)?;
                decoded.as_slice()
            } else { data };
            let mut joined = Vec::with_capacity(size);
            for row in range {
                let n = row.parts[9].len();
                ensure!(get(&mut plain)? == n as u64, "Inconsistent Demo text lengths");
                joined.extend_from_slice(take(&mut plain, n)?);
            }
            ensure!(plain.is_empty(), "Trailing Demo text");
            self.recent = Some((k, joined));
        }
        let span = &rows[i].parts[9];
        Ok(&self.recent.as_ref().context("Missing Demo text chunk")?.1[span.start-start..span.end-start])
    }
}

fn text_chunks(bytes: &[u8], rows: &[Row]) -> Result<Option<Vec<u8>>> {
    let mut out = Vec::new();
    for chunk in rows.chunks(CHUNK) {
        let mut plain = Vec::new();
        for row in chunk {
            let text = &bytes[row.parts[9].clone()];
            put(&mut plain, text.len() as u64);
            plain.extend_from_slice(text);
        }
        let coded = entity::encode(&plain);
        if let Some(data) = &coded {
            ensure!(entity::decode(data, plain.len())? == plain, "Entity round trip failed");
        }
        let item = coded.as_deref().unwrap_or(&plain);
        put(&mut out, (item.len() as u64 * 2) | u64::from(coded.is_some()));
        out.extend_from_slice(item);
        if out.len() > bytes.len() { return Ok(None); }
    }
    Ok(Some(out))
}

fn compress(column: &[u8], short: bool) -> Result<Vec<u8>> {
    use zstd::zstd_safe::CParameter;
    let mut encoder = zstd::bulk::Compressor::new(9)?;
    for setting in [
        CParameter::WindowLog(27), CParameter::HashLog(19),
        CParameter::ChainLog(20), CParameter::SearchLog(6),
        CParameter::MinMatch(if short { 4 } else { 6 }),
    ] {
        encoder.set_parameter(setting)?;
    }
    let packed = encoder.compress(column)?;
    let mut out = (packed.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(&packed);
    ensure!(section(&mut out.as_slice(), column.len())? == column, "Demo column round trip failed");
    Ok(out)
}

fn directory(rows: &[Row], flags: &[u8], chunks: bool) -> Result<(u32, Vec<u8>)> {
    let mut data = Vec::new();
    let adaptive = chunks || flags.iter().any(|&x| x != 0);
    if adaptive {
        data.push(u8::from(chunks));
        data.extend_from_slice(flags);
    }
    for row in rows {
        for (i, part) in row.parts.iter().enumerate() {
            let n = if i == 9 { part.len() * 2 + usize::from(row.fields) } else { part.len() };
            put(&mut data, n as u64);
        }
    }
    Ok((if adaptive { 6 } else { 5 }, compress(&data, false)?))
}

// Try each aligned motion chunk independently. A chunk must win both
// locally and as part of the final packed group including its directory.
fn order_drawings(
    rows: &[Row], flags: &[u8], drawings: &mut [Vec<u8>], refs: &[u8],
) -> Result<Option<Vec<u8>>> {
    let [literals, masks, patches] = drawings else { return Ok(None) };
    let mut modes = flags.to_vec();
    for (chunk, tags) in rows.chunks(chains::CHUNK).zip(modes.chunks_mut(chains::CHUNK)) {
        if chunk.len() < 2 || tags.iter().any(|&f| f & (DRAW | PAIRED) != (DRAW | PAIRED))
            || chunk.iter().any(|r| r.parts[6].is_empty() || r.parts[7].is_empty())
        {
            continue;
        }
        let m = &mut masks[chains::span(chunk, 7)];
        let p = &mut patches[chains::span(chunk, 8)];
        let [bits, data] = chains::reorder(chunk, literals, refs, m, p, false)?;
        if bits.as_slice() == &*m && data.as_slice() == &*p { continue; }
        let size = |bits: &[u8], data: &[u8]| -> Result<usize> {
            Ok(compress(bits, false)?.len() + compress(data, true)?.len())
        };
        if size(&bits, &data)? >= size(m, p)? { continue; }
        let check = chains::reorder(chunk, literals, refs, &bits, &data, true)?;
        ensure!(check[0].as_slice() == &*m && check[1].as_slice() == &*p, "Motion chunk round trip failed");
        m.copy_from_slice(&bits);
        p.copy_from_slice(&data);
        for tag in tags { *tag |= chains::FLAG; }
    }
    Ok((modes.as_slice() != flags).then_some(modes))
}

impl Batch {
    fn alternative(&self, member: usize, flag: u8) -> Result<Option<Vec<Vec<u8>>>> {
        let part = |i: usize| &self.columns[i][self.rows[member].parts[i].clone()];
        Ok(match flag {
            CLOCK => {
                let original = clock(part(0), true)?;
                let Some(alt) = timing::encode(&original, &[]) else { return Ok(None) };
                ensure!(timing::decode(&alt, &[], COMPRESSED_BLOCK)? == original, "Clock predictor mismatch");
                Some(vec![alt])
            }
            PARENT => {
                let Some(alt) = ancestry::encode(part(3)) else { return Ok(None) };
                ensure!(ancestry::decode(&alt, COMPRESSED_BLOCK)? == part(3), "Parent predictor mismatch");
                Some(vec![alt])
            }
            DRAW => {
                let Some(alt) = motion::encode(part(3), part(4), part(6), part(7), part(8))
                    else { return Ok(None) };
                let check = motion::decode(part(3), &alt[0], part(6), &alt[1], &alt[2], COMPRESSED_BLOCK, true)?;
                ensure!(check[0] == part(4) && check[1] == part(7) && check[2] == part(8),
                    "Motion predictor mismatch");
                Some(Vec::from(alt))
            }
            COLOUR => {
                let mut rows = part(5);
                if rows.is_empty() { return Ok(None); }
                let mut indices = Vec::new();
                let mut values = Vec::new();
                while let Some((&index, tail)) = rows.split_first() {
                    rows = tail;
                    indices.push(index);
                    if index < 128 {
                        let Some((entry, next)) = rows.split_at_checked(16) else { return Ok(None) };
                        values.extend_from_slice(entry);
                        rows = next;
                    }
                }
                indices.append(&mut values);
                ensure!(colours(&indices)? == part(5), "Colour transform mismatch");
                Some(vec![indices])
            }
            _ => None,
        })
    }

    pub(super) fn pack(self, budget: usize) -> Result<Option<(u32, Vec<u8>)>> {
        let count = self.rows.len();
        let mut packed = Vec::with_capacity(COLUMNS);
        for (i, col) in self.columns.iter().enumerate() {
            packed.push(compress(col, matches!(i, 0 | 8))?);
        }
        let baseline = packed.iter().map(Vec::len).sum::<usize>();
        let mut selected = self.rows.clone();
        let mut flags = vec![0u8; count];
        let (_, original_dir) = directory(&self.rows, &flags, false)?;
        let mut size = self.size;
        let mut drawings = None;

        // Measure complete alternatives on the actual recording. The decoder
        // may also encounter a literal fallback anywhere in a selected group.
        for (flag, ids) in [(CLOCK, &[0usize][..]), (PARENT, &[3][..]), (DRAW, &[4, 7, 8][..]), (COLOUR, &[5][..])] {
            let mut columns = vec![Vec::new(); ids.len()];
            let mut rows = selected.clone();
            let mut modes = flags.clone();
            let mut total = size;
            for i in 0..count {
                let mut alt = self.alternative(i, flag)?;
                if let Some(parts) = &alt {
                    let old = ids.iter().map(|&j| rows[i].parts[j].len()).sum::<usize>();
                    let new = parts.iter().map(Vec::len).sum::<usize>();
                    if total - old + new > LIMIT
                        || rows[i].parts.iter().map(Range::len).sum::<usize>() - old + new > COMPRESSED_BLOCK {
                        alt = None;
                    } else {
                        total = total - old + new;
                        modes[i] |= if flag == DRAW { DRAW | PAIRED } else { flag };
                    }
                }
                for (k, &j) in ids.iter().enumerate() {
                    let src = match &alt {
                        Some(parts) => parts[k].as_slice(),
                        None => &self.columns[j][self.rows[i].parts[j].clone()],
                    };
                    let begin = columns[k].len();
                    columns[k].extend_from_slice(src);
                    rows[i].parts[j] = begin..columns[k].len();
                }
            }
            if flags == modes { continue; }
            let mut trial = Vec::new();
            for (&j, column) in ids.iter().zip(&columns) {
                trial.push(compress(column, matches!(j, 0 | 8))?);
            }
            if trial.iter().map(Vec::len).sum::<usize>() < ids.iter().map(|&j| packed[j].len()).sum::<usize>() {
                for (&j, col) in ids.iter().zip(trial) { packed[j] = col; }
                if flag == DRAW { drawings = Some(columns); }
                selected = rows;
                flags = modes;
                size = total;
            }
        }
        let mut chunks = false;
        if let Some(data) = text_chunks(&self.columns[9], &self.rows)? {
            let trial = compress(&data, false)?;
            if trial.len() < packed[9].len() {
                packed[9] = trial;
                chunks = true;
            }
        }
        let (mut codec, mut dir) = directory(&selected, &flags, chunks)?;
        if let Some(mut columns) = drawings
            && let Some(modes) = order_drawings(&selected, &flags, &mut columns, &self.columns[6])?
        {
            let (_, directory) = directory(&selected, &modes, chunks)?;
            let masks = compress(&columns[1], false)?;
            let patches = compress(&columns[2], true)?;
            if directory.len() + masks.len() + patches.len()
                < dir.len() + packed[7].len() + packed[8].len()
            {
                dir = directory;
                packed[7] = masks;
                packed[8] = patches;
            }
        }
        if codec == 6 && dir.len() + packed.iter().map(Vec::len).sum::<usize>() >= original_dir.len() + baseline {
            codec = 5;
            dir = original_dir;
            for (i, col) in self.columns.iter().enumerate() {
                packed[i] = compress(col, matches!(i, 0 | 8))?;
            }
        }
        for column in packed {
            if dir.len() + column.len() + 2 * count >= budget { return Ok(None); }
            dir.extend_from_slice(&column);
        }
        Ok((dir.len() >= count).then_some((codec, dir)))
    }
}

// The original colour format stores a one-byte node index followed by
// eight channels, except when the high bit marks an unavailable sample.
// The total byte count therefore identifies the split without a header.
pub(super) fn colours(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut end = 0;
    let mut used = 0;
    while used < bytes.len() {
        used += if bytes[end] < 128 { 17 } else { 1 };
        end += 1;
    }
    ensure!(used == bytes.len(), "Short colour values");
    let (indices, mut values) = bytes.split_at(end);
    let mut out = Vec::with_capacity(used);
    for &i in indices {
        out.push(i);
        if i < 128 { out.extend_from_slice(take(&mut values, 16)?); }
    }
    Ok(out)
}

#[test]
fn unavailable_colour_does_not_consume_channels() {
    let mut input = vec![1u8, 130, 3];
    input.extend([7; 16]);
    input.extend([9; 16]);
    let mut expected = vec![1];
    expected.extend([7; 16]);
    expected.extend([130, 3]);
    expected.extend([9; 16]);
    assert_eq!(colours(&input).unwrap(), expected);
    assert!(colours(&input[1..12]).is_err());
    assert!(colours(&[0]).is_err());
}
