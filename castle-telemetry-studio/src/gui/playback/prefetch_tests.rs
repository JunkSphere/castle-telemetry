use super::*;

fn detail(tick: u64) -> Detail {
    Detail {
        context: 10,
        tick,
        records: vec![],
        rng: vec![],
        state: None,
        state_phase: String::new(),
    }
}

fn recording() -> (App, Arc<Info>, mpsc::Receiver<Work>) {
    let mut app = App::create(egui::Context::default(), None, false);
    let (tx, rx) = mpsc::sync_channel(2);
    app.tx = tx;
    let info = Arc::new(Info {
        contexts: vec![10],
        ticks: (1..=8)
            .map(|tick| session::Tick {
                context: 10,
                tick,
                qpc: tick * 100,
                snapshot: Some(Arc::new(session::Snapshot {
                    scene: if tick < 4 { "level1" } else { "level2" }.into(),
                    ..Default::default()
                })),
                ..Default::default()
            })
            .collect(),
        frequency: 3000,
        ..Default::default()
    });
    app.info = Some(info.clone());
    app.select_context(10);
    app.detail = Some(detail(1));
    app.requested = Some(0);
    app.playing = true;
    app.speed = 1.;
    (app, info, rx)
}

fn next_batch(rx: &mpsc::Receiver<Work>) -> Batch {
    let Work::Ahead(batch) = rx.try_recv().unwrap() else {
        panic!("expected a prefetch job")
    };
    batch
}

#[test]
fn reads_real_ticks_across_a_scene_transition_without_presenting_early() {
    let (mut app, info, jobs) = recording();
    app.present(&info);
    let batch = next_batch(&jobs);
    assert_eq!(batch.0.len(), LOOKAHEAD);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("transition.cctlog");
    let mut file = container::Writer::new(Vec::new()).unwrap();
    for t in &info.ticks {
        let row = serde_json::json!({
            "event":"tick_end", "context":t.context, "tick":t.tick,
            "qpc":t.qpc, "scene":t.scene()
        });
        file.frame(1, format!("{row}\n").as_bytes()).unwrap();
    }
    std::fs::write(&path, file.finish().unwrap()).unwrap();
    let mut session = Session::open(&path, |_| {}).unwrap();
    let (tx, rx) = mpsc::channel();
    batch.read(&egui::Context::default(), Some(&mut session), &mut pages::Cache::default(), &tx);
    for expected in 1..=LOOKAHEAD {
        let Reply::Ahead(index, Some(frame)) = rx.try_recv().unwrap() else {
            panic!("expected a complete tick")
        };
        assert_eq!(index, expected);
        assert_eq!(frame.0.records[0]["scene"], info.ticks[index].scene());
        app.accept_ahead(index, Some(frame));
        app.present(&info);
        assert_eq!(app.detail.as_ref().unwrap().tick, 1);
    }
    assert!(jobs.try_recv().is_err());
    app.cursor = 3;
    app.present(&info);
    assert_eq!(app.detail.as_ref().unwrap().tick, 4);
    assert!(!app.busy);
    assert_eq!(app.playback.ahead.len(), LOOKAHEAD);
    let refill = next_batch(&jobs);
    assert_eq!(refill.0.iter().map(|v| v.0).collect::<Vec<_>>(), [5, 6, 7]);
}

#[test]
fn scrubbing_cancels_background_tickets_and_discards_an_obsolete_foreground_seek() {
    let (mut app, info, jobs) = recording();
    app.present(&info);
    let batch = next_batch(&jobs);
    app.playing = false;
    app.cursor = 6;
    app.present(&info);
    assert!(batch.0.iter().all(|(_, ticket)| ticket.strong_count() == 0));
    assert!(matches!(jobs.try_recv(), Ok(Work::Seek(6))));
    let (tx, rx) = mpsc::channel();
    app.rx = rx;
    app.cursor = 2;
    tx.send(Reply::Detail(detail(7), Default::default())).unwrap();
    tx.send(Reply::Ahead(2, Some((detail(3), Default::default())))).unwrap();
    app.poll();
    assert_eq!(app.detail.as_ref().unwrap().tick, 1);
    app.present(&info);
    assert!(matches!(jobs.try_recv(), Ok(Work::Seek(2))));
    tx.send(Reply::Detail(detail(3), Default::default())).unwrap();
    app.poll();
    assert_eq!(app.detail.as_ref().unwrap().tick, 3);
}

