//! Link only complete, supported script archives. Recorder chunks can be
//! separated by arbitrary telemetry, cross frames, or belong to distinct
//! revisions of the same PAK. Never export a range to make a whole Log.
use super::{Container, LoadControl, MAX_FRAME, Writer};
use crate::{artwork::scripts::{self, Collector, Linker}, session::Info};
use anyhow::{Result, ensure};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{BufWriter, Read, Seek, SeekFrom, Write},
    path::Path,
};
use tempfile::NamedTempFile;

pub(super) fn status(count: usize) -> String {
    match count {
        0 => "No new script links · kept ordinary compression".into(),
        1 => "Linked 1 script · matching playback pack required to restore code".into(),
        n => format!("Linked {n} scripts · matching playback packs required to restore code"),
    }
}

type Revision = (String, String);
type Slots = BTreeMap<Revision, Vec<(u64, usize, u64)>>;

// Require all six original fields, no duplicates, and no extensions. A
// future recorder might store additional evidence alongside a chunk.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Chunk<'a> {
    event: &'a str,
    movie: &'a str,
    sha256: &'a str,
    part: u64,
    parts: u64,
    data: &'a str,
}

// Discover only the evidence used by the recording's normal script reader
// and pack chooser. There is no need to index ticks, drawings or RNG here.
fn evidence_filter() -> impl Fn(u64, &[u8]) -> bool {
    let script = memchr::memmem::Finder::new(b"script_");
    let source = memchr::memmem::Finder::new(b"_source");
    let escaped = memchr::memmem::Finder::new(b"\\u");
    move |offset, line| offset == 0 || script.find(line).is_some()
        || source.find(line).is_some() || escaped.find(line).is_some()
}

fn inspect(source: &mut Container, mut progress: impl FnMut(&str)) -> Result<(Info, Slots)> {
    let mut info = Info::default();
    let mut collector = Collector::default();
    let mut slots = Slots::new();
    let mut rows = 0;
    let mut sources = BTreeSet::new();
    let mut eligible = true;
    let relevant = evidence_filter();
    let mut next = 0;
    let length = source.lengths[0].max(1);
    let load = source.load.clone();
    source.visit_lines(|offset, line| {
        if offset >= next {
            let pct = (offset as u128 * 100 / length as u128) as u64;
            progress(&format!("Checking recorded scripts · {pct}%"));
            next = offset.saturating_add((length / 100).max(1));
        }
        load.check()?;
        if !eligible || !relevant(offset, line) { return Ok(()); }
        let Ok(row) = serde_json::from_slice::<Value>(line) else { return Ok(()) };
        match row["event"].as_str() {
            Some("script_archive") => {
                // The reader caps valid input at 512 revisions and 64 MiB
                // of hex in 64 KiB chunks. Also bound malformed row maps.
                rows += 1;
                if rows > 2048 { eligible = false; return Ok(()); }
                if let Ok(c) = serde_json::from_slice::<Chunk>(line)
                    && c.event == "script_archive" && c.movie.len() <= 100 && c.sha256.len() == 64
                    && c.part < c.parts && c.data.len() <= 65_536
                    && !(c.part == 0 && c.data.get(192..200) == Some("43545344"))
                {
                    let key = (c.movie.to_ascii_lowercase(), c.sha256.to_owned());
                    let positions = slots.entry(key).or_default();
                    if c.part == positions.len() as u64 {
                        positions.push((offset, line.len(), c.parts));
                    }
                }
            }
            Some(event @ ("art_source" | "actor_source")) => {
                // Mirror Session::open. Scoped rows may inform Collector
                // but are not evidence for the reference selection.
                let field = if event == "art_source" { "scene" } else { "pak" };
                if (row["context"].as_u64().is_none() || row["tick"].as_u64().is_none())
                    && let (Some(name), Some(hash)) = (row[field].as_str(), row["sha256"].as_str())
                    && crate::pack_info::digest(hash).is_some()
                {
                    if name.len() > 100 { eligible = false; return Ok(()); }
                    let pair = (name.to_ascii_lowercase(), hash.to_ascii_lowercase());
                    if sources.insert(pair) {
                        if sources.len() > 4096 { eligible = false; return Ok(()); }
                        let mut source = serde_json::json!({"event":event, "sha256":hash});
                        source[field] = name.into();
                        info.metadata.push(source);
                    }
                }
            }
            Some("script_gap" | "session") => {}
            _ => return Ok(()),
        }
        collector.push(&row);
        Ok(())
    })?;
    if !eligible { return Ok((Info::default(), Slots::new())); }
    info.recorded_scripts = collector.finish().into();
    Ok((info, slots))
}

