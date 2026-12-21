use castle_telemetry_studio::{
    container::{Container, Writer},
    parts,
    rng::{Model, Record, State},
    session::{Session, camera, filter},
};
use serde_json::json;
use std::{
    fs,
    io::{Cursor, Read, Seek, SeekFrom, Write},
};
fn fixture() -> Vec<u8> {
    let mut writer = Writer::new(Vec::new()).unwrap();
    writer
        .frame(
            1,
            b"{\"event\":\"session\",\"schema\":1,\"pid\":7,\"qpc_frequency\":1000}\n",
        )
        .unwrap();
    writer
        .frame(
            1,
            b"{\"event\":\"tick_end\",\"context\":1,\"tick\":9,\"qpc\":30,\"scene\":\"map",
        )
        .unwrap();
    writer.frame(2, &rng_header()).unwrap();
    writer
        .frame(1, b"\",\"flags\":0}\n{\"event\":\"stopped\"}\n")
        .unwrap();
    writer.finish().unwrap()
}
fn rng_header() -> Vec<u8> {
    let mut b = vec![0; 64];
    b[..8].copy_from_slice(b"CCTRNG01");
    b[8..12].copy_from_slice(&1u32.to_le_bytes());
    b[12..16].copy_from_slice(&128u32.to_le_bytes());
    b[16..24].copy_from_slice(&1000u64.to_le_bytes());
    b[24..28].copy_from_slice(&7u32.to_le_bytes());
    b
}
#[test]
fn interleaved_streams_and_fragmented_json() {
    let mut c = Container::from_source(Box::new(Cursor::new(fixture()))).unwrap();
    let mut records = vec![];
    c.visit_json(|_, _, v| {
        records.push(v);
        Ok(())
    })
    .unwrap();
    assert_eq!(records.len(), 3);
    assert_eq!(records[1]["scene"], "map");
    assert_eq!(c.read_stream(1, 0, 64).unwrap(), rng_header());
    assert!(c.clean);
}
#[test]
fn crc_corruption_is_rejected() {
    let mut b = fixture();
    b[40] ^= 0x80;
    let mut c = Container::from_source(Box::new(Cursor::new(b))).unwrap();
    assert!(c.visit_json(|_, _, _| Ok(())).is_err());
}
#[test]
fn malicious_lengths_and_sequences_are_rejected() {
    for (at, val) in [(24, u32::MAX), (28, u32::MAX), (32, 44)] {
        let mut b = fixture();
        b[at..at + 4].copy_from_slice(&val.to_le_bytes());
        assert!(Container::from_source(Box::new(Cursor::new(b))).is_err());
    }
}
#[test]
fn truncated_tail_is_reported() {
    let mut b = fixture();
    b.truncate(b.len() - 20);
    let mut c = Container::from_source(Box::new(Cursor::new(b))).unwrap();
    assert!(!c.clean);
    let mut n = 0;
    c.visit_json(|_, _, _| {
        n += 1;
        Ok(())
    })
    .unwrap();
    assert_eq!(n, 3);
    assert!(!c.warnings.is_empty());
}
#[test]
fn split_roundtrip_limits_and_missing_part() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("test.cctlog");
    let original = fixture();
    fs::write(&file, &original).unwrap();
    let output = dir.path().join("parts");
    let paths = parts::split(&file, &output, 180).unwrap();
    assert!(paths.len() > 1);
    assert!(paths.iter().all(|p| fs::metadata(p).unwrap().len() <= 180));
    let mut source = parts::open_source(&paths[1]).unwrap();
    let mut actual = vec![];
    source.read_to_end(&mut actual).unwrap();
    assert_eq!(actual, original);
    source.seek(SeekFrom::Start(14)).unwrap();
    let mut slice = [0; 80];
    source.read_exact(&mut slice).unwrap();
    assert_eq!(&slice[..], &original[14..94]);
    let joined = dir.path().join("joined.cctlog");
    parts::join(&paths[0], &joined).unwrap();
    assert_eq!(fs::read(joined).unwrap(), original);
    fs::remove_file(paths.last().unwrap()).unwrap();
    assert!(parts::open_source(&paths[0]).is_err());
}
#[test]
fn identical_split_copies_open_and_join_once_per_index() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("test.cctlog");
    let original = fixture();
    fs::write(&file, &original).unwrap();
    let out = dir.path().join("parts");
    let paths = parts::split(&file, &out, 180).unwrap();
    let selected = out.join("part (1).CCTPART");
    fs::copy(&paths[1], &selected).unwrap();
    fs::copy(&paths[1], out.join("another copy.cctpart")).unwrap();
    fs::copy(&paths[0], out.join("part 1 - Copy.cctpart")).unwrap();
    for path in [&paths[0], &selected, paths.last().unwrap()] {
        let session = Session::open(path, |_| {}).unwrap();
        assert_eq!(session.info.ticks.len(), 1);
        assert_eq!(session.info.ticks[0].tick, 9);
    }
    let joined = dir.path().join("joined.cctlog");
    parts::join(&selected, &joined).unwrap();
    assert_eq!(fs::read(joined).unwrap(), original);

    // Opening the chosen copy must not depend on its same-index siblings later.
    let mut source = parts::open_source(&selected).unwrap();
    fs::remove_file(&paths[1]).unwrap();
    fs::remove_file(out.join("another copy.cctpart")).unwrap();
    let mut actual = vec![];
    source.read_to_end(&mut actual).unwrap();
    assert_eq!(actual, original);
    drop(source);
    // The extra copy of part 1 must never substitute for a missing part 2.
    fs::remove_file(selected).unwrap();
    assert!(parts::open_source(&paths[0]).is_err());
}
#[test]
fn conflicting_or_damaged_split_copies_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("test.cctlog");
    fs::write(&file, fixture()).unwrap();
    let out = dir.path().join("parts");
    let paths = parts::split(&file, &out, 180).unwrap();
    let duplicate = out.join("copy.cctpart");
    let original = fs::read(&paths[0]).unwrap();
    let joined = dir.path().join("joined.cctlog");
    // Conflicting counts, payload digests, reserved bytes, payloads and lengths.
    for at in [60, 80, 112, 128, original.len()] {
        let mut damaged = original.clone();
        if at == original.len() {
            damaged.pop();
        } else {
            damaged[at] ^= 1;
        }
        fs::write(&duplicate, damaged).unwrap();
        for path in [&paths[0], &duplicate, &paths[1]] {
            assert!(parts::join(path, &joined).is_err());
            assert!(!joined.exists());
        }
    }
    fs::remove_file(duplicate).unwrap();
    let mut f = fs::OpenOptions::new().write(true).open(&paths[1]).unwrap();
    f.seek(SeekFrom::Start(128)).unwrap();
    f.write_all(b"x").unwrap();
    drop(f);
    assert!(parts::open_source(&paths[0]).is_err());
}
#[test]
fn refuses_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("f.cctlog");
    fs::write(&f, fixture()).unwrap();
    assert!(parts::split(&f, dir.path(), 180).is_err());
    assert!(f.is_file());
    assert!(parts::split(&f, &dir.path().join("p"), 128).is_err());
}
#[test]
fn legacy_no_camera_stays_unavailable() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("f.cctlog");
    fs::write(&f, fixture()).unwrap();
    let mut s = Session::open(&f, |_| {}).unwrap();
    assert_eq!(s.preferred_context(), 1);
    assert!(s.info.closed);
    assert_eq!(s.info.summary()["normal_close"], false);
    assert_eq!(s.info.ticks[0].tick, 9);
    assert!(s.info.no_ticks_reason.is_none());
    let d = s.detail(0).unwrap();
    assert!(d.records.iter().all(|v| camera(v).is_none()));
    assert!(s.info.warnings.iter().any(|s| s.contains("Camera")));
}
#[test]
fn startup_only_recordings_explain_the_last_check() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("startup.cctlog");
    for (build, stage, block) in [
        ("entities-input-1", "runtime_profile_waiting", None),
        (
            "entities-input-2",
            "runtime_profile_waiting",
            Some("key_routes"),
        ),
        ("entities-input-2", "queue_allocation_begin", None),
    ] {
        let mut writer = Writer::new(Vec::new()).unwrap();
        let session = json!({"event":"session","schema":1,"qpc_frequency":1000,"build":build});
        let check = json!({"event":"startup","stage":stage,"block":block});
        writer
            .frame(1, format!("{session}\n{check}\n").as_bytes())
            .unwrap();
        let mut bytes = writer.finish().unwrap();
        bytes.truncate(bytes.len() - 32); // No container end marker, as in the reported file.
        fs::write(&path, bytes).unwrap();
        let opened = Session::open(&path, |_| {}).unwrap();
        let info = &opened.info;
        assert!(info.ticks.is_empty());
        let message = info.no_ticks_reason.as_deref().unwrap();
        assert!(message.contains("No simulation ticks were recorded"));
        assert_eq!(message.contains("0.2.1"), build == "entities-input-1");
        assert_eq!(message.contains("key_routes"), block.is_some());
        assert_eq!(
            message.contains("queue_allocation_begin"),
            stage == "queue_allocation_begin"
        );
        assert_eq!(info.summary()["no_ticks_reason"], message);
    }
}
#[test]
fn camera_requires_explicit_validity_and_finite_bounds() {
    let p = |v: f64| json!({"status":"ok","value":v});
    let mut record = json!({"event":"camera_state","frame_valid":true,"properties":{"left":p(-424.),"right":p(424.),"top":p(-480.),"bottom":p(0.)}});
    assert_eq!(camera(&record), Some([-424., 424., -480., 0.]));
    record["frame_valid"] = json!(false);
    assert!(camera(&record).is_none());
    record["frame_valid"] = json!(true);
    record["properties"]["left"] = p(600.);
    assert!(camera(&record).is_none());
}
#[test]
fn checklist_does_not_modify_data() {
    let original =
        json!({"properties":{"x":{"value":3,"raw_bits":"0x40400000"},"health":{"value":10}}});
    let hidden = ["entity.properties.x.value".into()].into_iter().collect();
    let filtered = filter(&original, "entity", &hidden).unwrap();
    assert!(filtered["properties"]["x"].get("value").is_none());
    assert_eq!(original["properties"]["x"]["value"], 3);
    assert_eq!(filtered["properties"]["health"]["value"], 10);
}
#[test]
fn mt_reference_outputs_and_gap_invalidates_state() {
    let mut state = State::seeded(4357);
    assert_eq!(state.next_word(), 3510405877);
    assert_eq!(state.next_word(), 4290933890);
    let mut model = Model::default();
    let mut seed = Record {
        seq: 1,
        qpc: 0,
        tick: 0,
        call: 0,
        kind: 4,
        flags: 0,
        context: 0,
        thread: 0,
        d: [0; 20],
    };
    seed.d[0] = 4357;
    seed.d[2] = 624;
    model.consume(&seed, 64);
    assert!(model.state.is_some());
    seed.kind = 6;
    seed.seq = 3;
    model.consume(&seed, 192);
    assert!(model.state.is_none());
}

