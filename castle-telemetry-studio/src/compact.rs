//! Repack old sessions without constructing the GUI's timeline. Only thin
//! explicitly diagnosed, contiguous, marker-only contexts. Keep all samples
//! from any context that ever produced a gameplay or other meaningful event.
use crate::{
    container::{Container, MAX_FRAME, Writer, u32le},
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
fn tracks(c: &mut Container) -> Result<BTreeMap<u32, Track>> {
    let mut map = BTreeMap::<u32, Track>::new();
    let mut stopped = false;
    let mut seq = 0;
    let mut header = false;
    c.visit_lines(|offset, line| {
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
    map.retain(|_, t| t.diagnostic && !t.busy && t.ticks > 33);
    if c.lengths[1] > 0 {
        for tr in map.values_mut() {
            let n = 1 + tr.ticks / 8;
            tr.pairs
                .try_reserve_exact(usize::try_from(n)?)
                .context("Insufficient memory to pair auxiliary markers")?;
            tr.pairs.resize(n as usize, 0);
        }
    }
    Ok(map)
}
pub(crate) struct Blocks<'a, W: Write> {
    out: &'a mut Writer<W>,
    stream: u32,
    buf: Vec<u8>,
}
impl<'a, W: Write> Blocks<'a, W> {
    pub(crate) fn new(out: &'a mut Writer<W>, stream: u32) -> Self {
        Self {
            out,
            stream,
            buf: Vec::with_capacity(MAX_FRAME),
        }
    }
    pub(crate) fn append(&mut self, mut data: &[u8]) -> Result<()> {
        while !data.is_empty() {
            let n = data.len().min(MAX_FRAME - self.buf.len());
            self.buf.extend_from_slice(&data[..n]);
            data = &data[n..];
            if self.buf.len() == MAX_FRAME {
                self.flush()?;
            }
        }
        Ok(())
    }
    pub(crate) fn flush(&mut self) -> Result<()> {
        if !self.buf.is_empty() {
            self.out.frame_at_level(self.stream, &self.buf, 6)?;
            self.buf.clear();
        }
        Ok(())
    }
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
) -> Result<u64> {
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
    dest.append(&head)?;
    let mut pos = 64;
    let mut last: Option<(Record, [u8; 128])> = None;
    let mut model = Model::default();
    let mut dropped = 0;
    while pos < bytes {
        let chunk = c.read_stream(1, pos, (bytes - pos).min(MAX_FRAME as u64) as usize)?;
        for raw in chunk.as_chunks::<128>().0 {
            let rec = Record::parse(raw)?;
            ensure!(
                rec.seq == 1 + (pos - 64) / 128,
                "RNG sequence gap. Keep the original recording"
            );
            model.consume(&rec, pos);
            pos += 128;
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
    let mut ids = map.keys().copied().collect::<Vec<_>>();
    ids.retain(|id| !has_rng || map[id].pairs.iter().any(|b| *b != 0));
    c.visit_lines(|offset,line|{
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
pub struct Report {
    pub skipped: u64,
    pub rng_markers: u64,
    pub bytes: u64,
}
impl Report {
    pub fn message(&self, p: &Path) -> String {
        format!(
            "Saved {:.2} MB to {}. Omitted {} auxiliary starts and {} RNG boundaries. Open the copy to split it.",
            self.bytes as f64 / 1e6,
            p.display(),
            self.skipped,
            self.rng_markers
        )
    }
}
pub fn copy(input: &Path, output: &Path, mut progress: impl FnMut(&str)) -> Result<Report> {
    ensure!(
        !output.exists(),
        "Choose a new filename. Original recordings are never overwritten"
    );
    let mut c = Container::open(input)?;
    ensure!(c.clean, "Wait for the recording to close");
    progress("Checking for contexts without gameplay…");
    let mut map = tracks(&mut c)?;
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
    progress("Verifying RNG and packing unchanged marker pairs…");
    let rng_markers = rng(&mut c, &mut map, &mut w)?;
    progress("Compressing gameplay and inputs…");
    let skipped = events(&mut c, &map, &mut w, rng_markers)?;
    if c.lengths[2] > 0 {
        progress("Copying embedded artwork…");
        let mut pos = 0;
        while pos < c.lengths[2] {
            let n = (c.lengths[2] - pos).min(MAX_FRAME as u64) as usize;
            w.frame(3, &c.read_stream(2, pos, n)?)?;
            pos += n as u64;
        }
    }
    w.finish()?;
    let bytes = temp.as_file().metadata()?.len();
    temp.persist_noclobber(output)
        .context("Could not save compact copy")?;
    Ok(Report {
        skipped,
        rng_markers,
        bytes,
    })
}