struct Edit {
    start: u64,
    end: u64,
    bytes: Vec<u8>,
}

#[derive(Default)]
struct Plan {
    edits: Vec<Edit>,
    count: usize,
}

impl Plan {
    fn build(info: &Info, mut slots: Slots, load: &LoadControl,
             mut pack: impl FnMut(&str, &scripts::Archive) -> Option<String>) -> Result<Self> {
        let mut plan = Self::default();
        for (name, doc) in &info.recorded_scripts.scripts {
            load.check()?;
            let movie = name.strip_suffix(&format!("@{}", doc.pak_sha256)).unwrap_or(name);
            let Some(positions) = slots.remove(&(movie.to_owned(), doc.pak_sha256.clone())) else { continue };
            // Collector has already validated order and part count. If any
            // part used an unknown envelope, retain the entire revision.
            if !positions.first().is_some_and(|p| p.2 == positions.len() as u64) { continue; }
            let Some(packed) = pack(name, doc) else { continue };
            let mut linked = doc.clone();
            linked.packed = packed;
            let mut replacement = scripts::rows(name, &linked);
            let mut edits = Vec::new();
            for (start, len, _) in positions {
                let mut bytes = Vec::new();
                if let Some(row) = replacement.next() {
                    serde_json::to_writer(&mut bytes, &row)?;
                    bytes.push(b'\n');
                }
                if bytes.len() > len { edits.clear(); break; }
                edits.push(Edit { start, end: start + len as u64, bytes });
            }
            if !edits.is_empty() && replacement.next().is_none() {
                plan.edits.extend(edits);
                plan.count += 1;
            }
        }
        plan.edits.sort_unstable_by_key(|edit| edit.start);
        Ok(plan)
    }

    fn overlapping(&self, start: u64, end: u64) -> &[Edit] {
        let first = self.edits.partition_point(|edit| edit.end <= start);
        let last = self.edits.partition_point(|edit| edit.start < end);
        &self.edits[first..last]
    }

    // Place each shorter replacement at its old starting offset. This also
    // works when a frame contains just the middle of a discarded chunk.
    fn apply(&self, start: u64, raw: &[u8]) -> Vec<u8> {
        let end = start + raw.len() as u64;
        let mut out = Vec::with_capacity(raw.len());
        let mut at = start;
        for edit in self.overlapping(start, end) {
            let lo = edit.start.max(start);
            let hi = edit.end.min(end);
            out.extend_from_slice(&raw[(at - start) as usize..(lo - start) as usize]);
            let within = |pos| ((pos - edit.start) as usize).min(edit.bytes.len());
            out.extend_from_slice(&edit.bytes[within(lo)..within(hi)]);
            at = hi;
        }
        out.extend_from_slice(&raw[(at - start) as usize..]);
        out
    }
}

// Copy complete untouched frames, including shared RNG and drawing windows.
// Only the outer sequence may change when a script chunk disappears.
fn copy_frame(source: &mut Container, id: usize, out: &mut Writer<impl Write>) -> Result<()> {
    source.load.check()?;
    let frame = &source.frames[id];
    source.source.seek(SeekFrom::Start(frame.offset - 32))?;
    let mut header = [0; 32];
    source.source.read_exact(&mut header)?;
    out.seq += 1;
    header[16..24].copy_from_slice(&out.seq.to_le_bytes());
    out.output.write_all(&header)?;
    let n = frame.stored as u64;
    ensure!(std::io::copy(&mut source.source.by_ref().take(n), &mut out.output)? == n, "Short recording frame");
    Ok(())
}

fn window(source: &mut Container, first: usize) -> Result<usize> {
    let frame = &source.frames[first];
    if !matches!(frame.codec, 5 | 6 | 8) { return Ok(1); }
    let mut tag = [0; 4];
    source.source.seek(SeekFrom::Start(frame.offset))?;
    source.source.read_exact(&mut tag)?;
    let count = if frame.codec == 8 { u16::from_le_bytes([tag[2], tag[3]]) as usize } else { tag[1] as usize };
    ensure!(count >= 2 && count <= source.frames.len() - first, "Incomplete script compression window");
    Ok(count)
}

