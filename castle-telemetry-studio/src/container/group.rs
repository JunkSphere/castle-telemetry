//! Codecs 5 and 6 store like columns of neighbouring codec 4 blocks together.
//! A seek reads one group, restores up to eight members of shared drawing
//! and text data, then expands just the requested block. CRCs stay local.
mod adaptive;
mod artopt;
mod density;
mod refs;
mod chains;
pub(crate) mod strong;
use super::{ancestry, motion, timing, COMPRESSED_BLOCK, Container, MAX_FRAME, Packet, delta::{get, put}, fields};
use anyhow::{Context, Result, ensure};
use std::{
    io::{BufWriter, Read, Seek, SeekFrom, Write},
    ops::Range,
    path::Path,
};
use tempfile::NamedTempFile;

const MEMBERS: usize = 64;
const LIMIT: usize = 192 * MAX_FRAME;
const COLUMNS: usize = 10; // qpc, seq, tick, parent, literal, colour, ref, mask, patch, text
const DIRECTORY: usize = MEMBERS * COLUMNS * 4;

fn take<'a>(src: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (bytes, tail) = src.split_at_checked(n).context("Truncated Demo group")?;
    *src = tail;
    Ok(bytes)
}

// Adjacent QPC deltas often alternate in sign. Their sum is the distance
// from two events back. Keep the first delta and reverse by subtraction.
fn clock(mut src: &[u8], inverse: bool) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(src.len());
    let mut last = 0;
    while !src.is_empty() {
        let code = get(&mut src)?;
        let d = (code >> 1) ^ 0u64.wrapping_sub(code & 1);
        let v = if inverse { d.wrapping_sub(last) } else { d.wrapping_add(last) };
        last = if inverse { v } else { d };
        put(&mut out, (v << 1) ^ 0u64.wrapping_sub(v >> 63));
        ensure!(out.len() <= COMPRESSED_BLOCK, "Oversized Demo clock");
    }
    Ok(out)
}

#[derive(Clone, Default)]
struct Row {
    flags: u8,
    parts: [Range<usize>; COLUMNS],
    fields: bool,
}

pub(super) struct Cache {
    first: usize,
    rows: Vec<Row>,
    columns: Vec<Vec<u8>>,
    chunks: Option<adaptive::Chunks>,
}

fn section(src: &mut &[u8], limit: usize) -> Result<Vec<u8>> {
    use zstd::zstd_safe::{find_frame_compressed_size, get_frame_content_size};
    let n = u32::from_le_bytes(take(src, 4)?.try_into()?) as usize;
    let data = take(src, n)?;
    ensure!(data.starts_with(&[0x28, 0xb5, 0x2f, 0xfd])
        && find_frame_compressed_size(data) == Ok(n), "Invalid Demo section boundary");
    let len = get_frame_content_size(data).ok().flatten().context("Missing Demo section size")?;
    ensure!(len <= limit as u64, "Oversized Demo section");
    let out = zstd::bulk::decompress(data, (len as usize).max(1))?;
    ensure!(out.len() as u64 == len, "Wrong Demo section length");
    Ok(out)
}

impl Cache {
    fn read(c: &mut Container, id: usize) -> Result<Self> {
        let mut tag = [0u8; 2];
        c.source.seek(SeekFrom::Start(c.frames[id].offset))?;
        c.source.read_exact(&mut tag)?;
        let [at, count] = tag.map(usize::from);
        let first = id.checked_sub(at).context("Missing Demo group start")?;
        ensure!((2..=MEMBERS).contains(&count) && at < count && count <= c.frames.len() - first,
            "Invalid or incomplete Demo group");
        let codec = c.frames[id].codec;
        let frames = &c.frames[first..first+count];
        let mut data = Vec::with_capacity(frames.iter().map(|f| f.stored).sum());
        for (i, f) in frames.iter().enumerate() {
            c.load.check()?;
            ensure!(f.codec == codec && f.stored >= 3, "Inconsistent Demo group");
            c.source.seek(SeekFrom::Start(f.offset))?;
            c.source.read_exact(&mut tag)?;
            ensure!(tag == [i as u8, count as u8], "Out-of-order Demo group");
            let start = data.len();
            data.resize(start + f.stored - 2, 0);
            c.source.read_exact(&mut data[start..])?;
        }
        Self::parse(&data, first, count, &c.load, codec)
    }

