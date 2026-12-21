//! Replace whole contiguous runs only. Failure to recognise a predictor
//! leaves the original packets available to the ordinary maximum pass.
use super::{blocks, filters, rng, read_rng, Layout, FIELDS, WINDOW, GROUPS, RNG_COUNT, STORED, LIMIT, MAX_FRAME, put};
use super::super::{Container, strong};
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
        strong::copy(&mut c.source, &mut self.output, self.copied, start)?;
        let mut h = [0; 32];
        for (i, f) in frames.iter().enumerate() {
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
        let mut data = vec![1];
        put(&mut data, batch.layouts.len() as u64);
        for layout in &batch.layouts {
            put(&mut data, layout.count as u64);
            put(&mut data, layout.flags);
            for (a, b) in layout.original.iter().zip(layout.encoded) {
                put(&mut data, *a as u64);
                put(&mut data, b as u64);
            }
        }
        for field in blocks::encode(&batch.columns)? { data.extend_from_slice(&field); }
        self.replace(c, batch.first, batch.count, 8, &data)?;
        *batch = Batch::default();
        Ok(())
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
        let Ok(plain) = rng::encode(&packets) else { return Ok(()) };
        if plain.len() > LIMIT { return Ok(()); }
        let mut data = vec![1];
        put(&mut data, plain.len() as u64);
        data.extend_from_slice(&blocks::pack(&plain, FIELDS)?);
        ensure!(read_rng(&data, &sizes)? == packets, "RNG predictions failed verification");
        self.replace(c, start, count, 9, &data)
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
    file: &mut NamedTempFile, dir: &Path, gameplay: bool, random: bool, mut progress: impl FnMut(&str),
) -> Result<()> {
    let mut c = Container::from_source(Box::new(file.reopen()?))?;
    ensure!(c.clean, "Unfinished maximum compression input");
    let size = file.as_file().metadata()?.len();
    let mut dest = tempfile::Builder::new().prefix(".cct-window-").tempfile_in(dir)?;
    let mut sink = Sink { output: BufWriter::new(dest.as_file_mut()), copied: 0 };
    let mut batch = Batch::default();
    let mut start = 0;
    let mut last = None;
    let lanes = thread::available_parallelism().map_or(1, usize::from).min(3);
    while start < c.frames.len() {
        let codec = c.frames[start].codec;
        if !gameplay || codec != 6 {
            sink.flush(&mut c, &mut batch)?;
            if random && codec == 7 {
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
            for _ in 0..lanes {
                if !c.frames.get(start).is_some_and(|f| f.codec == 6) { break; }
                let first = start;
                let (count, src) = trial(&mut c, start)?;
                start += count;
                workers.push((first, thread::Builder::new().spawn_scoped(scope, move || filters::encode(&src, count))?));
            }
            workers.into_iter().map(|(i, w)| {
                Ok((i, w.join().map_err(|_| anyhow::anyhow!("Log prediction worker stopped"))?))
            }).collect()
        })?;
        for (first, trial) in trials {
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
    if sink.copied > 0 {
        strong::copy(&mut c.source, &mut sink.output, sink.copied, size)?;
        sink.output.flush()?;
        drop(sink);
        drop(c);
        ensure!(dest.as_file().metadata()?.len() < size, "Expanded dense Log");
        *file = dest;
    }
    Ok(())
}