fn rewrite(
    source: &mut Container, plan: &Plan, dir: &Path, maximum: bool, out: &mut Writer<impl Write>,
) -> Result<()> {
    let mut pos = 0;
    while pos < source.stream_frames(0).len() {
        source.load.check()?;
        let first = source.stream_frames(0)[pos];
        let count = window(source, first)?;
        let last = &source.frames[first + count - 1];
        let end = last.logical + last.raw as u64;
        pos += count;
        ensure!(source.stream_frames(0).get(pos - 1) == Some(&(first + count - 1)), "Invalid gameplay window");
        if plan.overlapping(source.frames[first].logical, end).is_empty() {
            for id in first..first + count { copy_frame(source, id, out)?; }
            continue;
        }
        if count == 1 {
            let start = source.frames[first].logical;
            let bytes = plan.apply(start, source.frame(first)?);
            if !bytes.is_empty() { out.compressed_frame(&bytes)?; }
            continue;
        }
        // Rebuild only the shared window containing a change. Running a
        // second maximum pass on an entire long Log can take minutes.
        let mut file = NamedTempFile::new_in(dir)?;
        let mut writer = Writer::new(BufWriter::new(file.as_file_mut()))?;
        for id in first..first + count {
            let start = source.frames[id].logical;
            let bytes = plan.apply(start, source.frame(id)?);
            if !bytes.is_empty() { writer.compressed_frame(&bytes)?; }
        }
        writer.finish()?.flush()?;
        // No later window shares a dictionary with this one.
        source.group = None;
        source.dense = None;
        crate::container::group::optimise(&mut file, dir, maximum, &source.load, |_| {})?;
        if maximum || source.frames[first].codec == 8 {
            crate::container::group::dense::repack(&mut file, dir, true, false, &source.load, |_| {})?;
            crate::container::group::strong::repack(&mut file, dir, &source.load, |_| {})?;
        }
        let mut group = Container::from_source_with_load(Box::new(file.reopen()?), source.load.clone())?;
        for id in 0..group.frames.len() { copy_frame(&mut group, id, out)?; }
    }
    for stream in 1..3 {
        for pos in 0..source.stream_frames(stream).len() {
            let id = source.stream_frames(stream)[pos];
            copy_frame(source, id, out)?;
        }
    }
    Ok(())
}

// Check actual reopened bytes against the original gaps and replacements,
// independently of packet layout. This covers blank lines, unsupported
// records, incomplete final lines, and binary streams byte for byte.
fn verify(
    source: &mut Container, dest: &mut Container, plan: &Plan, mut progress: impl FnMut(&str),
) -> Result<scripts::Recorded> {
    ensure!(dest.clean, "Incomplete linked copy");
    let mut scratch = Vec::new();
    let mut actual = Vec::new();
    // Feed the actual reopened bytes directly to the script reader. This
    // avoids inflating an entire long Log again just to validate its links.
    let mut lines = crate::container::GameplayLines::default();
    let mut collector = Collector::default();
    let relevant = evidence_filter();
    let mut observe = |offset, line: &[u8]| {
        if relevant(offset, line) && let Ok(row) = serde_json::from_slice::<Value>(line) {
            collector.push(&row);
        }
        Ok(())
    };
    let mut last_pct = 0;
    for stream in 0..3 {
        let mut input = 0;
        let mut output = 0;
        let edits: &[Edit] = if stream == 0 { &plan.edits } else { &[] };
        for edit in edits.iter().map(Some).chain([None]) {
            let end = edit.map_or(source.lengths[stream], |e| e.start);
            while input < end {
                source.load.check()?;
                let n = (end - input).min(MAX_FRAME as u64) as usize;
                scratch.clear();
                actual.clear();
                source.append_stream(stream, input, n, &mut scratch)?;
                dest.append_stream(stream, output, n, &mut actual)?;
                ensure!(actual == scratch, "Linked copy changed a recording stream");
                if stream == 0 {
                    lines.push(&actual, &mut observe)?;
                    let pct = input as u128 * 100 / source.lengths[0] as u128;
                    if pct > last_pct {
                        progress(&format!("Verifying linked recording · {pct}%"));
                        last_pct = pct;
                    }
                }
                input += n as u64;
                output += n as u64;
            }
            if let Some(edit) = edit {
                let replacement = dest.read_stream(stream, output, edit.bytes.len())?;
                ensure!(replacement == edit.bytes, "Invalid script replacement");
                lines.push(&replacement, &mut observe)?;
                input = edit.end;
                output += edit.bytes.len() as u64;
            }
        }
        ensure!(dest.lengths[stream] == output, "Unexpected linked stream length");
        for reader in [&mut *source, &mut *dest] {
            reader.group = None;
            reader.dense = None;
            reader.rng_group = None;
        }
    }
    Ok(collector.finish())
}

