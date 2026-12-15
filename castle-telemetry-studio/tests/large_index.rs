use castle_telemetry_studio::{
    container::{CHUNK, Writer},
    session::Session,
};
use std::{fs::File, io::Write, path::Path};

fn header() -> [u8; 64] {
    let mut b = [0; 64];
    b[..8].copy_from_slice(b"CCTRNG01");
    b[8..12].copy_from_slice(&1u32.to_le_bytes());
    b[12..16].copy_from_slice(&128u32.to_le_bytes());
    b[16..24].copy_from_slice(&10_000_000u64.to_le_bytes());
    b
}

fn record(seq: u64, context: u32, tick: u64, kind: u32, scoped: bool) -> [u8; 128] {
    let mut b = [0; 128];
    b[..8].copy_from_slice(&seq.to_le_bytes());
    b[8..16].copy_from_slice(&(seq * 100).to_le_bytes());
    b[16..24].copy_from_slice(&tick.to_le_bytes());
    b[32..36].copy_from_slice(&kind.to_le_bytes());
    b[36..40].copy_from_slice(&u32::from(scoped).to_le_bytes());
    b[40..44].copy_from_slice(&context.to_le_bytes());
    b
}

fn write_test(path: &Path, gameplay: &[u8], rng: &[u8]) {
    let mut w = Writer::new(File::create(path).unwrap()).unwrap();
    w.stream(1, gameplay).unwrap();
    if !rng.is_empty() {
        // Deliberately split a 128-byte record across two container frames.
        w.frame(2, &rng[..79]).unwrap();
        w.stream(2, &rng[79..]).unwrap();
    }
    w.finish().unwrap();
}

#[test]
fn sparse_out_of_order_interleaved_and_rng_only_ticks_preserve_order() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("interleaved.cctlog");
    let gameplay=br#"{"event":"tick_begin","context":7,"tick":42,"qpc":21}
{"event":"appearance","context":7,"tick":42,"uid":99,"properties":{"custom":{"status":"ok","value":22}}}
{"event":"diagnostic","detail":1}
{"event":"tick_begin","context":4,"tick":1,"qpc":1}
{"event":"tick_begin","context":7,"tick":100,"qpc":17}
{"event":"entity","context":7,"tick":42,"uid":99,"properties":{"health":{"status":"ok","value":13}}}
{"event":"tick_begin","context":7,"tick":17,"qpc":10}

