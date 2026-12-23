//! Repack old sessions without constructing the GUI's timeline. Only thin
//! explicitly diagnosed, contiguous, marker-only contexts. Keep all samples
//! from any context that ever produced a gameplay or other meaningful event.
//! Demo copies preserve all gameplay and RNG frames, including codec 2.
//! Their only saving comes from replacing reproducible embedded artwork.
mod encoder;
pub(crate) use encoder::Blocks;

use crate::{
    container::{Container, LoadControl, MAX_FRAME, Writer, u32le},
    rng::{Model, Record},
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    io::{BufWriter, Write},
    path::Path,
};

#[derive(Default)]
struct Track {
    diagnostic: bool,
    busy: bool,
    ticks: u64,
    // One bit per *observed* sequential tick, never sized by an untrusted ID.
    pairs: Vec<u8>,
}
impl Track {
    fn candidate(&self, t: u64) -> bool {
        self.diagnostic && !self.busy && t > 32 && t < self.ticks && !t.is_multiple_of(300)
    }
    fn omit(&self, t: u64, has_rng: bool) -> bool {
        self.candidate(t)
            && (!has_rng
                || self
                    .pairs
                    .get((t / 8) as usize)
                    .is_some_and(|b| b & (1 << (t % 8)) != 0))
    }
}

#[derive(Deserialize)]
struct Row {
    event: String,
    context: Option<u32>,
    tick: Option<u64>,
    flags: Option<u32>,
    message: Option<String>,
    seq: Option<u64>,
}
fn tracks(c: &mut Container) -> Result<(BTreeMap<u32, Track>, bool)> {
    let mut map = BTreeMap::<u32, Track>::new();
    let mut stopped = false;
    let mut seq = 0;
    let mut header = false;
    let mut demo = false;
    let load = c.load.clone();
    c.visit_lines(|offset, line| {
        load.check()?;
        let row: Row = serde_json::from_slice(line)?;
        if offset == 0 {
            let meta: serde_json::Value = serde_json::from_slice(line)?;
            ensure!(
                row.event == "session" && meta["schema"] == 1,
                "Expected a native session header"
            );
            ensure!(
                meta["compact_copy"].is_null(),
                "This is already a compact copy"
            );
            demo = crate::demo::is_demo_header(&meta);
            header = true;
        }
        if let Some(n) = row.seq {
            seq += 1;
            ensure!(seq == n, "Source sequence gap. Keep the original recording");
        }
        stopped |= row.event == "stopped";
        if let Some(id) = row.context {
            let tr = map.entry(id).or_default();
            match row.event.as_str() {
                "diagnostic" if row.message.as_deref() == Some("context_without_game_world") => {
                    tr.diagnostic = true
                }
                "context" => {}
                "tick_begin"
                    if row.flags == Some(0)
                        && row.tick == Some(tr.ticks + 1)
                        && row.seq.is_some() =>
                {
                    tr.ticks += 1
                }
                _ => tr.busy = true,
            }
        }
        Ok(())
    })?;
    ensure!(
        header && stopped && c.warnings.is_empty(),
        "Expected a complete, stopped recording"
    );
    map.retain(|_, t| !demo && t.diagnostic && !t.busy && t.ticks > 33);
    if c.lengths[1] > 0 {
        for tr in map.values_mut() {
            load.check()?;
            let n = 1 + tr.ticks / 8;
            tr.pairs
                .try_reserve_exact(usize::try_from(n)?)
                .context("Insufficient memory to pair auxiliary markers")?;
            tr.pairs.resize(n as usize, 0);
        }
    }
    Ok((map, demo))
}

