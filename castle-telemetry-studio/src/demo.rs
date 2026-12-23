//! Make a derived playback recording. Source and output are never opened for
//! writing together. Only the finished, validated temporary file is published.
mod art;
mod filter;
mod timing;

use crate::container::{COMPRESSED_BLOCK, Container, LoadControl, MAX_FRAME, Writer};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{collections::BTreeSet, io::{BufWriter, Write}, path::Path};

pub const EXTENSION: &str = "cctdemo";

pub fn is_demo_header(header: &Value) -> bool {
    header["demo"] == true || header["demo_conversion"].is_object()
}

/// Filename hints for dialogs. Only the recorded session can identify the mode.
pub fn extension(path: &Path) -> &'static str {
    if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case(EXTENSION)) {
        EXTENSION
    } else {
        "cctlog"
    }
}

pub fn is_recording(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("cctlog") || ext.eq_ignore_ascii_case(EXTENSION))
}

fn check_output(path: &Path) -> Result<()> {
    ensure!(extension(path) == EXTENSION, "Choose a new filename ending in .cctdemo.");
    ensure!(!path.try_exists()?, "Choose a new filename. Existing files are never replaced.");
    Ok(())
}

pub const DEFAULT_PROPERTIES: &str = "x,y,health,active,alive,health_max,body_y,prey,target_x,target_y,wander,wander_timer,priority,temp_speed_x,temp_speed_y,chases,skiptarget";

#[derive(Default, Clone, Copy)]
pub struct Options {
    pub compact_timing: bool,
    pub max_compression: bool,
}

pub struct Report {
    pub bytes: u64,
    pub ticks: u64,
    pub linked: bool,
}

impl Report {
    pub fn message(&self, path: &Path) -> String {
        let packs = if self.linked { " · Requires matching resource packs" } else { "" };
        format!("Saved Demo · {} ticks · {:.2} MB{packs} · {}", self.ticks, self.bytes as f64 / 1e6, path.display())
    }
}

// Keep event first so that the predictor can match the previous row by type.
// The flattened map preserves custom fields, numbers and the original IDs.
#[derive(serde::Serialize)]
struct Event<'a> {
    event: &'a str,
    #[serde(flatten)]
    fields: &'a serde_json::Map<String, Value>,
}

// The producer owns one block of JSON. On larger captures a single writer
// holds a second block during compression. A pair of synchronous handoffs
// lets the parser reuse the previous buffer and bounds the number of blocks.
fn write_blocks(
    dest: &mut Writer<impl Write + Send>,
    parallel: bool,
    produce: impl FnOnce(&mut dyn FnMut(&mut Vec<u8>) -> Result<()>) -> Result<u64>,
) -> Result<u64> {
    use std::{sync::mpsc::sync_channel, thread};
    if !parallel {
        return produce(&mut |block| {
            dest.compressed_frame(block)?;
            block.clear();
            Ok(())
        });
    }
    thread::scope(|scope| {
        let (send, work) = sync_channel::<Vec<u8>>(0);
        let (recycle, free) = sync_channel::<Vec<u8>>(0);
        let worker = thread::Builder::new().name("demo-writer".into())
            .spawn_scoped(scope, move || -> Result<()> {
                let mut buffer = Vec::with_capacity(COMPRESSED_BLOCK);
                loop {
                    if recycle.send(buffer).is_err() { break; }
                    let Ok(block) = work.recv() else { break };
                    dest.compressed_frame(&block)?;
                    buffer = block;
                    buffer.clear();
                }
                Ok(())
            })?;
        let ticks = produce(&mut |block| {
            let buffer = free.recv().context("Demo writer stopped")?;
            send.send(std::mem::replace(block, buffer))
                .map_err(|_| anyhow::anyhow!("Demo writer stopped"))
        });
        // Close both channels even when parsing failed. The writer may
        // still be finishing a block or waiting to return its empty one.
        drop(send);
        drop(free);
        worker.join().map_err(|_| anyhow::anyhow!("Demo writer panicked"))??;
        ticks
    })
}

enum Source<'a> {
    Recording(Box<Container>),
    Selection { session: &'a mut crate::session::Session, ctx: u32, first: u64, last: u64 },
}

