use castle_telemetry_studio::{
    container::Writer,
    session::{Detail, Session, player_inputs},
};
use serde_json::{Value, json};
use std::{fs::File, path::Path};

fn selected(rows: &[Value], kind: &str) -> Vec<Value> {
    let mut v: Vec<_> = rows
        .iter()
        .filter(|r| r["event"] == kind)
        .cloned()
        .collect();
    for r in &mut v {
        if let Some(map) = r.as_object_mut() {
            for k in ["seq", "qpc", "tick", "selection_baseline"] {
                map.remove(k);
            }
        }
    }
    v.sort_by_key(|r| r.to_string());
    v
}
fn same(a: &Detail, b: &Detail) {
    assert_eq!((a.context, a.tick), (b.context, b.tick));
    assert_eq!(a.state, b.state);
    assert_eq!(a.state_phase, b.state_phase);
    assert_eq!(player_inputs(a), player_inputs(b));
    assert_eq!(a.rng.len(), b.rng.len());
    for (x, y) in a.rng.iter().zip(&b.rng) {
        let (mut x, mut y) = (x.clone(), y.clone());
        x.as_object_mut().unwrap().remove("seq");
        y.as_object_mut().unwrap().remove("seq");
        assert_eq!(x, y);
    }
    for field in [
        "entity",
        "appearance",
        "input_mapping",
        "display_tree",
        "attribute_writes",
        "call_enter",
        "call_exit",
        "camera_state",
        "tick_end",
    ] {
        assert!(
            selected(&a.records, field) == selected(&b.records, field),
            "different {field} at {}",
            a.tick
        );
    }
}

#[test]
fn one_tick_inherits_only_the_active_cells_and_names() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("source.cctlog");
    let save = folder.path().join("one.cctlog");
    let events = [
        json!({"event":"session","schema":1,"qpc_frequency":1000}),
        json!({"event":"appearance","context":8,"tick":3,"uid":27,"role":"enemy","properties":{"name":{"status":"ok","value":"green"}}}),
        json!({"event":"entity","context":8,"tick":3,"uid":27,"role":"enemy","slot":1,"properties":{},"attrs":{"reset":true,"count":3,"names":[[1,"mod"],[2,"old"],[3,"health"]],"changes":[[1,1,8,2,"test",1],[2,1,4,2],[3,1,4,50]]}}),
        json!({"event":"tick_end","context":8,"tick":3,"qpc":200,"scene":"start"}),
        json!({"event":"entity","context":8,"tick":7,"uid":27,"role":"enemy","slot":1,"properties":{},"attrs":{"count":2,"changes":[[2],[3,1,4,23]]}}),
        json!({"event":"attribute_writes","context":8,"tick":7,"changes":[[1,209,27,"health",[4,50],[4,23]]]}),
        json!({"event":"tick_end","context":8,"tick":7,"qpc":210,"scene":"next","writes":1}),
        json!({"event":"tick_end","context":9,"tick":7,"qpc":212,"scene":"foreign"}),
        json!({"event":"stopped"}),
    ];
    let mut w = Writer::new(File::create(&path).unwrap()).unwrap();
    for e in events {
        w.frame(1, format!("{e}\n").as_bytes()).unwrap();
    }
    w.finish().unwrap();
    let mut src = Session::open(&path, |_| {}).unwrap();
    assert!(src.export_selection(8, 7, 3, &save, |_| {}).is_err());
    assert!(src.export_selection(8, 4, 7, &save, |_| {}).is_err());
    assert!(!save.exists());
    src.export_selection(8, 7, 7, &save, |_| {}).unwrap();
    assert!(src.export_selection(8, 7, 7, &save, |_| {}).is_err());
    let mut dst = Session::open(&save, |_| {}).unwrap();
    assert!(dst.info.closed);
    assert_eq!(dst.info.ticks.len(), 1);
    assert_eq!(dst.info.contexts, vec![8]);
    assert!(!dst.info.attributes.observed.contains("old"));
    same(&src.detail(1).unwrap(), &dst.detail(0).unwrap());
}

#[test]
#[ignore = "Set CT_UI_SESSION to 201231 with embedded art"]
fn cut_real_recording() {
    let dir = tempfile::tempdir().unwrap();
    let mut src = Session::open(
        Path::new(&std::env::var_os("CT_UI_SESSION").unwrap()),
        |_| {},
    )
    .unwrap();
    for (first, last) in [
        (1638, 1638),
        (1879, 1910),
        (2491, 2496),
        (4188, 4203),
        (5198, 5202),
        (1718, 1729),
    ] {
        let path = dir.path().join(format!("selected-{first}.cctlog"));
        let bytes = src
            .export_selection(10, first, last, &path, |_| {})
            .unwrap();
        let mut clip = Session::open(&path, |_| {}).unwrap();
        assert_eq!(clip.info.contexts, vec![10]);
        assert!(clip.info.rng_clean, "{:?}", clip.info.warnings);
        assert!(clip.info.assets.is_some());
        assert_eq!(clip.info.ticks.len() as u64, last - first + 1);
        for i in 0..clip.info.ticks.len() {
            let tick = first + i as u64;
            let j = src
                .info
                .ticks
                .binary_search_by_key(&(10, tick), |t| (t.context, t.tick))
                .unwrap();
            same(&src.detail(j).unwrap(), &clip.detail(i).unwrap());
        }
        let hits = |s: &Session| {
            s.info
                .analysis
                .report(10, first, last)
                .players
                .iter()
                .map(|p| (p.critical.crits, p.critical.rolls))
                .collect::<Vec<_>>()
        };
        assert_eq!(hits(&src), hits(&clip));
        println!(
            "{first}–{last}  {} ticks · {bytes} bytes · clean RNG",
            clip.info.ticks.len()
        );
        let twice = dir.path().join(format!("again-{first}.cctlog"));
        clip.export_selection(10, last, last, &twice, |_| {})
            .unwrap();
        let mut recut = Session::open(&twice, |_| {}).unwrap();
        same(
            &clip.detail((last - first) as usize).unwrap(),
            &recut.detail(0).unwrap(),
        );
        std::fs::remove_file(twice).unwrap();
        std::fs::remove_file(path).unwrap();
    }
}
