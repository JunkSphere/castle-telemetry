//! Codec 5 stores like columns of neighbouring codec 4 blocks together.
//! Prediction and CRC still restart at every member. A seek decompresses
//! at most one group of columns, then expands just the requested block.
use super::{COMPRESSED_BLOCK, Container, MAX_FRAME, Packet, delta::{get, put}, fields};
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

struct Row {
    parts: [Range<usize>; COLUMNS],
    fields: bool,
}

pub(super) struct Cache {
    first: usize,
    rows: Vec<Row>,
    columns: Vec<Vec<u8>>,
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
        let frames = &c.frames[first..first+count];
        let mut data = Vec::with_capacity(frames.iter().map(|f| f.stored).sum());
        for (i, f) in frames.iter().enumerate() {
            c.load.check()?;
            ensure!(f.codec == 5 && f.stored >= 3, "Inconsistent Demo group");
            c.source.seek(SeekFrom::Start(f.offset))?;
            c.source.read_exact(&mut tag)?;
            ensure!(tag == [i as u8, count as u8], "Out-of-order Demo group");
            let start = data.len();
            data.resize(start + f.stored - 2, 0);
            c.source.read_exact(&mut data[start..])?;
        }
        Self::parse(&data, first, count, &c.load)
    }

    fn parse(mut src: &[u8], first: usize, count: usize, load: &super::LoadControl) -> Result<Self> {
        let directory = section(&mut src, DIRECTORY)?;
        let mut dir = directory.as_slice();
        let mut offsets = [0; COLUMNS];
        let mut rows = Vec::with_capacity(count);
        for _ in 0..count {
            let mut size = 0;
            let mut row = Row { parts: Default::default(), fields: false };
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
        for n in offsets {
            load.check()?;
            let bytes = section(&mut src, n)?;
            ensure!(bytes.len() == n, "Wrong Demo column length");
            columns.push(bytes);
        }
        ensure!(src.is_empty(), "Trailing Demo group data");
        Ok(Self { first, rows, columns })
    }

    fn restore(&self, id: usize, raw: usize) -> Result<Vec<u8>> {
        let row = &self.rows[id - self.first];
        let part = |i: usize| &self.columns[i][row.parts[i].clone()];
        let qpc = clock(part(0), true)?;
        let mut out = Vec::new();
        for i in 0..COLUMNS-1 {
            let src = if i == 0 { qpc.as_slice() } else { part(i) };
            put(&mut out, src.len() as u64);
            ensure!(out.len() + src.len() <= raw, "Oversized Demo scene");
            out.extend_from_slice(src);
        }
        let text = part(COLUMNS-1);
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
    let packed = c.group.as_ref().context("Missing Demo group")?.restore(id, frame.raw)?;
    Ok(Packet { frame, packed })
}

#[derive(Default)]
struct Batch {
    columns: [Vec<u8>; COLUMNS + 1],
    size: usize,
    count: usize,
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
        for (i, part) in parts.into_iter().enumerate() {
            let length = if i == COLUMNS-1 {
                (part.len() << 1) | usize::from(coded.is_some())
            } else { part.len() };
            put(&mut self.columns[0], length as u64);
            self.columns[i+1].extend_from_slice(part);
        }
        self.count += 1;
        self.size += extra;
        Ok(true)
    }

    fn pack(self, budget: usize) -> Result<Option<Vec<u8>>> {
        use zstd::zstd_safe::CParameter;
        let mut data = Vec::new();
        for (i, column) in self.columns.into_iter().enumerate() {
            let mut encoder = zstd::bulk::Compressor::new(9)?;
            for setting in [
                CParameter::WindowLog(27), CParameter::HashLog(19),
                CParameter::ChainLog(20), CParameter::SearchLog(6),
                CParameter::MinMatch(if matches!(i, 1 | 9) { 4 } else { 6 }),
            ] {
                encoder.set_parameter(setting)?;
            }
            let packed = encoder.compress(&column)?;
            if data.len() + 4 + packed.len() + 2 * self.count >= budget { return Ok(None); }
            let start = data.len();
            data.extend_from_slice(&(packed.len() as u32).to_le_bytes());
            data.extend_from_slice(&packed);
            ensure!(section(&mut &data[start..], column.len())? == column, "Demo section round trip failed");
        }
        Ok((data.len() >= self.count).then_some(data))
    }
}

// Start with an already verified, independently readable file. Replace runs
// only if they get smaller, retaining physical sequence numbers, raw sizes,
// CRCs and every non-scene packet (including embedded artwork) verbatim.
pub(crate) fn optimise(file: &mut NamedTempFile, dir: &Path) -> Result<()> {
    let mut c = Container::from_source(Box::new(file.reopen()?))?;
    ensure!(c.clean, "Incomplete Demo before grouping");
    if !c.frames.windows(2).any(|p| p[0].codec == 4 && p[1].codec == 4) { return Ok(()); }
    let mut dest = tempfile::Builder::new().prefix(".cct-group-").tempfile_in(dir)?;
    let mut sink = BufWriter::new(dest.as_file_mut());
    c.source.rewind()?;
    let mut header = [0u8; 16];
    c.source.read_exact(&mut header)?;
    sink.write_all(&header)?;
    let mut start = 0;
    while start < c.frames.len() {
        let mut batch = Batch::default();
        while batch.count < MEMBERS && start + batch.count < c.frames.len() {
            let id = start + batch.count;
            if c.frames[id].codec != 4 { break; }
            let p = c.packet(id)?;
            let bytes = zstd::bulk::decompress(&p.packed, p.frame.raw)?;
            if !batch.add(&bytes)? { break; }
        }
        let count = batch.count.max(1);
        let frames = &c.frames[start..start+count];
        let budget = frames.iter().map(|f| f.stored).sum::<usize>();
        let data = if count >= 2 { batch.pack(budget)? } else { None };
        c.source.seek(SeekFrom::Start(frames[0].offset - 32))?;
        if let Some(payload) = data {
            for (i, f) in frames.iter().enumerate() {
                let piece = &payload[payload.len()*i/count..payload.len()*(i+1)/count];
                let mut h = [0u8; 32];
                c.source.seek(SeekFrom::Start(f.offset - 32))?;
                c.source.read_exact(&mut h)?;
                h[4..8].copy_from_slice(&5u32.to_le_bytes());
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
        let mut data = batch.pack(1024)?.unwrap();
        let load = super::super::LoadControl::default();
        let parse = |data: &[u8]| Cache::parse(data, 0, 2, &load);
        let cache = parse(&data)?;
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
