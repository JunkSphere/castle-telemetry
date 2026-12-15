use castle_telemetry_studio::{
    compact,
    container::{Container, Writer},
    rng::Record,
};
use std::io::Write;
use std::path::Path;

fn session(path: &Path, rng: bool, broken: bool) {
    let mut w = Writer::with_assets(std::fs::File::create(path).unwrap()).unwrap();
    let mut lines = Vec::new();
    writeln!(
        &mut lines,
        r#"{{"event":"session","schema":1,"qpc_frequency":10,"pid":7}}"#
    )
    .unwrap();
    let mut seq = 0;
    for ctx in [3, 10] {
        seq += 1;
        writeln!(&mut lines,r#"{{"event":"diagnostic","seq":{seq},"context":{ctx},"tick":1,"message":"context_without_game_world"}}"#).unwrap();
        for t in 1..=38 {
            seq += 1;
            writeln!(
                &mut lines,
                r#"{{"event":"tick_begin","seq":{seq},"context":{ctx},"tick":{t},"flags":0}}"#
            )
            .unwrap();
        }
    }
    // This context became the game on the final tick. Retain its entire history.
    seq += 1;
    writeln!(
        &mut lines,
        r#"{{"event":"tick_end","seq":{seq},"context":10,"tick":38,"flags":0}}"#
    )
    .unwrap();
    seq += 1;
    writeln!(
        &mut lines,
        r#"{{"event":"stopped","seq":{seq},"stop_reason":"normal_process_exit"}}"#
    )
    .unwrap();
    for block in lines.chunks(137) {
        w.frame(1, block).unwrap();
    }
    if rng {
        let mut bytes = vec![0u8; 64];
        bytes[..8].copy_from_slice(b"CCTRNG01");
        bytes[8] = 1;
        bytes[12] = 128;
        bytes[16] = 10;
        bytes[24] = 7;
        let mut record = |kind: u8, t: u8, ctx: u8, flag: u8, value: u8| {
            let mut raw = [0u8; 128];
            let n = (bytes.len() - 64) / 128 + 1;
            raw[0..8].copy_from_slice(&(n as u64).to_le_bytes());
            raw[8] = t;
            raw[16] = t;
            raw[32] = kind;
            raw[36] = flag;
            raw[40] = ctx;
            raw[48] = value;
            bytes.extend(raw);
        };
        for ctx in [3, 10] {
            for t in 1..=38 {
                record(6, t, ctx, 1, 0);
                if t == 34 {
                    record(5, t, ctx, 1, 29);
                }
                record(7, t, ctx, if t == 35 { 9 } else { 1 }, u8::from(t == 36));
            }
        }
        record(8, 0, 0, 0, 0);
        if broken {
            bytes[64] = 2;
        }
        for block in bytes.chunks(197) {
            w.frame(2, block).unwrap();
        }
    }
    w.frame(3, b"exact artwork payload").unwrap();
    w.finish().unwrap();
}

#[test]
fn only_redundant_auxiliary_pairs_are_removed() {
    for has_rng in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("in.cctlog");
        let output = dir.path().join("out.cctlog");
        session(&original, has_rng, false);
        let before = std::fs::read(&original).unwrap();
        let report = compact::copy(&original, &output, |_| {}).unwrap();
        assert_eq!(report.skipped, if has_rng { 2 } else { 5 });
        assert_eq!(report.rng_markers, if has_rng { 4 } else { 0 });
        let mut c = Container::open(&output).unwrap();
        let mut counts = [0; 11];
        let mut n = 0;
        c.visit_json(|_, _, v| {
            if let Some(seq) = v["seq"].as_u64() {
                n += 1;
                assert_eq!(seq, n);
            }
            if v["event"] == "tick_begin" {
                counts[v["context"].as_u64().unwrap() as usize] += 1;
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(counts[3], 38 - report.skipped);
        assert_eq!(counts[10], 38);
        if has_rng {
            let r = c.read_stream(1, 64, (c.lengths[1] - 64) as usize).unwrap();
            let mut calls = 0;
            for (i, raw) in r.as_chunks::<128>().0.iter().enumerate() {
                let record = Record::parse(raw).unwrap();
                assert_eq!(record.seq, i as u64 + 1);
                if record.kind == 5 {
                    calls += 1;
                    assert_eq!(record.d[0], 29);
                }
                assert!(!(record.context == 3 && matches!(record.tick, 33 | 37)));
            }
            assert_eq!(calls, 2);
        }
        assert_eq!(
            c.read_stream(2, 0, c.lengths[2] as usize).unwrap(),
            b"exact artwork payload"
        );
        assert!(compact::copy(&original, &original, |_| {}).is_err());
        assert!(compact::copy(&output, &dir.path().join("twice.cctlog"), |_| {}).is_err());
        assert_eq!(std::fs::read(original).unwrap(), before);
    }
}

#[test]
fn a_sequence_gap_is_never_repaired_or_published() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("source.cctlog");
    let output = dir.path().join("out.cctlog");
    session(&input, true, true);
    assert!(compact::copy(&input, &output, |_| {}).is_err());
    assert!(!output.exists());
}
