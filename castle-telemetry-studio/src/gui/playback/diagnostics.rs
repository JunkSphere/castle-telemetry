//! Classify only observed skips. A short recorded interval and a late
//! reader reply can coincide, so they are independent measurements.
use super::*;
use std::collections::VecDeque;

// 023. Compare recorded QPC intervals to real time between changes of
// the displayed tick at 1×. This measures UI progress, not GPU swap time.
const WINDOW: usize = 240;

struct Interval {
    first: u64,
    last: u64,
    source_ms: f64,
    // A recorded tick that Studio passed over has no presentation time.
    playback_ms: Option<f64>,
}

#[derive(Default)]
pub(super) struct Cadence {
    scene: String,
    hud_list: bool,
    previous: Option<(usize, Instant)>,
    intervals: VecDeque<Interval>,
}

impl Cadence {
    pub(super) fn stop(&mut self) {
        // Keep the last window available for inspection while stopped.
        self.previous = None;
    }

    pub(super) fn advance(
        &mut self, info: &Info, indices: &[usize], shown: usize, hud_list: bool, now: Instant,
    ) {
        let tick = |pos: usize| &info.ticks[indices[pos]];
        let current = tick(shown);
        if info.frequency == 0 || current.scene().is_empty() || current.scene() == "pause" {
            self.stop();
            return;
        }
        let previous = self.previous;
        self.previous = Some((shown, now));
        let Some((last, at)) = previous.filter(|(pos, _)| {
            *pos <= shown && shown - *pos <= WINDOW && self.hud_list == hud_list
                && tick(*pos).context == current.context
                && tick(*pos).scene_id() == current.scene_id()
                && tick(*pos).scene() == current.scene()
        }) else {
            self.intervals.clear();
            self.scene.clear();
            self.scene.push_str(current.scene());
            self.hud_list = hud_list;
            return;
        };
        if last == shown {
            // Repeated layout passes and repaints cannot shorten the interval.
            self.previous = previous;
            return;
        }
        let elapsed = now.saturating_duration_since(at).as_secs_f64() * 1000.;
        for i in last + 1..=shown {
            let (a, b) = (tick(i - 1), tick(i));
            if b.scene() != current.scene() || b.scene_id() != current.scene_id()
                || b.qpc < a.qpc || b.tick <= a.tick
            {
                self.intervals.clear();
                return;
            }
            if self.intervals.len() == WINDOW {
                self.intervals.pop_front();
            }
            self.intervals.push_back(Interval {
                first: a.tick,
                last: b.tick,
                source_ms: (b.qpc - a.qpc) as f64 * 1000. / info.frequency as f64,
                playback_ms: (i == shown).then_some(elapsed),
            });
        }
    }

    pub(super) fn explain(&self, ui: &mut egui::Ui) {
        use crate::gui::i18n::tr;
        let (Some(a), Some(b)) = (self.intervals.front(), self.intervals.back()) else {
            return;
        };
        let source: Vec<_> = self.intervals.iter().map(|i| i.source_ms).collect();
        let playback: Vec<_> = self.intervals.iter().filter_map(|i| i.playback_ms).collect();
        let missing: u64 = self.intervals.iter().map(|i| i.last - i.first - 1).sum();
        let dropped = self.intervals.len() - playback.len();
        ui.separator();
        ui.strong(format!("{}  {} · 1× · {}  {}–{}", tr("Scene"), self.scene, tr("Tick"), a.first, b.last));
        ui.label(format!("{}  {} · {}  {missing}", tr("HUD list"),
            tr(if self.hud_list { "On" } else { "Off" }), tr("Missing tick numbers")));
        // Sorting is confined to this tooltip, never the playback hot path.
        for (label, mut samples) in [(tr("Recording"), source), (tr("Playback"), playback)] {
            samples.sort_by(f64::total_cmp);
            let n = samples.len();
            ui.label(format!("{label} ({n})   p50 {:.2} ms   p95 {:.2} ms   max {:.2} ms",
                samples[(n - 1) / 2], samples[(95 * n).div_ceil(100) - 1], samples[n - 1]));
        }
        ui.label(format!("Dropped frames  {dropped} / {}", self.intervals.len()));
    }
}