    fn parse(mut src: &[u8], first: usize, count: usize, load: &super::LoadControl, codec: u32) -> Result<Self> {
        let directory = section(&mut src, DIRECTORY + if codec == 6 { count + 1 } else { 0 })?;
        let mut dir = directory.as_slice();
        let plain = [0u8; MEMBERS + 1];
        let modes = if codec == 6 { take(&mut dir, count + 1)? } else { &plain[..count+1] };
        ensure!(modes[0] <= 15 && (modes[0] & 4 == 0 || modes[0] & 1 != 0) && modes[1..].iter().all(|&n| {
            (n & artopt::DEPTH == 0 || n & adaptive::PARENT != 0)
                && (n & adaptive::PAIRED == 0 || n & adaptive::DRAW != 0)
        }), "Unknown Demo predictor");
        chains::validate_flags(&modes[1..])?;
        let mut offsets = [0; COLUMNS];
        let mut rows = Vec::with_capacity(count);
        for &flags in &modes[1..] {
            let mut size = 0;
            let mut row = Row { flags, ..Default::default() };
            for (i, offset) in offsets.iter_mut().enumerate() {
                let mut n = usize::try_from(get(&mut dir)?)?;
                if i == COLUMNS - 1 {
                    row.fields = n & 1 != 0;
                    n >>= 1;
                }
                ensure!(n <= COMPRESSED_BLOCK - size, "Oversized Demo group member");
                size += n;
                row.parts[i] = *offset..*offset + n;
                *offset += n;
            }
            rows.push(row);
        }
        ensure!(dir.is_empty() && offsets.iter().sum::<usize>() <= LIMIT, "Invalid Demo directory");
        let mut columns = Vec::with_capacity(COLUMNS);
        for (i, n) in offsets.into_iter().enumerate() {
            load.check()?;
            let mut bytes = section(&mut src, n)?;
            if i == 0 && modes[0] & 2 != 0 {
                let layout: Vec<_> = rows.iter().map(|row| (row.flags, row.parts[0].len())).collect();
                bytes = super::qpc::decode(&bytes, &layout)?;
            } else if i == 6 && modes[0] & 8 != 0 {
                let sizes: Vec<_> = rows.iter().map(|row| row.parts[6].len()).collect();
                bytes = refs::decode(&bytes, &sizes)?;
            } else if i == 9 && modes[0] & 4 != 0 {
                bytes = density::unrotate(&bytes, count, n)?;
            }
            ensure!((i == 9 && modes[0] & 1 != 0) || bytes.len() == n, "Wrong Demo column length");
            columns.push(bytes);
        }
        ensure!(src.is_empty(), "Trailing Demo group data");
        let chunks = if modes[0] & 1 != 0 {
            Some(adaptive::Chunks::read(&columns[9], count)?)
        } else { None };
        Ok(Self { first, rows, columns, chunks })
    }

    fn restore(&mut self, id: usize, raw: usize) -> Result<Vec<u8>> {
        let index = id - self.first;
        if self.rows[index].flags & chains::FLAG != 0 {
            chains::restore(&mut self.rows, &mut self.columns, index)?;
        }
        let row = &self.rows[index];
        let mut parts: [&[u8]; COLUMNS] =
            std::array::from_fn(|i| if i == 9 { &[][..] } else { &self.columns[i][row.parts[i].clone()] });
        let qpc = if row.flags & adaptive::CLOCK != 0 {
            timing::decode(parts[0], &[], raw)?
        } else { clock(parts[0], true)? };
        parts[0] = &qpc;
        let text = if let Some(chunks) = &mut self.chunks {
            chunks.member(&self.columns[9], &self.rows, index)?
        } else { &self.columns[9][row.parts[9].clone()] };
        let depths;
        if row.flags & artopt::DEPTH != 0 {
            depths = artopt::depths(parts[3], parts[6])?;
            parts[3] = &depths;
        }
        let parents;
        if row.flags & adaptive::PARENT != 0 {
            parents = ancestry::decode(parts[3], raw)?;
            parts[3] = &parents;
        }
        let colours;
        if row.flags & artopt::TINT != 0 {
            colours = artopt::tints(parts[5], parts[6], text, row.fields)?;
            parts[5] = &colours;
        } else if row.flags & adaptive::COLOUR != 0 {
            colours = adaptive::colours(parts[5])?;
            parts[5] = &colours;
        }
        let drawings;
        if row.flags & adaptive::DRAW != 0 {
            drawings = motion::decode(parts[3], parts[4], parts[6], parts[7], parts[8], raw, row.flags & adaptive::PAIRED != 0)?;
            parts[4] = &drawings[0];
            parts[7] = &drawings[1];
            parts[8] = &drawings[2];
        }
        let mut out = Vec::new();
        for src in &parts[..COLUMNS-1] {
            put(&mut out, src.len() as u64);
            ensure!(out.len() + src.len() <= raw, "Oversized Demo scene");
            out.extend_from_slice(src);
        }
        if row.fields {
            out.extend_from_slice(&fields::decode(text, raw - out.len())?);
        } else {
            ensure!(out.len() + text.len() <= raw, "Oversized Demo text");
            out.extend_from_slice(text);
        }
        Ok(out)
    }
}