#[test]
fn relative_part_path_from_command_line() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("source.cctlog");
    std::fs::write(&input, fixture()).unwrap();
    let out = dir.path().join("parts");
    let files = parts::split(&input, &out, 180).unwrap();
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_castle-telemetry-studio"))
        .current_dir(&out)
        .args([
            "join",
            files[0].file_name().unwrap().to_str().unwrap(),
            "--output",
            "rejoined.cctlog",
        ])
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(
        std::fs::read(out.join("rejoined.cctlog")).unwrap(),
        fixture()
    );
}

#[test]
fn draw_without_state_is_not_treated_as_verified_capture() {
    let r = Record {
        seq: 1,
        qpc: 0,
        tick: 0,
        call: 0,
        kind: 3,
        flags: 0,
        context: 0,
        thread: 0,
        d: [0; 20],
    };
    let mut model = Model::default();
    model.consume(&r, 64);
    assert!(model.state.is_none());
    assert!(model.warnings.iter().any(|w| w.contains("preceding state")));
}

#[test]
fn embedded_assets_roundtrip_dedup_and_split() {
    use castle_telemetry_studio::assets;
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("capture.cctlog");
    fs::write(&input, fixture()).unwrap();
    // Minimal real 1x1 transparent PNG, generated fixture, no game artwork.
    let png: Vec<u8> = [
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6,
        0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 11, 73, 68, 65, 84, 120, 156, 99, 96, 0, 2, 0, 0, 5, 0,
        1, 165, 246, 69, 64, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ]
    .into();
    fs::write(dir.path().join("test.png"), &png).unwrap();
    let manifest = dir.path().join("art.json");
    fs::write(&manifest,serde_json::to_vec(&json!({"version":1,"images":[{"id":"a","file":"test.png"},{"id":"b","file":"test.png"}],"scenes":[{"name":"map","layers":[{"image":"a","rect":[0,0,100,50]}],"lines":[{"a":[0,0],"b":[100,10],"kind":200}]}]})).unwrap()).unwrap();
    let output = dir.path().join("bundled.cctlog");
    assets::bundle(&input, &manifest, &output).unwrap();
    let mut c = Container::open(&output).unwrap();
    let bundle = assets::read(&mut c).unwrap().unwrap();
    assert_eq!(bundle.png.len(), 1);
    assert_eq!(
        bundle.manifest.images[0].offset,
        bundle.manifest.images[1].offset
    );
    assert!(bundle.manifest.images.iter().all(|i| i.file.is_empty()));
    assert_eq!(c.read_stream(1, 0, 64).unwrap(), rng_header());
    let split = parts::split(&output, &dir.path().join("parts"), 400).unwrap();
    let mut split_c = Container::open(&split[0]).unwrap();
    assert_eq!(assets::read(&mut split_c).unwrap().unwrap().png, bundle.png);
    let old = fs::read(&input).unwrap();
    assert_eq!(old, fixture());
    // Existing output must not be overwritten.
    assert!(assets::bundle(&input, &manifest, &output).is_err());
    assert_eq!(
        &old[16..old.len() - 32],
        &fs::read(&output).unwrap()[16..old.len() - 32]
    );
    let sprite = dir.path().join("sprite.json");
    fs::write(&sprite,serde_json::to_vec(&json!({"version":1,"images":[{"id":"actor","file":"test.png"}],"sprites":[{"role":"player","image":"actor","size":[12,14],"pivot":[0.5,1]}]})).unwrap()).unwrap();
    let revised = dir.path().join("with-players.cctlog");
    assets::bundle(&output, &sprite, &revised).unwrap();
    let merged = assets::read(&mut Container::open(&revised).unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(merged.manifest.scenes[0].layers.len(), 1);
    assert_eq!(merged.manifest.scenes[0].lines.len(), 1);
    assert_eq!(merged.manifest.sprites.len(), 1);
    assert_eq!(merged.png.len(), 1);
}
#[test]
fn bsp_endian_geometry_and_truncation() {
    use castle_telemetry_studio::assets;
    for be in [false, true] {
        let mut data = vec![0; 20];
        data[..4].copy_from_slice(if be { b"PDAG" } else { b"GADP" });
        data[16..20].copy_from_slice(&if be {
            8u32.to_be_bytes()
        } else {
            8u32.to_le_bytes()
        });
        for f in [
            7f32, 10., 20., 30., 40., 300., -1., -1., 55., 66., 0., 0., 0., 0.,
        ] {
            data.extend(if be { f.to_be_bytes() } else { f.to_le_bytes() });
        }
        let s = assets::pdag(&data, "level21".into()).unwrap();
        assert_eq!(s.lines[0].a, [10., 20.]);
        assert_eq!(s.lines[0].kind, 300);
        assert_eq!(s.points[0].xy, [55., 66.]);
        data.pop();
        assert!(assets::pdag(&data, "level21".into()).is_err());
    }
}

#[test]
fn appearance_and_button_mappings_persist_only_for_their_identity_and_tick() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("metadata.cctlog");
    let mut w = Writer::new(Vec::new()).unwrap();
    let prop = |v| json!({"status":"ok","value":v});
    let records = vec![
        json!({"event":"session","schema":1,"pid":1,"qpc_frequency":1000}),
        json!({"event":"appearance","context":1,"tick":1,"uid":7,"properties":{"helmet":prop(4)}}),
        json!({"event":"input_mapping","context":1,"tick":1,"uid":7,"slot":2,"properties":{"start":prop(50),"punch1":prop(65)}}),
        json!({"event":"entity","context":1,"tick":2,"uid":7}),
        json!({"event":"entity","context":1,"tick":2,"uid":8}),
        json!({"event":"input_state","context":1,"tick":2,"phase":"begin","known_codes":[65],"down_codes":[65]}),
        json!({"event":"input_state","context":1,"tick":2,"phase":"end","known_codes":[65],"down_codes":[]}),
        json!({"event":"key_queries","context":1,"tick":2,"returned_true":[65],"returned_false":[65]}),
        json!({"event":"appearance","context":1,"tick":3,"uid":7,"properties":{"helmet":prop(9)}}),
        json!({"event":"entity","context":1,"tick":4,"uid":7}),
    ];
    for v in records {
        w.frame(1, format!("{v}\n").as_bytes()).unwrap();
    }
    fs::write(&file, w.finish().unwrap()).unwrap();
    let mut s = Session::open(&file, |_| {}).unwrap();
    let later = s.detail(3).unwrap();
    assert_eq!(
        later
            .records
            .iter()
            .find(|v| v["event"] == "appearance")
            .unwrap()["properties"]["helmet"]["value"],
        9
    );
    let earlier = s.detail(1).unwrap();
    assert_eq!(
        earlier
            .records
            .iter()
            .filter(|v| v["event"] == "appearance")
            .count(),
        1
    );
    assert_eq!(
        earlier
            .records
            .iter()
            .find(|v| v["event"] == "appearance")
            .unwrap()["properties"]["helmet"]["value"],
        4
    );
    let inputs = castle_telemetry_studio::session::player_inputs(&earlier);
    assert_eq!(inputs.len(), 1);
    let p = &inputs[0]["buttons"]["punch1"];
    assert_eq!(p["before_tick"], true);
    assert_eq!(p["after_tick"], false);
    assert_eq!(p["queried_true"], true);
    assert_eq!(p["queried_false"], true);
    assert!(inputs[0]["buttons"]["start"]["before_tick"].is_null());
}

