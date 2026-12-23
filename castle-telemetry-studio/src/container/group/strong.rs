//! Optional final pass on a verified staging file. Reuse drawing references,
//! compress event clocks and transpose text only inside one seekable group.
use super::{artopt, density, refs};
use crate::container::qpc;
use super::{COLUMNS, DIRECTORY, LIMIT, MAX_FRAME, MEMBERS, section};
use crate::container::{LoadControl, copy_for_load, u32le};
use anyhow::{Context, Result, ensure};
use std::{
    io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::Path,
    thread,
};
use tempfile::NamedTempFile;

struct Section<'a> {
    original: &'a [u8], // includes the little-endian Zstd frame length
    plain: Vec<u8>,
}

impl<'a> Section<'a> {
    fn read(src: &mut &'a [u8], limit: usize) -> Result<Self> {
        let before = *src;
        let plain = section(src, limit)?;
        Ok(Self { original: &before[..before.len() - src.len()], plain })
    }

    fn append(&self, out: &mut Vec<u8>) -> Result<()> {
        let packed = {
            // Limit the match tables to 80 MiB per worker even on a
            // 192 MiB column. Small columns use Zstd's own smaller tables.
            use zstd::zstd_safe::CParameter;
            let mut encoder = zstd::bulk::Compressor::new(22)?;
            if self.plain.len() > 2 * MAX_FRAME {
                encoder.set_parameter(CParameter::HashLog(22))?;
                encoder.set_parameter(CParameter::ChainLog(24))?;
            }
            encoder.compress(&self.plain)?
        };
        if 4 + packed.len() >= self.original.len() {
            out.extend_from_slice(self.original);
        } else {
            let start = out.len();
            out.extend_from_slice(&(packed.len() as u32).to_le_bytes());
            out.extend_from_slice(&packed);
            let mut check = &out[start..];
            ensure!(section(&mut check, self.plain.len())? == self.plain && check.is_empty(),
                "High compression column round trip failed");
        }
        Ok(())
    }
}

// Alternatives compete against the stored bytes, including the prefix.
// The ordinary pass remains available for mixed and older groups.
fn choose(section: Section<'_>, alternative: Option<(Vec<u8>, u8)>) -> Result<(Vec<u8>, u8)> {
    let mut out = Vec::new();
    if let Some((plain, flag)) = alternative {
        let candidate = Section { original: section.original, plain };
        candidate.append(&mut out)?;
        if out.len() < section.original.len() { return Ok((out, flag)); }
        out.clear();
    }
    section.append(&mut out)?;
    Ok((out, 0))
}

fn directory_bytes(dir: &Section<'_>, bits: u8) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    if bits == 0 {
        dir.append(&mut out)?;
    } else {
        let mut plain = dir.plain.clone();
        plain[0] |= bits;
        let packed = zstd::bulk::compress(&plain, 22)?;
        ensure!(zstd::bulk::decompress(&packed, plain.len())? == plain, "Invalid new directory");
        out.extend_from_slice(&(packed.len() as u32).to_le_bytes());
        out.extend_from_slice(&packed);
    }
    Ok(out)
}

