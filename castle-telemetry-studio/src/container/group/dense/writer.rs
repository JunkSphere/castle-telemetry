//! Replace whole contiguous runs only. Failure to recognise a predictor
//! leaves the original packets available to the ordinary maximum pass.
use super::{
    blocks, filters, load, rng, read_rng, Layout, Window, FIELDS, WINDOW, GROUPS, MEMBERS,
    RNG_COUNT, STORED, LIMIT, MAX_FRAME, put,
};
use super::super::{Container, strong};
use crate::container::{LoadControl, rng_columns};
use anyhow::{Result, ensure};
use std::{io::{BufWriter, Read, Seek, SeekFrom, Write}, path::Path, thread};
use tempfile::NamedTempFile;

struct Batch {
    first: usize,
    count: usize,
    layouts: Vec<Layout>,
    columns: [Vec<u8>; FIELDS],
    size: usize,
}

impl Default for Batch {
    fn default() -> Self {
        Self { first: 0, count: 0, layouts: Vec::new(), columns: std::array::from_fn(|_| Vec::new()), size: 0 }
    }
}

struct Sink<'a> {
    output: BufWriter<&'a mut std::fs::File>,
    copied: u64,
}

impl Sink<'_> {
    fn replace(&mut self, c: &mut Container, first: usize, count: usize, codec: u32, data: &[u8]) -> Result<()> {
        let frames = &c.frames[first..first+count];
        let budget = frames.iter().map(|f| f.stored).sum::<usize>();
        if data.len() + 4 * count >= budget || data.len() < count || data.len() > STORED
            || data.len().div_ceil(count) + 4 > MAX_FRAME + 65536 { return Ok(()); }
        let start = frames[0].offset - 32;
        ensure!(start >= self.copied, "Overlapping compression windows");
        strong::copy(&mut c.source, &mut self.output, self.copied, start, &c.load)?;
        let mut h = [0; 32];
        for (i, f) in frames.iter().enumerate() {
            c.load.check()?;
            let offset = |index: usize| (data.len() as u64 * index as u64 / count as u64) as usize;
            let piece = &data[offset(i)..offset(i+1)];
            c.source.seek(SeekFrom::Start(f.offset - 32))?;
            c.source.read_exact(&mut h)?;
            h[4..8].copy_from_slice(&codec.to_le_bytes());
            h[12..16].copy_from_slice(&((piece.len()+4) as u32).to_le_bytes());
            self.output.write_all(&h)?;
            self.output.write_all(&(i as u16).to_le_bytes())?;
            self.output.write_all(&(count as u16).to_le_bytes())?;
            self.output.write_all(piece)?;
            self.copied = f.offset + f.stored as u64;
        }
        Ok(())
    }

    fn flush(&mut self, c: &mut Container, batch: &mut Batch) -> Result<()> {
        if batch.count == 0 { return Ok(()); }
        let mut data = vec![super::VERSION];
        put(&mut data, batch.layouts.len() as u64);
        for layout in &batch.layouts {
            put(&mut data, layout.count as u64);
            put(&mut data, layout.flags);
            for (a, b) in layout.original.iter().zip(layout.encoded) {
                put(&mut data, *a as u64);
                put(&mut data, b as u64);
            }
        }
        for field in blocks::encode(&batch.columns, &batch.layouts, &c.load)? {
            c.load.check()?;
            data.extend_from_slice(&field);
        }
        self.replace(c, batch.first, batch.count, 8, &data)?;
        *batch = Batch::default();
        Ok(())
    }

    // The original dense window is indivisible. Only publish a replacement
    // after every group has been reconstructed and the entire window wins.
    fn upgrade(&mut self, c: &mut Container, start: usize) -> Result<usize> {
        let (first, count, data) = load(c, start, GROUPS * MEMBERS)?;
        ensure!(first == start, "Partial dense window");
        if data.first() == Some(&super::VERSION) { return Ok(count); }
        let window = Window::parse(&data, first, count, &c.load)?;
        drop(data);
        let mut batch = Batch { first, ..Batch::default() };
        while batch.count < count {
            c.load.check()?;
            let id = first + batch.count;
            let (at, members, sections) = window.group(id)?;
            ensure!(at == id && (2..=count - batch.count).contains(&members) && sections.len() == 11,
                "Invalid dense upgrade group");
            // Recreate one codec 6 payload at a time. These temporary frames
            // are only read by the predictor, so use fast Zstandard here.
            let mut src = Vec::new();
            for section in sections {
                let packed = zstd::bulk::compress(&section, 1)?;
                src.extend_from_slice(&u32::try_from(packed.len())?.to_le_bytes());
                src.extend_from_slice(&packed);
            }
            let Ok((layout, columns)) = filters::encode(&src, members) else {
                return Ok(count);
            };
            let bytes = columns.iter().map(Vec::len).sum::<usize>();
            if bytes > WINDOW - batch.size { return Ok(count); }
            batch.size += bytes;
            batch.count += members;
            batch.layouts.push(layout);
            for (out, data) in batch.columns.iter_mut().zip(columns) { out.extend_from_slice(&data); }
        }
        drop(window);
        self.flush(c, &mut batch)?;
        Ok(count)
    }

    fn rng(&mut self, c: &mut Container, start: usize, count: usize) -> Result<()> {
        if count < 2 { return Ok(()); }
        let mut packets = Vec::with_capacity(count);
        let mut sizes = Vec::with_capacity(count);
        for id in start..start + count {
            let packet = c.packet(id)?;
            let size = packet.frame.raw;
            let bytes = zstd::bulk::decompress(&packet.packed, size)?;
            ensure!(bytes.len() == size, "Invalid RNG column size");
            packets.push(bytes);
            sizes.push(size);
        }
        self.rng_candidates(c, start, &packets, &sizes, true)
    }

    fn upgrade_rng(&mut self, c: &mut Container, start: usize) -> Result<usize> {
        let (first, count, data) = load(c, start, RNG_COUNT)?;
        ensure!(first == start, "Partial dense RNG window");
        if data.first() == Some(&2) { return Ok(count); }
        let sizes: Vec<_> = c.frames[first..first+count].iter().map(|f| f.raw).collect();
        let packets = read_rng(&data, &sizes)?;
        self.rng_candidates(c, start, &packets, &sizes, false)?;
        Ok(count)
    }

    fn rng_candidates(&mut self, c: &mut Container, start: usize, packets: &[Vec<u8>],
        sizes: &[usize], try_independent: bool) -> Result<()>
    {
        let mut best = None;
        let mut consider = |version: u8, columns: &[Vec<u8>]| -> Result<()> {
            c.load.check()?;
            let Ok(plain) = rng::encode(columns) else { return Ok(()) };
            if plain.len() > LIMIT { return Ok(()); }
            let mut data = vec![version];
            put(&mut data, plain.len() as u64);
            data.extend_from_slice(&blocks::pack_for_load(&plain, FIELDS, &c.load)?);
            if best.as_ref().is_none_or(|old: &Vec<u8>| data.len() < old.len()) {
                best = Some(data);
            }
            Ok(())
        };
        if try_independent { consider(1, packets)?; }
        c.load.check()?;
        let mut shared = packets.to_vec();
        rng_columns::continuous(&mut shared, false)?;
        consider(2, &shared)?;
        drop(shared);
        if let Some(data) = best {
            ensure!(read_rng(&data, sizes)? == packets, "RNG predictions failed verification");
            self.replace(c, start, packets.len(), 9, &data)?;
        }
        Ok(())
    }
}

