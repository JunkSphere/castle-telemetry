//! Lossless offline compression. By default only frame boundaries and encoding
//! change. Explicit code linking may also replace validated script envelopes.
mod linked;
use super::{COMPRESSED_BLOCK, Container, LoadControl, MAX_FRAME, Packet, Writer, delta, scene};
use anyhow::{Context, Result, ensure};
use std::{
    collections::VecDeque,
    io::{BufWriter, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    thread,
};

pub struct Report {
    pub before: u64,
    pub after: u64,
    /// Newly linked scripts, when the user opted into pack dependencies.
    pub linked_code: Option<usize>,
}

impl Report {
    pub fn message(&self, output: &Path) -> String {
        let mut message = format!(
            "Compressed copy saved · {:.2} MB → {:.2} MB · {}",
            self.before as f64 / 1e6, self.after as f64 / 1e6, output.display()
        );
        if let Some(count) = self.linked_code {
            message.push_str(" · ");
            message.push_str(&linked::status(count));
        }
        message
    }
}

// Spend less time searching each block in standard compression. Preserve
// the full search for Maximum, Save as Demo and the binary RNG stream.
#[derive(Clone, Copy)]
enum Search { Standard = 5, Full = 6 }

// Larger offline blocks contain recurring rows many frames apart. Search
// the whole 8 MiB block, favouring longer matches with smaller hash tables.
// These settings only affect the encoder. Every frame remains independent.
fn archive(bytes: &[u8], search: Search) -> Result<Vec<u8>> {
    use zstd::zstd_safe::CParameter;
    let mut encoder = zstd::bulk::Compressor::new(9)?;
    for setting in [
        CParameter::WindowLog(23),
        CParameter::HashLog(19),
        CParameter::ChainLog(20),
        CParameter::SearchLog(search as u32),
        CParameter::MinMatch(6),
    ] {
        encoder.set_parameter(setting)?;
    }
    Ok(encoder.compress(bytes)?)
}

// Return only independently decodable frames that pass an exact round trip.
// The source may split an integer or a UTF-8 sequence at either edge.
fn pack(raw: &[u8], parallel: bool, search: Search) -> Result<Option<(u32, Vec<u8>)>> {
    let Some(columns) = delta::encode(raw) else { return Ok(None) };
    // Run the two independent trials together when a core is free. Always
    // compare both encodings, with the same parameters and tie breaker.
    let drawings = || scene::encode(&columns).map(|pages| archive(&pages, search)).transpose();
    let (mut stored, candidate) = if parallel && columns.len() >= MAX_FRAME
        && memchr::memmem::find(&columns, b",\"nodes\":\"").is_some()
    {
        thread::scope(|scope| -> Result<_> {
            let Ok(job) = thread::Builder::new().spawn_scoped(scope, || archive(&columns, search)) else {
                return Ok((archive(&columns, search)?, drawings()?));
            };
            let candidate = drawings();
            let original = job.join().map_err(|_| anyhow::anyhow!("Compression worker stopped"))??;
            Ok((original, candidate?))
        })?
    } else {
        (archive(&columns, search)?, drawings()?)
    };
    let mut codec = 3;
    if let Some(candidate) = candidate && candidate.len() < stored.len() {
        codec = 4;
        stored = candidate;
    }
    if stored.len() >= raw.len() || stored.len() > MAX_FRAME + 65536 {
        return Ok(None);
    }
    let decoded = zstd::bulk::decompress(&stored, raw.len())?;
    let restored = if codec == 4 {
        scene::decode(&decoded, raw.len())?
    } else {
        delta::decode(&decoded, raw.len())?
    };
    ensure!(restored == raw, "Compression round trip failed");
    Ok(Some((codec, stored)))
}

impl<W: Write> Writer<W> {
    pub(crate) fn compressed_frame(&mut self, raw: &[u8]) -> Result<()> {
        ensure!(!raw.is_empty() && raw.len() <= COMPRESSED_BLOCK, "Invalid gameplay block");
        // Save as Demo has already projected these rows onto the Demo schema.
        let parallel = raw.len() > MAX_FRAME && thread::available_parallelism().is_ok_and(|n| n.get() >= 3);
        if let Some((codec, stored)) = pack(raw, parallel, Search::Full)? {
            self.emit(1, codec, raw, &stored)
        } else {
            // High-entropy data or no metadata. Keep the original frame bounds.
            for chunk in raw.chunks(MAX_FRAME) {
                self.demo_frame(chunk)?;
            }
            Ok(())
        }
    }

    // Validate the original payload and CRC. Physical frame numbers can change.
    pub(crate) fn preserve(&mut self, stream: u32, packet: Packet) -> Result<()> {
        let codec = packet.frame.codec;
        ensure!((1..=self.max_stream).contains(&stream) && codec <= 1, "Expected a raw or Zstandard frame");
        if codec == 0 {
            // For uncompressed artwork the verified bytes are the stored payload.
            let raw = packet.decode()?;
            return self.emit(stream, codec, &raw, &raw);
        }
        let raw = packet.clone().decode()?;
        self.emit(stream, codec, &raw, &packet.packed)
    }
}

enum Group {
    Encoded(u32, Vec<u8>, Vec<u8>),
    Original(Vec<Packet>, Vec<u8>),
}

fn compress(packets: Vec<Packet>, stream: usize, parallel: bool, search: Search) -> Result<Group> {
    // An older Studio may already have grouped the input. Revisit even a
    // single block, keeping its original payload on a tie or expansion.
    let mut raw = Vec::with_capacity(packets.iter().map(|p| p.frame.raw).sum());
    let mut original = 0;
    for p in &packets {
        original += 32 + p.packed.len();
        raw.extend_from_slice(&p.clone().decode()?);
    }
    if stream == 0 {
        if let Some((codec, stored)) = pack(&raw, parallel, search)? && 32 + stored.len() < original {
            return Ok(Group::Encoded(codec, raw, stored));
        }
    } else {
        // Coalesce the recorder's short binary RNG flushes. Keep the standard
        // 1 MiB bound and codec 1. No RNG record is parsed or resampled.
        let stored = archive(&raw, Search::Full)?;
        if stored.len() < raw.len() && 32 + stored.len() < original {
            ensure!(zstd::bulk::decompress(&stored, raw.len())? == raw, "RNG round trip failed");
            return Ok(Group::Encoded(1, raw, stored));
        }
    }
    Ok(Group::Original(packets, raw))
}

// Group whole packets. The packet count cap bounds working memory even for
// pathological files containing many one-byte frames.
fn next_group(source: &mut Container, stream: usize, index: &mut usize) -> Result<Vec<Packet>> {
    let limit = if stream == 0 { COMPRESSED_BLOCK } else { MAX_FRAME };
    let mut packets = Vec::new();
    let mut total = 0;
    let mut stored = 0;
    while let Some(&id) = source.stream_frames(stream).get(*index) {
        let frame = &source.frames[id];
        if total + frame.raw > limit || stored + frame.stored > COMPRESSED_BLOCK
            || packets.len() >= 4096
        {
            break;
        }
        total += frame.raw;
        stored += frame.stored;
        packets.push(source.packet(id)?);
        *index += 1;
    }
    Ok(packets)
}

fn transcode(
    source: &mut Container, writer: &mut Writer<impl Write>, search: Search, mut progress: impl FnMut(&str),
) -> Result<()> {
    // Order is significant within a logical stream only. Bounded batches avoid
    // loading a long recording into RAM and keep output order deterministic.
    let cores = thread::available_parallelism().map_or(1, usize::from);
    let lanes = cores.clamp(1, 3);
    let total = source.frames.len();
    let mut last = None;
    let mut update = |done: usize| {
        let percent = done * 100 / total;
        if last != Some(percent) {
            progress(&format!("Compressing recording · {percent}%"));
            last = Some(percent);
        }
    };
    let mut done = 0;
    update(done);
    for stream in 0..2 {
        // Keep at most three input groups alive. Refill each slot as soon
        // as its ordered result is written, even if a later job is busy.
        let count = source.stream_frames(stream).len();
        let id = stream as u32 + 1;
        thread::scope(|scope| -> Result<()> {
            let mut cursor = 0;
            let mut jobs = VecDeque::new();
            let mut slot = 0;
            while cursor < count || !jobs.is_empty() {
                source.load.check()?;
                while jobs.len() < lanes && cursor < count {
                    let packets = next_group(source, stream, &mut cursor)?;
                    ensure!(!packets.is_empty(), "Invalid compression group");
                    let size = packets.len();
                    let parallel = slot < cores - lanes;
                    slot = (slot + 1) % lanes;
                    let job = thread::Builder::new()
                        .spawn_scoped(scope, move || compress(packets, stream, parallel, search))?;
                    jobs.push_back((size, job));
                }
                let (size, job) = jobs.pop_front().context("Missing compression group")?;
                let group = job.join().map_err(|_| anyhow::anyhow!("Compression worker stopped"))??;
                source.load.check()?;
                match group {
                    Group::Encoded(codec, raw, stored) => writer.emit(id, codec, &raw, &stored)?,
                    Group::Original(packets, raw) => {
                        // The worker has already decoded and checked each CRC.
                        let mut rest = raw.as_slice();
                        for packet in packets {
                            let (bytes, tail) = rest.split_at(packet.frame.raw);
                            writer.emit(id, packet.frame.codec, bytes, &packet.packed)?;
                            rest = tail;
                        }
                    }
                }
                done += size;
                update(done);
            }
            Ok(())
        })?;
    }
    for id in source.stream_frames(2).to_vec() {
        writer.preserve(3, source.packet(id)?)?;
        done += 1;
        update(done);
    }
    Ok(())
}

pub fn copy(input: &Path, output: &Path, progress: impl FnMut(&str)) -> Result<Report> {
    copy_with_level(input, output, false, progress)
}

pub fn copy_with_level(
    input: &Path, output: &Path, maximum: bool, progress: impl FnMut(&str),
) -> Result<Report> {
    compress_for_load(input, output, maximum, None, &LoadControl::default(), progress)
}

/// Compare a pack-linked Log with the ordinary compressed copy. Keep the
/// ordinary one on a tie and never add a dependency without explicit opt-in.
pub fn copy_with_linked_code(
    input: &Path, output: &Path, maximum: bool, progress: impl FnMut(&str),
) -> Result<Report> {
    copy_with_code_choice(input, output, maximum, crate::reference::Select::Auto, progress)
}

/// Restrict new script links to the chosen mod or use automatic detection.
pub fn copy_with_code_choice(
    input: &Path, output: &Path, maximum: bool, choice: crate::reference::Select,
    progress: impl FnMut(&str),
) -> Result<Report> {
    compress_for_load(input, output, maximum, Some(LinkChoice::Fixed(choice)), &LoadControl::default(), progress)
}

fn open_recording(input: &Path, load: &LoadControl) -> Result<(Container, u64, &'static str)> {
    let mut source = Container::open_with_load(input, load)?;
    ensure!(source.clean && source.lengths[0] > 0, "Close or recover the recording before saving a copy.");
    let before = source.source_len()?;
    // Split parts and renamed files need the embedded type, not the input filename.
    let head = source.read_stream(0, 0, source.lengths[0].min(MAX_FRAME as u64) as usize)?;
    let line = head.split(|&b| b == b'\n').next().context("Missing session header")?;
    let session: serde_json::Value = serde_json::from_slice(line).context("Invalid session header")?;
    ensure!(session["event"] == "session", "Expected a session header");
    let ext = if crate::demo::is_demo_header(&session) { "cctdemo" } else { "cctlog" };
    Ok((source, before, ext))
}

fn destination_dir<'a>(output: &'a Path, ext: &str) -> Result<&'a Path> {
    ensure!(!output.try_exists()?, "Choose a new filename. Existing files are never replaced.");
    ensure!(output.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)),
        "Save this recording as a .{ext} file.");
    Ok(output.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")))
}