fn stronger(data: &[u8], codec: u32, count: usize, parallel: bool, load: &LoadControl) -> Result<Vec<u8>> {
    load.check()?;
    let art = artopt::repack(data, codec, count)?;
    let data = art.as_deref().unwrap_or(data);
    let mut src = data;
    let mut remaining = LIMIT;
    let directory = DIRECTORY + if codec == 6 { count + 1 } else { 0 };
    let mut columns = vec![Section::read(&mut src, directory)?];
    for _ in 0..COLUMNS - 1 {
        load.check()?;
        let part = Section::read(&mut src, remaining)?;
        remaining -= part.plain.len();
        columns.push(part);
    }
    let text = Section::read(&mut src, remaining)?;
    ensure!(src.is_empty(), "Trailing Demo sections");

    // Usually the text takes about as long as the other columns combined.
    // Each group uses at most one extra Zstd worker.
    let dir = columns.remove(0);
    let times = columns.remove(0);
    let modes = if codec == 6 { dir.plain.first().copied().context("Empty group directory")? } else { 0 };
    let (rows, lengths, limit) = if codec == 6 {
        density::layout(&dir.plain, count)?
    } else { (Vec::new(), Vec::new(), 0) };
    let text_job = move || -> Result<_> {
        load.check()?;
        let regrouped = if modes & 1 != 0 {
            density::regroup(&text.plain, count, limit, modes & 4 != 0)?
        } else { None };
        let alternative = if modes & 5 == 1 { density::text(&text.plain, count, limit)? } else { None };
        load.check()?;
        let (best, flag) = choose(text, alternative)?;
        let mut trial = None;
        if let Some(plain) = regrouped {
            load.check()?;
            let mut bytes = Vec::new();
            Section { original: &best, plain }.append(&mut bytes)?;
            if bytes.len() < best.len() { trial = Some(bytes); }
        }
        Ok((best, flag, trial))
    };
    let column_job = move || -> Result<(Vec<u8>, u8)> {
        let mut alternative = None;
        if modes & 2 == 0 && !rows.is_empty()
            && let Some(coded) = qpc::encode(&times.plain, &rows)
            && coded.len() < times.plain.len()
        {
            ensure!(qpc::decode(&coded, &rows)? == times.plain, "Clock group did not round-trip");
            alternative = Some((coded, 2));
        }
        let (mut output, mut mode) = choose(times, alternative)?;
        for (index, part) in columns.into_iter().enumerate() {
            load.check()?;
            // The directory and clock have already been removed.
            if index + 1 == 6 && modes & 8 == 0 && !lengths.is_empty()
                && let Some(packed) = refs::encode(&part.plain, &lengths)
            {
                ensure!(refs::decode(&packed, &lengths)? == part.plain,
                    "Drawing references did not round-trip");
                let (chosen, bit) = choose(part, Some((packed, 8)))?;
                mode |= bit;
                output.extend_from_slice(&chosen);
            } else {
                part.append(&mut output)?;
            }
        }
        Ok((output, mode))
    };
    let ((body, modes_used), (mut tail, transposed, trial)) = if parallel && limit >= MAX_FRAME {
        thread::scope(|scope| -> Result<_> {
            let job = thread::Builder::new().spawn_scoped(scope, text_job)?;
            let body = column_job();
            let tail = job.join().map_err(|_| anyhow::anyhow!("Compression worker stopped"))??;
            Ok((body?, tail))
        })?
    } else { (column_job()?, text_job()?) };
    let mut out = directory_bytes(&dir, modes_used | transposed)?;
    if let Some(smaller) = trial {
        // A newly rotated layout needs a new directory. Include that cost
        // before replacing the ordinary maximum-compression result.
        if (modes | transposed) & 4 != 0 {
            tail = smaller;
        } else {
            let rotated = directory_bytes(&dir, modes_used | 4)?;
            if rotated.len() + smaller.len() < out.len() + tail.len() {
                out = rotated;
                tail = smaller;
            }
        }
    }
    out.reserve(body.len() + tail.len());
    out.extend_from_slice(&body);
    out.extend_from_slice(&tail);
    if out.len() < data.len() { Ok(out) } else { Ok(data.to_vec()) }
}