fn project(
    source: &mut Source<'_>, properties: &BTreeSet<String>,
    options: Options, load: &LoadControl, progress: &mut impl FnMut(&str),
    flush: &mut dyn FnMut(&mut Vec<u8>) -> Result<()>,
) -> Result<u64> {
    let mut timing = timing::Timing::default();
    let mut state = filter::Filter::default();
    let (mut started, mut stopped) = (false, false);
    let (mut ticks, mut seq) = (0u64, 0u64);
    let mut block = Vec::with_capacity(COMPRESSED_BLOCK);
    let mut line = Vec::new();
    let mut emit = |mut row: Value, final_offset: Option<u64>| -> Result<()> {
        load.check()?;
        let kind = row["event"].as_str().context("Missing event type")?;
        if kind == "session" {
            ensure!(!started && row["schema"] == 1 && row["qpc_frequency"].as_u64().unwrap_or(0) > 0,
                "Expected a single supported recording header");
            started = true;
            timing::describe(&mut row, options.compact_timing);
            row["demo"] = true.into();
            if let Some(m) = row.get_mut("selection").and_then(Value::as_object_mut) {
                m.remove("rng_checkpoint");
                m.remove("source_rng_clean");
            }
        } else {
            ensure!(started, "Missing recording header");
            // Recovery seals a verified prefix with a final report. Check its
            // byte boundary and keep the report, including the interrupted
            // tick. Never invent a normal stop event in the exported Demo.
            stopped |= kind == "stopped" || (kind == "recovery"
                && final_offset.is_some_and(|offset| row["gameplay_bytes"].as_u64() == Some(offset))
                && row["last_context"].as_u64().is_some()
                && row["last_tick"].as_u64().is_some()
                && row["original_stopped"].is_boolean()
                && row["source_issues"].is_array());
            ticks += u64::from(kind == "tick_end");
        }
        if !state.filter(&mut row, properties)? { return Ok(()); }
        let fields = row.as_object_mut().context("Missing event fields")?;
        if let Some(n) = fields.get_mut("seq") {
            seq += 1;
            *n = seq.into();
        }
        let event = fields.remove("event").context("Missing event")?;
        if options.compact_timing {
            timing.apply(event.as_str().context("Invalid event")?, fields);
        }
        line.clear();
        serde_json::to_writer(&mut line, &Event {event: event.as_str().context("Invalid event")?, fields})?;
        line.push(b'\n');
        ensure!(line.len() <= MAX_FRAME, "Demo record exceeds 1 MiB");
        if block.len() + line.len() > COMPRESSED_BLOCK {
            flush(&mut block)?;
        }
        block.extend_from_slice(&line);
        Ok(())
    };
    let clean = match source {
        Source::Recording(c) => {
            let total = c.lengths[0].max(1);
            let mut next = 0;
            c.visit_json(|offset, len, row| {
                if offset >= next {
                    progress(&format!("Converting gameplay to Demo · {}%", offset.saturating_mul(100) / total));
                    next = offset.saturating_add((total / 100).max(1));
                }
                let last = offset.checked_add(u64::from(len)) == Some(total);
                emit(row, last.then_some(offset))
            })?;
            c.warnings.is_empty()
        }
        Source::Selection { session, ctx, first, last } => {
            // A selection writes its own stop event and has no recovery byte offset.
            session.visit_demo_selection(*ctx, *first, *last, progress, |row| emit(row, None))?;
            true
        }
    };
    ensure!(ticks > 0 && stopped && clean,
        "Expected a completed recording with gameplay. Recover unfinished recordings first.");
    if !block.is_empty() { flush(&mut block)?; }
    Ok(ticks)
}

fn folder(path: &Path) -> &Path {
    path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."))
}

pub fn copy(input: &Path, output: &Path, extra: &[String], progress: impl FnMut(&str)) -> Result<Report> {
    copy_with_options(input, output, extra, Options::default(), progress)
}

pub fn copy_with_options(
    input: &Path, output: &Path, extra: &[String], options: Options, progress: impl FnMut(&str),
) -> Result<Report> {
    copy_recording(input, output, extra, options, &LoadControl::default(), progress)
}

/// Convert a whole recording with the default actor fields. The caller owns
/// the staging path and finishes the job after validation.
pub fn copy_for_load(
    input: &Path, output: &Path, options: Options, load: &LoadControl, progress: impl FnMut(&str),
) -> Result<Report> {
    copy_recording(input, output, &[], options, load, progress)
}

