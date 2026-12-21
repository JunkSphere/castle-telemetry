use super::*;
use crate::assets::Manifest;
use serde_json::json;
fn feed(index: &mut Index, e: Value) {
    index.observe(&serde_json::to_vec(&e).unwrap());
}
fn ok(x: impl Into<Value>) -> Value {
    json!({"status":"ok","value":x.into()})
}
fn active(role: &str, uid: u64, tick: u64) -> Value {
    json!({"event":"entity","context":4,"uid":uid,"tick":tick,"slot":2,"role":role,"properties":{"active":ok(true)}})
}
fn look(uid: u64, weapon: u16, beefy: bool) -> Value {
    json!({"event":"appearance","context":4,"uid":uid,"properties":{"helmet":ok(2),"emblem":ok(2),"shield":ok(2),"weapon":ok(weapon),"beefy":ok(beefy)}})
}
#[test]
fn observed_outfits_change_on_weapon_swap_but_beefy_shares_art() {
    let mut index = Index::default();
    for (tick, weapon, big) in [
        (1, 0, false),
        (2, 6, false),
        (3, 22, false),
        (4, 22, true),
        (5, 64, true),
    ] {
        feed(&mut index, active("player", 8, tick));
        feed(&mut index, look(8, weapon, big));
        index.tick(4, tick, None);
    }
    let mut m = Manifest::default();
    for h in index.humans.keys() {
        let template = Sprite {
            animation: None,
            image: format!("{}-{}", h.outfit.weapon, h.outfit.beefy),
            role: String::new(),
            scene: String::new(),
            properties: BTreeMap::new(),
            size: [30., 30.],
            pivot: [0.5, 1.],
        };
        m.sprites.push(h.rule(&template, false));
    }
    assert_eq!(m.sprites.len(), 4);
    for (weapon, big, expected) in [
        (0, false, "0-false"),
        (6, false, "6-false"),
        (22, false, "22-false"),
        (22, true, "0-true"),
        (64, true, "0-true"),
    ] {
        assert_eq!(
            m.sprite("player", "", &look(8, weapon, big)).unwrap().image,
            expected
        );
    }
    assert!(m.sprite("player", "", &look(8, 12, false)).is_none());
    assert!(m.sprite("ally", "", &look(8, 6, false)).is_none());
}
#[test]
fn ally_uses_prior_appearance_of_that_uid_only() {
    let mut index = Index::default();
    feed(&mut index, look(33, 11, false));
    let mut inactive = active("ally", 33, 6);
    inactive["properties"]["active"] = ok(false);
    feed(&mut index, inactive);
    index.tick(4, 6, None);
    assert!(!index.needed());
    feed(&mut index, active("ally", 33, 7));
    index.tick(4, 7, None);
    feed(&mut index, active("ally", 99, 8));
    index.tick(4, 8, None);
    assert_eq!(index.humans.len(), 1);
    let (key, count) = index.humans.first_key_value().unwrap();
    assert_eq!(key.role, "ally");
    assert_eq!(key.outfit.weapon, 11);
    assert_eq!(*count, 1);
}
#[test]
fn old_pool_calls_match_the_return_uid_in_the_right_context() {
    let mut idx = Index::default();
    feed(
        &mut idx,
        json!({"event":"call_enter","context":4,"call_id":5,"name":"f_NewEnemy","args":[ok("e_troll")]}),
    );
    feed(
        &mut idx,
        json!({"event":"call_exit","context":3,"call_id":5,"return":{"status":"ok","uid":99}}),
    );
    feed(
        &mut idx,
        json!({"event":"call_exit","context":4,"call_id":5,"return":{"status":"ok","uid":42}}),
    );
    feed(&mut idx, active("enemy", 42, 3));
    feed(&mut idx, look(42, 1, false));
    idx.tick(4, 3, None);
    assert_eq!(idx.external["etroll"], BTreeSet::from([(4, 42)]));
    assert!(idx.humans.is_empty());
    assert!(external_name("e_../main").is_none());
    assert!(external_name("e_foo\\bar").is_none());
    assert_eq!(external_name("e_scorpion").as_deref(), Some("escorp"));
}
#[test]
fn direct_instance_name_and_explicit_family_cover_untraced_calls() {
    let mut idx = Index::default();
    for (uid, name, family) in [
        (1, "e_barboss2", ""),
        (2, "e_human15", "e_human"),
        (3, "e_troll7", "e_troll"),
    ] {
        feed(&mut idx, active("enemy", uid, 9));
        let mut a = look(uid, 1, false);
        a["properties"]["instance_name"] = ok(name);
        a["properties"]["spawn_family"] = ok(family);
        feed(&mut idx, a);
    }
    idx.tick(4, 9, None);
    assert_eq!(idx.external["ebarboss2"], BTreeSet::from([(4, 1)]));
    assert_eq!(idx.external["etroll"], BTreeSet::from([(4, 3)]));
    assert_eq!(idx.humans.len(), 1);
}
#[test]
fn inactive_frost_poses_are_scoped_to_the_boss_and_new_artwork() {
    let sample = |scene, name: &str, legacy| {
        let mut index = Index::default();
        index.legacy_frost_poses = legacy;
        let mut e = active("enemy", 2, 1);
        e["properties"]["active"] = ok(false);
        e["properties"]["health"] = ok(2);
        e["display_visible"] = true.into();
        e["frame"] = 2.into();
        e["frames"] = 8.into();
        e["child_frame"] = 74.into();
        e["child_frames"] = 130.into();
        feed(&mut index, e);
        feed(&mut index, json!({"event":"appearance","context":4,"uid":2,
            "properties":{"instance_name":ok(name)}}));
        index.tick(4, 1, Some(scene));
        index.needs_frost_poses
    };
    assert!(sample("level83", "e_boss", false));
    assert!(!sample("level83", "e_boss", true));
    assert!(!sample("level83", "e_other", false));
    assert!(!sample("level82", "e_boss", false));
}