pub(super) fn read_group(
    src: &mut impl Read, mut header: [u8; 32], codec: u32,
) -> Result<(Vec<[u8; 32]>, Vec<u8>)> {
    let mut headers = Vec::new();
    let mut payload = Vec::new();
    let mut count = 0;
    loop {
        let stored = u32le(&header, 12) as usize;
        ensure!(u32le(&header, 0) == 1 && u32le(&header, 4) == codec
            && (3..=MAX_FRAME + 65536).contains(&stored), "Invalid Demo group frame");
        let mut tag = [0; 2];
        src.read_exact(&mut tag)?;
        if headers.is_empty() {
            count = usize::from(tag[1]);
            ensure!((2..=MEMBERS).contains(&count), "Invalid Demo group size");
        }
        ensure!(tag == [headers.len() as u8, count as u8], "Out-of-order Demo group");
        headers.push(header);
        let offset = payload.len();
        payload.resize(offset + stored - 2, 0);
        src.read_exact(&mut payload[offset..])?;
        if headers.len() == count { return Ok((headers, payload)); }
        src.read_exact(&mut header)?;
    }
}

// Copy untouched intervals verbatim, including non-grouped gameplay, RNG,
// embedded artwork, the recording header, and its final end marker.
pub(super) fn copy(
    src: &mut (impl Read + Seek), dst: &mut impl Write, start: u64, end: u64, load: &LoadControl,
) -> Result<()> {
    if end > start {
        src.seek(SeekFrom::Start(start))?;
        copy_for_load(src, dst, end - start, load)?;
    }
    Ok(())
}

// Scheduling hint only. The regular section reader still validates every
// frame and checks its decoded length before the data is used.
pub(super) fn expanded(mut src: &[u8]) -> Option<usize> {
    let mut total = 0usize;
    for _ in 0..=COLUMNS {
        let n = u32::from_le_bytes(super::take(&mut src, 4).ok()?.try_into().ok()?) as usize;
        let frame = super::take(&mut src, n).ok()?;
        let size = zstd::zstd_safe::get_frame_content_size(frame).ok()??;
        total = total.checked_add(usize::try_from(size).ok()?)?;
    }
    src.is_empty().then_some(total)
}

struct Group {
    start: u64,
    end: u64,
    headers: Vec<[u8; 32]>,
    data: Vec<u8>,
}

impl Group {
    fn pack(&self, parallel: bool, load: &LoadControl) -> Result<Vec<u8>> {
        stronger(&self.data, u32le(&self.headers[0], 4), self.headers.len(), parallel, load)
    }

    fn write(&self, packed: Vec<u8>, src: &mut (impl Read + Seek), sink: &mut impl Write,
             copied: &mut u64, load: &LoadControl) -> Result<()> {
        if packed.len() >= self.data.len() { return Ok(()); }
        let count = self.headers.len();
        ensure!(packed.len() >= count, "Empty group member");
        copy(src, sink, *copied, self.start, load)?;
        *copied = self.end;
        let mut at = 0;
        for (i, mut h) in self.headers.iter().copied().enumerate() {
            load.check()?;
            let next = (packed.len() as u64 * (i + 1) as u64 / count as u64) as usize;
            let piece = &packed[at..next];
            h[12..16].copy_from_slice(&((piece.len() + 2) as u32).to_le_bytes());
            sink.write_all(&h)?;
            sink.write_all(&[i as u8, count as u8])?;
            sink.write_all(piece)?;
            at = next;
        }
        Ok(())
    }
}

pub(crate) fn repack(
    file: &mut NamedTempFile, dir: &Path, load: &LoadControl, progress: impl FnMut(&str),
) -> Result<()> {
    repack_with_cores(file, dir, load, progress, thread::available_parallelism().map_or(1, usize::from))
}

