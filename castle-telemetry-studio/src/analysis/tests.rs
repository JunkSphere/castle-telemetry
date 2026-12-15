use super::*;
use serde_json::json;
#[derive(Default)]
struct Run {
    collector: Collector,
    data: Index,
    attrs: attributes::Index,
}
impl Run {
    fn send(&mut self, t: u64, mut v: Value) {
        v["context"] = 10.into();
        v["tick"] = t.into();
        if v["event"] == "entity" {
            self.attrs.ingest(&v).unwrap();
        }
        self.collector.ingest(
            &mut self.data,
            &self.attrs,
            v["event"].as_str().unwrap(),
            &v,
        )
    }
    fn finish(&mut self, t: u64) {
        self.send(t, json!({"event":"tick_end","scene":"sample","scene_id":1}))
    }
    fn handoff(&mut self, t: u64, old: u64, new: u64, rank: u32, speed: f64) {
        self.send(t,json!({"event":"call_enter","name":"f_EnemyDie","args":[{"uid":old}],"death_state":[true,rank,speed,0.205846]}));
        self.send(t,json!({"event":"identity","uid":new,"object":"0x1234","allocation_cookie":77,"checkout_state":[true,rank,speed,0.205846]}))
    }
}
fn val(v: impl Into<Value>) -> Value {
    let v: Value = v.into();
    json!({"status":"ok","value":v})
}
fn enemy(uid: u64, role: u32, v: f64) -> Value {
    json!({"event":"entity","object":"0x1234","allocation_cookie":77,"slot":5,"uid":uid,"role":"enemy","properties":{
  "health":val(4000),"active":val(true),"priority":val(role),"temp_speed_x":val(v),"temp_speed_y":val(0.205846),"wander":val(true),"chases":val(true),"walking":val(true),"x":val(10),"y":val(7)}})
}
#[test]
fn e5_snapshot_sequence() {
    // Sparse evidence from the reported handoff, with a shortened wait between samples.
    let mut s = Run::default();
    for (t, x, y) in [
        (1, 574.375732, -439.375793),
        (2, 581.871826, -439.168762),
        (3, 567.871826, -439.168762),
    ] {
        let mut a = enemy(5679, 1, 7.497175);
        a["properties"]["x"] = val(x);
        a["properties"]["y"] = val(y);
        if t == 3 {
            a["properties"]["health"] = val(0)
        }
        s.send(t, a);
        s.finish(t)
    }
    for (t, v) in [
        (4, 7.497175),
        (5, -7.497175),
        (6, 7.497175),
        (7, -7.497175),
        (8, -7.497175),
        (9, 7.5),
    ] {
        let mut a = enemy(8573, 5, v);
        if t == 8 {
            a["properties"]["wander"] = val(false)
        }
        s.send(t, a);
        s.finish(t)
    }
    let e = &s.data.instances[0];
    assert_eq!(
        (e.moved, e.start, e.end, e.stop, e.verified),
        (2, 4, 7, Some(8), false)
    );
    assert_eq!(e.reason, "Wander cleared");
    assert_eq!(s.data.matches(10, 8, 9).count(), 0);
    assert_eq!(s.data.matches(10, 7, 6).count(), 0);
    assert_eq!(e.active_ticks(10, 5, 6, false), Some((5, 6)));
    assert_eq!(e.active_ticks(10, 5, 6, true), None);
    assert_eq!(e.active_ticks(10, 4, 4, true), Some((4, 4)));
    assert_eq!(e.active_ticks(10, 7, 7, false), Some((7, 7)));
    assert_eq!(e.active_ticks(10, 8, 8, false), None);
    assert_eq!(e.active_ticks(10, 1, 3, false), None);
    assert_eq!(e.active_ticks(11, 4, 7, false), None);
}
#[test]
fn roles_persist_until_clear_and_chain() {
    for rank in 1..=3 {
        let mut s = Run::default();
        s.send(1, json!({"event":"session","role_evidence":true}));
        let mut a = enemy(1, rank, 7.);
        a["walk_priority"] = rank.into();
        s.send(1, a);
        s.finish(1);
        s.handoff(2, 1, 2, rank, 7.);
        for (t, id, v) in [
            (2, 2, 7.),
            (3, 2, -7.),
            (4, 2, 7.),
            (5, 3, 7.),
            (6, 3, -7.),
            (7, 3, -7.),
        ] {
            if t == 5 {
                s.handoff(5, 2, 3, 4, 7.)
            }
            let mut a = enemy(id, 4, v);
            if t == 7 {
                a["wander_cleared"] = true.into()
            }
            s.send(t, a);
            s.finish(t);
        }
        let m = &s.data.instances;
        assert_eq!(m.len(), 2);
        assert!(m.iter().all(|e| e.verified));
        assert_eq!((m[1].generation, m[1].origin_uid, m[1].role), (2, 1, rank));
        assert_eq!((m[0].end, m[1].end, m[1].stop), (4, 6, Some(7)));
        assert_eq!(s.data.matches(10, 4, 5).count(), 2);
        assert_eq!(m[0].active_ticks(10, 4, 5, true), None);
        assert_eq!(m[1].active_ticks(10, 4, 5, true), Some((5, 5)));
        assert_eq!(m[1].active_ticks(10, 6, 7, false), Some((6, 6)));
    }
}
#[test]
fn rejects_juggle_gap_reset_new_allocation_and_bad_handoffs() {
    for variant in 0..11 {
        let mut s = Run::default();
        s.send(1, json!({"event":"session","role_evidence":true}));
        let mut a = enemy(1, 2, 7.);
        if variant != 0 {
            a["walk_priority"] = 2.into()
        }
        s.send(1, a);
        s.finish(1);
        let t = if variant == 1 { 3 } else { 2 };
        if variant != 2 {
            s.handoff(t, 1, 2, if variant == 3 { 1 } else { 2 }, 7.)
        }
        let mut b = enemy(2, 5, 7.);
        match variant {
            4 => b["properties"]["wander"] = val(false),
            5 => b["wander_cleared"] = true.into(),
            6 => b["allocation_cookie"] = 78.into(),
            7 => b["properties"]["priority"] = val(3),
            8 => b["properties"]["temp_speed_y"] = val(5),
            9 => b["properties"]["chases"] = val(false),
            10 => b["uid"] = 1.into(),
            _ => (),
        }
        s.send(t, b);
        s.finish(t);
        assert!(s.data.instances.is_empty(), "case {variant}")
    }
}
#[test]
fn healing_and_damage_at_zero_exclude_finishing_blow() {
    let mut s = Run::default();
    for t in 1..=3 {
        if t >= 2 {
            s.send(t,json!({"event":"call_enter","name":"f_Damage","args":[{"uid":99}],"call_id":17,"hp_before":if t==2{3}else{0},"owner_uid":1}));
            s.send(t,json!({"event":"call_enter","name":"f_ShowVal","parent_call_id":17,"args":[null,{"value":5}]}));
        }
        if t == 3 {
            s.send(t,json!({"event":"call_enter","name":"f_Heal","args":[{"uid":1}],"hp_before":2,"call_id":19}));
            s.send(t, json!({"event":"call_exit","call_id":19,"hp_after":6}));
        }
        s.send(t,json!({"event":"entity","role":"player","uid":1,"slot":1,"properties":{"damageDealt":val((t-1)*5),"damageTaken":val((t-1)*2),"health":val(if t==3{6}else{2})}}));
        let mut a = enemy(99, 1, 7.);
        a["properties"]["health"] = val(if t == 1 { 3 } else { 0 });
        s.send(t, a);
        s.finish(t)
    }
    let report = s.data.report(10, 1, 3);
    let p = &report.players[0];
    assert_eq!(
        (p.dealt, p.dps, p.received, p.gain),
        (Some(10.), Some(30.), Some(4.), Some(4.))
    );
    assert_eq!((p.zero, p.bracket, p.heals), (Some(5.), Some(5.), Some(4.)));
    assert_eq!(p.effective, Some(3.));
    let kill = &s.data.report(10, 2, 2).players[0];
    assert_eq!(
        (kill.zero, kill.effective, kill.dps),
        (Some(0.), Some(3.), Some(90.))
    );
    assert_eq!(s.data.report(10, 3, 3).players[0].dps, Some(0.));
}
#[test]
#[ignore = "Set CT_ANALYSIS_LOG to the original 153328 recording"]
fn original_session() {
    let path = std::path::PathBuf::from(std::env::var_os("CT_ANALYSIS_LOG").unwrap());
    let s = crate::session::Session::open(&path, |_| {}).unwrap();
    let a = &s.info.analysis;
    let starts: Vec<_> = a.matches(10, 1, u64::MAX).map(|e| e.start).collect();
    assert_eq!(
        starts,
        [14305, 20279, 27379, 98453, 169501, 175507, 202301, 205419]
    );
    let e = a.matches(10, 14305, 14305).next().unwrap();
    assert_eq!(
        (e.slot, e.source_uid, e.uid, e.end, e.stop),
        (5, 5679, 8573, 14916, Some(14917))
    );
    assert_eq!(a.report(10, 5367, 61640).players[0].dealt, Some(311453.));
}