type Trial = Result<(Layout, Vec<Vec<u8>>)>;
fn trial(c: &mut Container, start: usize) -> Result<(usize, Vec<u8>)> {
    c.source.seek(SeekFrom::Start(c.frames[start].offset - 32))?;
    let mut header = [0; 32];
    c.source.read_exact(&mut header)?;
    let (headers, src) = strong::read_group(&mut c.source, header, 6)?;
    Ok((headers.len(), src))
}

pub(crate) fn repack(
    file: &mut NamedTempFile, dir: &Path, gameplay: bool, random: bool, control: &LoadControl,
    mut progress: impl FnMut(&str),
) -> Result<()> {
    let mut c = Container::from_source_with_load(Box::new(file.reopen()?), control.clone())?;
    ensure!(c.clean, "Unfinished maximum compression input");
    let size = file.as_file().metadata()?.len();
    let mut dest = tempfile::Builder::new().prefix(".cct-window-").tempfile_in(dir)?;
    let mut sink = Sink { output: BufWriter::new(dest.as_file_mut()), copied: 0 };
    let mut batch = Batch::default();
    let mut start = 0;
    let mut last = None;
    let lanes = thread::available_parallelism().map_or(1, usize::from).min(3);
    while start < c.frames.len() {
        control.check()?;
        let codec = c.frames[start].codec;
        if !gameplay || codec != 6 {
            sink.flush(&mut c, &mut batch)?;
            if gameplay && codec == 8 {
                progress(&format!("Applying highest compression · {}%", start * 100 / c.frames.len()));
                start += sink.upgrade(&mut c, start)?;
            } else if random && codec == 9 {
                progress("Compressing RNG columns…");
                start += sink.upgrade_rng(&mut c, start)?;
            } else if random && codec == 7 {
                let count = c.frames[start..].iter().take(RNG_COUNT).take_while(|f| f.codec == 7).count();
                progress("Compressing RNG columns…");
                sink.rng(&mut c, start, count)?;
                start += count;
            } else { start += 1; }
            continue;
        }
        let percent = start * 100 / c.frames.len();
        if last != Some(percent) {
            progress(&format!("Applying highest compression · {percent}%"));
            last = Some(percent);
        }
        // No more than three source groups are in flight. Output order is
        // fixed, independent of hardware and timing.
        let trials = thread::scope(|scope| -> Result<Vec<(usize, Trial)>> {
            let mut workers = Vec::new();
            let mut remaining = LIMIT;
            for _ in 0..lanes {
                control.check()?;
                if !c.frames.get(start).is_some_and(|f| f.codec == 6) { break; }
                let first = start;
                let (count, src) = trial(&mut c, start)?;
                // Re-read a deferred group by its recorded offset. A large
                // batch of unexpanded inputs must not exhaust worker memory.
                let bytes = strong::expanded(&src).unwrap_or(LIMIT);
                if bytes > remaining && !workers.is_empty() { break; }
                remaining = remaining.saturating_sub(bytes);
                start += count;
                workers.push((first, thread::Builder::new().spawn_scoped(scope, move || filters::encode(&src, count))?));
            }
            workers.into_iter().map(|(i, w)| {
                Ok((i, w.join().map_err(|_| anyhow::anyhow!("Log prediction worker stopped"))?))
            }).collect()
        })?;
        for (first, trial) in trials {
            control.check()?;
            let Ok((layout, columns)) = trial else {
                sink.flush(&mut c, &mut batch)?;
                continue;
            };
            let bytes = columns.iter().map(Vec::len).sum::<usize>();
            if batch.layouts.len() == GROUPS || bytes > WINDOW - batch.size {
                sink.flush(&mut c, &mut batch)?;
            }
            if batch.count == 0 { batch.first = first; }
            ensure!(batch.first + batch.count == first, "Non-contiguous compression window");
            batch.count += layout.count;
            batch.size += bytes;
            batch.layouts.push(layout);
            for (out, data) in batch.columns.iter_mut().zip(columns) { out.extend_from_slice(&data); }
        }
    }
    sink.flush(&mut c, &mut batch)?;
    control.check()?;
    if sink.copied > 0 {
        strong::copy(&mut c.source, &mut sink.output, sink.copied, size, control)?;
        sink.output.flush()?;
        drop(sink);
        drop(c);
        ensure!(dest.as_file().metadata()?.len() < size, "Expanded dense Log");
        *file = dest;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container::{Writer, rng_columns};
    use std::{fs, io::Cursor};

    // A literal drawing with a single clock value, represented in the
    // original scene columns and a plain (unpredicted) text column.
    fn fixture(letter: u8, batch: &mut Batch, writer: &mut Writer<Vec<u8>>) -> Result<()> {
        let head = b"{\"event\":\"draw\"";
        let mut raw = head.to_vec();
        raw.extend_from_slice(b",\"qpc\":1,\"nodes\":\"");
        raw.extend_from_slice(&[b'0'; 88]);
        raw.extend_from_slice(b"\",\"text\":\"");
        raw.extend_from_slice(&[letter; 1024]);
        raw.extend_from_slice(b"\"}\n");
        let mut text = head.to_vec();
        text.extend_from_slice(b"\x01\x04\x2c,\"text\":\"");
        text.extend_from_slice(&[letter; 1024]);
        text.extend_from_slice(b"\"}\n");
        let parts: [&[u8]; 10] = [&[2], &[], &[], &[0, 0], &[0; 42], &[], &[], &[], &[], &text];
        let mut dir = vec![0; 3];
        let mut sizes = [0; FIELDS];
        for _ in 0..2 {
            writer.emit(1, 0, &raw, &raw)?;
            for (i, part) in parts.iter().enumerate() {
                let len = if i == 9 { part.len() * 2 } else { part.len() };
                put(&mut dir, len as u64);
                batch.columns[i+1].extend_from_slice(part);
                sizes[i+1] += part.len();
            }
        }
        sizes[0] = dir.len();
        batch.columns[0].extend_from_slice(&dir);
        batch.layouts.push(Layout { count: 2, flags: 0, original: sizes, encoded: sizes });
        batch.count += 2;
        Ok(())
    }

    #[test]
    fn seeks_between_groups_checks_indices_and_preserves_streams() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut batch = Batch::default();
        let mut w = Writer::with_assets(Vec::new())?;
        fixture(b'a', &mut batch, &mut w)?;
        fixture(b'b', &mut batch, &mut w)?;
        for n in 0..3 {
            let mut raw = vec![0; 128 * 4096];
            for (i, row) in raw.chunks_exact_mut(128).enumerate() {
                row[32] = 6 + (i % 2) as u8;
                row[..8].copy_from_slice(&(4096 * n + i as u64).to_le_bytes());
            }
            let encoded = rng_columns::encode(&raw).unwrap();
            // Store with a plain Zstd frame so the RNG window has room.
            w.emit(2, 7, &raw, &zstd::bulk::compress(&encoded, -100)?)?;
        }
        w.frame(3, b"unchanged embedded artwork")?;
        let original = w.finish()?;
        let mut input = Container::from_source(Box::new(Cursor::new(original.clone())))?;
        let mut output = NamedTempFile::new_in(dir.path())?;
        let mut sink = Sink { output: BufWriter::new(output.as_file_mut()), copied: 0 };
        sink.flush(&mut input, &mut batch)?;
        sink.rng(&mut input, 4, 3)?;
        strong::copy(&mut input.source, &mut sink.output, sink.copied, original.len() as u64, &input.load)?;
        sink.output.flush()?;
        drop(sink);
        let after = fs::read(output.path())?;
        let mut result = Container::from_source(Box::new(Cursor::new(after.clone())))?;
        assert_eq!(result.lengths, input.lengths);
        assert_eq!(result.frames.iter().map(|f| f.codec).collect::<Vec<_>>(), [8, 8, 8, 8, 9, 9, 9, 0]);
        let version = result.frames[0].offset as usize + 4;
        assert_eq!(after[version], super::super::VERSION);
        assert!(matches!(after[result.frames[4].offset as usize + 4], 1 | 2));
        repack(&mut output, dir.path(), true, false, &input.load, |_| {})?;
        assert_eq!(fs::read(output.path())?, after);
        for i in [3, 5, 0, 7, 6, 2, 4, 1] {
            assert_eq!(result.packet(i)?.decode()?, input.packet(i)?.decode()?);
        }
        // Unpack both dense windows and retain the original artwork bytes.
        let mut w = Writer::with_assets(Vec::new())?;
        crate::compression::write_playback(&mut result, &mut w, |_| {})?;
        let mut local = Container::from_source(Box::new(Cursor::new(w.finish()?)))?;
        assert!(local.clean && local.frames.iter().all(|f| f.codec <= 1));
        assert_eq!(local.lengths, input.lengths);
        for stream in 0..3 {
            let len = input.lengths[stream] as usize;
            let page = crate::container::MAX_FRAME;
            for start in (0..len).step_by(page).rev() {
                let size = (len - start).min(page);
                let offset = start as u64;
                assert!(local.read_stream(stream, offset, size)? == input.read_stream(stream, offset, size)?);
            }
        }
        for (id, member) in [(3, 1), (6, 4)] {
            let mut broken = after.clone();
            broken[result.frames[member].offset as usize] ^= 1;
            let mut reader = Container::from_source(Box::new(Cursor::new(broken)))?;
            assert!(reader.packet(id).is_err());
        }
        // An old window claiming zero groups must fail before any of
        // its members can be published or the RNG window can be changed.
        let mut broken = after;
        broken[version] = 1;
        broken[version + 1] = 0;
        fs::write(output.path(), &broken)?;
        assert!(repack(&mut output, dir.path(), true, false, &input.load, |_| {}).is_err());
        assert_eq!(fs::read(output.path())?, broken);
        Ok(())
    }
}
