use castle_telemetry_studio::{
    attributes::{Index, VANILLA, vanilla_path},
    session::{Session, property},
    slots::{Role, Slot},
};
use serde_json::{Value, json};
use std::path::Path;
fn demo(name: &str) -> Session {
    Session::open(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples")
            .join(name),
        |_| {},
    )
    .unwrap()
}
#[test]
fn cpp_writer_to_rust_random_access_and_slot_comparison() {
    let mut session = demo("synthetic-attributes.cctlog");
    assert_eq!(session.info.ticks.len(), 5);
    assert_eq!(session.info.attributes.partial, 0);
    let names = &session.info.attributes.observed;
    assert!(
        names.contains("mod_message") && names.contains("wander") && names.contains("resists[1]")
    );
    assert!(vanilla_path("resists[1]") && !vanilla_path("resists[1].mod"));
    assert_eq!(
        session.info.attributes.summary()["extra_fields"],
        json!(["mod_message", "mod_wave"])
    );
    for tick in [5, 2, 3, 1, 4, 2] {
        let d = session.detail(tick - 1).unwrap();
        let enemy = d.records.iter().find(|v| v["role"] == "enemy").unwrap();
        assert_eq!(property(enemy, "magic_timer"), Some((14 - tick) as f64));
        assert_eq!(enemy["properties"]["wander"]["value"], tick != 1);
        assert_eq!(property(enemy, "weapon_strength"), Some(-3.));
        assert_eq!(property(enemy, "resists[1]"), Some(42.5));
        assert_eq!(property(enemy, "mod_wave"), (tick == 2).then_some(0.));
        assert_eq!(
            enemy["properties"]["mod_message"]["value"].as_str(),
            (tick == 2).then_some("bonus round")
        );
        assert_eq!(enemy["prey_target"], "P1 #2");
        assert_eq!(
            enemy["ai_role"],
            [
                "Chaser",
                "Chaser",
                "Primary assist",
                "Secondary assist",
                "Strafer"
            ][tick - 1]
        );
        assert_eq!(enemy["weapon_stats_id"], 35);
        assert_eq!(enemy["weapon_draw_frame"], 57);
        assert_eq!(property(enemy, "weapon"), Some(57.));
        assert_eq!(enemy["facing"], "left");
        assert_eq!(enemy["body_frame"], tick + 3);
        let player = d.records.iter().find(|v| v["role"] == "player").unwrap();
        assert_eq!(property(player, "agility"), Some(15.));
        assert!(!player["properties"]["mod_wave"].is_object());
        assert_eq!(d.records.iter().any(|v| v["role"] == "drop"), tick != 5);
        assert!(d.records.iter().any(|v| v["role"] == "animal"));
    }
    let key = Slot {
        role: Role::Enemy,
        context: 1,
        number: 1,
    };
    let old = session
        .info
        .slots
        .neighbors(key, 4, Some(18))
        .previous
        .unwrap();
    assert_eq!((old.uid, old.last), (17, 3));
    let prior = session.slot_sample(key, old).unwrap();
    assert_eq!(prior.records[0]["prey_target"], "P1 #2");
    assert_eq!(prior.records[0]["ai_role"], "Primary assist");
    assert_eq!(property(&prior.records[0], "magic_timer"), Some(11.));
    assert_eq!(prior.records[0]["properties"]["wander"]["value"], true);
    let other = demo("synthetic-slot-demo.cctlog");
    assert!(!other.info.attributes.observed.contains("mod_wave"));
    for k in [
        "wander",
        "wander_timer",
        "magic_timer",
        "weapon_critical",
        "agility",
        "defense",
        "strength",
        "magic",
    ] {
        assert!(VANILLA.contains(k));
    }
}
fn row(t: u64, a: Value) -> Value {
    json!({"event":"entity","tick":t,"context":1,"uid":2,"attrs":a})
}
#[test]
fn partial_scan_never_carries_old_or_future_values() {
    let mut index = Index::default();
    let a = row(
        1,
        json!({"names":[[1,"abc"]],"changes":[[1,1,4,9]],"count":1,"reset":true}),
    );
    let mut b = row(2, json!({"count":0,"reset":true,"flags":8}));
    let mut c = row(3, json!({"count":1,"changes":[[1,1,4,22]],"reset":true}));
    for v in [&a, &b, &c] {
        index.ingest(v).unwrap();
    }
    let mut budget = 1024;
    index.expand(&mut c, &mut budget).unwrap();
    index.expand(&mut b, &mut budget).unwrap();
    assert_eq!(property(&c, "abc"), Some(22.0));
    assert!(b["properties"].get("abc").is_none());
    assert_eq!(b["attribute_flags"], 8);
    assert_eq!(index.partial, 1);
}
#[test]
fn reject_missing_baselines_duplicate_fields_and_malformed_deltas() {
    for a in [
        json!({"count":1,"changes":[[1,1,4,7]]}),
        json!({"count":1,"reset":true,"changes":[[1,1,4,7]]}),
        json!({"count":0,"reset":true,"names":[[1,"a"],[1,"b"]]}),
        json!({"count":0,"reset":true,"names":[[1,"a"]],"changes":[[1]]}),
        json!({"count":1,"reset":true,"names":[[1,"a"]],"changes":[[1,1,8,7]]}),
        json!({"count":4097,"reset":true}),
    ] {
        assert!(Index::default().ingest(&row(1, a)).is_err());
    }
}