fn copy_recording(
    input: &Path, output: &Path, extra: &[String], options: Options, load: &LoadControl,
    mut progress: impl FnMut(&str),
) -> Result<Report> {
    load.check()?;
    check_output(output)?;
    let props = properties(extra)?;
    progress("Checking source recording…");
    let c = Container::open_with_load(input, load)?;
    ensure!(c.clean, "Wait for the recording to close or recover the unfinished file first.");
    save(Source::Recording(Box::new(c)), output, &props, options, progress)
}

fn properties(extra: &[String]) -> Result<BTreeSet<String>> {
    let mut props: BTreeSet<_> = DEFAULT_PROPERTIES.split(',').map(str::to_owned).collect();
    for key in extra {
        let key = key.trim();
        ensure!(!key.is_empty() && key.len() <= 128 && !key.chars().any(char::is_control),
            "Invalid extra actor field");
        props.insert(key.to_owned());
    }
    ensure!(props.len() <= 24, "Select up to seven extra actor fields");
    Ok(props)
}

fn save(
    mut source: Source<'_>, output: &Path, props: &BTreeSet<String>, options: Options,
    mut progress: impl FnMut(&str),
) -> Result<Report> {
    let (lengths, load) = match &source {
        Source::Recording(c) => (c.lengths, c.load.clone()),
        Source::Selection { session, .. } => (session.container.lengths, session.container.load.clone()),
    };
    let parallel = lengths[0] > COMPRESSED_BLOCK as u64
        && std::thread::available_parallelism().is_ok_and(|n| n.get() > 1);
    let mut file = tempfile::Builder::new().prefix(".cct-demo-").tempfile_in(folder(output))?;
    let sink = BufWriter::new(file.as_file_mut());
    let mut writer = if lengths[2] > 0 { Writer::with_assets(sink)? } else { Writer::new(sink)? };
    let ticks = write_blocks(&mut writer, parallel, |flush| {
        project(&mut source, props, options, &load, &mut progress, flush)
    })?;
    load.check()?;
    // Release the recording's decoded group, recent text chunk and frame
    // cache before allocating the destination columns.
    let linked = match source {
        Source::Recording(mut c) => art::copy(&mut c, &mut writer, &mut progress)?,
        Source::Selection { .. } => false,
    };
    writer.finish()?.flush()?;
    crate::container::group::optimise(&mut file, folder(output), options.max_compression, &load, &mut progress)?;
    if options.max_compression {
        crate::container::group::strong::repack(&mut file, folder(output), &load, &mut progress)?;
    }
    load.check()?;
    file.as_file().sync_all()?;
    progress("Checking the finished Demo…");
    {
        let mut check = Container::from_source_with_load(Box::new(file.reopen()?), load.clone())?;
        ensure!(check.clean && check.lengths[0] > 0 && check.lengths[1] == 0,
            "Demo stream validation failed");
        for id in check.stream_frames(0).to_vec() { check.packet(id)?.decode()?; }
        if linked {
            crate::assets::catalog(&mut check)
                .context("The converted Demo could not reconstruct its artwork. The original is unchanged.")?
                .context("Missing Demo artwork")?;
        }
    }
    let bytes = file.as_file().metadata()?.len();
    load.check()?;
    file.persist_noclobber(output).context("Could not save Demo. Choose a new filename.")?;
    Ok(Report { bytes, ticks, linked })
}

pub fn selection(
    source: &mut crate::session::Session, ctx: u32, first: u64, last: u64,
    output: &Path, extra: &[String], progress: impl FnMut(&str),
) -> Result<Report> {
    selection_with_options(source, ctx, first, last, output, extra, Options::default(), progress)
}

