use super::*;
use serde_json::json;
fn set(uid: u64, n: u32) -> Value {
    json!({"args":[{"uid":uid,"object":"0xa","allocation_cookie":9},{"value":n}]})
}
fn hit(uid: u64) -> Value {
    json!({"attacker_uid":uid})
}
fn sample(s: &mut Scan, t: u64, uid: u64, cookie: u32, active: bool) {
    let v = json!({"object":"0xa","allocation_cookie":cookie,"uid":uid});
    s.sample(
        Slot {
            context: 10,
            number: 1,
            role: Role::Player,
        },
        t,
        &v,
        |k| match k {
            "weapon" => Some(97.),
            "active" => Some(if active { 1. } else { 0. }),
            "weapon_strength" => Some(-1.),
            _ => None,
        },
        true,
    )
}
#[test]
fn same_tick_dispatch_never_uses_the_next_switch() {
    let mut s = Scan::default();
    assert_eq!(s.damage(&hit(7), 2, true), None);
    s.call(&set(7, 22), 2);
    assert_eq!(s.damage(&hit(7), 2, true), Some(22));
    s.call(&set(7, 25), 2);
    assert_eq!(s.damage(&hit(7), 2, true), Some(25));
    assert_eq!(s.damage(&hit(6), 2, true), None);
    let h = json!({"attacker_uid":7,"attacker_stats_id":22,"attacker_stats_tick":2});
    assert_eq!(s.damage(&h, 2, true), None);
    assert_eq!(Scan::default().damage(&h, 1, true), None);
    assert_eq!(Scan::default().damage(&h, 2, true), Some(22));
    s.call(
        &json!({"args":[{"uid":7},{"status":"missing","value":25}]}),
        2,
    );
    assert_eq!(s.damage(&hit(7), 2, true), None);
}
#[test]
fn activation_link_requires_new_call_same_object_and_cookie() {
    for mode in 0..5 {
        let mut s = Scan::default();
        let mut out = Equipment::default();
        sample(&mut s, 1, 1, 9, mode == 1);
        s.finish(&mut out, 10, 1, false, "level1", false);
        if mode != 2 {
            s.call(&set(1, 22), 2);
        }
        sample(&mut s, 2, 2, if mode == 3 { 99 } else { 9 }, true);
        s.finish(
            &mut out,
            10,
            2,
            false,
            if mode == 4 { "level2" } else { "level1" },
            mode == 4,
        );
        let r = &out.at(10, 2, 2).unwrap().sample;
        assert_eq!(
            r.assignment.applied,
            if mode == 0 { Some(22) } else { None }
        );
        assert_eq!(r.display, Some(97));
        assert_eq!(
            s.damage(&hit(2), 3, true),
            if mode == 0 { Some(22) } else { None }
        );
        assert_eq!(s.damage(&hit(2), 4, false), None);
    }
}
#[test]
fn activation_survives_loading_status_but_not_gaps() {
    let mut s = Scan::default();
    let mut out = Equipment::default();
    sample(&mut s, 1, 1, 9, false);
    s.finish(&mut out, 10, 1, false, "level1", false);
    s.call(&set(1, 22), 2);
    for t in 2..7 {
        sample(&mut s, t, 2, 9, true);
        s.finish(&mut out, 10, t, t == 5, "level1", t == 3);
    }
    let r = out.report(10, 3, 6, Baseline::default());
    assert_eq!(r.rows.len(), 2);
    assert_eq!(r.actors, 1);
    assert_eq!((r.rows[0].span.start, r.rows[0].span.end), (3, 4));
    assert!(r.rows[0].display_differs);
    assert_eq!(r.rows[0].verdict, Verdict::NoRule);
    assert_eq!(r.rows[1].verdict, Verdict::Unassigned);
    assert!(out.at(10, 5, 2).is_none());
    assert!(out.at(9, 3, 2).is_none());
    assert!(out.report(10, 19, 1, Baseline::default()).rows.is_empty());
    let mut cut = Scan::default();
    cut.seed(&json!({"first":3,"equipment":out.baseline(10,3)}));
    assert_eq!(cut.damage(&hit(2), 3, false), Some(22));
    assert_eq!(cut.damage(&hit(2), 2, false), None);
    assert_eq!(cut.damage(&hit(3), 3, false), None);
    let mut start = Scan::default();
    start.seed(&json!({"first":2,"equipment":out.baseline(10,2)}));
    assert_eq!(start.damage(&hit(2), 2, false), None);
}
#[test]
fn missing_stats_and_conflicts_cannot_pass_a_rule() {
    use crate::reference::{Choices, Select};
    let mut r = crate::artwork::rules::Rules::default();
    r.stats.insert(22, [-1, 0, 3, 3, 0, 0, 0, 15].map(Some));
    let mut choices = Choices::default();
    choices.embedded = Some(r);
    let b = choices.resolve(Select::Embedded);
    let mut s = Scan::default();
    let mut out = Equipment::default();
    s.call(&set(2, 22), 2);
    sample(&mut s, 2, 2, 9, true);
    s.finish(&mut out, 10, 2, false, "test", false);
    let mut span = out.at(10, 2, 2).unwrap().clone();
    assert_eq!(span.compare(b).verdict, Verdict::Partial);
    span.sample.observed = [-1., 0., 3., 3., 0., 0., 0., 15.].map(Some);
    assert_eq!(span.compare(b).verdict, Verdict::Matched);
    span.sample.observed[1] = Some(1.);
    assert_eq!(span.compare(b).differences, vec!["weapon_defense"]);
    span.sample.assignment = Assignment::conflict();
    assert_eq!(span.compare(b).verdict, Verdict::Conflict);
}
