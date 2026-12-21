//! Run on both revisions with the same toolchain and machine.
//! cargo test --release --locked --no-default-features --test selection_perf -- --ignored --nocapture --test-threads=1
use anyhow::Result;
use castle_telemetry_studio::{
    container::{CHUNK, Container, Writer, compression, hex, u32le},
    demo,
    rng::State,
    session::Session,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::Write,
    path::Path,
    time::Instant,
};

const CTX: u32 = 7;
const FREQUENCY: u64 = 10_000_000;

fn attributes(tick: u64, uid: u64) -> Value {
    // ID 7 disappears before the cut, then returns without a declaration.
    // ID 29 never comes back. ID 47 is declared inside the cut but unused.
    let hp = 100 - (tick + uid) % 80;
    let mut attrs = match tick {
        1 => json!({"reset":true,"count":5,"changes":[
            [1,1,4,hp],[7,1,4,1],[19,1,8,17,"green",1],[23,1,4,42],[29,1,4,0]]}),
        2 => json!({"count":3,"changes":[[7],[29]]}),
        3 => json!({"count":3,"changes":[[1,1,4,hp]]}),
        4 => json!({"count":4,"changes":[[7,1,4,2]]}),
        5 => json!({"count":5,"changes":[[19,1,8,18,"blue",1],[43,1,2,1]]}),
        9 => json!({"reset":true,"count":2,"flags":2,"changes":[[1,1,4,hp],[7,1,4,1]]}),
        t if t == 10 || t.is_multiple_of(120) => json!({"reset":true,"count":5,"changes":[
            [1,1,4,hp],[7,1,4,1],[19,1,8,17,"green",1],[23,1,4,42],[43,1,2,0]]}),
        t if t.is_multiple_of(7) => json!({"count":5}),
        _ => json!({"count":5,"changes":[[1,1,4,hp],[23,1,4,tick]]}),
    };
    if uid == 1 && tick == 1 {
        attrs["names"] = json!([[1,"health"],[7,"prey"],[19,"instance_name"],[23,"internal"],[29,"expired"]]);
    } else if uid == 1 && tick == 5 {
        attrs["names"] = json!([[43,"wander"],[47,"unused"]]);
    }
    attrs
}

// One native display page with a game root and 27 moving children.
fn display(tick: u64) -> String {
    let mut nodes = [0u8; 44 * 28];
    for (i, node) in nodes.chunks_exact_mut(44).enumerate() {
        node[0] = u8::from(i != 0);
        node[2] = i as u8;
        node[4] = i as u8;
        node[8] = 1 + ((tick + i as u64) % 12) as u8;
        node[10] = 12;
        node[14] = if i == 0 { 15 } else { 3 };
        node[16..20].copy_from_slice(&100f32.to_le_bytes());
        node[20..24].copy_from_slice(&100f32.to_le_bytes());
        node[32..36].copy_from_slice(&(((tick + i as u64 * 30) % 900) as f32).to_le_bytes());
        node[36..40].copy_from_slice(&(i as f32 * 8.).to_le_bytes());
    }
    hex(&nodes)
}