#[test]
fn frost_king_requires_an_exact_level_and_actor_with_no_named_replacement() {
    let scene = "soulflylevel30";
    let level = "ae426275b1f8a51b25f3a63d28529e0946dc215b2ed657c49994c7bd163f9c6a";
    let resolve = |hash: &str, conflict: Option<&str>| {
        let mut idx = Index::default();
        idx.sources.entry("eboss".into()).or_default().unavailable = true;
        if let Some(name) = conflict {
            idx.sources.entry(name.into()).or_default().hashes.insert("a".repeat(64));
        }
        for (uid, total) in [(11, 7), (12, 7), (13, 6)] {
            feed(&mut idx, json!({"event":"appearance", "context":4, "uid":uid,
                "properties":{"instance_name":ok("e_boss")}}));
            let mut e = active("enemy", uid, uid);
            e["frame"] = 4.into();
            e["frames"] = total.into();
            feed(&mut idx, e);
            idx.tick(4, uid, Some(scene));
        }
        let mut owner = Target::default();
        owner.hashes.insert(hash.to_owned());
        idx.complete(&BTreeMap::from([(scene.to_owned(), owner)]));
        idx
    };
    for digest in [
        level,
        "82b76c9b4eb975dd644b29d60742ff94f70586db01d789cd5b7cd7775253f602",
        "72c2c08eb14d953d5ad4ab4644788c9f3576fc419e1acdbc43f3733863d1d3ad",
    ] {
        let idx = resolve(digest, None);
        assert_eq!(idx.external["efrost2"], BTreeSet::from([(4, 11), (4, 12)]));
        assert_eq!(idx.external["eboss"], BTreeSet::from([(4, 13)]));
        assert!(idx.sources["efrost2"].alias_only);
        let other = Library::from_pack(BTreeMap::from([("efrost2".into(), b"other".to_vec())]));
        assert!(other.read("efrost2", &idx.sources["efrost2"], false).is_err());
    }
    for idx in [resolve("unverified", None), resolve(level, Some("eboss")), resolve(level, Some("efrost2"))] {
        assert!(!idx.external.contains_key("efrost2"));
        assert_eq!(idx.external["eboss"].len(), 3);
    }
}