fn repack_with_cores(
    file: &mut NamedTempFile, dir: &Path, load: &LoadControl, mut progress: impl FnMut(&str), cores: usize,
) -> Result<()> {
    load.check()?;
    let size = file.as_file().metadata()?.len();
    let mut src = BufReader::new(file.reopen()?);
    let mut dest = tempfile::Builder::new().prefix(".cct-strong-").tempfile_in(dir)?;
    let mut sink = BufWriter::new(dest.as_file_mut());
    let mut copied = 0;
    let mut last = None;
    let mut groups = Vec::with_capacity(2);
    src.seek(SeekFrom::Start(16))?;
    loop {
        load.check()?;
        let start = src.stream_position()?;
        let mut header = [0; 32];
        src.read_exact(&mut header)?;
        let codec = u32le(&header, 4);
        let stored = u32le(&header, 12);
        let done = u32le(&header, 0) == 0;
        if done {
            ensure!(codec == 0 && stored == 0 && start + 32 == size, "Invalid recording end");
        } else if !matches!(codec, 5 | 6) {
            src.seek_relative(i64::from(stored))?;
            continue;
        } else {
            let percent = start.saturating_mul(100) / size;
            if last != Some(percent) {
                progress(&format!("Applying highest compression · {percent}%"));
                load.check()?;
                last = Some(percent);
            }
            let (headers, data) = read_group(&mut src, header, codec)?;
            groups.push(Group { start, end: src.stream_position()?, headers, data });
            // Only retain a small compressed group while looking for a partner.
            if cores >= 4 && groups.len() == 1 && groups[0].data.len() <= 16 * MAX_FRAME {
                continue;
            }
        }
        let resume = src.stream_position()?;
        let mut emit = |g: &Group, packed| g.write(packed, &mut src, &mut sink, &mut copied, load);
        if let [a, b] = groups.as_slice()
            && let Some(left) = expanded(&a.data)
            && let Some(right) = expanded(&b.data)
            && left.checked_add(right).is_some_and(|n| n <= LIMIT)
        {
            thread::scope(|scope| -> Result<()> {
                let Ok(worker) = thread::Builder::new().spawn_scoped(scope, || b.pack(true, load)) else {
                    emit(a, a.pack(true, load)?)?;
                    return emit(b, b.pack(true, load)?);
                };
                let first = a.pack(true, load);
                let second = worker.join().map_err(|_| anyhow::anyhow!("Compression worker stopped"))?;
                emit(a, first?)?;
                emit(b, second?)
            })?;
        } else {
            for g in &groups { emit(g, g.pack(cores > 1, load)?)?; }
        }
        groups.clear();
        if done { break; }
        src.seek(SeekFrom::Start(resume))?;
    }
    if copied != 0 {
        copy(&mut src, &mut sink, copied, size, load)?;
        sink.flush()?;
        drop(sink);
        drop(src);
        ensure!(dest.as_file().metadata()?.len() < size, "Expanded high compression output");
        *file = dest;
    }
    if last.is_some() { progress("Applying highest compression · 100%"); }
    load.check()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container::{Container, Writer, delta::put};
    use std::{fs, io::Cursor};

    fn group(writer: &mut Writer<Vec<u8>>, codec: u32) -> Result<()> {
        let raw = format!("{{\"event\":\"draw\",\"qpc\":1,\"nodes\":\"{}\"}}\n", "0".repeat(88));
        let columns: [&[u8]; COLUMNS] = [
            &[2], &[], &[], &[0, 0], &[0; 42], &[], &[], &[], &[],
            b"{\"event\":\"draw\"\x01\x04\x2c}\n",
        ];
        let mut directory = if codec == 6 { vec![0; 3] } else { Vec::new() };
        for _ in 0..2 {
            for (i, part) in columns.iter().enumerate() {
                let len = if i == 9 { 2 * part.len() } else { part.len() };
                put(&mut directory, len as u64);
            }
        }
        // A frame checksum makes even an already level-19 section beatable.
        let mut encoder = zstd::bulk::Compressor::new(19)?;
        encoder.set_parameter(zstd::zstd_safe::CParameter::ChecksumFlag(true))?;
        let mut payload = Vec::new();
        for data in std::iter::once(directory).chain(columns.iter().map(|col| col.repeat(2))) {
            let packed = encoder.compress(&data)?;
            payload.extend_from_slice(&(packed.len() as u32).to_le_bytes());
            payload.extend_from_slice(&packed);
        }
        // The directory itself spans the physical frame boundary.
        for (id, piece) in [&payload[..5], &payload[5..]].into_iter().enumerate() {
            let mut block = vec![id as u8, 2];
            block.extend_from_slice(piece);
            writer.emit(1, codec, raw.as_bytes(), &block)?;
        }
        Ok(())
    }

    #[test]
    fn preserves_members_and_unrelated_frames_on_both_group_codecs() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut file = NamedTempFile::new_in(dir.path())?;
        let mut writer = Writer::with_assets(Vec::new())?;
        writer.frame(1, b"ungrouped gameplay")?;
        group(&mut writer, 5)?;
        writer.frame(2, b"RNG")?;
        group(&mut writer, 6)?;
        group(&mut writer, 5)?; // Unpaired final group
        writer.frame(3, b"artwork")?;
        let before = writer.finish()?;
        file.write_all(&before)?;
        let mut serial = NamedTempFile::new_in(dir.path())?;
        serial.write_all(&before)?;
        let load = LoadControl::default();
        repack_with_cores(&mut serial, dir.path(), &load, |_| {}, 1)?;
        repack_with_cores(&mut file, dir.path(), &load, |_| {}, 4)?;
        let after = fs::read(file.path())?;
        assert_eq!(after, fs::read(serial.path())?);
        assert!(after.len() < before.len());
        let mut a = Container::from_source(Box::new(Cursor::new(before.clone())))?;
        let mut b = Container::from_source(Box::new(Cursor::new(after.clone())))?;
        assert!(a.clean && b.clean);
        assert_eq!(a.frames.len(), b.frames.len());
        for i in 0..a.frames.len() {
            assert_eq!(a.packet(i)?.decode()?, b.packet(i)?.decode()?);
            let old = &a.frames[i];
            let new = &b.frames[i];
            assert_eq!(old.codec, new.codec);
            if old.codec < 5 {
                let x = old.offset as usize;
                let y = new.offset as usize;
                assert_eq!(before[x - 32..x + old.stored], after[y - 32..y + new.stored]);
            }
        }
        let path = file.path().to_owned();
        repack(&mut file, dir.path(), &load, |_| {})?;
        assert_eq!(file.path(), path);
        assert_eq!(fs::read(file.path())?, after);
        Ok(())
    }

    #[test]
    fn checks_sections_and_preserves_the_staged_file_on_failure() -> Result<()> {
        let mut input = Vec::new();
        for i in 0..=COLUMNS {
            let plain = if i == COLUMNS { vec![7; MAX_FRAME] } else { Vec::new() };
            let bytes = zstd::bulk::compress(&plain, 1)?;
            input.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            input.extend_from_slice(&bytes);
        }
        assert_eq!(expanded(&input), Some(MAX_FRAME));
        assert_eq!(expanded(&input[..input.len() - 1]), None);
        let load = LoadControl::default();
        assert_eq!(stronger(&input, 5, 2, true, &load)?, stronger(&input, 5, 2, false, &load)?);
        assert!(stronger(&input[..input.len() - 1], 5, 2, false, &load).is_err());
        input.push(0);
        assert!(stronger(&input, 5, 2, false, &load).is_err());

        let dir = tempfile::tempdir()?;
        let mut file = NamedTempFile::new_in(dir.path())?;
        let mut writer = Writer::with_assets(Vec::new())?;
        group(&mut writer, 5)?;
        group(&mut writer, 6)?;
        let mut bad = writer.finish()?;
        let c = Container::from_source(Box::new(Cursor::new(bad.clone())))?;
        bad[c.frames[3].offset as usize] = 0; // second member out of order
        file.write_all(&bad)?;
        assert!(repack(&mut file, dir.path(), &load, |_| {}).is_err());
        assert_eq!(fs::read(file.path())?, bad);
        Ok(())
    }
}