pub(super) fn packet(c: &mut Container, id: usize) -> Result<Packet> {
    if !c.group.as_ref().is_some_and(|g| (g.first..g.first + g.rows.len()).contains(&id)) {
        c.group = None;
        c.group = Some(Cache::read(c, id)?);
    }
    let frame = c.frames[id].clone();
    let packed = c.group.as_mut().context("Missing Demo group")?.restore(id, frame.raw)?;
    Ok(Packet { frame, packed })
}

#[derive(Default)]
struct Batch {
    columns: [Vec<u8>; COLUMNS],
    rows: Vec<Row>,
    size: usize,
}

impl Batch {
    fn add(&mut self, mut bytes: &[u8]) -> Result<bool> {
        let mut parts: [&[u8]; COLUMNS] = [&[]; COLUMNS];
        for part in &mut parts[..COLUMNS-1] {
            let n = usize::try_from(get(&mut bytes)?)?;
            *part = take(&mut bytes, n)?;
        }
        let Ok(qpc) = clock(parts[0], false) else { return Ok(false) };
        ensure!(clock(&qpc, true)? == parts[0], "Demo clock round trip failed");
        parts[0] = &qpc;
        let coded = fields::encode(bytes);
        if let Some(text) = &coded {
            ensure!(fields::decode(text, bytes.len())? == bytes, "Demo field round trip failed");
        }
        parts[COLUMNS-1] = coded.as_deref().unwrap_or(bytes);
        let extra = parts.iter().map(|p| p.len()).sum::<usize>();
        if extra > COMPRESSED_BLOCK || self.size + extra > LIMIT { return Ok(false); }
        let mut row = Row { fields: coded.is_some(), ..Default::default() };
        for (i, part) in parts.into_iter().enumerate() {
            let begin = self.columns[i].len();
            self.columns[i].extend_from_slice(part);
            row.parts[i] = begin..self.columns[i].len();
        }
        self.rows.push(row);
        self.size += extra;
        Ok(true)
    }
}

// RNG frames stay independently decodable. If the record layout is unknown
// or prediction costs more than the current packet, copy that packet intact.
fn compress_rng(c: &mut Container, id: usize, sink: &mut impl Write) -> Result<bool> {
    let raw = c.packet(id)?.decode()?;
    let Some(columns) = super::rng_columns::encode(&raw) else { return Ok(false) };
    let compressed = zstd::bulk::compress(&columns, 9)?;
    if compressed.len() >= c.frames[id].stored { return Ok(false); }
    let check = zstd::bulk::decompress(&compressed, raw.len())?;
    ensure!(super::rng_columns::decode(&check, raw.len())? == raw, "RNG frame did not round-trip");
    let mut header = [0u8; 32];
    c.source.seek(SeekFrom::Start(c.frames[id].offset - 32))?;
    c.source.read_exact(&mut header)?;
    header[4..8].copy_from_slice(&7u32.to_le_bytes());
    header[12..16].copy_from_slice(&(compressed.len() as u32).to_le_bytes());
    sink.write_all(&header)?;
    sink.write_all(&compressed)?;
    Ok(true)
}