#[test]
fn bossr_011_013_014_016_017_018_020_021_022_use_each_levels_own_movie() {
    let mut idx = Index::default();
    let mut scenes = BTreeMap::new();
    idx.sources.entry("eboss".into()).or_default().unavailable = true;
    idx.preview_differences.extend(["main".to_owned(), "map".to_owned()]);
    for (i, (scene, name, total, pak, owner)) in [
        ("level64", "e_warmach", 7, "lewarmach", "a5d98ae44e227ac9fd5a6d61d531f8320f13ae670fa1bb3c6c755c75cd82f5b1"),
        ("level65", "e_barboss", 24, "lebarboss", "06f46aa10617bc66388560a4a85181db80be9a1cc8c7f6930ebaf7a43ba3718a"),
        ("level71", "e_batboss", 10, "lebatboss", "c03892fb6487e63deb15fe47f46953a08b89a4baa5e48ce3587a351fed7e3927"),
        ("level71", "e_poop8", 10, "lebatboss", "c03892fb6487e63deb15fe47f46953a08b89a4baa5e48ce3587a351fed7e3927"),
        ("level74", "e_boss", 15, "lecyclops", "7a7d807f99c1786d2b92797347f996586e3c7be971de1fa93bc7fa67e2de8a79"),
        ("level81", "e_cornboss", 14, "lecorn", "9001ca6207c87c47681a55ec548f5833c73362699e9a53a2863c0b00cc2e5a44"),
        ("level82", "e_medusa", 6, "lemedusa", "06411824f38b49e3d70a6e5773072ae5c6a26d61706b08872a873a86bca43f4c"),
        ("level83", "e_boss", 8, "lefrost", "8d461d3c67a0b8192017c9bb744c11695c8603f9fc1914dc11e4c2196a425887"),
        ("level85", "e_boss", 6, "lepainter", "9cbd9d12f9327046d146741ecda33e4263313efe41dffe498304e48743ac0d47"),
        ("level86", "e_boss", 17, "leundead", "51d0545f236d906c3ff22e3fc262c890712d0bd90b9a2c18cbe1cbcee953e014"),
        ("level88", "e_boss", 25, "lewizard", "34ac3c14b330cd37835d01f60b29c923af4d0d1cfa9f7eee706e8e0fb3915a30"),
    ].into_iter().enumerate() {
        let uid = i as u64 + 1;
        let mut level = Target::default();
        level.hashes.insert(owner.into());
        scenes.insert(scene.to_owned(), level);
        feed(&mut idx, json!({"event":"appearance","context":4,"uid":uid,
            "properties":{"instance_name":ok(name)}}));
        let mut e = active("enemy", uid, uid);
        e["frame"] = 2.into();
        e["frames"] = total.into();
        feed(&mut idx, e);
        idx.tick(4, uid, Some(scene));
        assert_eq!(idx.aliases[&(4, uid)].pak, pak);
    }
    for name in ["ecornboss", "epoop", "epoop8"] {
        idx.sources.entry(name.to_owned()).or_default().unavailable = true;
    }
    idx.complete(&scenes);
    assert!(idx.needs_actor_movies);
    assert_eq!(idx.external.len(), 10);
    assert_eq!(idx.external["lebatboss"].len(), 2);
    assert!(idx.external.keys().all(|stem| idx.sources[stem].alias_only));
    for name in ["eboss", "ecornboss", "epoop", "epoop8"] {
        assert!(!idx.sources.contains_key(name));
    }
}

#[test]
fn bossr_021_preserves_replacements_and_legacy_recipe_selection() {
    let resolve = |legacy, preview: &str, probe: &str| {
        let mut idx = Index::default();
        idx.legacy_actor_movies = legacy;
        idx.preview_differences.insert(preview.into());
        idx.sources.entry("ewarmach".into()).or_default().hashes.insert(probe.into());
        let mut level = Target::default();
        level.hashes.insert(
            "a5d98ae44e227ac9fd5a6d61d531f8320f13ae670fa1bb3c6c755c75cd82f5b1".into(),
        );
        feed(&mut idx, json!({"event":"appearance","context":4,"uid":51,
            "properties":{"instance_name":ok("e_warmach")}}));
        let mut e = active("enemy", 51, 6);
        e["frame"] = 5.into();
        e["frames"] = 7.into();
        feed(&mut idx, e);
        idx.tick(4, 6, Some("level64"));
        idx.complete(&BTreeMap::from([("level64".into(), level)]));
        idx
    };
    let vanilla = "45f67be3efd94752e3b474d5d672e534c29b90e07fa5574ca8960082cdca3ca4";
    let exact = resolve(false, "main", vanilla);
    assert!(exact.needs_actor_movies && exact.external.contains_key("lewarmach"));
    assert!(exact.sources["ewarmach"].hashes.contains(vanilla));
    assert!(exact.sources["lewarmach"].hashes.contains(
        "e212ab4f854281e4876eefc34ac92062e283352ae09c4ff14c27745e13423690"
    ));
    for idx in [resolve(true, "", vanilla), resolve(false, "level64", vanilla),
                resolve(false, "lewarmach", vanilla), resolve(false, "", "replacement")] {
        assert!(idx.external.contains_key("ewarmach"));
        assert!(!idx.needs_actor_movies && !idx.sources.contains_key("lewarmach"));
    }
}