fn restored(before: &scripts::Recorded, after: &scripts::Recorded) -> bool {
    before.scripts.len() == after.scripts.len()
        && before.scripts.iter().all(|(name, original)| {
            after.scripts.get(name).is_some_and(|doc| {
                doc.pak_sha256 == original.pak_sha256 && doc.swf_sha256 == original.swf_sha256
                    && doc.action_sha256 == original.action_sha256 && doc.tags == original.tags && doc.bytes == original.bytes
            })
        })
}

pub(super) fn try_link(
    mut source: Container, file: &mut NamedTempFile, dir: &Path, maximum: bool,
    choice: super::LinkChoice, mut progress: impl FnMut(&str),
) -> Result<usize> {
    progress("Checking recorded scripts against installed playback packs…");
    source.load.check()?;
    let (mut info, slots) = inspect(&mut source, &mut progress)?;
    if slots.is_empty() || info.recorded_scripts.scripts.is_empty() { return Ok(0); }
    source.group = None;
    source.dense = None;
    let choice = match choice {
        super::LinkChoice::Fixed(choice) => {
            info.references = crate::reference::Choices::for_linking(&info, choice);
            choice
        }
        super::LinkChoice::Recording(resolve) => {
            info.references = crate::reference::Choices::inspect(&info);
            resolve(&info)
        }
    };
    source.load.check()?;
    let mut linker = Linker::for_choice(&info, choice);
    let plan = Plan::build(&info, slots, &source.load, |name, doc| linker.pack(name, doc))?;
    drop(linker);
    let original = info.recorded_scripts.clone();
    drop(info);
    if plan.count == 0 { return Ok(0); }

    progress("Compressing recorded script differences…");
    let mut candidate = NamedTempFile::new_in(dir)?;
    let sink = BufWriter::new(candidate.as_file_mut());
    let mut writer = if source.lengths[2] == 0 { Writer::new(sink)? } else { Writer::with_assets(sink)? };
    rewrite(&mut source, &plan, dir, maximum, &mut writer)?;
    writer.finish()?.flush()?;
    if candidate.as_file().metadata()?.len() >= file.as_file().metadata()?.len() { return Ok(0); }

    progress("Verifying linked scripts and recording streams…");
    let mut check = Container::from_source_with_load(Box::new(candidate.reopen()?), source.load.clone())?;
    let reopened = verify(&mut source, &mut check, &plan, &mut progress)?;
    drop(source);
    // The matching pack may have disappeared, or the reader's aggregate
    // budgets may have been reached. The ordinary copy is still available.
    if !restored(&original, &reopened) { return Ok(0); }
    drop(check);
    *file = candidate;
    Ok(plan.count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container::{compression::{copy, copy_with_linked_code}, hex};
    use sha2::{Digest, Sha256};
    use std::{fs, io::Cursor};

    fn archive() -> Result<scripts::Archive> {
        let mut data = b"CTACT001\x06".to_vec();
        data.extend(0u16.to_le_bytes());
        data.extend(2u32.to_le_bytes());
        data.extend(3u32.to_le_bytes());
        data.extend(12u16.to_le_bytes());
        data.extend(65536u32.to_le_bytes());
        for i in 0..2048u32 { data.extend(Sha256::digest(i.to_le_bytes())); }
        Ok(scripts::Archive {
            scope: Some("Gameplay DoAction".into()), tags: 1, bytes: data.len(),
            pak_sha256: "55".repeat(32), swf_sha256: "66".repeat(32), evidence: "recorded in Log".into(),
            action_sha256: hex(&Sha256::digest(&data)), packed: hex(&zstd::bulk::compress(&data, 5)?),
        })
    }

    #[test]
    fn captured_script_paks_whole_log_preserves_interleaved_chunks_and_unknown_rows() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let doc = archive()?;
        let mut extension = doc.clone();
        extension.pak_sha256 = "77".repeat(32);
        let mut raw = b"{\"event\":\"session\",\"script_capture\":true}\n\n".to_vec();
        let mut expected = raw.clone();
        let mut changed = doc.clone();
        changed.packed = "00".repeat(73);
        let mut count = 0;
        for (part, (row, mut extended)) in scripts::rows("main", &doc)
            .zip(scripts::rows("main", &extension)).enumerate()
        {
            writeln!(raw, "{row}")?;
            if part == 0 {
                writeln!(expected, "{}", scripts::rows("main", &changed).next().unwrap())?;
            }
            if part == 1 { extended["extra"] = true.into(); }
            let gap = format!(" \t{{\"event\": \"tick_end\", \"tick\":{part}}}\r\n\n{extended}\n");
            raw.extend(gap.as_bytes());
            expected.extend(gap.as_bytes());
            count += 1;
        }
        assert!(count >= 2);
        let tail = b"{\"event\":\"script_archive\",\"movie\":\"level6\"}\n{\"incomplete\":";
        raw.extend(tail);
        expected.extend(tail);
        let mut writer = Writer::with_assets(Vec::new())?;
        for chunk in raw.chunks(4093) {
            writer.frame(1, chunk)?;
            writer.frame(2, b"rng")?;
            writer.frame(3, b"art")?;
        }
        let mut source = Container::from_source(Box::new(Cursor::new(writer.finish()?)))?;
        let (info, slots) = inspect(&mut source, |_| {})?;
        assert_eq!(info.recorded_scripts.scripts.len(), 2);
        let plan = Plan::build(&info, slots, &source.load, |_, _| Some(changed.packed.clone()))?;
        assert_eq!(plan.count, 1);
        let mut out = Writer::with_assets(Vec::new())?;
        rewrite(&mut source, &plan, dir.path(), false, &mut out)?;
        let mut dest = Container::from_source(Box::new(Cursor::new(out.finish()?)))?;
        let after = verify(&mut source, &mut dest, &plan, |_| {})?;
        assert_eq!(dest.read_stream(0, 0, expected.len())?, expected);
        // Even a well-formed outer copy must fail the archive restore check
        // when a replacement does not authenticate as the captured script.
        assert!(!restored(&info.recorded_scripts, &after));
        Ok(())
    }

    #[test]
    fn repeated_source_rows_do_not_change_or_disable_mod_detection() -> Result<()> {
        let mut bytes = Vec::new();
        let hash = "aa".repeat(32);
        let mut row = serde_json::json!({"event":"actor_source","pak":"MAIN","sha256":hash,"other":"data"});
        for _ in 0..4100 { writeln!(bytes, "{row}")?; }
        row["context"] = 1.into();
        row["tick"] = 2.into();
        row["sha256"] = "bb".repeat(32).into();
        writeln!(bytes, "{row}")?;
        let mut writer = Writer::new(Vec::new())?;
        for part in bytes.chunks(4093) { writer.frame(1, part)?; }
        let mut source = Container::from_source(Box::new(Cursor::new(writer.finish()?)))?;
        let (info, _) = inspect(&mut source, |_| {})?;
        assert_eq!(info.metadata, vec![serde_json::json!({"event":"actor_source","pak":"MAIN","sha256":hash})]);
        Ok(())
    }

    #[test]
    fn captured_script_paks_no_match_retains_the_ordinary_compressed_copy_of_a_split_log() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let input = dir.path().join("source.cctlog");
        let mut writer = Writer::new(Vec::new())?;
        writer.frame(1, b"{\"event\":\"session\"}\n")?;
        for row in scripts::rows("main", &archive()?) {
            writer.frame(1, format!("{row}\n").as_bytes())?;
        }
        fs::write(&input, writer.finish()?)?;
        let parts = crate::parts::split(&input, &dir.path().join("parts"), 16_384)?;
        let plain = dir.path().join("plain.cctlog");
        let trial = dir.path().join("trial.cctlog");
        assert!(copy(&input, &plain, |_| {})?.linked_code.is_none());
        let report = copy_with_linked_code(&parts[1], &trial, false, |_| {})?;
        assert_eq!(report.linked_code, Some(0));
        assert_eq!(fs::read(&plain)?, fs::read(&trial)?);
        assert!(copy_with_linked_code(&input, &trial, false, |_| {}).is_err());
        let demo = dir.path().join("demo.cctdemo");
        let mut writer = Writer::new(Vec::new())?;
        writer.frame(1, b"{\"event\":\"session\",\"demo\":true}\n")?;
        fs::write(&demo, writer.finish()?)?;
        let bad = dir.path().join("linked.cctdemo");
        assert!(copy_with_linked_code(&demo, &bad, false, |_| {}).is_err());
        assert!(!bad.exists());
        Ok(())
    }
}