// Only adjacent, scoped begin/end records with identical state can vanish.
// Keep all unusual flags, intervening calls, seeds and checkpoint records.
fn identical_pair(a: &Record, b: &Record) -> bool {
    a.kind == 6
        && b.kind == 7
        && a.flags == 1
        && b.flags == 1
        && a.context == b.context
        && a.tick == b.tick
        && a.thread == b.thread
        && a.call == 0
        && b.call == 0
        && a.d == b.d
        && a.qpc <= b.qpc
}
fn rng(
    c: &mut Container,
    map: &mut BTreeMap<u32, Track>,
    w: &mut Writer<impl Write>,
    verify_only: bool,
) -> Result<u64> {
    c.load.check()?;
    let bytes = c.lengths[1];
    if bytes == 0 {
        return Ok(0);
    }
    ensure!(
        bytes >= 64 && (bytes - 64).is_multiple_of(128),
        "Partial RNG stream"
    );
    let head = c.read_stream(1, 0, 64)?;
    ensure!(
        &head[..8] == b"CCTRNG01" && u32le(&head, 8) == 1 && u32le(&head, 12) == 128,
        "Unknown RNG stream"
    );
    let mut dest = Blocks::new(w, 2);
    if !verify_only {
        dest.append(&head)?;
    }
    let mut pos = 64;
    let mut last: Option<(Record, [u8; 128])> = None;
    let mut model = Model::default();
    let mut dropped = 0;
    while pos < bytes {
        c.load.check()?;
        let chunk = c.read_stream(1, pos, (bytes - pos).min(MAX_FRAME as u64) as usize)?;
        for raw in chunk.as_chunks::<128>().0 {
            let rec = Record::parse(raw)?;
            ensure!(
                rec.seq == 1 + (pos - 64) / 128,
                "RNG sequence gap. Keep the original recording"
            );
            model.consume(&rec, pos);
            pos += 128;
            if verify_only {
                continue;
            }
            if let Some((begin, b)) = last.take() {
                if identical_pair(&begin, &rec) {
                    let track = map.get_mut(&begin.context).unwrap();
                    let byte = &mut track.pairs[(rec.tick / 8) as usize];
                    let bit = 1 << (rec.tick % 8);
                    ensure!(*byte & bit == 0, "Duplicate RNG tick markers");
                    *byte |= bit;
                    dropped += 2;
                    continue;
                }
                dest.append(&(begin.seq - dropped).to_le_bytes())?;
                dest.append(&b[8..])?;
            }
            if rec.kind == 6
                && map
                    .get(&rec.context)
                    .is_some_and(|tr| tr.candidate(rec.tick))
            {
                last = Some((rec, *raw));
            } else {
                dest.append(&(rec.seq - dropped).to_le_bytes())?;
                dest.append(&raw[8..])?;
            }
        }
    }
    ensure!(
        last.is_none() && model.ended && model.clean && model.warnings.is_empty(),
        "RNG verification failed. Keep the original recording"
    );
    dest.flush()?;
    Ok(dropped)
}
fn events(
    c: &mut Container,
    map: &BTreeMap<u32, Track>,
    w: &mut Writer<impl Write>,
    removed: u64,
) -> Result<u64> {
    let mut dest = Blocks::new(w, 1);
    let mut skipped = 0u64;
    let has_rng = c.lengths[1] > 0;
    let load = c.load.clone();
    let mut ids = map.keys().copied().collect::<Vec<_>>();
    ids.retain(|id| !has_rng || map[id].pairs.iter().any(|b| *b != 0));
    c.visit_lines(|offset,line|{
        load.check()?;
        if offset==0 {
            let mut header:serde_json::Value=serde_json::from_slice(line)?;
            header["compact_copy"]=serde_json::json!({"version":1,"sampled_contexts":ids,"removed_rng_markers":removed,"stats_basis":"original_capture"});
            let bytes=serde_json::to_vec(&header)?;
            ensure!(bytes.len()<MAX_FRAME,"Session header too large");
            dest.append(&bytes)?;
            return dest.append(b"\n");
        }
        let row:Row=serde_json::from_slice(line)?;
        if row.event=="tick_begin" && row.flags==Some(0)
            && let (Some(ctx),Some(t))=(row.context,row.tick)
            && map.get(&ctx).is_some_and(|tr|tr.omit(t,has_rng)){
                skipped+=1;
                return Ok(())
            }
        // Change only the top-level native sequence field. Do not parse and
        // reserialize arbitrary floats, strings, attribute deltas or IDs.
        if let Some(seq)=row.seq && skipped>0 {
            let text=std::str::from_utf8(line)?;
            let key=",\"seq\":";
            let at=text.find(key).context("Non-native sequence field")?+key.len();
            ensure!(!text[1..at].contains(['[','{']),"Expected a top-level native sequence");
            let tail=text[at..].strip_prefix(&seq.to_string()).context("Unexpected sequence encoding")?;
            ensure!(tail.starts_with(',')||tail.starts_with('}'),"Invalid sequence terminator");
            dest.append(&line[..at])?;
            dest.append(&(seq-skipped).to_string().into_bytes())?;
            dest.append(tail.as_bytes())
        }else{dest.append(line)}
    })?;
    ensure!(
        !has_rng || skipped * 2 == removed,
        "Unmatched JSON and RNG markers"
    );
    dest.flush()?;
    Ok(skipped)
}