#[test]
fn bossr_019_requires_the_fish_pool_and_named_body_timeline() {
    let mut idx = Index::default();
    for (uid, pool, body) in [(1, "le_fish", 8), (2, "le_fish", 7), (3, "", 8)] {
        feed(&mut idx, json!({"event":"appearance","context":4,"uid":uid,
            "properties":{"instance_name":ok("le_fish"),"spawn_family":ok(pool)}}));
        let mut e = active("enemy", uid, uid);
        e["frame"] = 3.into();
        e["frames"] = 13.into();
        e["body_frame"] = 2.into();
        e["body_frames"] = body.into();
        feed(&mut idx, e);
        idx.tick(4, uid, Some("level70"));
    }
    let mut level = Target::default();
    level.hashes.insert(
        "fe98e82ac417a550ea0efd1859a3a315a189f9b49e9821ecc87a58244a537040".into(),
    );
    idx.complete(&BTreeMap::from([("level70".into(), level)]));
    assert_eq!(idx.external["lefish"], BTreeSet::from([(4, 1)]));
    assert_eq!(idx.unknown, BTreeSet::from([(4, 2), (4, 3)]));
}

#[test]
fn issues_011_014_016_017_only_recorded_unambiguous_alternates_enter_the_search() {
    let mut idx = Index::default();
    for stem in ["main", "ecorn", "efrost2", "eundead", "eboss", "ephase", "enamed"] {
        idx.sources.entry(stem.to_owned()).or_default().hashes.insert("a".repeat(64));
    }
    idx.sources.get_mut("eboss").unwrap().ambiguous = true;
    idx.sources.get_mut("ephase").unwrap().substitute = true;
    idx.external.entry("enamed".into()).or_default().insert((4, 71));
    assert_eq!(idx.additional_movies().count(), 0);
    let mut actor = active("enemy", 71, 1);
    actor["frame"] = 2.into();
    actor["frames"] = 14.into();
    feed(&mut idx, actor);
    assert_eq!(idx.additional_movies().collect::<Vec<_>>(), ["ecorn", "efrost2", "eundead"]);
    idx.sources.get_mut("ecorn").unwrap().hashes.insert("b".repeat(64));
    assert_eq!(idx.additional_movies().collect::<Vec<_>>(), ["efrost2", "eundead"]);
}

#[test]
fn a_similar_scene_and_health_cannot_trigger_legacy_match() {
    let mut idx = Index::default();
    feed(
        &mut idx,
        json!({"event":"identity","uid":800,"context":4,"tick":2,"source":"f_InsertEnemy_return"}),
    );
    let mut e = active("enemy", 800, 2);
    e["properties"]["x"] = ok(4500);
    e["properties"]["y"] = ok(-500);
    e["properties"]["health"] = ok(5500);
    feed(&mut idx, e);
    feed(
        &mut idx,
        json!({"event":"appearance","uid":800,"context":4,"properties":{}}),
    );
    idx.tick(4, 2, Some("soulflylevel5"));
    idx.complete(&BTreeMap::new());
    assert!(idx.external.is_empty());
    assert!(idx.unknown.contains(&(4, 800)));
}
#[test]
fn special_rule_is_local_to_one_life_and_context() {
    let m = Manifest {
        sprites: vec![Sprite {
            animation: None,
            role: "enemy".into(),
            scene: String::new(),
            image: "test".into(),
            properties: BTreeMap::from([
                ("@context".to_owned(), 4.into()),
                ("@uid".to_owned(), 8.into()),
            ]),
            size: [30., 30.],
            pivot: [0.5, 1.],
        }],
        ..Default::default()
    };
    let mut a = look(8, 1, false);
    assert!(m.sprite("enemy", "", &a).is_some());
    a["context"] = json!(7);
    assert!(m.sprite("enemy", "", &a).is_none());
    assert!(m.sprite("enemy", "", &look(9, 1, false)).is_none());
}

#[test]
fn world_selectors_are_deduplicated_and_type_specific() {
    let mut idx = Index::default();
    for (role, key, id) in [
        ("animal", "animal_type", 5),
        ("drop", "item_type", 9),
        ("drop", "item_type", 9),
        ("drop", "item_type", 8),
    ] {
        let mut v = active(role, 11, 1);
        v["properties"][key] = ok(id);
        v["properties"]["gem_type"] = ok(3);
        feed(&mut idx, v);
    }
    assert_eq!(idx.animals, BTreeSet::from([5]));
    assert_eq!(idx.items, BTreeSet::from([(9, 3), (8, 0)]));
    assert!(idx.needed());
    assert!(idx.humans.is_empty());
}
#[test]
#[ignore = "Needs the vanilla data directory in CT_GAME_DATA"]
fn vanilla_animals_and_drops() {
    let mut idx = Index::default();
    for n in 1..=29 {
        idx.animals.insert(n);
    }
    for n in [
        1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 12, 13, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29,
    ] {
        idx.items.insert((n, 0));
    }
    for n in 1..=12 {
        idx.items.insert((9, n));
    }
    for n in 1..=3 {
        idx.items.insert((15, n));
    }
    for n in [2, 31, 35, 57] {
        idx.items.insert((14, n));
    }
    let folder = std::path::PathBuf::from(std::env::var_os("CT_GAME_DATA").unwrap());
    let library = Library::open(&folder, &BTreeMap::new()).unwrap();
    let mut b = Builder::default();
    idx.add(&mut b, &library, false, &mut |_| {});
    println!("{:?} {:?}", b.report.details, b.report.skipped);
    let count = |role: &str| b.manifest.sprites.iter().filter(|r| r.role == role).count();
    let failed: Vec<_> = idx
        .items
        .iter()
        .filter(|(kind, sub)| {
            let mut v = active("drop", 1, 1);
            for (key, n) in [
                ("item_type", *kind),
                ("weapon_type", *sub),
                ("gem_type", *sub),
            ] {
                v["properties"][key] = ok(n);
            }
            b.manifest.sprite("drop", "", &v).is_none()
        })
        .collect();
    println!("Unresolved {failed:?}");
    assert_eq!(count("animal"), 29);
    assert!(failed.is_empty());
}