#[test]
fn a_restarted_clock_cannot_display_an_earlier_runs_seek() {
    let (mut app, _, _) = recording();
    app.requested = Some(4);
    app.play_cursor = 2;
    app.cursor = 3;
    assert!(!app.seek_still_relevant(&detail(5)));
    app.cursor = 5;
    assert!(app.seek_still_relevant(&detail(5)));
    app.play_cursor = 5;
    assert!(!app.seek_still_relevant(&detail(5)));
    app.playing = false;
    app.cursor = 4;
    let mut wrong_context = detail(5);
    wrong_context.context = 12;
    assert!(!app.seek_still_relevant(&wrong_context));
    assert!(app.seek_still_relevant(&detail(5)));
}

#[test]
fn failed_or_mismatched_prefetch_is_retried_only_when_selected() {
    for bad in [None, Some((detail(5), Default::default()))] {
        let (mut app, info, jobs) = recording();
        app.present(&info);
        let _batch = next_batch(&jobs);
        app.accept_ahead(1, bad);
        app.present(&info);
        assert!(jobs.try_recv().is_err());
        assert!(!app.error);
        app.cursor = 1;
        app.present(&info);
        assert!(matches!(jobs.try_recv(), Ok(Work::Seek(1))));
        assert_eq!(app.detail.as_ref().unwrap().tick, 1);
    }
}

#[test]
fn reverse_uses_only_context_indices_and_pause_releases_all_tickets() {
    let mut playback = Playback::default();
    let (tx, rx) = mpsc::sync_channel(1);
    playback.fill(&[3, 8, 10, 17], 2, true, &tx);
    let batch = next_batch(&rx);
    assert_eq!(batch.0.iter().map(|v| v.0).collect::<Vec<_>>(), [8, 3]);
    playback.pause();
    assert!(batch.0.iter().all(|(_, ticket)| ticket.strong_count() == 0));
    tx.send(Work::Seek(10)).unwrap();
    playback.fill(&[3, 8, 10, 17], 2, false, &tx);
    assert!(playback.ahead.is_empty());
}

#[test]
fn close_timestamps_after_loading_are_presented_in_order_across_repaints() {
    let (mut app, original, jobs) = recording();
    let mut info = (*original).clone();
    // A long wait followed by two roughly 1 ms gaps, then normal cadence.
    info.frequency = 1_000_000;
    for (t, qpc) in info.ticks.iter_mut().zip([
        0, 980_000, 981_000, 982_000, 1_000_000, 1_033_000, 1_066_000, 1_099_000,
    ]) {
        t.qpc = qpc;
    }
    app.info = Some(Arc::new(info.clone()));
    app.tab = 0;
    app.present(&info);
    let _batch = next_batch(&jobs);
    for index in 1..=LOOKAHEAD {
        app.accept_ahead(index, Some((detail(info.ticks[index].tick), Default::default())));
    }
    assert_eq!(app.due_position(&info, 979_999., 1), 0);
    for (frame, target, position) in [
        (2, 986_000., 1), (2, 987_000., 1), (3, 1_002_000., 2),
        (4, 1_019_000., 3), (5, 1_035_000., 4),
    ] {
        app.cursor = app.due_position(&info, target, frame);
        app.present(&info);
        assert_eq!(app.cursor, position);
        assert_eq!(app.detail.as_ref().unwrap().tick, info.ticks[position].tick);
    }
    assert_eq!(app.playback.meter.dropped, 0);
    assert_eq!(app.playback.meter.shown, 4);
}

#[test]
fn catch_up_is_bounded_and_does_not_slow_fast_playback_or_seeks() {
    let (mut app, info, _jobs) = recording();
    app.tab = 0;
    app.present(&info);
    assert_eq!(app.due_position(&info, 400., 1), 1);
    app.cursor = 1;
    // A pending frame cannot be overtaken until the bounded wait expires.
    assert_eq!(app.due_position(&info, 499., 2), 1);
    assert_eq!(app.due_position(&info, 501., 3), 4);
    assert_eq!(app.due_position(&info, 800., 4), 7);
    app.speed = 2.;
    assert_eq!(app.due_position(&info, 400., 5), 3);
    app.speed = 1.;
    app.play_cursor = 2;
    assert_eq!(app.due_position(&info, 400., 6), 3);
    app.play_cursor = 0;
    app.playback.pause();
    assert_eq!(app.due_position(&info, 400., 7), 3);
}
