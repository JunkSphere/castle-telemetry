//! Optional end-to-end assertions over the rebuilt Troll Mod test run.
//! No user recording or PAKs are distributed with the tests.
use castle_telemetry_studio::session::{Session, property};
use std::path::PathBuf;
#[test]
#[ignore = "Needs the rebuilt 130916 recording in CT_TROLL_REPLAY"]
fn modded_playback() {
    let path = PathBuf::from(std::env::var_os("CT_TROLL_REPLAY").unwrap());
    let mut session = Session::open(&path, |_| {}).unwrap();
    let info = session.info.clone();
    assert!(info.warnings.is_empty(), "{:?}", info.warnings);
    let art = &info.assets.as_ref().unwrap().manifest;
    let mut donut = std::collections::BTreeSet::new();
    let mut angles = Vec::new();
    for (uid, ticks) in [(292, 1317..=1334), (422, 2500..=2504)] {
        for tick in ticks {
            let i = info
                .ticks
                .binary_search_by_key(&(10, tick), |t| (t.context, t.tick))
                .unwrap();
            let detail = session.detail(i).unwrap();
            let v = detail
                .records
                .iter()
                .find(|v| v["event"] == "entity" && v["uid"] == uid)
                .unwrap();
            let rule = art
                .sprite_with_record(v["role"].as_str().unwrap(), info.ticks[i].scene(), v, v)
                .unwrap();
            let f = &art.animations[rule.animation.unwrap()];
            if uid == 292 {
                assert!(f.select(v, 0).is_none() || !f.select(v, 0).unwrap().estimated);
                donut.insert(v["frame"].as_u64());
            } else {
                let pose = f.select(v, 0).unwrap();
                let rot = pose.pose.rotation.as_ref().unwrap();
                assert!(rot.reflected);
                angles.push(property(v, &rot.property).unwrap());
            }
        }
    }
    println!(
        "{} distinct shot tiles and angles {:?}",
        donut.len(),
        angles
    );
    assert!(!donut.is_empty() && angles.windows(2).any(|v| v[0] != v[1]));
    assert!(!info.effect_samples.contains_key("explosion"));
    for tick in [11027, 11028, 11035, 11039] {
        let i = info
            .ticks
            .binary_search_by_key(&(10, tick), |t| (t.context, t.tick))
            .unwrap();
        let d = session.detail(i).unwrap();
        let v = d
            .records
            .iter()
            .find(|v| v["event"] == "entity" && v["uid"] == 3141)
            .unwrap();
        let look = d
            .records
            .iter()
            .find(|v| v["event"] == "appearance" && v["uid"] == 3141)
            .unwrap();
        let s = art
            .sprite_with_record("player", "v_level41", look, v)
            .unwrap();
        let p = art.animations[s.animation.unwrap()].select(v, 0).unwrap();
        let step = v["body_frame"].as_u64().unwrap() as u16;
        if (34..=38).contains(&step) {
            assert!(p.pose.left_buttons.contains_key(&step));
            assert_eq!(p.pose.left_buttons[&step].uv, p.tile.uv);
        }
    }
    let scorpions: Vec<_> = art
        .sprites
        .iter()
        .filter(|s| s.image.contains("escorp"))
        .collect();
    assert_eq!(scorpions.len(), 3);
    assert!(scorpions.iter().all(|s| s.animation.is_some()));
    let corn = art
        .sprites
        .iter()
        .find(|s| s.properties.get("@uid").and_then(|v| v.as_u64()) == Some(3771))
        .unwrap();
    let anim = &art.animations[corn.animation.unwrap()];
    assert!(corn.image.contains("ecorn") && anim.poses.len() >= 7);
    println!(
        "{} corn poses, {} recorded RNG draws",
        anim.poses.len(),
        info.verified_draws
    );
}