#[test]
fn measured_hp_wins_and_owner_never_double_counts() {
    let mut s = Run::default();
    for (call, before, after, source) in [(7, 9, 4, 1), (8, 4, -20, 77), (9, 0, 0, 77)] {
        s.send(1,json!({"event":"call_enter","name":"f_Damage","args":[{"uid":99}],"call_id":call,"hp_before":before,"attacker_uid":source,"owner_uid":2}));
        s.send(1,json!({"event":"call_enter","name":"f_ShowVal","parent_call_id":call,"args":[null,{"value":33}]}));
        s.send(
            1,
            json!({"event":"call_exit","call_id":call,"hp_after":after}),
        );
    }
    for slot in [1, 2] {
        s.send(1,json!({"event":"entity","role":"player","uid":slot,"slot":slot,"properties":{"health":val(100)}}));
    }
    let mut a = enemy(99, 2, 1.);
    a["properties"]["health"] = val(0);
    s.send(1, a);
    s.finish(1);
    let report = s.data.report(10, 1, 1);
    let (p, q) = (&report.players[0], &report.players[1]);
    assert_eq!(
        (p.effective, p.dps, p.zero, p.measured_hits),
        (Some(5.), Some(150.), Some(0.), 1)
    );
    assert_eq!(
        (q.effective, q.dps, q.zero, q.measured_hits),
        (Some(4.), Some(120.), Some(33.), 1)
    );
}
#[test]
fn removed_enemy_has_last_hit_but_unknown_target_does_not() {
    let mut s = Run::default();
    s.send(1, enemy(99, 1, 1.));
    s.finish(1);
    for (t, target) in [(2, 99), (3, 100)] {
        s.send(t,json!({"event":"call_enter","name":"f_Damage","call_id":7,"hp_before":1,"owner_uid":1,"args":[{"uid":target}]}));
        s.send(t,json!({"event":"call_enter","name":"f_ShowVal","parent_call_id":7,"args":[null,{"value":42}]}));
        s.send(t,json!({"event":"entity","role":"player","uid":1,"slot":1,"properties":{"health":val(40)}}));
        s.finish(t)
    }
    assert_eq!(s.data.report(10, 2, 2).players[0].effective, Some(1.));
    let p = &s.data.report(10, 3, 3).players[0];
    assert_eq!((p.dealt, p.effective, p.dps), (Some(42.), None, None));
}
