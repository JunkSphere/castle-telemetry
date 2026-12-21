//! Choose independently between the original and predicted columns for
//! each group. A candidate must round-trip and win on actual stored bytes.
use super::{Batch, COLUMNS, COMPRESSED_BLOCK, LIMIT, Row, chains, clock, section, take};
use crate::container::{ancestry, delta::{get, put}, entity, motion, timing};
use anyhow::{Context, Result, ensure};
use std::{ops::Range, thread};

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
    recent: Option<Recent>,
}

// Keep the member lengths in place. The spans skip their prefixes, so
// encoded chunks need one expansion and plain chunks use the source slice.
struct Recent {
    index: usize,
    decoded: Option<Vec<u8>>,
    spans: [Range<usize>; CHUNK],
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
        let (part, encoded) = self.items.get(k).context("Missing Demo text chunk")?;
        let data = text.get(part.clone()).context("Truncated Demo text chunk")?;
        if !self.recent.as_ref().is_some_and(|chunk| chunk.index == k) {
            self.recent = None;
            let range = &rows[first..rows.len().min(first + CHUNK)];
            let size = range.iter().map(|row| row.parts[9].len()).sum::<usize>();
            let decoded = if *encoded {
                Some(entity::decode(data, size + CHUNK * 4)?)
            } else { None };
            let mut plain = decoded.as_deref().unwrap_or(data);
            let len = plain.len();
            let mut spans = std::array::from_fn(|_| 0..0);
            for (row, span) in range.iter().zip(&mut spans) {
                let n = row.parts[9].len();
                ensure!(get(&mut plain)? == n as u64, "Inconsistent Demo text lengths");
                let start = len - plain.len();
                take(&mut plain, n)?;
                *span = start..len - plain.len();
            }
            ensure!(plain.is_empty(), "Trailing Demo text");
            self.recent = Some(Recent { index: k, decoded, spans });
        }
        let chunk = self.recent.as_ref().context("Missing Demo text chunk")?;
        let bytes = chunk.decoded.as_deref().unwrap_or(data);
        Ok(&bytes[chunk.spans[i - first].clone()])
    }
}

#[test]
fn seek_across_encoded_and_plain_text_without_copying_plain_members() -> Result<()> {
    let mut rows = Vec::new();
    let mut bytes = Vec::new();
    for i in 0..CHUNK + 2 {
        let mut row = Row::default();
        let start = bytes.len();
        if i < CHUNK {
            let line = b"{\"event\":\"entity\",\"uid\":32,\"frame\":7}\n";
            put(&mut bytes, (line.len() * 12 + 256) as u64);
            bytes.extend([0; 7]);
            bytes.extend_from_slice(&line.repeat(12));
        } else if i == CHUNK + 1 {
            bytes.extend([255; 200]);
        }
        row.parts[9] = start..bytes.len();
        rows.push(row);
    }
    let text = text_chunks(&bytes, &rows)?.unwrap();
    let mut chunks = Chunks::read(&text, rows.len())?;
    assert!(chunks.items[0].1 && !chunks.items[1].1);
    for i in [3, 0, 7, 8, 9, 8, 1, 9] {
        let value = chunks.member(&text, &rows, i)?;
        assert_eq!(value, &bytes[rows[i].parts[9].clone()]);
        if i == 9 {
            assert_eq!(value.as_ptr(), text[text.len() - 200..].as_ptr());
        }
    }
    Ok(())
}

#[test]
fn validate_the_whole_text_chunk_before_caching_a_member() -> Result<()> {
    let mut rows = vec![Row::default(); 2];
    rows[0].parts[9] = 0..1;
    rows[1].parts[9] = 1..3;
    for text in [&[8, 1, 42, 1, 9][..], &[8, 1, 42, 2, 9], &[12, 1, 42, 2, 9, 9, 0]] {
        let mut chunks = Chunks::read(text, rows.len())?;
        assert!(chunks.member(text, &rows, 0).is_err());
        assert!(chunks.recent.is_none());
    }
    Ok(())
}