#[test]
fn slot_history_distinguishes_context_role_gaps_and_last_observation() {
    use castle_telemetry_studio::slots::{Role, Slot};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("slots.cctlog");
    let mut w = Writer::new(Vec::new()).unwrap();
    let mut emit = |v: serde_json::Value| w.frame(1, format!("{v}\n").as_bytes()).unwrap();
    emit(json!({"event":"session","schema":1,"qpc_frequency":30000}));
    for (context, tick, role, uid, hp) in [
        (1, 1, "enemy", 11, 101),
        (1, 1, "player", 17, 150),
        (2, 1, "enemy", 13, 121),
        (1, 2, "enemy", 11, 0),
        (1, 4, "enemy", 12, 250),
        (1, 6, "enemy", 0, 2),
        (1, 7, "enemy", 15, 63),
    ] {
        emit(
            json!({"event":"entity","context":context,"tick":tick,"role":role,"slot":1,"uid":uid,"properties":{"health":{"status":"ok","value":hp}}}),
        );
        if tick == 1 || tick == 4 {
            emit(
                json!({"event":"appearance","context":context,"tick":tick,"uid":uid,"properties":{"kind":{"status":"ok","value":uid}}}),
            );
        }
    }
    // An observation after the handover must not appear in the older snapshot.
    emit(
        json!({"event":"appearance","context":1,"tick":8,"uid":11,"properties":{"kind":{"status":"ok","value":77}}}),
    );
    fs::write(&path, w.finish().unwrap()).unwrap();
    let mut s = Session::open(&path, |_| {}).unwrap();
    let key = Slot {
        context: 1,
        role: Role::Enemy,
        number: 1,
    };
    let gap = s.info.slots.neighbors(key, 3, None);
    assert!(gap.current.is_none());
    assert_eq!(gap.previous.unwrap().uid, 11);
    assert_eq!(gap.next.unwrap().uid, 12);
    let runs = s.info.slots.neighbors(key, 4, Some(12));
    assert_eq!(runs.previous, gap.previous);
    let prior = runs.previous.unwrap();
    assert_eq!((prior.first, prior.last), (1, 2));
    let d = s.slot_sample(key, prior).unwrap();
    assert_eq!(d.tick, 2);
    assert_eq!(d.records[0]["properties"]["health"]["value"], 0);
    assert_eq!(d.records[1]["properties"]["kind"]["value"], 11);
    assert!(s.slot_sample(Slot { context: 2, ..key }, prior).is_err());
    assert!(s.info.slots.neighbors(key, 7, Some(15)).previous.is_none());
    assert_eq!(
        s.info
            .slots
            .neighbors(
                Slot {
                    role: Role::Player,
                    ..key
                },
                1,
                Some(17)
            )
            .current
            .unwrap()
            .uid,
        17
    );
    assert_eq!(
        s.info
            .slots
            .neighbors(Slot { context: 2, ..key }, 1, Some(13))
            .current
            .unwrap()
            .uid,
        13
    );
    assert_eq!(
        s.info.slots.neighbors(key, 1, Some(11)).next.unwrap().first,
        4
    );
}