#[derive(Default)]
pub(super) struct Timing {
    accelerated: u64,
    short: u64,
    pending: u64,
    waits: BTreeSet<usize>,
    last: Option<(u64, u64)>,
}
impl Timing {
    pub(super) fn wait(&mut self, pos: usize) {
        self.waits.insert(pos);
    }
    pub(super) fn clear_waits(&mut self) {
        self.waits.clear();
    }
    pub(super) fn shown(&mut self, at: usize, reverse: bool) {
        self.waits.retain(|&i| if reverse { i < at } else { i > at });
    }
    pub(super) fn skip(
        &mut self, info: &Info, indices: &[usize], a: usize, b: usize, normal: bool,
    ) {
        let (lo, hi) = (a.min(b) + 1, a.max(b));
        if lo >= hi || hi >= indices.len() { return; }
        let tick = |i: usize| &info.ticks[indices[i]];
        self.last = Some((tick(lo).tick, tick(hi - 1).tick));
        self.pending += self.waits.range(lo..hi).count() as u64;
        if !normal {
            self.accelerated += (hi - lo) as u64;
        } else if info.frequency > 0 {
            for i in lo..hi {
                if let Some(gap) = tick(i+1).qpc.checked_sub(tick(i).qpc)
                    && gap.saturating_mul(100) < info.frequency
                {
                    self.short += 1;
                }
            }
        }
    }
    pub(super) fn explain(&self, ui: &mut egui::Ui) {
        ui.separator();
        if let Some((lo, hi)) = self.last {
            if lo == hi { ui.strong(format!("Last skipped tick  {lo}")); }
            else { ui.strong(format!("Last skipped ticks  {lo}–{hi}")); }
        }
        ui.label(format!("{} during fast playback or held arrows", self.accelerated));
        ui.label(format!("{} with less than 10 ms until the next recorded tick at 1× or slower", self.short));
        ui.label(format!("{} still loading when Studio tried to display them", self.pending));
        ui.weak(crate::gui::i18n::tr("These counts can overlap. Other skips can happen between screen refreshes."));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn profile_fixture() -> (Info, Vec<usize>) {
        let mut info = Info { frequency: 1000, ..Info::default() };
        let mut indices = Vec::new();
        for scene in ["level77", "level85", "level88"] {
            for (tick, qpc) in [(20, 0), (21, 33), (25, 67), (26, 100)] {
                indices.push(info.ticks.len());
                info.ticks.push(session::Tick {
                    context: 10, tick, qpc,
                    snapshot: Some(Arc::new(session::Snapshot {
                        scene: scene.into(), ..Default::default()
                    })),
                    ..Default::default()
                });
            }
        }
        (info, indices)
    }

    #[test]
    fn issue_023_separates_missing_ticks_from_ui_skips_and_excludes_redraws() {
        let (info, indices) = profile_fixture();
        let mut c = Cadence::default();
        let t = Instant::now();
        for (pos, ms) in [(0, 0), (0, 28), (1, 35), (1, 90), (3, 102)] {
            c.advance(&info, &indices, pos, false, t + Duration::from_millis(ms));
        }
        assert_eq!(c.intervals.len(), 3);
        let source: Vec<_> = c.intervals.iter().map(|i| i.source_ms).collect();
        assert_eq!(source, [33., 34., 33.]);
        assert_eq!(c.intervals[1].last - c.intervals[1].first - 1, 3);
        assert!(c.intervals[1].playback_ms.is_none());
        assert!((c.intervals[0].playback_ms.unwrap() - 35.).abs() < 0.001);
        assert!((c.intervals[2].playback_ms.unwrap() - 67.).abs() < 0.001);
    }

    #[test]
    fn issue_023_starts_new_windows_on_scene_hud_and_clock_changes() {
        let (info, indices) = profile_fixture();
        let mut c = Cadence::default();
        let t = Instant::now();
        for (pos, hud, count) in [
            (0, false, 0), (1, false, 1), (2, true, 0), (3, true, 1),
            (4, true, 0), (5, true, 1), (8, true, 0), (9, true, 1),
        ] {
            c.advance(&info, &indices, pos, hud, t + Duration::from_millis(pos as u64 * 33));
            assert_eq!(c.intervals.len(), count);
        }
        assert_eq!(c.scene, "level88");
        c.stop();
        assert_eq!(c.intervals.len(), 1);
        c.advance(&info, &indices, 10, true, t + Duration::from_secs(3));
        assert!(c.intervals.is_empty());
    }

    #[test]
    fn issue_023_bounds_the_window_and_rejects_backwards_recording_time() {
        let (mut info, _) = profile_fixture();
        let sample = info.ticks[0].clone();
        let indices: Vec<_> = (0..WINDOW + 3).collect();
        info.ticks = indices.iter().map(|&i| session::Tick {
            tick: i as u64, qpc: i as u64 * 33, ..sample.clone()
        }).collect();
        let mut c = Cadence::default();
        let t = Instant::now();
        for i in 0..=WINDOW + 1 {
            c.advance(&info, &indices, i, false, t + Duration::from_millis(i as u64 * 33));
        }
        assert_eq!(c.intervals.len(), WINDOW);
        assert_eq!(c.intervals[0].first, 1);
        info.ticks[WINDOW + 2].qpc = 0;
        c.advance(&info, &indices, WINDOW + 2, false, t + Duration::from_secs(9));
        assert!(c.intervals.is_empty());
    }

    #[test]
    fn count_only_unshown_ticks_and_keep_waits_separate_from_timing() {
        let mut info = Info::default();
        info.frequency = 1000;
        for (tick, qpc) in [(7,0),(8,33),(9,36),(13,46),(14,80)] {
            info.ticks.push(session::Tick { tick, qpc, ..Default::default() });
        }
        let mut d = Timing::default();
        d.wait(1);
        d.wait(1);
        d.wait(3);
        d.skip(&info, &[0,1,2,3,4], 0, 3, true);
        assert_eq!((d.last, d.pending, d.short), (Some((8,9)), 1, 1));
        d.shown(3, false);
        assert!(d.waits.is_empty());
        d.skip(&info, &[0,1,2,3,4], 3, 0, false);
        assert_eq!((d.accelerated, d.pending, d.short), (2,1,1));
    }
}