#[test]
fn disappeared_actor_is_never_extended_into_the_next_slot_occupant() {
    let mut idx = Index::default();
    let mut first = active("enemy", 20, 8);
    first["frame"] = 4.into();
    first["frames"] = 257.into();
    first["body_frame"] = 6.into();
    first["body_frames"] = 16.into();
    let mut ap = look(20, 3, false);
    ap["properties"]["instance_name"] = ok("e_human");
    feed(&mut idx, ap);
    feed(&mut idx, first);
    idx.tick(4, 8, Some("level"));
    idx.tick(4, 9, Some("level"));
    let mut next = active("enemy", 21, 10);
    next["frame"] = 3.into();
    next["frames"] = 257.into();
    next["body_frame"] = 1.into();
    next["body_frames"] = 13.into();
    feed(&mut idx, next);
    let mut ap = look(21, 2, false);
    ap["properties"]["instance_name"] = ok("e_human");
    feed(&mut idx, ap);
    idx.tick(4, 10, Some("level"));
    assert_eq!(idx.humans.len(), 2);
    assert_eq!(idx.motion.samples, 2);
}
#[test]
#[ignore = "Set CT_MOTION_DATA to a matching data folder with player.pak and ebeetle.pak"]
fn local_animation_frames() {
    let mut idx = Index::default();
    feed(&mut idx, look(1, 6, false));
    feed(
        &mut idx,
        json!({"event":"appearance","context":4,"tick":1,"uid":2,"properties":{"spawn_family":ok("e_beetle")}}),
    );
    for (tick, body, child) in [(1, 1, 11), (2, 3, 7), (3, 3, 7), (4, 5, 12)] {
        let mut hero = active("player", 1, tick);
        hero["frame"] = 5.into();
        hero["frames"] = 257.into();
        hero["body_frame"] = body.into();
        hero["body_frames"] = 12.into();
        let mut enemy = active("enemy", 2, tick);
        enemy["frame"] = 3.into();
        enemy["frames"] = 25.into();
        enemy["child_frame"] = child.into();
        enemy["child_frames"] = 24.into();
        feed(&mut idx, hero);
        feed(&mut idx, enemy);
        idx.tick(4, tick, Some("battle"));
    }
    let folder = std::path::PathBuf::from(std::env::var_os("CT_MOTION_DATA").unwrap());
    let library = Library::open(&folder, &BTreeMap::new()).unwrap();
    let mut b = Builder::default();
    b.manifest.version = 1;
    idx.add(&mut b, &library, false, &mut |_| {});
    // Simulate the image prefixes introduced by combining a static bundle.
    for image in &mut b.manifest.images {
        image.id = format!("0:{}", image.id);
    }
    for sprite in &mut b.manifest.sprites {
        sprite.image = format!("0:{}", sprite.image);
    }
    idx.animate(&mut b, &library, false, &mut |_| {}).unwrap();
    let m = &b.manifest;
    m.validate().unwrap();
    assert_eq!(m.animations.len(), 2);
    let rule = m.sprite("player", "battle", &look(1, 6, false)).unwrap();
    let a = &m.animations[rule.animation.unwrap()];
    let pose = &a.poses[&5];
    assert_eq!(pose.label, "dash");
    assert_eq!(pose.tiles.len(), 3);
    assert_ne!(pose.tiles[&1].uv, pose.tiles[&5].uv);
    let e = m.sprite("enemy", "battle", &active("enemy", 2, 1)).unwrap();
    let clip = &m.animations[e.animation.unwrap()];
    assert_eq!(clip.poses[&3].tiles.len(), 3);
    let v = json!({"frame":3,"frames":25,"child_frame":11,"child_frames":24});
    let sample = clip.select(&v, 0).unwrap();
    assert_eq!(sample.index, 11);
    assert!(!sample.estimated);
    assert_eq!(sample.pose.label, "walk");
}