// Reassemble the logical artwork stream before compression. Keep the original
// output sizes for Compact copy and Demo, regardless of source frame boundaries.
pub(crate) fn repack_artwork(
    c: &mut Container,
    w: &mut Writer<impl Write>,
    chunk: usize,
) -> Result<()> {
    ensure!((1..=MAX_FRAME).contains(&chunk), "Invalid artwork frame size");
    let mut buf = Vec::new();
    let mut pos = 0;
    while pos < c.lengths[2] {
        c.load.check()?;
        let n = (c.lengths[2] - pos).min(chunk as u64) as usize;
        buf.clear();
        c.append_stream(2, pos, n, &mut buf)?;
        w.frame(3, &buf)?;
        pos += n as u64;
    }
    Ok(())
}

pub struct Report {
    pub skipped: u64,
    pub rng_markers: u64,
    pub bytes: u64,
    pub pack_artwork: bool,
}
impl Report {
    pub fn message(&self, p: &Path) -> String {
        if self.pack_artwork {
            return format!(
                "Saved {:.2} MB to {}. Gameplay and RNG frames are unchanged. Share this Demo with people who have the same resource packs.",
                self.bytes as f64 / 1e6,
                p.display(),
            );
        }
        format!(
            "Saved {:.2} MB to {}. Omitted {} auxiliary starts and {} RNG boundaries. Open the copy to split it.",
            self.bytes as f64 / 1e6,
            p.display(),
            self.skipped,
            self.rng_markers
        )
    }
}
pub fn copy(input: &Path, output: &Path, progress: impl FnMut(&str)) -> Result<Report> {
    copy_for_load(input, output, &LoadControl::default(), progress)
}