impl Container {
    /// Check the existing frame index before opening the timeline. Dense
    /// gameplay and RNG share large windows. For ordinary grouped gameplay,
    /// suggest extraction only when the data exceeds one full 64-block group.
    pub fn suggest_playback_copy(&self) -> bool {
        if !self.clean || self.lengths[0] == 0 {
            return false;
        }
        let mut grouped = 0u64;
        for frame in &self.frames {
            match frame.codec {
                8 | 9 => return true,
                5 | 6 => {
                    grouped += frame.raw as u64;
                    if grouped > 64 * COMPRESSED_BLOCK as u64 {
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }
}

/// Restore each logical stream in order, without parsing rows or projecting
/// the recording onto a different schema. Decoding verifies each frame CRC.
pub(crate) fn write_playback(
    source: &mut Container, writer: &mut Writer<impl Write>, mut progress: impl FnMut(&str),
) -> Result<()> {
    let total = source.lengths.iter().sum::<u64>();
    ensure!(total != 0, "Empty recording");
    let mut done = 0u64;
    let mut last = 0;
    progress("Extracting recording · 0%");
    let mut advance = |bytes: usize| {
        done += bytes as u64;
        let percent = u128::from(done) * 100 / u128::from(total);
        if percent != last && percent < 100 {
            progress(&format!("Extracting recording · {percent}%"));
            last = percent;
        }
    };
    for stream in 0..3 {
        let output_id = stream as u32 + 1;
        let count = source.stream_frames(stream).len();
        if source.stream_frames(stream).iter().all(|&id| source.frames[id].codec <= 1) {
            // Already independent, including artwork. Keep the existing payloads.
            for index in 0..count {
                source.load.check()?;
                let id = source.stream_frames(stream)[index];
                writer.preserve(output_id, source.packet(id)?)?;
                advance(source.frames[id].raw);
            }
        } else {
            // Reuse the decoder's current group/window and feed a bounded queue
            // of independent 1 MiB frames at the recorder's fast Zstandard level.
            let mut blocks = crate::compact::Blocks::with_level(writer, output_id, 1);
            for index in 0..count {
                source.load.check()?;
                let id = source.stream_frames(stream)[index];
                let raw = source.frame(id)?;
                blocks.append(raw)?;
                advance(raw.len());
            }
            blocks.flush()?;
        }
        // Release gameplay windows before allocating a dense RNG window.
        if stream == 0 {
            source.group = None;
            source.dense = None;
        }
    }
    progress("Extracting recording · 100%");
    Ok(())
}

/// Save a playback copy with the recording's exact Log or Demo extension.
pub fn playback_copy(input: &Path, output: &Path, progress: impl FnMut(&str)) -> Result<Report> {
    let (_, report) = save_playback(input, output, false, &LoadControl::default(), progress)?
        .context("Extraction cancelled")?;
    Ok(report)
}

/// A save dialog shown before opening the source may not know whether a
/// split or renamed recording contains a Log or a Demo.
pub fn playback_copy_auto(
    input: &Path, output: &Path, progress: impl FnMut(&str),
) -> Result<(PathBuf, Report)> {
    save_playback(input, output, true, &LoadControl::default(), progress)?.context("Extraction cancelled")
}

/// Studio owns a cancellable load until the validated file is ready to publish.
pub fn playback_copy_for_load(
    input: &Path, output: &Path, load: &LoadControl, progress: impl FnMut(&str),
) -> Result<Option<(PathBuf, Report)>> {
    save_playback(input, output, true, load, progress)
}

fn save_playback(
    input: &Path, output: &Path, auto: bool, load: &LoadControl, progress: impl FnMut(&str),
) -> Result<Option<(PathBuf, Report)>> {
    let (mut source, before, ext) = open_recording(input, load)?;
    let output = if auto && output.extension().is_none_or(|e| {
        !e.eq_ignore_ascii_case(ext) && crate::demo::is_recording(output)
    }) {
        output.with_extension(ext)
    } else {
        output.to_path_buf()
    };
    let dir = destination_dir(&output, ext)?;
    let mut file = tempfile::Builder::new().prefix(".cct-playback-").tempfile_in(dir)?;
    let sink = BufWriter::new(file.as_file_mut());
    let lengths = source.lengths;
    let mut writer = if lengths[2] == 0 { Writer::new(sink)? } else { Writer::with_assets(sink)? };
    write_playback(&mut source, &mut writer, progress)?;
    writer.finish()?.flush()?;
    drop(source);
    let check = Container::from_source(Box::new(file.reopen()?))?;
    ensure!(check.clean && check.lengths == lengths && check.frames.iter().all(|f| f.codec <= 1),
        "Incomplete playback copy");
    drop(check);
    let after = file.as_file().metadata()?.len();
    file.as_file().sync_all()?;
    if !load.finish() { return Ok(None); }
    file.persist_noclobber(&output).context("Could not save playback copy")?;
    Ok(Some((output, Report { before, after, linked_code: None })))
}

/// Resolve the GUI preference only after reading this recording's fingerprints.
/// CLI callers always use their explicit choice.
#[derive(Clone, Copy)]
pub enum LinkChoice {
    Fixed(crate::reference::Select),
    Recording(fn(&crate::session::Info) -> crate::reference::Select),
}

/// Compress into a staging path. Only an explicit choice enables script
/// linking. The caller finishes the job before publishing the result.
pub fn compress_for_load(
    input: &Path, output: &Path, maximum: bool, link_code: Option<LinkChoice>,
    load: &LoadControl, mut progress: impl FnMut(&str),
) -> Result<Report> {
    let (mut source, before, ext) = open_recording(input, load)?;
    let demo = ext == "cctdemo";
    ensure!(link_code.is_none() || !demo, "Only Logs can link recorded scripts to playback packs.");
    let dir = destination_dir(output, ext)?;
    let mut file = tempfile::Builder::new().prefix(".cct-compress-").tempfile_in(dir)?;
    let dense = source.frames.iter().any(|frame| matches!(frame.codec, 8 | 9));
    let grouped = source.frames.iter().any(|frame| matches!(frame.codec, 5 | 6));
    if grouped || dense {
        // Grouped packets share data. Validate every stream, then keep the
        // original packet layout, including any interleaved RNG or artwork.
        progress("Checking compressed recording…");
        super::group::verify(&mut source)?;
        progress("Copying compressed recording…");
        source.source.seek(SeekFrom::Start(0))?;
        super::copy_for_load(&mut source.source, file.as_file_mut(), before, load)?;
        ensure!(source.source_len()? == before, "Recording changed while copying");
        source.group = None;
        source.dense = None;
        source.rng_group = None;
        if maximum && !demo {
            super::group::dense::repack(&mut file, dir, true, dense, load, &mut progress)?;
        }
        // The normal optimiser works on individual RNG packets. Only
        // the dense pass can replace a complete shared RNG window.
        if !dense {
            super::group::optimise(&mut file, dir, maximum, load, &mut progress)?;
        }
    } else {
        let sink = BufWriter::new(file.as_file_mut());
        let mut writer = if source.lengths[2] == 0 { Writer::new(sink)? } else { Writer::with_assets(sink)? };
        let search = if maximum { Search::Full } else { Search::Standard };
        transcode(&mut source, &mut writer, search, &mut progress)?;
        writer.finish()?.flush()?;
        super::group::optimise(&mut file, dir, maximum, load, &mut progress)?;
    }
    if maximum && !dense {
        source.group = None;
        if !demo {
            super::group::dense::repack(&mut file, dir, !grouped, true, load, &mut progress)?;
        }
        super::group::strong::repack(&mut file, dir, load, &mut progress)?;
    }
    let mut after = file.as_file().metadata()?.len();
    let check = Container::from_source_with_load(Box::new(file.reopen()?), load.clone())?;
    ensure!(check.clean && check.lengths == source.lengths && after <= before,
        "Incomplete compressed recording");
    drop(source);
    let linked_code = if let Some(choice) = link_code {
        let count = linked::try_link(check, &mut file, dir, maximum, choice, &mut progress)?;
        load.check()?;
        after = file.as_file().metadata()?.len();
        progress(&linked::status(count));
        Some(count)
    } else {
        drop(check);
        None
    };
    load.check()?;
    file.as_file().sync_all()?;
    load.check()?;
    file.persist_noclobber(output).context("Could not save compressed copy")?;
    Ok(Report { before, after, linked_code })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Cursor};

    fn assert_playback(path: &Path, streams: [&[u8]; 3]) -> Result<()> {
        let mut copy = Container::open(path)?;
        assert!(copy.clean);
        assert!(!copy.suggest_playback_copy());
        assert_eq!(copy.lengths, streams.map(|s| s.len() as u64));
        assert!(copy.frames.iter().all(|f| f.codec <= 1 && f.raw <= MAX_FRAME));
        for (stream, expected) in streams.into_iter().enumerate() {
            for (i, page) in expected.chunks(MAX_FRAME).enumerate().rev() {
                let bytes = copy.read_stream(stream, (i * MAX_FRAME) as u64, page.len())?;
                assert!(bytes == page, "Mismatch in stream {stream}, page {i}");
            }
        }
        Ok(())
    }

    #[test]
    fn cancelling_compression_or_script_linking_discards_the_staged_copy() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let input = dir.path().join("input.cctlog");
        let output = dir.path().join("output.cctlog");
        let mut writer = Writer::new(Vec::new())?;
        writer.frame(1, b"{\"event\":\"session\"}\n{\"event\":\"stopped\"}\n")?;
        fs::write(&input, writer.finish()?)?;
        let load = LoadControl::default();
        let auto = Some(LinkChoice::Fixed(crate::reference::Select::Auto));
        for (stage, choice) in [("Compressing recording · 100%", None), ("Checking recorded scripts", auto)] {
            assert!(load.begin());
            let result = compress_for_load(&input, &output, true, choice, &load, |message| {
                if message.starts_with(stage) { assert!(load.cancel()); }
            });
            assert_eq!(result.err().unwrap().to_string(), "Loading cancelled");
            assert!(load.cancelled() && !load.finish());
            assert!(!output.exists());
            assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        }
        assert!(load.begin());
        let report = compress_for_load(&input, &output, false, auto, &load, |_| {})?;
        assert_eq!(report.linked_code, Some(0));
        assert!(load.active() && load.finish());
        Ok(())
    }

    #[test]
    fn cancelling_even_after_the_last_block_does_not_publish_a_playback_copy() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let input = dir.path().join("input.cctlog");
        let output = dir.path().join("output.cctlog");
        let mut writer = Writer::new(Vec::new())?;
        writer.frame(1, b"{\"event\":\"session\"}\n")?;
        fs::write(&input, writer.finish()?)?;
        let load = LoadControl::default();
        assert!(load.begin());
        let saved = playback_copy_for_load(&input, &output, &load, |message| {
            if message.ends_with("100%") { assert!(load.cancel()); }
        })?;
        assert!(saved.is_none() && !load.active() && !output.exists());
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn playback_suggestion_uses_only_closed_recording_headers() -> Result<()> {
        // Synthetic payloads are intentionally undecodable. Only the headers
        // should be consulted before offering the user a choice.
        for (stream, codec) in [(1, 8), (2, 9)] {
            let mut w = Writer::new(Vec::new())?;
            w.frame(1, b"{\"event\":\"session\"}\n")?;
            w.emit(stream, codec, b"data", b"dummy")?;
            let mut bytes = w.finish()?;
            let closed = Container::from_source(Box::new(Cursor::new(bytes.clone())))?;
            assert!(closed.suggest_playback_copy());
            bytes.truncate(bytes.len() - 32);
            let open = Container::from_source(Box::new(Cursor::new(bytes)))?;
            assert!(!open.suggest_playback_copy());
        }
        let mut w = Writer::new(Vec::new())?;
        w.emit(2, 9, b"data", b"dummy")?;
        let rng_only = Container::from_source(Box::new(Cursor::new(w.finish()?)))?;
        assert!(!rng_only.suggest_playback_copy());
        Ok(())
    }

    #[test]
    fn playback_suggestion_counts_only_grouped_gameplay_bytes() -> Result<()> {
        for (extra, expected) in [(4, false), (5, true), (6, true)] {
            let mut w = Writer::with_assets(Vec::new())?;
            // Declare 512 MiB without allocating or hashing that much data.
            for i in 0..64 {
                let at = w.output.len() + 8;
                w.emit(1, 5 + i % 2, b"data", b"dummy")?;
                w.output[at..at + 4].copy_from_slice(&(COMPRESSED_BLOCK as u32).to_le_bytes());
            }
            w.emit(1, extra, b"data", b"dummy")?;
            w.emit(2, 7, b"data", b"dummy")?;
            w.frame(3, b"embedded artwork")?;
            let recording = Container::from_source(Box::new(Cursor::new(w.finish()?)))?;
            assert_eq!(recording.suggest_playback_copy(), expected);
        }
        Ok(())
    }

    #[test]
    fn rng_columns_are_independent_and_only_valid_for_stream_two() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let input = dir.path().join("input.cctlog");
        let output = dir.path().join("output.cctlog");
        let mut w = Writer::new(Vec::new())?;
        w.frame(1, b"{\"event\":\"session\",\"demo\":false}\n")?;
        let mut rng = vec![0u8; 64];
        for i in 0..4096u64 {
            let mut row = [0u8; 128];
            row[..8].copy_from_slice(&(i+1).to_le_bytes());
            row[8..16].copy_from_slice(&(123456789 + i * 97).to_le_bytes());
            row[32] = 6;
            rng.extend_from_slice(&row);
        }
        w.frame(2, &rng)?;
        fs::write(&input, w.finish()?)?;
        copy(&input, &output, |_| {})?;
        let mut c = Container::open(&output)?;
        let f = &c.frames[c.stream_frames(1)[0]];
        assert_eq!(f.codec, 7);
        let start = f.offset as usize - 32;
        assert_eq!(c.read_stream(1, 0, rng.len())?, rng);
        let mut bad = fs::read(output)?;
        bad[start] = 1;
        assert!(Container::from_source(Box::new(Cursor::new(bad))).is_err());
        Ok(())
    }

    #[test]
    fn rng_alignment_preserves_split_markers_and_rejects_bad_crc() -> Result<()> {
        let game = b"{\"event\":\"session\",\"qpc_frequency\":1000,\"pid\":5}\n{\"event\":\"stopped\"}\n";
        let art = b"embedded artwork";
        // The recorder's 1 MiB cuts bisect two tick markers after the 64-byte header.
        let tail = 513 * 128;
        let mut rng = vec![0; 64 + 2 * MAX_FRAME + tail];
        rng[..8].copy_from_slice(b"CCTRNG01");
        rng[8] = 1;
        rng[12] = 128;
        rng[16..24].copy_from_slice(&1000u64.to_le_bytes());
        rng[24] = 5;
        let end = rng.len() - 128;
        for (i, row) in rng[64..].chunks_exact_mut(128).enumerate() {
            let seq = i as u64 + 1;
            row[..8].copy_from_slice(&seq.to_le_bytes());
            row[8..16].copy_from_slice(&(seq * 16).to_le_bytes());
            if 64 + i * 128 == end {
                row[32] = 8; // End
            } else {
                row[16..24].copy_from_slice(&seq.div_ceil(2).to_le_bytes());
                row[32] = 6 + (i % 2) as u8; // TickBegin, TickEnd
                row[36] = 1; // Scoped
                row[40] = 3;
            }
        }
        for supported in [true, false] {
            let dir = tempfile::tempdir()?;
            let src = dir.path().join("capture.cctlog");
            let dst = dir.path().join("compressed.cctlog");
            // An unknown final kind must abandon the entire alignment trial.
            if !supported { rng[end + 32] = 99; }
            let mut w = Writer::with_assets(Vec::new())?;
            w.frame(1, game)?;
            for part in rng.chunks(MAX_FRAME) { w.frame(2, part)?; }
            w.frame(3, art)?;
            fs::write(&src, w.finish()?)?;
            let report = copy(&src, &dst, |_| {})?;
            let mut c = Container::open(&dst)?;
            assert_eq!(c.lengths, [game.len() as u64, rng.len() as u64, art.len() as u64]);
            assert_eq!(c.read_stream(0, 0, game.len())?, game);
            assert_eq!(c.read_stream(2, 0, art.len())?, art);
            let shift = if supported { 64 } else { 0 };
            let sizes: Vec<_> = c.stream_frames(1).iter().map(|&id| c.frames[id].raw).collect();
            assert_eq!(sizes, [MAX_FRAME - shift, MAX_FRAME, 64 + tail + shift]);
            for (i, part) in rng.chunks(MAX_FRAME).enumerate().rev() {
                assert!(c.read_stream(1, (i * MAX_FRAME) as u64, part.len())? == part, "RNG page {i}");
            }
            if !supported { continue; }
            assert!(report.after < report.before);
            assert!(c.stream_frames(1).iter().all(|&id| c.frames[id].codec == 7));
            let crc = c.frames[c.stream_frames(1)[2]].offset as usize - 8;
            drop(c);
            let again = dir.path().join("again.cctlog");
            copy(&dst, &again, |_| {})?;
            let mut bytes = fs::read(&dst)?;
            assert_eq!(bytes, fs::read(&again)?);
            fs::remove_file(&again)?;
            playback_copy(&dst, &again, |_| {})?;
            assert_playback(&again, [game, &rng, art])?;
            fs::remove_file(&again)?;
            bytes[crc] ^= 1;
            fs::write(&src, bytes)?;
            assert!(copy(&src, &again, |_| {}).is_err());
            assert!(playback_copy(&src, &again, |_| {}).is_err());
            assert!(!again.exists());
        }
        Ok(())
    }

    #[test]
    fn split_log_preserves_interleaved_streams_and_random_access() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let input = dir.path().join("test.cctlog");
        let output = dir.path().join("compressed.CCTLOG");
        let mut rows = b"{\"event\":\"session\",\"schema\":1,\"demo\":false}\n".to_vec();
        for i in 1..=120_000u64 {
            writeln!(rows, "{{\"event\":\"unknown\",\"seq\":{i},\"qpc\":{},\"tick\":{},\"exact\":-12.12345678912345}}",
                1_234_567_890_123 + i * 19, i / 6)?;
        }
        let mut writer = Writer::with_assets(Vec::new())?;
        let mut rng = Vec::new();
        for (i, chunk) in rows.chunks(300_001).enumerate() {
            writer.frame(1, chunk)?;
            writer.frame(2, &i.to_le_bytes())?;
            rng.extend_from_slice(&i.to_le_bytes());
        }
        writer.frame(3, b"embedded artwork")?;
        let original = writer.finish()?;
        fs::write(&input, &original)?;
        let parts = crate::parts::split(&input, &dir.path().join("parts"), 130_000)?;
        assert!(parts.len() > 1);
        let report = copy(&parts[1], &output, |_| {})?;
        assert_eq!(report.before, original.len() as u64);
        assert!(report.after < report.before);
        assert_eq!(fs::read(input)?, original);
        let mut c = Container::open(&output)?;
        let boundary = c.frames[0].raw;
        assert_eq!(c.frames[0].codec, 3);
        assert!(boundary > MAX_FRAME);
        assert_eq!(c.read_stream(0, boundary as u64 - 5, 10)?, rows[boundary-5..boundary+5]);
        assert_eq!(c.stream_frames(1).len(), 1);
        assert_eq!(c.frames[c.stream_frames(1)[0]].codec, 1);
        assert_eq!(c.read_stream(1, 0, rng.len())?, rng);
        assert_eq!(c.read_stream(2, 0, 16)?, b"embedded artwork");
        for (n, bytes) in rows.chunks(MAX_FRAME).enumerate().rev() {
            assert_eq!(c.read_stream(0, (n * MAX_FRAME) as u64, bytes.len())?, bytes);
        }
        let again = dir.path().join("again.cctlog");
        let second = copy(&output, &again, |_| {})?;
        assert!(second.after <= second.before);
        assert!(copy(&output, &again, |_| {}).is_err());
        assert!(copy(&output, &dir.path().join("wrong.cctdemo"), |_| {}).is_err());
        let suggested = dir.path().join("play.cctdemo");
        let (path, report) = playback_copy_auto(&parts[1], &suggested, |_| {})?;
        assert_eq!(path, dir.path().join("play.cctlog"));
        assert!(!suggested.exists());
        assert_eq!(report.before, original.len() as u64);
        assert_playback(&path, [&rows, &rng, b"embedded artwork"])?;
        Ok(())
    }