#[test]
fn shots_are_distinct_from_pickups_and_use_both_playheads() {
    let mut idx = Index::default();
    for f in [1, 1, 3, 6, 0] {
        let mut v = active("projectile", 44, 1);
        v["frame"] = 45.into();
        v["frames"] = 227.into();
        v["body_frame"] = f.into();
        v["body_frames"] = 5.into();
        v["properties"]["item_type"] = ok("arrow");
        feed(&mut idx, v);
    }
    assert!(idx.needed());
    assert_eq!(
        idx.shots,
        BTreeSet::from([[45, 227, 1, 5], [45, 227, 3, 5]])
    );
    assert!(idx.items.is_empty() && idx.active.is_empty());
}
#[test]
#[ignore = "Needs the supplied vanilla game data in CT_GAME_DATA"]
fn vanilla_projectile_poses() {
    let folder = std::path::PathBuf::from(std::env::var_os("CT_GAME_DATA").unwrap());
    let data = Library::open(&folder, &BTreeMap::new()).unwrap();
    let mut idx = Index::default();
    let (bytes, _) = idx.read(&data, "fx", false).unwrap();
    let m = Movie::for_actors(&bytes).unwrap();
    let mut samples = vec![];
    for (label, n) in [
        ("arrow", 1),
        ("bone_arrow", 2),
        ("troll_arrow", 4),
        ("general_projectile", 1),
        ("general_projectile", 25),
        ("dagger", 3),
        ("boomerang", 2),
        ("blazingarrow", 4),
        ("cannonball", 1),
        ("alienbullet", 1),
        ("hatty_tears", 1),
    ] {
        let root = m.pose(label).unwrap();
        let body = m.placed(0, root, "body").unwrap();
        let mut sample = active("projectile", 3, 1);
        sample["frame"] = (root + 1).into();
        sample["frames"] = m.count(0).into();
        sample["body_frame"] = n.into();
        sample["body_frames"] = m.count(body).into();
        sample["properties"]["item_type"] = ok("unrelated_old_name");
        feed(&mut idx, sample.clone());
        samples.push((label, sample));
    }
    let mut b = Builder::default();
    idx.add(&mut b, &data, false, &mut |_| {});
    println!("{:?}, {:?}", b.report.details, b.report.skipped);
    for (name, mut sample) in samples {
        assert!(
            b.manifest.sprite("projectile", "", &sample).is_some(),
            "{name}"
        );
        sample["body_frames"] = 999.into();
        assert!(b.manifest.sprite("projectile", "", &sample).is_none());
    }
}

#[test]
#[ignore = "Needs matching vanilla player.pak in CT_GAME_DATA"]
fn vanilla_nested_shield_and_walk() {
    let folder = std::path::PathBuf::from(std::env::var_os("CT_GAME_DATA").unwrap());
    let library = Library::open(&folder, &BTreeMap::new()).unwrap();
    let mut idx = Index::default();
    let (data, _) = idx.read(&library, "player", false).unwrap();
    let m = Movie::for_actors(&data).unwrap();
    let shield = m.pose("blocking").unwrap();
    let block = m.placed(0, shield, "body").unwrap();
    let flash = m.placed(block, 1, "laser").unwrap();
    assert!(m.initial_stop(flash) && m.frame(flash, 0).unwrap().is_empty());
    let walk = m.pose("walkthru").unwrap();
    let mut records = vec![];
    feed(&mut idx, look(1, 6, false));
    for (i, (root, body, inner, laser)) in [
        (shield, 2, 0, 0),
        (shield, 2, 2, 1),
        (shield, 2, 2, 2),
        (walk, 1, 0, 0),
        (walk, 1, 0, 0),
        (walk, 1, 0, 0),
        (walk, 1, 6, 0),
        (walk, 1, 9, 0),
    ]
    .into_iter()
    .enumerate()
    {
        let tick = i as u64 + 1;
        let mut v = active("player", 1, tick);
        v["frame"] = (root + 1).into();
        v["frames"] = m.count(0).into();
        v["body_frame"] = body.into();
        v["body_frames"] = m.count(m.placed(0, root, "body").unwrap()).into();
        if inner > 0 {
            v["inner_frame"] = inner.into();
            v["inner_frames"] = (if root == shield { 22 } else { 12 }).into();
        }
        if laser > 0 {
            v["laser_frame"] = laser.into();
            v["laser_frames"] = 5.into();
        }
        feed(&mut idx, v.clone());
        idx.tick(4, tick, Some("test"));
        records.push(v);
    }
    let mut b = Builder::default();
    b.manifest.version = 1;
    idx.add(&mut b, &library, false, &mut |_| {});
    idx.animate(&mut b, &library, false, &mut |_| {}).unwrap();
    let manifest: Manifest =
        serde_json::from_slice(&serde_json::to_vec(&b.manifest).unwrap()).unwrap();
    manifest.validate().unwrap();
    let rule = manifest.sprite("player", "", &look(1, 6, false)).unwrap();
    let a = &manifest.animations[rule.animation.unwrap()];
    let select = |i: usize, age| a.select(&records[i], age).unwrap();
    let base = select(0, 0);
    assert_eq!(
        base.tile.uv,
        select(1, 0).tile.uv,
        "walk alone must not trigger laser"
    );
    assert_ne!(
        base.tile.uv,
        select(2, 0).tile.uv,
        "explicit trigger remains visible"
    );
    for record in &records[3..=5] {
        let tile = |age| a.select(record, age).map(|x| x.tile.uv);
        assert_eq!(tile(1), tile(9));
    }
    assert!(!select(6, 90).estimated);
    assert_eq!(select(6, 90).tile.uv, select(6, 0).tile.uv);
    assert_ne!(select(6, 90).tile.uv, select(7, 90).tile.uv);
}