/// Write to the caller's staging path without finishing its cancellable job.
pub fn copy_for_load(
    input: &Path, output: &Path, load: &LoadControl, mut progress: impl FnMut(&str),
) -> Result<Report> {
    ensure!(
        !output.exists(),
        "Choose a new filename. Original recordings are never overwritten"
    );
    let mut c = Container::open_with_load(input, load)?;
    let original_bytes = c.source_len()?;
    ensure!(c.clean, "Wait for the recording to close");
    progress("Checking the recording and its capture settings…");
    let (mut map, demo) = tracks(&mut c)?;
    ensure!(!demo || c.lengths[2] > 0,
        "This Demo has no embedded artwork to compact. Share the original recording.");
    let folder = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temp = tempfile::Builder::new()
        .prefix(".cct-compact-")
        .tempfile_in(folder)?;
    let f = BufWriter::new(temp.as_file_mut());
    let mut w = if c.lengths[2] > 0 {
        Writer::with_assets(f)?
    } else {
        Writer::new(f)?
    };
    let (skipped, rng_markers) = if demo {
        // Re-encoding just to mark the header as compact could grow the file
        // substantially. Preserve even the original compressed frame boundaries.
        progress("Verifying the original Demo streams…");
        rng(&mut c, &mut map, &mut w, true)?;
        progress("Comparing embedded artwork with installed resource packs…");
        load.check()?;
        let (manifest, remaining) = crate::artwork::Playback::compact_demo(&mut c, &mut progress)
            .context("No smaller verified Demo copy was created. The original artwork is unchanged.")?;
        progress("Copying original streams and verified artwork references…");
        w.copy_recording(&mut c)?;
        w.manifest(&manifest)?;
        for page in remaining {
            load.check()?;
            w.stream(3, page.as_slice())?;
        }
        (0, 0)
    } else {
        progress("Verifying RNG and packing unchanged marker pairs…");
        let rng_markers = rng(&mut c, &mut map, &mut w, false)?;
        progress("Compressing gameplay and inputs…");
        let skipped = events(&mut c, &map, &mut w, rng_markers)?;
        if c.lengths[2] > 0 {
            progress("Copying embedded artwork…");
            repack_artwork(&mut c, &mut w, MAX_FRAME)?;
        }
        (skipped, rng_markers)
    };
    w.finish()?;
    let bytes = temp.as_file().metadata()?.len();
    ensure!(!demo || bytes < original_bytes,
        "The verified Demo would be no smaller. Share the original recording.");
    load.check()?;
    temp.persist_noclobber(output)
        .context("Could not save compact copy")?;
    Ok(Report {
        skipped,
        rng_markers,
        bytes,
        pack_artwork: demo,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn cancelling_compact_during_the_second_pass_discards_the_temporary_file() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let input = dir.path().join("original.cctlog");
        let output = dir.path().join("compact.cctlog");
        let mut writer = Writer::new(Vec::new())?;
        writer.frame(1, b"{\"event\":\"session\",\"schema\":1}\n{\"event\":\"stopped\"}\n")?;
        fs::write(&input, writer.finish()?)?;
        let load = LoadControl::default();
        assert!(load.begin());
        let result = copy_for_load(&input, &output, &load, |msg| {
            if msg.starts_with("Compressing gameplay") { assert!(load.cancel()); }
        });
        assert_eq!(result.err().unwrap().to_string(), "Loading cancelled");
        assert!(load.cancelled() && !load.finish());
        assert!(!output.exists());
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn compact_log_repacks_interleaved_artwork_and_checks_its_crc() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let input = dir.path().join("original.cctlog");
        let output = dir.path().join("compact.cctlog");
        let mut writer = Writer::with_assets(Vec::new())?;
        writer.frame(1, b"{\"event\":\"session\",\"schema\":1}\n")?;
        writer.frame(3, b"art")?;
        writer.frame(1, b"{\"event\":\"stopped\"}\n")?;
        let image = vec![77; MAX_FRAME];
        writer.frame_at_level(3, &image, 6)?;
        let mut original = writer.finish()?;
        fs::write(&input, &original)?;
        copy(&input, &output, |_| {})?;
        let mut saved = Container::open(&output)?;
        // The original Compact writer used level 1 on successive 1 MiB
        // ranges. A short input frame must merge into the following frame.
        let mut expected = Writer::with_assets(Vec::new())?;
        let rows = saved.read_stream(0, 0, saved.lengths[0] as usize)?;
        expected.frame_at_level(1, &rows, 6)?;
        let mut artwork = b"art".to_vec();
        artwork.extend_from_slice(&image);
        for chunk in artwork.chunks(1024 * 1024) {
            expected.frame_at_level(3, chunk, 1)?;
        }
        assert!(fs::read(&output)? == expected.finish()?);
        assert_eq!(saved.read_stream(2, 3, MAX_FRAME)?, image);

        let source = Container::open(&input)?;
        let id = *source.stream_frames(2).last().unwrap();
        let crc = source.frames[id].offset as usize - 8;
        drop(source);
        original[crc] ^= 1;
        fs::write(&input, original)?;
        let damaged = dir.path().join("damaged.cctlog");
        assert!(copy(&input, &damaged, |_| {}).is_err());
        assert!(!damaged.exists());
        Ok(())
    }

    #[test]
    fn demo_keeps_auxiliary_markers_and_does_not_publish_unverified_or_duplicate_copies() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let input = dir.path().join("demo.cctlog");
        let output = dir.path().join("linked.cctlog");
        for art in [false, true] {
            let mut writer = Writer::with_assets(Vec::new())?;
            let mut lines = String::from(
                "{\"event\":\"session\",\"schema\":1,\"demo\":true}\n\
                 {\"event\":\"diagnostic\",\"context\":1,\"message\":\"context_without_game_world\"}\n",
            );
            for i in 1..=40 {
                lines.push_str(&format!(
                    "{{\"event\":\"tick_begin\",\"context\":1,\"seq\":{i},\"tick\":{i},\"flags\":0}}\n"
                ));
            }
            lines.push_str("{\"event\":\"stopped\"}\n");
            writer.frame(1, lines.as_bytes())?;
            if art {
                writer.frame(3, b"unknown artwork")?;
            }
            let original = writer.finish()?;
            fs::write(&input, &original)?;
            let (map, demo) = tracks(&mut Container::open(&input)?)?;
            assert!(demo && map.is_empty());
            assert!(copy(&input, &output, |_| {}).is_err());
            assert!(!output.exists());
            assert_eq!(fs::read(&input)?, original);
            assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        }
        Ok(())
    }
}