fn text_chunks(bytes: &[u8], rows: &[Row]) -> Result<Option<Vec<u8>>> {
    let mut out = Vec::new();
    let mut plain = Vec::new();
    for chunk in rows.chunks(CHUNK) {
        // A member's length takes at most four ULEB bytes.
        plain.clear();
        plain.reserve_exact(chunk.iter().map(|row| row.parts[9].len() + 4).sum());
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
        if out.len() + item.len() > bytes.len() { return Ok(None); }
        out.extend_from_slice(item);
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
    drop(encoder);
    let mut out = Vec::with_capacity(4 + packed.len());
    out.extend_from_slice(&(packed.len() as u32).to_le_bytes());
    out.extend_from_slice(&packed);
    // Release Zstandard's worst-case output buffer before verification.
    drop(packed);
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
        // Entity prediction and its round trip only read the original rows.
        // Overlap them with the baseline and drawing trials, at most one
        // worker per group. Keep very large text workspaces sequential.
        let parallel = (super::MAX_FRAME..=CHUNK * COMPRESSED_BLOCK).contains(&self.columns[9].len())
            && thread::available_parallelism().is_ok_and(|n| n.get() > 1);
        self.pack_with(budget, parallel)
    }

    fn pack_with(&self, budget: usize, parallel: bool) -> Result<Option<(u32, Vec<u8>)>> {
        let text = || -> Result<Option<Vec<u8>>> {
            text_chunks(&self.columns[9], &self.rows)?.map(|data| compress(&data, false)).transpose()
        };
        if !parallel { return self.pack_columns(budget, text); }
        thread::scope(|scope| {
            let Ok(job) = thread::Builder::new().spawn_scoped(scope, text) else {
                return self.pack_columns(budget, text);
            };
            self.pack_columns(budget, || {
                job.join().map_err(|_| anyhow::anyhow!("Text compression worker stopped"))?
            })
        })
    }

    fn pack_columns(
        &self, budget: usize, text: impl FnOnce() -> Result<Option<Vec<u8>>>,
    ) -> Result<Option<(u32, Vec<u8>)>> {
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
        // The final adaptive directory may erase a column's savings. Retain
        // only replaced, already verified sections when codec 5 could win.
        let keep_original = original_dir.len() + baseline + 2 * count < budget;
        let mut replaced = Vec::new();
        let mut replace = |packed: &mut [Vec<u8>], id: usize, bytes: Vec<u8>| {
            let old = std::mem::replace(&mut packed[id], bytes);
            if keep_original { replaced.push((id, old)); }
        };

        // Measure complete alternatives on the actual recording. The decoder
        // may also encounter a literal fallback anywhere in a selected group.
        for (flag, ids) in [(CLOCK, &[0usize][..]), (PARENT, &[3][..]), (DRAW, &[4, 7, 8][..]), (COLOUR, &[5][..])] {
            let mut columns: Vec<_> = ids.iter()
                .map(|&j| Vec::with_capacity(self.columns[j].len())).collect();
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
                for (&j, col) in ids.iter().zip(trial) { replace(&mut packed, j, col); }
                if flag == DRAW { drawings = Some(columns); }
                selected = rows;
                flags = modes;
                size = total;
            }
        }
        let trial = text()?.filter(|bytes| bytes.len() < packed[9].len());
        let chunks = trial.is_some();
        if let Some(trial) = trial {
            replace(&mut packed, 9, trial);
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
        let mut payload = packed.iter().map(Vec::len).sum::<usize>();
        if codec == 6 && dir.len() + payload >= original_dir.len() + baseline {
            if !keep_original { return Ok(None); }
            codec = 5;
            dir = original_dir;
            for (id, bytes) in replaced { packed[id] = bytes; }
            payload = baseline;
        } else {
            drop(replaced);
        }
        if dir.len() + payload + 2 * count >= budget { return Ok(None); }
        dir.reserve_exact(payload);
        for column in packed {
            dir.extend_from_slice(&column);
        }
        Ok((dir.len() >= count).then_some((codec, dir)))
    }
}

#[test]
fn parallel_text_trial_preserves_group_bytes_budget_and_random_access() -> Result<()> {
    use std::io::Write;
    let mut batch = Batch::default();
    let mut members = Vec::new();
    for i in 0..CHUNK + 1 {
        let mut raw = vec![64];
        raw.extend([2; 64]);
        raw.extend([0; 8]);
        for n in 0..128 {
            writeln!(raw, r#"{{"event":"entity","uid":{},"frame":{},"call_id":{}}}"#,
                n % 8, n % 17, i * 128 + n)?;
        }
        assert!(batch.add(&raw)?);
        members.push(raw);
    }
    assert!(text_chunks(&batch.columns[9], &batch.rows)?.is_some());
    let (codec, bytes) = batch.pack_with(usize::MAX, false)?.unwrap();
    let budget = bytes.len() + 2 * members.len();
    assert!(batch.pack_with(budget, true)?.is_none());
    let (mode, packed) = batch.pack_with(budget + 1, true)?.unwrap();
    assert_eq!(mode, codec);
    assert_eq!(packed, bytes);
    let load = crate::container::LoadControl::default();
    let mut cache = super::Cache::parse(&packed, 0, members.len(), &load, mode)?;
    for (i, raw) in members.iter().enumerate().rev() {
        assert_eq!(cache.restore(i, raw.len())?, raw.as_slice());
    }
    Ok(())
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
