//! Offline crash recovery. Stop at the first untrusted block or record.
//! An end-of-container marker is structural and never asserts a normal game exit.
use crate::container::{Container, MAX_FRAME, Writer, u32le, u64le};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{BufWriter, Write},
    path::Path,
};

#[derive(Deserialize, Default)]
#[serde(default)]
struct Row {
    event: String,
    context: Option<u32>,
    tick: Option<u64>,
    qpc: u64,
    scene: Option<String>,
    qpc_frequency: u64,
    schema: u32,
    flags: Option<u32>,
}
#[derive(Default)]
struct Boundary {
    open: BTreeMap<u32, u64>,
    last: BTreeMap<u32, u64>,
    game: Option<Row>,
    any: Option<Row>,
    logical: u64,
    complete: u64,
    qpc: u64,
    frequency: u64,
    processed: u64,
    stopped: bool,
}
impl Boundary {
    fn observe(&mut self, pos: u64, bytes: &[u8]) -> Result<()> {
        let row: Row = serde_json::from_slice(bytes)?;
        ensure!(!row.event.is_empty(), "Missing event type");
        if self.processed == 0 {
            ensure!(
                row.event == "session" && row.schema == 1 && row.qpc_frequency > 0,
                "Missing supported session header"
            );
            self.frequency = row.qpc_frequency;
        }
        self.processed += 1;
        let at = pos + bytes.len() as u64;
        let time = row.qpc;
        match row.event.as_str() {
            "tick_begin" if row.flags != Some(0) => {
                let ctx = row.context.context("Missing context")?;
                let tick = row.tick.context("Missing tick")?;
                ensure!(
                    !self.open.contains_key(&ctx),
                    "Unfinished tick in context {ctx}"
                );
                self.open.insert(ctx, tick);
            }
            "tick_end" => {
                let ctx = row.context.context("Missing context")?;
                let tick = row.tick.context("Missing tick")?;
                ensure!(
                    self.open.get(&ctx).is_none_or(|&n| n == tick),
                    "Mismatched tick boundary"
                );
                self.open.remove(&ctx);
                // Only commit a boundary if all nested contexts have closed.
                if self.open.is_empty() {
                    self.last.insert(ctx, tick);
                    self.complete += 1;
                    if row.scene.as_deref().is_some_and(|s| !s.is_empty()) {
                        self.game = Some(row)
                    } else {
                        self.any = Some(row)
                    }
                }
            }
            "stopped" => self.stopped = self.open.is_empty(),
            _ => {}
        }
        if self.open.is_empty() {
            self.logical = at;
            self.qpc = self.qpc.max(time);
        }
        Ok(())
    }
    fn rng_bytes(&self, c: &mut Container) -> Result<u64> {
        if c.lengths[1] < 64 {
            return Ok(0);
        }
        let head = c.read_stream(1, 0, 64)?;
        if &head[..8] != b"CCTRNG01"
            || u32le(&head, 8) != 1
            || u32le(&head, 12) != 128
            || u64le(&head, 16) != self.frequency
        {
            return Ok(0);
        }
        let mut end = 64;
        while end + 128 <= c.lengths[1] {
            let n = (c.lengths[1] - end).min(MAX_FRAME as u64) as usize;
            let bytes = c.read_stream(1, end, n)?;
            for raw in bytes.as_chunks::<128>().0 {
                let ctx = u32le(raw, 40);
                if (self.qpc > 0 && u64le(raw, 8) > self.qpc)
                    || (u32le(raw, 36) & 1 != 0
                        && self.last.get(&ctx).is_some_and(|&t| u64le(raw, 16) > t))
                    || (u32le(raw, 36) & 1 != 0
                        && self.open.get(&ctx).is_some_and(|&t| u64le(raw, 16) >= t))
                {
                    return Ok(end);
                }
                end += 128;
            }
        }
        Ok(end)
    }
}