// Include a real seed and one verified draw per tick, so the selection has
// to reconstruct a checkpoint and preserve the remaining draw sequence.
fn rng(ticks: u64) -> Vec<u8> {
    let mut bytes = vec![0u8; 64];
    bytes[..8].copy_from_slice(b"CCTRNG01");
    bytes[8] = 1;
    bytes[12] = 128;
    bytes[16..24].copy_from_slice(&FREQUENCY.to_le_bytes());
    bytes[24] = 1;
    let mut record = |kind: u8, tick: u64, data: &[u32]| {
        let seq = ((bytes.len() - 64) / 128 + 1) as u64;
        let mut row = [0u8; 128];
        row[..8].copy_from_slice(&seq.to_le_bytes());
        row[8..16].copy_from_slice(&(seq * FREQUENCY / 90).to_le_bytes());
        row[16..24].copy_from_slice(&tick.to_le_bytes());
        row[32] = kind;
        if tick != 0 {
            row[36] = 1;
            row[40..44].copy_from_slice(&CTX.to_le_bytes());
        }
        for (word, value) in row[48..].chunks_exact_mut(4).zip(data) {
            word.copy_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(&row);
    };
    let mut state = State::seeded(123);
    record(4, 0, &[123, 0, 624]);
    for tick in 1..=ticks {
        let before = state.index as u32;
        record(6, tick, &[before]);
        let draw = state.next_word();
        let after = state.index as u32;
        record(3, tick, &[draw, before, after, 0, 0, 0, 0, 0, tick as u32]);
        record(7, tick, &[after]);
    }
    record(8, 0, &[ticks as u32, 0, 0, 0, 1]);
    bytes
}

fn fixture(path: &Path, ticks: u64) -> Result<Session> {
    let mut writer = Writer::new(File::create(path)?)?;
    let mut rows = Vec::new();
    writeln!(rows, r#"{{"event":"session","schema":1,"qpc_frequency":{FREQUENCY},"pid":1,"rng_enabled":true,"all_attributes":true}}"#)?;
    let mut seq = 0u64;
    for tick in 1..=ticks {
        let mut event = |kind: &str, flags: u32, fields: &str| -> Result<()> {
            seq += 1;
            let qpc = tick * FREQUENCY / 30 + seq;
            writeln!(rows, r#"{{"event":"{kind}","seq":{seq},"qpc":{qpc},"context":{CTX},"thread":1,"tick":{tick},"flags":{flags}{fields}}}"#)?;
            Ok(())
        };
        event("tick_begin", 0, "")?;
        if tick == 1 {
            event("appearance", 0, r#","uid":1,"slot":0,"properties":{"name":{"status":"ok","value":"green"}}"#)?;
            event("input_mapping", 0, r#","uid":1,"slot":0,"properties":{"start":13}"#)?;
        }
        // Use the recorder's key order, including event first and attrs last.
        for uid in 1..=32u64 {
            let slot = uid - 1;
            let x = (uid * 30 + tick) % 900;
            let y = (uid * 20 + tick / 3) % 400;
            let frame = (tick + uid) % 12 + 1;
            let (role, extra) = if uid <= 12 {
                let role = if uid == 1 { "player" } else { "enemy" };
                (role, format!(r#","body_frame":{frame},"body_frames":12,"attrs":{}"#, attributes(tick, uid)))
            } else {
                ("fx", r#","fx_label":"spark""#.to_owned())
            };
            event("entity", 0, &format!(
                concat!(
                    r#","role":"{role}","slot":{slot},"object":"0x{uid:08x}","allocation_cookie":1,"uid":{uid},"properties":{{"#,
                    r#""x":{{"status":"ok","raw_bits":"0x{x:08x}","type":4,"value":{x}}},"y":{{"status":"ok","raw_bits":"0x{y:08x}","type":4,"value":{y}}}}},"#,
                    r#""frame":{frame},"frames":12,"x_scale":100,"y_scale":100,"facing":"right","display_depth":{slot},"display_visible":true{extra}"#
                ),
                role=role, slot=slot, uid=uid, x=x, y=y, frame=frame, extra=extra,
            ))?;
        }
        event("display_tree", 1, &format!(r#","first":0,"nodes":"{}","colours":"""#, display(tick)))?;
        event("tick_end", 0, r#","scene":"level14","scene_id":14"#)?;
        if rows.len() >= CHUNK {
            writer.frame(1, &rows)?;
            rows.clear();
        }
    }
    writeln!(rows, r#"{{"event":"stopped","stop_reason":"normal_process_exit"}}"#)?;
    writer.frame(1, &rows)?;
    writer.stream(2, rng(ticks).as_slice())?;
    drop(writer.finish()?);
    let session = Session::open(path, |_| {})?;
    assert!(session.info.rng_clean, "{:?}", session.info.warnings);
    assert_eq!(session.info.verified_draws, ticks);
    Ok(session)
}

#[test]
fn late_dictionary_entries_survive_rebasing_and_demo_filtering() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut source = fixture(&dir.path().join("input.cctlog"), 12)?;
    for demo in [false, true] {
        let out = dir.path().join(if demo { "cut.cctdemo" } else { "cut.cctlog" });
        if demo {
            demo::selection(&mut source, CTX, 3, 11, &out, &[], |_| {})?;
        } else {
            source.export_selection(CTX, 3, 11, &out, |_| {})?;
        }
        let mut cut = Session::open(&out, |_| {})?;
        let has = |key: &str| cut.info.attributes.names().any(|s| s == key);
        assert!(!has("expired") && !has("unused"));
        assert!(has("prey") && has("wander"));
        assert_eq!(has("internal"), !demo);
        assert_eq!(cut.info.ticks.len(), 9);
        assert_eq!(cut.info.demo_without_rng(), demo);
        for i in 0..9 {
            let before = source.detail(i + 2)?;
            let after = cut.detail(i)?;
            assert_eq!(before.tick, after.tick);
            if !demo {
                assert_eq!(before.state, after.state);
            }
            if i == 0 {
                for kind in ["appearance", "input_mapping"] {
                    assert!(after.records.iter().any(|v| v["event"] == kind && v["selection_baseline"] == true));
                }
            }
            let actors = |records: Vec<Value>| {
                records.into_iter().filter(|v| v["event"] == "entity").map(|mut v| {
                    if demo {
                        v["properties"].as_object_mut().unwrap().remove("internal");
                    }
                    v["properties"].take()
                }).collect::<Vec<_>>()
            };
            assert_eq!(actors(before.records), actors(after.records), "tick {}", after.tick);
        }
    }
    Ok(())
}

// Compare logical streams independently of compression, frame boundaries or
// key order. Keep array order, all row fields and the full binary RNG stream.
fn verify(path: &Path, demo: bool, last: u64) -> Result<(String, String)> {
    let mut cut = Session::open(path, |_| {})?;
    assert!(cut.info.closed && cut.container.clean);
    assert_eq!(cut.info.demo(), demo);
    assert_eq!(cut.info.ticks.len() as u64, last - 2);
    assert_eq!(cut.info.ticks[0].tick, 3);
    assert_eq!(cut.info.ticks.last().unwrap().tick, last);
    assert_eq!(cut.info.rng_bytes == 0, demo);
    if !demo {
        assert!(cut.info.rng_clean, "{:?}", cut.info.warnings);
        assert_eq!(cut.info.verified_draws, last - 2);
    }
    let mut events = Sha256::new();
    let mut row = Vec::new();
    cut.container.visit_json(|_, _, mut v| {
        v.sort_all_objects();
        row.clear();
        serde_json::to_writer(&mut row, &v)?;
        row.push(b'\n');
        events.update(&row);
        Ok(())
    })?;
    let mut rng = Sha256::new();
    let mut offset = 0;
    while offset < cut.info.rng_bytes {
        let length = (cut.info.rng_bytes - offset).min(CHUNK as u64);
        rng.update(cut.container.read_stream(1, offset, length as usize)?);
        offset += length;
    }
    Ok((hex(&events.finalize()), hex(&rng.finalize())))
}

#[test]
#[ignore = "Release benchmark for Log and Demo selection exports"]
fn selection_export_timings() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut source = fixture(&dir.path().join("input.cctlog"), 3600)?;
    println!("source gameplay_bytes={} rng_bytes={}", source.info.json_bytes, source.info.rng_bytes);
    println!("Timing export API calls only. Source open and independent output validation excluded.");
    for last in [122, 3598] {
        for demo in [false, true] {
            let mode = if demo { "cctdemo" } else { "cctlog" };
            let mut times = [0.0; 3];
            let mut expected = None;
            for (i, elapsed) in times.iter_mut().enumerate() {
                let path = dir.path().join(format!("cut-{last}-{i}.{mode}"));
                let start = Instant::now();
                let size = if demo {
                    demo::selection(&mut source, CTX, 3, last, &path, &[], |_| {})?.bytes
                } else {
                    source.export_selection(CTX, 3, last, &path, |_| {})?
                };
                *elapsed = start.elapsed().as_secs_f64() * 1000.;
                let hashes = verify(&path, demo, last)?;
                println!("{mode} ticks=3..={last} run={} ms={elapsed:.3} bytes={size} gameplay_sha256={} rng_sha256={}",
                    i + 1, hashes.0, hashes.1);
                assert_eq!(expected.get_or_insert_with(|| hashes.clone()), &hashes);
            }
            times.sort_by(f64::total_cmp);
            println!("{mode} ticks=3..={last} median_ms={:.3}", times[1]);
        }
    }
    Ok(())
}

// A full compressed copy must preserve even whitespace and JSON key order.
// Compare the decoded bytes independently of frame boundaries and codecs.
fn verify_compression(source: &mut Container, path: &Path, physical: &[u8]) -> Result<(usize, String)> {
    let mut output = Container::open(path)?;
    assert!(output.clean);
    assert_eq!(output.lengths, source.lengths);
    for (stream, length) in source.lengths.into_iter().enumerate() {
        let mut offset = 0;
        while offset < length {
            let size = (length - offset).min(CHUNK as u64) as usize;
            let original = source.read_stream(stream, offset, size)?;
            let decoded = output.read_stream(stream, offset, size)?;
            assert!(original == decoded, "Stream {stream} differs in chunk at {offset}");
            offset += size as u64;
        }
    }
    // Frame offsets point at the payload. Hash each stream 1 header and
    // payload in file order so a different RNG encoding can be compared.
    let mut gameplay = Sha256::new();
    let mut bytes = 0;
    for frame in &output.frames {
        let payload = usize::try_from(frame.offset)?;
        let header = payload - 32;
        if u32le(physical, header) == 1 {
            let stored = u32le(physical, header + 12) as usize;
            let packet = &physical[header..payload + stored];
            gameplay.update(packet);
            bytes += packet.len();
        }
    }
    assert!(bytes > 0);
    Ok((bytes, hex(&gameplay.finalize())))
}

#[test]
#[ignore = "Release benchmark for regular and maximum full-file compression"]
fn full_file_compression_timings() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("input.cctlog");
    let mut source = fixture(&input, 3600)?.container;
    let input_bytes = input.metadata()?.len();
    println!("Timing copy_with_level only. Fixture generation, stream comparisons and hashing excluded.");
    for maximum in [false, true] {
        let mut times = [0.0; 3];
        let mut expected = None;
        for (i, elapsed) in times.iter_mut().enumerate() {
            let run = i + 1;
            let path = dir.path().join(format!("compressed-{maximum}-{run}.cctlog"));
            let start = Instant::now();
            let report = compression::copy_with_level(&input, &path, maximum, |_| {})?;
            *elapsed = start.elapsed().as_secs_f64() * 1000.;

            let physical = std::fs::read(&path)?;
            let (gameplay_bytes, gameplay_hash) = verify_compression(&mut source, &path, &physical)?;
            let bytes = physical.len() as u64;
            assert_eq!((report.before, report.after), (input_bytes, bytes));
            let sha256 = hex(&Sha256::digest(&physical));
            println!("compress maximum={maximum} run={run} ms={elapsed:.3} bytes={bytes} sha256={sha256} gameplay_stored_bytes={gameplay_bytes} gameplay_stored_sha256={gameplay_hash}");
            assert_eq!(expected.get_or_insert_with(|| (bytes, sha256.clone())), &(bytes, sha256));
        }
        times.sort_by(f64::total_cmp);
        let (bytes, _) = expected.unwrap();
        println!("compress maximum={maximum} median_ms={:.3} bytes={bytes}", times[1]);
    }
    Ok(())
}