pub fn selection_with_options(
    source: &mut crate::session::Session, ctx: u32, first: u64, last: u64,
    output: &Path, extra: &[String], options: Options, mut progress: impl FnMut(&str),
) -> Result<Report> {
    source.container.load.check()?;
    check_output(output)?;
    // With no embedded artwork, feed the rebased rows directly to the Demo
    // filter. Local preview and cached artwork stay on this machine.
    if source.container.lengths[2] == 0 {
        let selection = Source::Selection { session: source, ctx, first, last };
        return save(selection, output, &properties(extra)?, options, progress);
    }
    // The artwork converter needs a complete recording of just this range
    // to verify playback against installed packs.
    let staging = tempfile::Builder::new().prefix(".cct-range-").tempdir_in(folder(output))?;
    let range = staging.path().join("selected.cctlog");
    source.stage_demo_selection(ctx, first, last, &range, &mut progress)?;
    copy_recording(&range, output, extra, options, &source.container.load, progress)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Session;
    use serde_json::json;
    use std::fs;

    #[test]
    fn extension_separates_output_types() {
        assert!(is_recording(Path::new("player.CCTDEMO")));
        assert_eq!(extension(Path::new("player.CCTDEMO")), "cctdemo");
        assert!(is_recording(Path::new("player.CCTLOG")));
        assert!(!is_recording(Path::new("player.cctdemo.exe")));
        assert!(check_output(Path::new("capture.cctlog")).is_err());
    }

    fn fixture(path: &Path, stopped: bool) -> Result<()> {
        let mut writer = Writer::new(fs::File::create(path)?)?;
        let mut data = Vec::new();
        for row in [
            json!({"event":"session","schema":1,"qpc_frequency":1000,"intra_tick":true,
                "rng_enabled":true,"properties":["x","prey","wander","agility","internal"]}),
            json!({"event":"tick_begin","seq":1,"context":2,"tick":7,"qpc":100}),
            json!({"event":"entity","seq":2,"context":2,"tick":7,"qpc":101,"uid":30,"role":"enemy","slot":2,
                "properties":{"x":12.0,"prey":2,"wander":true,"agility":41,"internal":999}}),
            json!({"event":"tick_end","seq":3,"context":2,"tick":7,"qpc":103,"scene":"map"}),
            json!({"event":"tick_begin","seq":4,"context":2,"tick":8,"qpc":105}),
            json!({"event":"attribute_writes","seq":5,"context":2,"tick":8,"qpc":106,"changes":[]}),
            json!({"event":"entity","seq":6,"context":2,"tick":8,"qpc":107,"uid":30,"role":"enemy","slot":2,
                "properties":{"x":-12.12345678912345,"prey":2,"wander":false,"agility":42,"internal":1000}}),
            json!({"event":"tick_end","seq":7,"context":2,"tick":8,"qpc":108,"scene":"map","writes":0}),
        ] {
            serde_json::to_writer(&mut data, &row)?;
            data.push(b'\n');
        }
        if stopped { data.extend_from_slice(b"{\"event\":\"stopped\"}\n"); }
        // A JSON record may straddle compressed frames.
        writer.frame(1, &data[..28])?;
        writer.frame(1, &data[28..])?;
        writer.finish()?;
        Ok(())
    }

    #[test]
    fn cancelled_recording_and_selection_leave_no_demo_and_keep_the_caller_in_control() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let src = dir.path().join("run.cctlog");
        let out = dir.path().join("demo.cctdemo");
        fixture(&src, true)?;
        let mut session = Session::open(&src, |_| {})?;
        let load = session.container.load.clone();
        for stage in ["Converting gameplay", "Checking the finished Demo"] {
            assert!(load.begin());
            let result = copy_for_load(&src, &out, Options::default(), &load, |msg| {
                if msg.starts_with(stage) { assert!(load.cancel()); }
            });
            assert_eq!(result.err().unwrap().to_string(), "Loading cancelled");
            assert!(load.cancelled() && !load.finish());
            assert!(!out.exists());
        }
        assert!(load.begin());
        let result = selection(&mut session, 2, 7, 8, &out, &[], |msg| {
            if msg.starts_with("Checking the finished Demo") { assert!(load.cancel()); }
        });
        assert_eq!(result.err().unwrap().to_string(), "Loading cancelled");
        assert!(load.cancelled() && !load.finish());
        assert!(!out.exists());
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn compact_timing_is_opt_in_and_preserves_tick_clocks() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let src = dir.path().join("source.cctlog");
        let mut writer = Writer::new(fs::File::create(&src)?)?;
        let data = concat!(
            r#"{"event":"session","schema":1,"qpc_frequency":1000}"#, "\n",
            r#"{"event":"tick_begin","seq":1,"context":1,"tick":1,"qpc":10}"#, "\n",
            r#"{"event":"player_name","seq":2,"context":1,"tick":1,"qpc":11,"uid":1,"name":"A"}"#, "\n",
            r#"{"event":"tick_end","seq":3,"context":1,"tick":1,"qpc":13}"#, "\n",
            r#"{"event":"stopped"}"#, "\n",
        );
        writer.frame(1, data.as_bytes())?;
        writer.finish()?;
        for compact_timing in [true, false] {
            let dst = dir.path().join(format!("test-{compact_timing}.cctdemo"));
            let options = Options { compact_timing, max_compression: true };
            copy_with_options(&src, &dst, &[], options, |_| {})?;
            let mut rows = Vec::new();
            Container::open(&dst)?.visit_json(|_, _, v| { rows.push(v); Ok(()) })?;
            assert_eq!(rows.len(), 5);
            assert_eq!(rows[0]["demo_conversion"]["event_timing_omitted"].is_array(), compact_timing);
            assert_eq!(rows[1]["qpc"], 10);
            assert_eq!(rows[2].get("qpc").is_none(), compact_timing);
            assert_eq!(rows[2]["name"], "A");
            assert_eq!(rows[3]["qpc"], 13);
        }
        Ok(())
    }

    #[test]
    fn playback_copy_preserves_actor_precision_and_ranges() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let src = dir.path().join("run.cctlog");
        let out = dir.path().join("demo.cctdemo");
        let clip = dir.path().join("cut.cctdemo");
        fixture(&src, true)?;
        let original = fs::read(&src)?;
        let report = copy(&src, &out, &["agility".into()], |_| {})?;
        assert_eq!(report.ticks, 2);
        let mut demo = Session::open(&out, |_| {})?;
        assert!(demo.info.demo_without_rng());
        assert_eq!(demo.info.summary()["recording"]["kind"], "demo");
        assert_eq!(demo.info.ticks.len(), 2);
        assert_eq!(demo.info.artwork_bytes, 0);
        let mut found = false;
        demo.container.visit_json(|_,_,v| {
            assert_ne!(v["event"], "attribute_writes");
            if v["event"] == "entity" && v["tick"] == 8 {
                let p = &v["properties"];
                assert_eq!(p["x"].as_f64(), Some(-12.12345678912345));
                assert_eq!(p["prey"], 2);
                assert_eq!(p["wander"], false);
                assert_eq!(p["agility"], 42);
                assert!(p.get("internal").is_none());
                found = true;
            }
            Ok(())
        })?;
        assert!(found);
        let mut session = Session::open(&src, |_| {})?;
        assert_eq!(session.info.summary()["recording"]["kind"], "log");
        selection(&mut session, 2, 8, 8, &clip, &[], |_| {})?;
        let cut = Session::open(&clip, |_| {})?;
        assert!(cut.info.demo_without_rng());
        assert_eq!(cut.info.summary()["recording"]["kind"], "demo");
        assert_eq!(cut.info.ticks.len(), 1);
        assert_eq!((cut.info.ticks[0].context, cut.info.ticks[0].tick), (2,8));
        assert!(copy(&src,&src,&[],|_|{}).is_err());
        assert!(copy(&src,&out,&[],|_|{}).is_err());
        assert_eq!(original,fs::read(src)?);
        Ok(())
    }

    #[test]
    fn direct_selection_matches_staged_demo_after_rebasing() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let src = dir.path().join("run.cctlog");
        let staged = dir.path().join("selected.cctlog");
        let mut writer = Writer::new(fs::File::create(&src)?)?;
        let mut rows = Vec::new();
        for row in [
            json!({"event":"session","schema":1,"qpc_frequency":1000,"all_attributes":true}),
            json!({"event":"actor_source","pak":"main","sha256":"a".repeat(64)}),
            json!({"event":"appearance","context":2,"tick":7,"qpc":100,"seq":1,"uid":30,"helmet":3}),
            json!({"event":"entity","context":2,"tick":7,"qpc":101,"seq":2,"role":"enemy","uid":30,
                "attrs":{"reset":true,"count":3,"names":[[3,"health"],[7,"private"],[12,"agility"]],
                    "changes":[[3,1,4,100],[7,1,4,999],[12,1,4,41]]}}),
            json!({"event":"tick_end","context":2,"tick":7,"qpc":102,"seq":3,"scene":"map"}),
            json!({"event":"tick_begin","context":2,"tick":8,"qpc":103,"seq":4}),
            json!({"event":"player_name","context":2,"tick":8,"qpc":104,"seq":5,"uid":30,"name":"A"}),
            json!({"event":"entity","context":2,"tick":8,"qpc":105,"seq":6,"role":"enemy","uid":30,
                "attrs":{"count":3,"changes":[[12,1,4,42]]}}),
            json!({"event":"tick_end","context":2,"tick":8,"qpc":106,"seq":7,"scene":"map"}),
            json!({"event":"stopped"}),
        ] {
            serde_json::to_writer(&mut rows, &row)?;
            rows.push(b'\n');
        }
        writer.frame(1, &rows)?;
        drop(writer.finish()?);
        let mut session = Session::open(&src, |_| {})?;
        session.stage_demo_selection(2, 8, 8, &staged, |_| {})?;
        let extra = ["agility".to_owned()];
        for compact in [false, true] {
            let options = Options { compact_timing: compact, max_compression: compact };
            let expected = dir.path().join(format!("staged-{compact}.cctdemo"));
            let actual = dir.path().join(format!("direct-{compact}.cctdemo"));
            copy_with_options(&staged, &expected, &extra, options, |_| {})?;
            let report = selection_with_options(&mut session, 2, 8, 8, &actual, &extra, options, |_| {})?;
            assert_eq!(report.ticks, 1);
            assert!(!report.linked);
            assert_eq!(fs::read(expected)?, fs::read(&actual)?);
            let mut cut = Vec::new();
            Container::open(&actual)?.visit_json(|_, _, row| { cut.push(row); Ok(()) })?;
            let event = |name: &str| cut.iter().find(|row| row["event"] == name).unwrap();
            assert_eq!(event("appearance")["selection_baseline"], true);
            assert_eq!(event("player_name").get("qpc").is_none(), compact);
            assert_eq!(event("entity")["attrs"]["changes"], json!([[3,1,4,100],[12,1,4,42]]));
            assert_eq!(event("actor_source")["sha256"], "a".repeat(64));
        }
        Ok(())
    }

    #[test]
    fn direct_selection_rejects_bad_fields_or_range_and_never_overwrites() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let src = dir.path().join("run.cctlog");
        let out = dir.path().join("clip.cctdemo");
        fixture(&src, true)?;
        let mut session = Session::open(&src, |_| {})?;
        assert!(selection(&mut session, 2, 7, 8, &out, &["".into()], |_| {}).is_err());
        assert!(selection(&mut session, 2, 7, 9, &out, &[], |_| {}).is_err());
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        fs::write(&out, b"original")?;
        assert!(selection(&mut session, 2, 7, 8, &out, &[], |_| {}).is_err());
        assert_eq!(fs::read(out)?, b"original");
        Ok(())
    }

    #[test]
    fn overlapping_writer_preserves_order_and_reuses_two_blocks() -> Result<()> {
        let encode = |parallel| -> Result<Vec<u8>> {
            let mut writer = Writer::new(Vec::new())?;
            let ticks = write_blocks(&mut writer, parallel, |flush| {
                let mut block = Vec::with_capacity(COMPRESSED_BLOCK);
                let mut seen = BTreeSet::new();
                for n in 0..7 {
                    assert!(block.is_empty());
                    seen.insert(block.as_ptr());
                    writeln!(block, "{{\"event\":\"tick_end\",\"seq\":{n},\"tick\":{n}}}")?;
                    flush(&mut block)?;
                }
                assert_eq!(seen.len(), if parallel { 2 } else { 1 });
                Ok(7)
            })?;
            assert_eq!(ticks, 7);
            writer.finish()
        };
        assert_eq!(encode(true)?, encode(false)?);
        Ok(())
    }

    #[test]
    fn overlapping_writer_exits_on_producer_or_destination_error() -> Result<()> {
        for started in [false, true] {
            let mut writer = Writer::new(Vec::new())?;
            let result = write_blocks(&mut writer, true, |flush| {
                if started { flush(&mut vec![1; 32])?; }
                anyhow::bail!("Invalid source")
            });
            assert_eq!(result.unwrap_err().to_string(), "Invalid source");
        }
        // Header fits. A write error on the final block must still reach
        // the caller even when no subsequent buffer exchange takes place.
        let mut header = [0u8; 16];
        let mut writer = Writer::new(header.as_mut_slice())?;
        let err = write_blocks(&mut writer, true, |flush| {
            flush(&mut vec![1; 32])?;
            Ok(1)
        }).unwrap_err();
        assert!(err.downcast_ref::<std::io::Error>().is_some());
        Ok(())
    }

    #[test]
    fn converted_demo_spans_multiple_large_blocks() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let src = dir.path().join("long.cctlog");
        let out = dir.path().join("long.cctdemo");
        let mut writer = Writer::new(fs::File::create(&src)?)?;
        writer.frame(1, b"{\"event\":\"session\",\"schema\":1,\"qpc_frequency\":1000}\n")?;
        let payload = "a".repeat(120_000);
        for i in 1..=80 {
            let row = format!("{{\"event\":\"tick_end\",\"tick\":{i},\"seq\":{i},\"custom\":\"{payload}\"}}\n");
            writer.frame(1, row.as_bytes())?;
        }
        writer.frame(1, b"{\"event\":\"stopped\"}\n")?;
        drop(writer.finish()?);
        assert_eq!(copy(&src, &out, &[], |_| {})?.ticks, 80);
        let mut c = Container::open(&out)?;
        assert!(c.frames[0].raw > MAX_FRAME && c.frames.len() >= 2);
        let mut seen = 0;
        c.visit_json(|_, _, row| {
            if row["event"] == "tick_end" {
                seen += 1;
                assert_eq!(row["tick"], seen);
                assert_eq!(row["custom"].as_str(), Some(payload.as_str()));
            }
            Ok(())
        })?;
        assert_eq!(seen, 80);
        Ok(())
    }

    #[test]
    fn a_recovered_prefix_exports_with_its_interruption_report() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let src = dir.path().join("unfinished.cctlog");
        let recovered = dir.path().join("recovered.cctlog");
        let out = dir.path().join("copy.cctdemo");
        fixture(&src, false)?;
        let report = crate::recovery::recover(&src, &recovered, |_| {})?;
        assert_eq!(report["original_stopped"], false);
        let result = copy(&recovered, &out, &[], |_| {})?;
        assert_eq!(result.ticks, 2);
        let mut tail = Value::Null;
        Container::open(&out)?.visit_json(|_, _, row| {
            assert_ne!(row["event"], "stopped");
            tail = row;
            Ok(())
        })?;
        assert_eq!(tail, report);
        Ok(())
    }

    #[test]
    fn stale_or_incomplete_recovery_metadata_cannot_close_a_capture() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let src = dir.path().join("test.cctlog");
        let out = dir.path().join("copy.cctdemo");
        let rows = b"{\"event\":\"session\",\"schema\":1,\"qpc_frequency\":1000}\n{\"event\":\"tick_end\",\"context\":1,\"tick\":3}\n";
        for case in 0..3 {
            let mut w = Writer::new(fs::File::create(&src)?)?;
            w.frame(1, rows)?;
            let mut report = json!({"event":"recovery","gameplay_bytes":rows.len(),
                "last_context":1,"last_tick":3,"original_stopped":false,"source_issues":[]});
            if case == 0 { report["gameplay_bytes"] = 0.into(); }
            if case == 1 { report["source_issues"] = Value::Null; }
            w.frame(1, format!("{report}\n").as_bytes())?;
            if case == 2 { w.frame(1, b"{\"event\":\"tick_begin\",\"context\":1,\"tick\":4}\n")?; }
            w.finish()?;
            assert!(copy(&src, &out, &[], |_| {}).is_err());
            assert!(!out.exists());
        }
        Ok(())
    }

    #[test]
    fn incomplete_source_never_publishes_a_partial_demo() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let src = dir.path().join("run.cctlog");
        let out = dir.path().join("demo.cctdemo");
        fixture(&src,false)?;
        assert!(copy(&src,&out,&[], |_| {}).is_err());
        assert!(!out.exists());
        assert_eq!(fs::read_dir(dir.path())?.count(),1);
        Ok(())
    }
}