pub fn recover(input: &Path, output: &Path, mut progress: impl FnMut(&str)) -> Result<Value> {
    ensure!(
        !output.try_exists()?,
        "Choose a new file. Recovery never replaces an existing file."
    );
    progress("Verifying recording blocks and checksums…");
    let mut c = Container::verified_prefix(input)?;
    let mut state = Boundary::default();
    progress("Looking for the last complete tick…");
    if let Err(e) = c.visit_lines(|at, line| {
        state
            .observe(at, line)
            .with_context(|| format!("Bad gameplay record at byte {at}"))
    }) {
        c.warnings.push(format!("{e:#}"));
    }
    ensure!(
        state.frequency > 0,
        "No intact session header survived. Original unchanged."
    );
    let last = state
        .game
        .as_ref()
        .or(state.any.as_ref())
        .context("No complete simulation tick survived. Original unchanged.")?;
    let ctx = last.context.unwrap_or_default();
    let tick = last.tick.unwrap_or_default();
    let scene = last
        .scene
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("scene unknown");
    let mut summary = format!("Recovered through {scene} · context {ctx} · tick {tick}");
    if let Some((id, t)) = state.open.iter().next() {
        summary.push_str(&format!(" · interrupted at context {id}, tick {t}"));
    } else if state.stopped {
        summary.push_str(" · capture had already stopped")
    } else {
        summary.push_str(" · exact crash tick unknown")
    }
    let rng = state.rng_bytes(&mut c)?;
    let mut art = 0;
    if c.lengths[2] > 0 {
        progress("Checking the embedded artwork…");
        let check = (|| -> Result<()> {
            let catalog = crate::assets::catalog(&mut c)?.context("Missing artwork")?;
            for key in catalog.sources.keys() {
                catalog.load(&mut c, key)?;
            }
            Ok(())
        })();
        match check {
            Ok(()) => art = c.lengths[2],
            Err(e) => c.warnings.push(format!("Artwork omitted • {e}")),
        }
    }
    if c.lengths[1] > rng {
        c.warnings.push(format!(
            "Omitted {} bytes beyond the usable RNG boundary",
            c.lengths[1] - rng
        ))
    }
    let report = json!({"event":"recovery","summary":summary,"scene":last.scene,"last_context":ctx,
        "last_tick":tick,"last_tick_qpc":last.qpc,"partial_ticks":state.open,"gameplay_bytes":state.logical,
        "rng_bytes":rng,"artwork_bytes":art,"original_stopped":state.stopped,"source_end_marker":c.clean,
        "source_issues":c.warnings,"note":"The last persisted boundary cannot locate a fault inside an unsaved buffer."});
    let mut temp = tempfile::NamedTempFile::new_in(
        output
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?;
    let buf = BufWriter::new(temp.as_file_mut());
    let mut w = if art > 0 {
        Writer::with_assets(buf)?
    } else {
        Writer::new(buf)?
    };
    progress("Writing the verified copy…");
    for (i, n) in [state.logical, rng, art].into_iter().enumerate() {
        let mut at = 0;
        while at < n {
            let len = (n - at).min(MAX_FRAME as u64) as usize;
            let data = c.read_stream(i, at, len)?;
            w.frame_at_level((i + 1) as u32, &data, if i == 2 { 1 } else { 3 })?;
            at += len as u64;
        }
        if i == 0 {
            let mut meta = serde_json::to_vec(&report)?;
            meta.push(b'\n');
            w.frame(1, &meta)?;
        }
    }
    w.finish()?.flush()?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(output)
        .context("Could not publish recovered copy under this new name")?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    const HEADER: &[u8] = b"{\"event\":\"session\",\"schema\":1,\"qpc_frequency\":9000}\n";
    const GOOD:&[u8]=b"{\"event\":\"tick_begin\",\"tick\":6,\"context\":2}\n{\"event\":\"tick_end\",\"tick\":6,\"context\":2,\"scene\":\"garden\",\"qpc\":200}\n";
    #[test]
    fn rejects_missing_ticks_and_never_overwrites() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("raw");
        let out = d.path().join("recovered");
        let mut w = Writer::new(vec![]).unwrap();
        w.frame(1, HEADER).unwrap();
        std::fs::write(&p, w.finish().unwrap()).unwrap();
        assert!(recover(&p, &out, |_| {}).is_err());
        assert!(!out.exists());
        assert!(recover(&p, &p, |_| {}).is_err());
    }
    #[test]
    fn torn_crc_header_payload_and_partial_tick() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("raw");
        let out = d.path().join("recovered");
        let mut w = Writer::new(vec![]).unwrap();
        w.frame(1, HEADER).unwrap();
        w.frame(1, &GOOD[..16]).unwrap();
        w.frame(1, &GOOD[16..]).unwrap();
        w.frame(1, b"{\"event\":\"tick_begin\",\"tick\":7,\"context\":2}\n")
            .unwrap();
        let mut rng = vec![0; 64 + 256 + 31];
        rng[..8].copy_from_slice(b"CCTRNG01");
        rng[8] = 1;
        rng[12] = 128;
        rng[16..24].copy_from_slice(&9000u64.to_le_bytes());
        rng[64 + 128 + 8] = 201;
        w.frame(2, &rng).unwrap();
        w.frame(1, b"{\"event\":\"tick_end\",\"tick\":7,\"context\":2}\n")
            .unwrap();
        let bytes = w.finish().unwrap();
        for n in [0, 1, 38] {
            let mut bad = bytes[..bytes.len() - 32 - n].to_vec();
            if n == 0 {
                *bad.last_mut().unwrap() ^= 1
            }
            std::fs::write(&p, &bad).unwrap();
            let rep = recover(&p, &out, |_| {}).unwrap();
            assert_eq!(rep["last_tick"], 6);
            assert_eq!(rep["partial_ticks"]["2"], 7);
            let c = Container::open(&out).unwrap();
            assert!(c.clean);
            assert_eq!(c.lengths[1], 192);
            assert_eq!(std::fs::read(&p).unwrap(), bad);
            assert!(recover(&p, &out, |_| {}).is_err());
            std::fs::remove_file(&out).unwrap();
        }
    }
}