#[test]
fn flags_follow_actor_changes_and_resets_even_with_string_attributes() {
    let mut idx = Index::default();
    feed(&mut idx, look(89, 3, false));
    for (n,flags) in [
 json!({"names":[[2,"flag"],[3,"wings"]],"reset":true,"changes":[[2,1,4,3],[19,1,6,0,"text"]]}),
 json!({"changes":[[3,1,4,2]]}),
 json!({"changes":[[2,1,4,1]]}),
 json!({"reset":true})].into_iter().enumerate(){
 let mut v=active("player",89,n as u64+1);v["attrs"]=flags;
 feed(&mut idx,v);idx.tick(4,n as u64+1,None);
 }
    let variants = idx
        .humans
        .keys()
        .map(|k| (k.outfit.flag, k.outfit.wings))
        .collect::<BTreeSet<_>>();
    assert_eq!(variants, BTreeSet::from([(3, 0), (3, 2), (0, 2), (0, 0)]));
}
#[test]
#[ignore = "Needs matching vanilla player.pak in CT_GAME_DATA"]
fn vanilla_flag_stays_on_its_selected_frame() {
    let folder = std::path::PathBuf::from(std::env::var_os("CT_GAME_DATA").unwrap());
    let library = Library::open(&folder, &BTreeMap::new()).unwrap();
    let idx = Index::default();
    let (data, _) = idx.read(&library, "player", false).unwrap();
    let m = Movie::for_actors(&data).unwrap();
    assert_eq!(m.part(44), Some(super::super::movie::Part::Flag));
    assert_eq!(m.part(38), Some(super::super::movie::Part::Wings));
    let outfit = Outfit {
        helmet: 2,
        weapon: 3,
        shield: 2,
        emblem: 2,
        ..Default::default()
    };
    let bare = render::dressed(&m, outfit, 176).unwrap();
    let flagged = render::dressed(&m, Outfit { flag: 2, ..outfit }, 176).unwrap();
    assert_ne!(bare.png, flagged.png);
    assert_eq!(
        bare.png,
        render::dressed(&m, Outfit { flag: 1, ..outfit }, 176)
            .unwrap()
            .png
    );
}