    #[test]
    fn repacks_an_existing_demo_and_keeps_the_smaller_payload() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let src = dir.path().join("old.cctdemo");
        let dst = dir.path().join("new.cctdemo");
        let mut raw = b"{\"event\":\"session\",\"demo\":true}\n".to_vec();
        for n in 0..50_000 {
            writeln!(raw, "{{\"event\":\"x\",\"seq\":{n},\"qpc\":{},\"tick\":{}}}", n * 37, n / 5)?;
        }
        let mut w = Writer::new(Vec::new())?;
        let columns = delta::encode(&raw).unwrap();
        let fast = zstd::bulk::compress(&columns, -5)?;
        w.emit(1, 3, &raw, &fast)?;
        fs::write(&src, w.finish()?)?;
        let report = copy(&src, &dst, |_| {})?;
        assert!(report.after < report.before);
        let mut reader = Container::open(&dst)?;
        assert_eq!(reader.frames.len(), 1);
        assert_eq!(reader.frame(0)?, raw.as_slice());

        let play = dir.path().join("play.CCTDEMO");
        playback_copy(&dst, &play, |_| {})?;
        assert_playback(&play, [&raw, &[], &[]])?;
        let again = dir.path().join("again.cctdemo");
        let report = copy(&dst, &again, |_| {})?;
        assert_eq!(report.after, report.before);
        assert_eq!(fs::read(dst)?, fs::read(again)?);
        Ok(())
    }

    // Moving allocations, changing playheads and variable page sizes. Each
    // page contains 1–28 complete, little-endian 44-byte display nodes.
    fn tree_recording(demo: bool, ticks: u32) -> Result<Vec<u8>> {
        let mut raw = Vec::new();
        writeln!(raw, "{{\"event\":\"session\",\"schema\":1,\"qpc_frequency\":1000,\"demo\":{demo}}}")?;
        for tick in 1..=ticks {
            let mut page = Vec::new();
            for id in 1..=1 + tick % 28 {
                let t = (tick * id) as f32;
                page.extend(u16::from(id > 1).to_le_bytes());
                page.extend((id as u16 + 50).to_le_bytes());
                page.extend((id as i32 - 16384).to_le_bytes());
                page.extend(((tick % 60 + 1) as u16).to_le_bytes());
                page.extend([60, 0, 0, 0, 3, 0]);
                for v in [100., 100., 0., 0., 1.25 * t, -0.375 * t] {
                    page.extend(v.to_le_bytes());
                }
                page.extend(id.to_le_bytes());
            }
            writeln!(raw, "{{\"event\":\"display_tree\",\"seq\":{},\"tick\":{tick},\"qpc\":{},\"first\":0,\"nodes\":\"{}\"}}",
                tick * 2 - 1, tick * 33, crate::container::hex(&page))?;
            writeln!(raw, "{{\"event\":\"tick_end\",\"seq\":{},\"tick\":{tick}}}", tick * 2)?;
        }
        writeln!(raw, "{{\"event\":\"stopped\"}}")?;
        Ok(raw)
    }

    #[test]
    fn scene_compression_keeps_a_log_complete_and_exportable() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let src = dir.path().join("renamed.cctdemo");
        let log = dir.path().join("compressed.cctlog");
        let demo = dir.path().join("converted.cctdemo");
        let raw = tree_recording(false, 900)?;
        assert!(raw.len() > MAX_FRAME);
        let mut w = Writer::new(Vec::new())?;
        for chunk in raw.chunks(MAX_FRAME) {
            w.frame(1, chunk)?;
        }
        fs::write(&src, w.finish()?)?;
        copy(&src, &log, |_| {})?;
        let mut c = Container::open(&log)?;
        assert!(c.frames.iter().any(|f| f.codec >= 4));
        for (i, chunk) in raw.chunks(MAX_FRAME).enumerate() {
            assert_eq!(c.read_stream(0, (i * MAX_FRAME) as u64, chunk.len())?, chunk);
        }
        assert_eq!(crate::demo::copy(&log, &demo, &[], |_| {})?.ticks, 900);
        let mut converted = Container::open(&demo)?;
        assert_eq!(converted.frames[0].codec, 4);
        assert!(converted.frames[0].raw > MAX_FRAME);
        let mut expected = raw.split(|&b| b == b'\n');
        converted.visit_json(|_, _, row| {
            let original: serde_json::Value = serde_json::from_slice(expected.next().unwrap())?;
            if row["event"] == "session" {
                assert!(crate::demo::is_demo_header(&row));
            } else {
                assert_eq!(row, original);
            }
            Ok(())
        })?;
        assert_eq!(expected.next(), Some(&b""[..]));
        Ok(())
    }

    #[test]
    fn scene_repack_preserves_bytes_and_never_publishes_corruption() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let src = dir.path().join("older.cctlog");
        let dst = dir.path().join("smaller.cctdemo");
        let again = dir.path().join("again.cctdemo");
        let raw = tree_recording(true, 300)?;
        let mut w = Writer::new(Vec::new())?;
        w.emit(1, 3, &raw, &archive(&delta::encode(&raw).unwrap(), Search::Full)?)?;
        fs::write(&src, w.finish()?)?;
        let report = copy(&src, &dst, |_| {})?;
        assert!(report.after < report.before);
        let mut c = Container::open(&dst)?;
        assert_eq!(c.frames[0].codec, 4);
        assert_eq!(c.frame(0)?, raw.as_slice());
        drop(c);
        let second = copy(&dst, &again, |_| {})?;
        assert_eq!(second.after, second.before);
        let bytes = fs::read(&dst)?;
        assert_eq!(bytes, fs::read(&again)?);
        fs::remove_file(&again)?;
        // Corrupt the decoded checksum and the Zstandard payload separately.
        for index in [40, 48] {
            let mut broken = bytes.clone();
            broken[index] ^= 1;
            fs::write(&dst, broken)?;
            assert!(copy(&dst, &again, |_| {}).is_err());
            assert!(!again.exists());
        }
        Ok(())
    }

    #[test]
    fn grouped_log_preserves_diagnostics_rng_and_artwork() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let src = dir.path().join("capture.cctlog");
        let dst = dir.path().join("archived.cctlog");
        let again = dir.path().join("archived-again.cctlog");
        let raw = tree_recording(false, 200)?;
        let mut input = Vec::new();
        let mut writer = Writer::with_assets(Vec::new())?;
        let (header, body) = raw.split_at(raw.iter().position(|&b| b == b'\n').unwrap()+1);
        input.extend_from_slice(header);
        let body = body.strip_suffix(b"{\"event\":\"stopped\"}\n").unwrap();
        let mut rng = Vec::new();
        for i in 0..80 {
            input.extend_from_slice(body);
            writeln!(input, "{{\"event\":\"vm_set\",\"seq\":{i},\"value\":-0.01230000000000001}}")?;
            rng.extend_from_slice(&[0xff, i as u8, 0, 0xfe]);
        }
        input.extend_from_slice(b"{\"event\":\"stopped\"}\n");
        assert!(input.len() > COMPRESSED_BLOCK * 2);
        for page in input.chunks(MAX_FRAME) {
            writer.frame(1, page)?;
        }
        writer.frame(2, &rng)?;
        writer.frame(3, b"embedded artwork")?;
        fs::write(&src, writer.finish()?)?;
        copy(&src, &dst, |_| {})?;
        let mut c = Container::open(&dst)?;
        assert!(c.frames.iter().any(|frame| matches!(frame.codec, 5 | 6)));
        for (i, part) in input.chunks(MAX_FRAME).enumerate().rev() {
            assert_eq!(c.read_stream(0, (i * MAX_FRAME) as u64, part.len())?, part);
        }
        assert_eq!(c.read_stream(1, 0, rng.len())?, rng);
        assert_eq!(c.read_stream(2, 0, 16)?, b"embedded artwork");
        copy(&dst, &again, |_| {})?;
        let play = dir.path().join("play.cctlog");
        let mut updates = Vec::new();
        let report = playback_copy(&dst, &play, |message| updates.push(message.to_owned()))?;
        assert_eq!(report.before, fs::metadata(&dst)?.len());
        assert_eq!(report.after, fs::metadata(&play)?.len());
        assert_eq!(report.linked_code, None);
        assert_eq!(updates.first().unwrap(), "Extracting recording · 0%");
        assert_eq!(updates.last().unwrap(), "Extracting recording · 100%");
        assert!((3..=101).contains(&updates.len()));
        assert_playback(&play, [&input, &rng, b"embedded artwork"])?;
        assert_eq!(fs::read(&dst)?, fs::read(&again)?);
        Ok(())
    }

    #[test]
    fn parallel_trials_choose_identical_gameplay_bytes() -> Result<()> {
        let raw = tree_recording(true, 150)?;
        let rows = raw.repeat((3 * MAX_FRAME).div_ceil(raw.len()));
        ensure!(rows.len() <= COMPRESSED_BLOCK && delta::encode(&rows).unwrap().len() >= MAX_FRAME);
        for search in [Search::Standard, Search::Full] {
            let serial = pack(&rows, false, search)?;
            ensure!(serial.is_some() && serial == pack(&rows, true, search)?);
        }
        Ok(())
    }

    #[test]
    fn grouped_demo_copy_keeps_the_layout_and_validates_late_artwork() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let dst = dir.path().join("again.cctdemo");
        let raw = tree_recording(true, 150)?;
        let header = raw.iter().position(|&b| b == b'\n').unwrap() + 1;
        let rows = raw[header..].strip_suffix(b"{\"event\":\"stopped\"}\n").unwrap();
        let (codec, packed) = pack(rows, false, Search::Full)?.unwrap();
        assert_eq!(codec, 4);
        let mut file = tempfile::NamedTempFile::new_in(dir.path())?;
        let mut w = Writer::with_assets(file.as_file_mut())?;
        w.frame(1, &raw[..header])?;
        // Two groups even at the 64-block cap. Reuse the same synthetic
        // motion so grouping can eliminate repeated data across blocks.
        for _ in 0..66 {
            w.emit(1, codec, rows, &packed)?;
        }
        w.frame(1, &raw[header + rows.len()..])?;
        w.frame(3, b"embedded artwork")?;
        w.finish()?.flush()?;
        crate::container::group::optimise(&mut file, dir.path(), false, &LoadControl::default(), |_| {})?;
        let mut c = Container::open(file.path())?;
        assert!(c.frames.iter().filter(|f| matches!(f.codec, 5 | 6)).count() >= 2);
        let boundary = (header + 64 * rows.len()) as u64;
        assert_eq!(c.read_stream(0, boundary, rows.len())?, rows);
        assert_eq!(c.read_stream(0, header as u64, rows.len())?, rows);
        let art = c.frames[c.stream_frames(2)[0]].offset;
        drop(c);
        let report = copy(file.path(), &dst, |_| {})?;
        assert_eq!(report.after, report.before);
        assert_eq!(fs::read(file.path())?, fs::read(&dst)?);
        fs::remove_file(&dst)?;
        file.as_file_mut().seek(SeekFrom::Start(art))?;
        file.as_file_mut().write_all(&[0xff])?;
        assert!(copy(file.path(), &dst, |_| {}).is_err());
        assert!(playback_copy(file.path(), &dst, |_| {}).is_err());
        assert!(!dst.exists());
        Ok(())
    }

    #[test]
    fn demos_stay_demos_and_damage_never_publishes_a_copy() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let src = dir.path().join("renamed.cctlog");
        let dst = dir.path().join("saved.cctdemo");
        let mut w = Writer::new(Vec::new())?;
        w.frame(1, b"{\"event\":\"session\",\"demo\":true}\n")?;
        w.frame(1, b"{\"event\":\"stopped\"}\n")?;
        let original = w.finish()?;
        fs::write(&src, &original)?;
        assert!(copy(&src, &src, |_| {}).is_err());
        assert!(copy(&src, &dir.path().join("log.cctlog"), |_| {}).is_err());
        copy(&src, &dst, |_| {})?;
        fs::remove_file(&dst)?;
        assert!(playback_copy(&src, &dst.with_extension("cctlog"), |_| {}).is_err());
        assert!(playback_copy_auto(&src, &dst.with_extension("txt"), |_| {}).is_err());
        let (path, _) = playback_copy_auto(&src, &dir.path().join("saved"), |_| {})?;
        assert_eq!(path, dst);
        assert!(playback_copy_auto(&src, &dst.with_extension("cctlog"), |_| {}).is_err());
        assert!(playback_copy(&src, &dst, |_| {}).is_err());
        assert_eq!(fs::read(&dst)?, original);
        fs::remove_file(&dst)?;
        let mut corrupt = original.clone();
        let last = corrupt.len() - 33;
        corrupt[last] ^= 1;
        for invalid in [&original[..original.len()-32], &corrupt[..]] {
            fs::write(&src, invalid)?;
            assert!(copy(&src, &dst, |_| {}).is_err());
            assert!(playback_copy(&src, &dst, |_| {}).is_err());
            assert!(!dst.exists());
            assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        }
        Ok(())
    }

    #[test]
    fn codec_is_limited_to_gameplay_and_bounded_before_allocation() -> Result<()> {
        let clocks = b"{\"event\":\"x\",\"qpc\":100,\"seq\":1,\"tick\":2}\n".repeat(1000);
        for (codec, rows) in [(3, clocks), (4, tree_recording(true, 150)?)] {
            let mut w = Writer::with_assets(Vec::new())?;
            w.compressed_frame(&rows)?;
            let valid = w.finish()?;
            assert_eq!(valid[20], codec);
            for (at, n) in [(16, 2), (16, 3), (20, 7), (24, COMPRESSED_BLOCK as u32 + 1),
                            (28, MAX_FRAME as u32 + 65537)] {
                let mut bad = valid.clone();
                bad[at..at+4].copy_from_slice(&n.to_le_bytes());
                assert!(Container::from_source(Box::new(Cursor::new(bad))).is_err());
            }
            let mut bad = valid;
            bad[40] ^= 1;
            let mut c = Container::from_source(Box::new(Cursor::new(bad)))?;
            assert!(c.read_stream(0, 0, 1).is_err());
        }
        Ok(())
    }
}