// Start with an already verified, independently readable file. Replace runs
// only if they get smaller, retaining physical sequence numbers, raw sizes,
// CRCs and embedded artwork. RNG uses its own independent size comparison.
pub(crate) fn optimise(
    file: &mut NamedTempFile, dir: &Path, mut progress: impl FnMut(&str),
) -> Result<()> {
    let mut c = Container::from_source(Box::new(file.reopen()?))?;
    ensure!(c.clean, "Incomplete recording before grouping");
    if c.stream_frames(1).is_empty() && !c.frames.windows(2).any(|p| matches!(p[0].codec, 5 | 6) || (p[0].codec == 4 && p[1].codec == 4)) { return Ok(()); }
    let mut dest = tempfile::Builder::new().prefix(".cct-group-").tempfile_in(dir)?;
    let mut sink = BufWriter::new(dest.as_file_mut());
    c.source.rewind()?;
    let mut header = [0u8; 16];
    c.source.read_exact(&mut header)?;
    sink.write_all(&header)?;
    let mut start = 0;
    let mut last = None;
    while start < c.frames.len() {
        let percent = start * 100 / c.frames.len();
        if last != Some(percent) {
            progress(&format!("Compressing recording columns · {percent}%"));
            last = Some(percent);
        }
        if c.stream_frames(1).binary_search(&start).is_ok() && compress_rng(&mut c, start, &mut sink)? {
            start += 1;
            continue;
        }
        let mut batch = Batch::default();
        let count = if matches!(c.frames[start].codec, 5 | 6) {
            // Revisit one complete old group at a time. Never split an
            // existing set of shared columns if the new candidate loses.
            let mut old = Cache::read(&mut c, start)?;
            ensure!(old.first == start, "Invalid group start");
            for i in 0..old.rows.len() {
                if !batch.add(&old.restore(start+i, c.frames[start+i].raw)?)? { break; }
            }
            old.rows.len()
        } else {
            while batch.rows.len() < MEMBERS && start + batch.rows.len() < c.frames.len() {
                let id = start + batch.rows.len();
                if c.frames[id].codec != 4 { break; }
                let p = c.packet(id)?;
                let bytes = zstd::bulk::decompress(&p.packed, p.frame.raw)?;
                if !batch.add(&bytes)? { break; }
            }
            batch.rows.len().max(1)
        };
        let frames = &c.frames[start..start+count];
        let budget = frames.iter().map(|f| f.stored).sum::<usize>();
        let data = if count >= 2 && count == batch.rows.len() { batch.pack(budget)? } else { None };
        c.source.seek(SeekFrom::Start(frames[0].offset - 32))?;
        if let Some((codec, payload)) = data {
            for (i, f) in frames.iter().enumerate() {
                let piece = &payload[payload.len()*i/count..payload.len()*(i+1)/count];
                let mut h = [0u8; 32];
                c.source.seek(SeekFrom::Start(f.offset - 32))?;
                c.source.read_exact(&mut h)?;
                h[4..8].copy_from_slice(&codec.to_le_bytes());
                h[12..16].copy_from_slice(&((piece.len() + 2) as u32).to_le_bytes());
                sink.write_all(&h)?;
                sink.write_all(&[i as u8, count as u8])?;
                sink.write_all(piece)?;
            }
        } else {
            let n = (budget + 32 * count) as u64;
            ensure!(std::io::copy(&mut c.source.by_ref().take(n), &mut sink)? == n, "Short Demo copy");
        }
        start += count;
    }
    c.source.seek(SeekFrom::End(-32))?;
    let mut end = [0u8; 32];
    c.source.read_exact(&mut end)?;
    sink.write_all(&end)?;
    sink.flush()?;
    drop(sink);
    drop(c);
    if dest.as_file().metadata()?.len() < file.as_file().metadata()?.len() {
        *file = dest;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clocks_preserve_wrap_and_reset() -> Result<()> {
        let mut src = Vec::new();
        for n in [0, u64::MAX, 1, 3, 11, 12, 1 << 63, 14, 12, 4] {
            put(&mut src, n);
        }
        let packed = clock(&src, false)?;
        assert_eq!(clock(&packed, true)?, src);
        assert!(clock(&[0x80], true).is_err());
        assert!(clock(&[0x80, 0], false).is_err());
        Ok(())
    }

    #[test]
    fn reject_damaged_and_oversized_groups() -> Result<()> {
        let mut batch = Batch::default();
        let input = [0u8; 9];
        for _ in 0..2 { assert!(batch.add(&input)?); }
        let (codec, mut data) = batch.pack(1024)?.unwrap();
        let load = super::super::LoadControl::default();
        let parse = |data: &[u8]| Cache::parse(data, 0, 2, &load, codec);
        let mut cache = parse(&data)?;
        assert_eq!(cache.restore(1, 9)?, input);
        assert!(cache.restore(0, 8).is_err());
        for n in 0..data.len() { assert!(parse(&data[..n]).is_err()); }
        data.push(0);
        assert!(parse(&data).is_err());
        let mut dir = Vec::new();
        put(&mut dir, COMPRESSED_BLOCK as u64 + 1);
        let bytes = zstd::bulk::compress(&dir, 1)?;
        let mut bad = (bytes.len() as u32).to_le_bytes().to_vec();
        bad.extend_from_slice(&bytes);
        assert!(parse(&bad).is_err());
        Ok(())
    }
}