#[test]
#[ignore = "Needs the matching Troll Mod 5.1.2 data in CT_TROLL_DATA"]
fn troll_rotation_projectile_and_impact() {
    let root = std::path::PathBuf::from(std::env::var_os("CT_TROLL_DATA").unwrap());
    let data = Library::open(&root, &BTreeMap::new()).unwrap();
    let mut idx = Index::default();
    let (bytes, _) = idx.read(&data, "echompii", false).unwrap();
    let movie = Movie::for_actors(&bytes).unwrap();
    let binding = movie.rotation(movie.pose("walk").unwrap()).unwrap();
    assert_eq!(binding.property, "rotation");
    assert!(binding.reflected);
    assert!(binding.pivot[1] < -20. && binding.pivot[1] > -52.);
    assert!(movie.rotation(0).is_none());
    let (bytes, _) = idx.read(&data, "player", false).unwrap();
    let player = Movie::for_actors(&bytes).unwrap();
    let dig = player
        .placed(0, player.pose("dig2").unwrap(), "body")
        .unwrap();
    let wrapper = player
        .frame(dig, 33)
        .unwrap()
        .values()
        .find(|p| p.button.is_some())
        .unwrap();
    assert_eq!(wrapper.button, Some((4, true)));
    for j in 0..4 {
        assert!(
            player
                .frame(wrapper.id, j)
                .unwrap()
                .values()
                .any(|child| player.button_art(child.id))
        );
    }
    let mut ground = active("impact", 20, 1);
    ground["frame"] = 27.into();
    ground["frames"] = 249.into();
    ground["child_frames"] = 6.into();
    ground["fx_label"] = "impact2".into();
    let mut extra = active("fx", 21, 1);
    extra["frame"] = 30.into();
    extra["frames"] = 249.into();
    extra["child_frames"] = 27.into();
    extra["fx_label"] = "shockwave".into();
    for v in [&mut ground, &mut extra] {
        for frame in [1, 2, 3] {
            v["child_frame"] = frame.into();
            feed(&mut idx, v.clone());
        }
    }
    let mut big = active("explosion", 22, 1);
    big["frame"] = 131.into();
    big["frames"] = 249.into();
    big["body_frames"] = 45.into();
    big["body_frame"] = 5.into();
    big["fx_label"] = "explosion4".into();
    feed(&mut idx, big.clone());
    let mut shot = active("projectile", 4, 1);
    shot["frame"] = 36.into();
    shot["frames"] = 249.into();
    shot["body_frame"] = 38.into();
    shot["body_frames"] = 81.into();
    feed(&mut idx, shot.clone());
    let mut bomb = shot.clone();
    bomb["body_frame"] = 74.into();
    feed(&mut idx, bomb.clone());
    let mut impact = bomb.clone();
    impact["role"] = "explosion".into();
    impact["frame"] = 54.into();
    impact["fx_label"] = "impact_general".into();
    impact["inner_frames"] = 16.into();
    for k in [2, 3] {
        impact["inner_frame"] = k.into();
        feed(&mut idx, impact.clone());
    }
    let mut b = Builder::default();
    idx.add(&mut b, &data, false, &mut |_| {});
    idx.animate(&mut b, &data, false, &mut |_| {}).unwrap();
    let film = |v: &Value| {
        &b.manifest.animations[b
            .manifest
            .sprite(v["role"].as_str().unwrap(), "", v)
            .unwrap()
            .animation
            .unwrap()]
    };
    for v in [&ground, &extra, &big] {
        let pose = film(v).select(v, 0).unwrap();
        assert!(!pose.estimated);
        assert_eq!(pose.pose.label, v["fx_label"].as_str().unwrap());
        assert!(!pose.tile.blank, "{}", pose.pose.label);
    }
    for anim in &b.manifest.animations {
        assert!(
            anim.poses
                .values()
                .all(|p| p.bursts.is_empty() && p.cycles.is_empty())
        );
    }
    let first = film(&impact).select(&impact, 0).unwrap().tile;
    impact["inner_frame"] = 2.into();
    let second = film(&impact).select(&impact, 0).unwrap().tile;
    assert!(
        !first.blank && !second.blank && (first.sheet != second.sheet || first.uv != second.uv)
    );
}

#[test]
#[ignore = "Set CT_CUSTOM_POPUP_SESSION to the 0.7.4 recording with colours at tick 1090"]
fn popup_custom_colour_requests_follow_the_actual_destination() {
    let path = std::env::var_os("CT_CUSTOM_POPUP_SESSION").unwrap();
    let mut session = crate::session::Session::open(std::path::Path::new(&path), |_| {}).unwrap();
    let mut index = Index::default();
    let mut requests = Vec::new();
    let mut ordinary = Vec::new();
    for tick in [1034, 1049, 1072, 1080, 1081, 1087, 1088, 1090] {
        let i = session
            .info
            .ticks
            .iter()
            .position(|t| t.context == 10 && t.tick == tick)
            .unwrap();
        for v in session.detail(i).unwrap().records {
            if v["event"] == "call_enter" && v["name"] == "f_ShowVal" {
                feed(&mut index, v);
            } else if tick == 1090 && v["event"] == "entity" && v["fx_label"] == "damage_val" {
                feed(&mut index, v.clone());
                let key = format!("10/{}", v["uid"]);
                let palette = index
                    .motion
                    .palettes
                    .get(&34)
                    .and_then(|p| p.get(&key))
                    .copied()
                    .unwrap_or(0);
                let amount = v["display_number"].as_i64().unwrap();
                if palette == crate::animation::CUSTOM_POPUP {
                    requests.push(amount);
                } else {
                    assert_eq!(palette, 0);
                    ordinary.push(amount);
                }
            }
        }
    }
    requests.sort_unstable();
    ordinary.sort_unstable();
    assert_eq!(requests, [6, 33, 33, 37]);
    assert_eq!(ordinary, [2, 2, 2, 30]);
}