{"event":"tick_end","context":7,"tick":42,"scene":"level56","scene_id":3,"flags":4,"qpc":1234}
{"event":"tick_end","context":7,"tick":17,"scene":"level56","scene_id":3,"flags":4,"qpc":11}
{"event":"entity","context":7,"tick":100,"uid":99,"properties":{}}
{"event":"tick_end","context":4294967295,"tick":18446744073709551615,"scene":"map","qpc":777}
"#;
    let mut rng = header().to_vec();
    for (i, (ctx, tick, kind, scoped)) in [
        (7, 42, 6, true),
        (7, 42, 5, true),
        (4, 1, 6, true),
        (7, 42, 5, false),
        (7, 20, 6, true),
        (7, 17, 6, true),
        (7, 42, 5, true),
        (7, 20, 7, true),
        (7, 42, 7, true),
        (9, 42, 6, true),
        (0, 0, 8, false),
    ]
    .into_iter()
    .enumerate()
    {
        rng.extend(record(i as u64 + 1, ctx, tick, kind, scoped));
    }
    write_test(&path, gameplay, &rng);
    let mut s = Session::open(&path, |_| {}).unwrap();
    assert_eq!(s.info.contexts, [4, 7, 9, u32::MAX]);
    assert_eq!(
        s.info
            .ticks
            .iter()
            .map(|t| (t.context, t.tick))
            .collect::<Vec<_>>(),
        [
            (4, 1),
            (7, 17),
            (7, 20),
            (7, 42),
            (7, 100),
            (9, 42),
            (u32::MAX, u64::MAX)
        ]
    );
    assert_eq!(s.preferred_context(), 7);
    assert_eq!(s.info.ticks[1].qpc, 11);
    assert_eq!(s.info.ticks[2].qpc, 500);
    let t = &s.info.ticks[3];
    assert_eq!(
        (t.qpc, t.scene(), t.scene_id(), t.flags(), t.entities),
        (1234, "level56", 3, 4, 1)
    );
    assert_eq!(s.info.unscoped_rng, [64 + 3 * 128, 64 + 10 * 128]);
    assert_eq!(s.unscoped(0).unwrap()[0]["detail"], 1);
    let names = |d: &castle_telemetry_studio::session::Detail| {
        d.records
            .iter()
            .map(|r| r["event"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    for i in [3, 2, 4, 3, 5, 6, 1, 3] {
        let d = s.detail(i).unwrap();
        let seq = d
            .rng
            .iter()
            .map(|r| r["seq"].as_u64().unwrap())
            .collect::<Vec<_>>();
        match i {
            3 => {
                assert_eq!(
                    names(&d),
                    ["tick_begin", "appearance", "entity", "tick_end"]
                );
                assert_eq!(seq, [1, 2, 7, 9]);
                assert_eq!(d.state_phase, "end of tick");
            }
            2 => {
                assert!(d.records.is_empty());
                assert_eq!(seq, [5, 8]);
            }
            4 => {
                assert!(seq.is_empty());
                assert_eq!(names(&d), ["tick_begin", "entity", "appearance"]);
            }
            5 => {
                assert!(d.records.is_empty());
                assert_eq!(seq, [10]);
            }
            6 => assert_eq!(d.tick, u64::MAX),
            1 => {
                assert_eq!(seq, [6]);
                assert_eq!(names(&d), ["tick_begin", "tick_end"]);
            }
            _ => unreachable!(),
        }
    }
}

#[test]
fn long_ticks_retain_every_record_inside_coalesced_ranges() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("many.cctlog");
    let mut text = b"{\"context\":1,\"tick\":1}\n".repeat(50_001);
    text.extend_from_slice(b"{\"event\":\"tick_end\",\"context\":1,\"tick\":2}\n");
    write_test(&path, &text, &[]);
    let mut s = Session::open(&path, |_| {}).unwrap();
    assert_eq!(s.info.ticks.len(), 2);
    assert_eq!(s.info.extra_ranges.len(), 1);
    assert_eq!(s.detail(0).unwrap().records.len(), 50_001);
    assert_eq!(s.detail(1).unwrap().records.len(), 1);
}

#[test]
fn combined_ranges_crossing_many_frames() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.cctlog");
    let mut text = vec![];
    for i in 0..136 {
        writeln!(
            text,
            "{{\"event\":\"e\",\"context\":2,\"tick\":1,\"i\":{i},\"data\":\"{}\"}}",
            "a".repeat(128_000)
        )
        .unwrap();
    }
    let mut rng = header().to_vec();
    for i in 1..=8_500 {
        rng.extend_from_slice(&record(i, 2, 1, 5, true));
    }
    write_test(&path, &text, &rng);
    let mut s = Session::open(&path, |_| {}).unwrap();
    assert_eq!(
        s.info.extra_ranges.len(),
        text.len()
            .div_ceil(castle_telemetry_studio::container::MAX_FRAME)
            + rng
                .len()
                .div_ceil(castle_telemetry_studio::container::MAX_FRAME)
            - 2
    );
    let d = s.detail(0).unwrap();
    assert_eq!(d.records.len(), 136);
    assert_eq!(d.rng.len(), 8_500);
    for (i, v) in d.records.iter().enumerate() {
        assert_eq!(v["i"], i);
    }
    for (i, v) in d.rng.iter().enumerate() {
        assert_eq!(v["seq"], i + 1);
    }
}

#[test]
#[ignore = "Streaming stress regression. Run with --release --test large_index -- --ignored"]
fn crosses_both_former_limits_without_external_files() {
    const N: u64 = 2_000_001;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("millions.cctlog");
    let mut w = Writer::new(File::create(&path).unwrap()).unwrap();
    let mut gameplay = Vec::with_capacity(CHUNK);
    let mut rng = header().to_vec();
    for t in 1..=N {
        writeln!(
            gameplay,
            "{{\"event\":\"tick_begin\",\"context\":3,\"tick\":{t},\"qpc\":{t}}}"
        )
        .unwrap();
        for (i, k) in [6, 5, 5, 7].into_iter().enumerate() {
            rng.extend_from_slice(&record(4 * (t - 1) + i as u64 + 1, 3, t, k, true));
        }
        if gameplay.len() >= CHUNK {
            w.frame(1, &gameplay).unwrap();
            gameplay.clear();
        }
        if rng.len() >= CHUNK {
            w.frame(2, &rng).unwrap();
            rng.clear();
        }
    }
    rng.extend_from_slice(&record(4 * N + 1, 0, 0, 8, false));
    w.stream(1, gameplay.as_slice()).unwrap();
    w.stream(2, rng.as_slice()).unwrap();
    drop(w.finish().unwrap());
    let mut s = Session::open(&path, |_| {}).unwrap();
    assert_eq!(s.info.ticks.len(), N as usize);
    assert_eq!(s.info.counts.values().sum::<u64>(), 5 * N + 1);
    assert!(s.info.extra_ranges.is_empty());
    for tick in [1, N, N - 1, 1_000_001, 1, N] {
        let d = s.detail(tick as usize - 1).unwrap();
        assert_eq!(d.tick, tick);
        assert_eq!(d.records.len(), 1);
        assert_eq!(d.rng.len(), 4);
        assert_eq!(d.rng[3]["seq"], tick * 4);
    }
}