#[test]
fn large_static_image_and_manifest_span_many_container_frames() {
    use castle_telemetry_studio::{
        assets,
        container::{MAX_FRAME, hex},
    };
    use sha2::{Digest, Sha256};
    // A private ancillary chunk with a correct CRC keeps the tiny demo PNG
    // decodable while exercising a single asset larger than one read.
    let mut image = include_bytes!("../examples/art/player.png").to_vec();
    let mut chunk = (MAX_FRAME as u32).to_be_bytes().to_vec();
    chunk.extend_from_slice(b"teSt");
    chunk.resize(MAX_FRAME + 8, 0);
    chunk.extend_from_slice(&crc32fast::hash(&chunk[4..]).to_be_bytes());
    image.splice(image.len() - 12..image.len() - 12, chunk);
    let hash = hex(&Sha256::digest(&image));
    let mut manifest=serde_json::to_vec(&json!({"version":1,"images":[{"id":"test","offset":0,"length":image.len(),"sha256":hash}]})).unwrap();
    manifest.resize(MAX_FRAME + 13, b' ');
    let mut w = Writer::with_assets(Vec::new()).unwrap();
    w.frame(
        1,
        b"{\"event\":\"session\",\"schema\":1,\"qpc_frequency\":30000}\n",
    )
    .unwrap();
    w.frame(3, &(manifest.len() as u32).to_le_bytes()).unwrap();
    w.stream(3, manifest.as_slice()).unwrap();
    w.stream(3, image.as_slice()).unwrap();
    let mut c = Container::from_source(Box::new(Cursor::new(w.finish().unwrap()))).unwrap();
    assert!(c.read_stream(2, 4, manifest.len()).is_err());
    let bundle = assets::read(&mut c).unwrap().unwrap();
    assert_eq!(bundle.png[&hash], image);
    #[cfg(feature = "gui")]
    image::load_from_memory(&bundle.png[&hash]).unwrap();
}
