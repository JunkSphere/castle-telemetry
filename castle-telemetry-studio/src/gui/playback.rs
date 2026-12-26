//! Advance by the recording clock. A prepared frame is displayed only
//! when the clock reaches it, and never replaces a manual seek.
use super::*;
use std::sync::Weak;

#[cfg(test)]
mod prefetch_tests;
mod diagnostics;

// Keep the reader ahead of short bursts of expensive frames, including
// scene changes. Indices always come from this recording's active context.
const LOOKAHEAD: usize = 4;

enum Prepared {
    Pending { _ticket: Arc<()> },
    Ready(Detail, pages::Textures),
    Failed,
}

pub(super) struct Batch(Vec<(usize, Weak<()>)>);

impl Batch {
    // One job occupies one channel slot. Publish each complete frame as
    // soon as it's ready so a slow page load cannot hold up earlier ticks.
    pub(super) fn read(
        self,
        ctx: &egui::Context,
        mut session: Option<&mut Session>,
        cache: &mut pages::Cache,
        replies: &mpsc::Sender<Reply>,
    ) {
        for (index, ticket) in self.0 {
            if ticket.strong_count() == 0 {
                continue;
            }
            let prepared = session.as_deref_mut().and_then(|reader| {
                let detail = reader.detail(index).ok()?;
                if ticket.strong_count() == 0 {
                    return None;
                }
                let textures = cache.for_tick(ctx, reader, index, &detail).ok()?;
                Some((detail, textures))
            });
            if ticket.strong_count() != 0 && replies.send(Reply::Ahead(index, prepared)).is_err() {
                return;
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Playback {
    ahead: BTreeMap<usize, Prepared>,
    meter: Meter,
    advanced_frame: Option<u64>,
    pauses: Option<Vec<(u64, usize)>>,
    pause_pending: Option<usize>,
    pause_frame: Option<((u32, u64), usize, Detail)>,
    pause_for: Option<(u32, u64)>,
    clock_origin: Option<(Instant, usize, u64)>,
}

#[derive(Default)]
struct Meter {
    dropped: u64,
    shown: u64,
    timing: diagnostics::Timing,
    cadence: diagnostics::Cadence,
    // Context-local position, never an absolute tick or a UI redraw count.
    last: Option<(usize, bool)>,
}
impl Meter {
    fn observe(&mut self, cursor: usize, shown: Option<usize>, reverse: Option<bool>) {
        let Some(reverse) = reverse else {
            self.last = None;
            return;
        };
        let Some((last, dir)) = self.last.filter(|(_, d)| *d == reverse) else {
            self.last = Some((cursor, reverse));
            return;
        };
        let Some(at) = shown else {
            return;
        };
        // The previous frame can remain visible during a seek or a restart.
        let on_path = if dir {
            cursor <= at && at < last
        } else {
            last < at && at <= cursor
        };
        if on_path {
            self.dropped += last.abs_diff(at).saturating_sub(1) as u64;
            self.shown += 1;
            self.last = Some((at, dir));
        }
    }
}

// The pause menu advances in its own VM while the gameplay clock is
// stationary. Keep the original tick numbers and use the two recorded
// clocks to overlay only samples inside the current gameplay interval.
fn menu_at(
    info: &Info,
    pauses: &[(u64, usize)],
    game: &session::Tick,
    target: u64,
) -> Option<usize> {
    if game.scene().is_empty() || matches!(game.scene(), "pause" | "menu") {
        return None;
    }
    let n = pauses.partition_point(|(qpc, _)| *qpc <= target);
    let &(when, index) = pauses.get(n.checked_sub(1)?)?;
    // Never carry the final frame of a closed menu into a loading stall.
    (when > game.qpc && info.ticks[index].context != game.context
        && target - when <= info.frequency / 8).then_some(index)
}

impl Playback {
    // 010. Pausing Studio or changing speed while the game's menu is
    // advancing used to rewind to the start of the entire frozen tick.
    // Resume from the displayed pause sample, exactly once per clock start.
    fn origin(&mut self, info: &Info, first: usize, started: Instant) -> u64 {
        if let Some((at, index, qpc)) = self.clock_origin
            && at == started && index == first
        {
            return qpc;
        }
        let game = &info.ticks[first];
        let mut qpc = game.qpc;
        if let Some((owner, index, detail)) = &self.pause_frame
            && self.pause_for == Some(*owner)
            && *owner == (game.context, game.tick)
            && let Some(menu) = info.ticks.get(*index)
            && (menu.context, menu.tick) == (detail.context, detail.tick)
            && menu.context != game.context && menu.scene() == "pause"
        {
            qpc = qpc.max(menu.qpc);
        }
        self.clock_origin = Some((started, first, qpc));
        qpc
    }

    pub(super) fn pause_detail(&self, game: &Detail) -> Option<&Detail> {
        let (owner, _, menu) = self.pause_frame.as_ref()?;
        (*owner == (game.context, game.tick) && self.pause_for == Some(*owner)).then_some(menu)
    }

    pub(super) fn accept_pause(&mut self, index: usize, detail: Option<Detail>) {
        if self.pause_pending != Some(index) { return; }
        self.pause_pending = None;
        if let (Some(owner), Some(detail)) = (self.pause_for, detail) {
            self.pause_frame = Some((owner, index, detail));
        }
    }

    pub(super) fn pause(&mut self) {
        self.meter.last = None;
        self.meter.cadence.stop();
        self.clock_origin = None;
        self.advanced_frame = None;
        self.ahead.clear();
    }

    fn fill(&mut self, indices: &[usize], cursor: usize, reverse: bool, tx: &mpsc::SyncSender<Work>) {
        // Refill in groups instead of waking the UI once per decoding job.
        if self.ahead.len() > LOOKAHEAD / 2
            || self.ahead.values().any(|f| matches!(f, Prepared::Pending { .. }))
        {
            return;
        }
        let mut requests = Vec::new();
        for step in 1..=LOOKAHEAD {
            let pos = if reverse { cursor.checked_sub(step) } else { cursor.checked_add(step) };
            let Some(&index) = pos.and_then(|p| indices.get(p)) else { break };
            if let std::collections::btree_map::Entry::Vacant(entry) = self.ahead.entry(index) {
                let ticket = Arc::new(());
                requests.push((index, Arc::downgrade(&ticket)));
                entry.insert(Prepared::Pending { _ticket: ticket });
            }
        }
        if !requests.is_empty() && tx.try_send(Work::Ahead(Batch(requests))).is_err() {
            self.ahead.retain(|_, f| !matches!(f, Prepared::Pending { .. }));
        }
    }
}
impl App {
    pub(super) fn jump_playback(&mut self, backwards: bool, percent: bool) {
        let Some(info) = &self.info else { return };
        let Some(&current) = self.indices.get(self.cursor) else { return };
        let last = self.indices.len() - 1;
        let time = |pos: usize| info.ticks[self.indices[pos]].qpc;
        let delta = if percent {
            let duration = time(last).saturating_sub(time(0));
            ((u128::from(duration) * u128::from(self.settings.ui.jump_percent) + 50) / 100) as u64
        } else {
            info.frequency.saturating_mul(u64::from(self.settings.ui.jump_seconds))
        };
        let now = info.ticks[current].qpc;
        let target = if backwards { now.saturating_sub(delta) } else { now.saturating_add(delta) };
        // Use the nearest recorded sample in the active context. Always
        // advance at least one tick across a gap or identical timestamps.
        let right = self.indices.partition_point(|&i| info.ticks[i].qpc < target);
        let nearest = if right == 0 {
            0
        } else if right > last || target >= time(last) {
            last
        } else if time(right - 1).abs_diff(target) < time(right).abs_diff(target) {
            right - 1
        } else {
            right
        };
        let next = if backwards {
            nearest.min(self.cursor.saturating_sub(1))
        } else {
            nearest.max((self.cursor + 1).min(last))
        };
        self.held = None;
        if self.cursor == next { return }
        // Reset prefetch and the dropped-frame baseline without toggling Play.
        self.playback.pause();
        self.audio.stop();
        self.cursor = next;
        self.play_cursor = next;
        self.play_at = Instant::now();
    }

    fn direction(&self) -> Option<bool> {
        if self.unscoped_only() {
            return None;
        }
        if self.playing {
            Some(false)
        } else {
            self.held.map(|h| h.reverse)
        }
    }

    // After loading, several recorded ticks can fall between two repaints.
    // Present them in order while the delay fits in the prefetch window and
    // is at most 100 ms of wall time. Never move a timestamp, invent a tick
    // or reset the playback clock. Longer stalls still catch up immediately.
    fn due_position(&mut self, info: &Info, target: f64, frame: u64) -> usize {
        let due = self.indices
            .partition_point(|&i| info.ticks[i].qpc as f64 <= target)
            .saturating_sub(1)
            .max(self.play_cursor)
            .min(self.indices.len() - 1);
        if !self.showing(panels::View::Positions) || self.speed > 1. || due <= self.cursor || info.frequency == 0 {
            return due;
        }
        let Some((last, false)) = self.playback.meter.last else { return due };
        if last < self.play_cursor || last > self.cursor {
            return due;
        }
        // A second layout pass can run without a screen presentation.
        if self.playback.advanced_frame == Some(frame) {
            return self.cursor;
        }
        self.playback.advanced_frame = Some(frame);
        let first_unshown = last + 1;
        let deadline = info.ticks[self.indices[first_unshown]].qpc as f64;
        if due - last <= LOOKAHEAD && target - deadline <= info.frequency as f64 * self.speed * 0.1 {
            return first_unshown.max(self.cursor);
        }
        due
    }

    pub(super) fn clock(&mut self, ctx: &egui::Context, info: &Info) {
        if !self.playing {
            return;
        }
        // A cold sound can finish on a later repaint. Keep pumping the UI,
        // but do not charge that wait against subsequent recorded ticks.
        let waiting = self.audio.waiting();
        if waiting {
            self.play_cursor = self.cursor;
            self.play_at = Instant::now();
        }
        let Some(&first) = self.indices.get(self.play_cursor) else {
            self.playing = false;
            return;
        };
        let target = self.playback.origin(info, first, self.play_at) as f64
            + self.play_at.elapsed().as_secs_f64() * self.speed * info.frequency as f64;
        if !waiting {
            self.cursor = self.due_position(info, target, ctx.cumulative_frame_nr());
        }
        let game = &info.ticks[self.indices[self.cursor]];
        let pauses = self.playback.pauses.get_or_insert_with(|| {
            let mut frames: Vec<_> = info.ticks.iter().enumerate()
                .filter(|(_, t)| t.scene() == "pause")
                .map(|(i, t)| (t.qpc, i)).collect();
            frames.sort_unstable();
            frames
        });
        // A pause belonging to a later gameplay tick must not cover a
        // preceding tick while the display catches up.
        let catching_up = self.indices.get(self.cursor + 1)
            .is_some_and(|&i| info.ticks[i].qpc as f64 <= target);
        if !catching_up && let Some(index) = menu_at(info, pauses, game, target as u64) {
            let owner = (game.context, game.tick);
            if self.playback.pause_for != Some(owner) {
                self.playback.pause_pending = None;
                self.playback.pause_frame = None;
            }
            self.playback.pause_for = Some(owner);
            if self.playback.pause_pending.is_none()
                && self.playback.pause_frame.as_ref().is_none_or(|(_, i, _)| *i != index)
                && self.tx.try_send(Work::PauseFrame(index)).is_ok()
            {
                self.playback.pause_pending = Some(index);
            }
        } else {
            self.playback.pause_for = None;
            self.playback.pause_pending = None;
            self.playback.pause_frame = None;
        }
        if self.sync_playback_mute() {
            self.audio.play(
                info,
                self.context,
                info.ticks[self.indices[self.cursor]].tick,
                &self.settings,
            );
            if self.audio.waiting() {
                ctx.request_repaint_after(Duration::from_millis(4));
                return;
            }
        }
        // Wake in time for the next deadline. While waiting, a ready worker
        // reply may also trigger a repaint without advancing the timeline.
        let delay = self.indices.get(self.cursor + 1).map_or(0.008, |&index| {
            (info.ticks[index].qpc as f64 - target) / (self.speed * info.frequency.max(1) as f64)
        });
        ctx.request_repaint_after(Duration::from_secs_f64(delay.clamp(0.001, 0.016)));
    }

    pub(super) fn accept_ahead(&mut self, index: usize, result: Option<(Detail, pages::Textures)>) {
        let Some(frame) = self.playback.ahead.get_mut(&index) else {
            return;
        };
        if !matches!(frame, Prepared::Pending { .. }) {
            return;
        }
        *frame = match result {
            Some((d, textures)) if d.context == self.context
                && self.info.as_ref().and_then(|i| i.ticks.get(index))
                    .is_some_and(|t| (t.context, t.tick) == (d.context, d.tick)) =>
                Prepared::Ready(d, textures),
            // Retry normally only if selected. A speculative read failure
            // must not interrupt playback of an unrelated tick.
            _ => Prepared::Failed,
        };
    }

    pub(super) fn present(&mut self, info: &Info) {
        let Some(&idx) = self.indices.get(self.cursor) else {
            return;
        };
        if self.playback.pause_for.is_some_and(|owner| owner != (self.context, info.ticks[idx].tick)) {
            self.playback.pause_for = None;
            self.playback.pause_pending = None;
            self.playback.pause_frame = None;
        }
        if self.unscoped_only() {
            if self.cursor + 1 == self.indices.len() && !self.audio.waiting() {
                self.playing = false;
            }
            self.playback.pause();
            return;
        }
        let direction = self.direction();
        let prefetch = direction.filter(|_| !self.busy && self.speed <= 1.);
        // A jump or reversal drops obsolete tickets before enqueuing a
        // foreground seek. Keep a ready manual target, never wait for a
        // speculative read when scrubbing through unrelated ticks.
        let window = match prefetch {
            Some(true) => &self.indices[self.cursor.saturating_sub(LOOKAHEAD)..=self.cursor],
            Some(false) => &self.indices[self.cursor..(self.cursor + LOOKAHEAD + 1).min(self.indices.len())],
            None => &[][..],
        };
        self.playback.ahead.retain(|&index, frame| {
            window.contains(&index) || (index == idx && matches!(frame, Prepared::Ready(..)))
        });
        if !self.busy && self.requested != Some(idx)
            && !matches!(self.playback.ahead.get(&idx), Some(Prepared::Pending { .. }))
        {
            if let Some(Prepared::Ready(detail, textures)) = self.playback.ahead.remove(&idx) {
                self.detail = Some(detail);
                self.textures = textures;
                self.requested = Some(idx);
            } else {
                self.playback.ahead.clear();
                self.work(Work::Seek(idx));
                if self.busy {
                    self.requested = Some(idx);
                }
            }
        }
        let displayed = self
            .detail
            .as_ref()
            .filter(|d| d.context == self.context)
            .and_then(|d| {
                self.indices
                    .binary_search_by_key(&d.tick, |&i| info.ticks[i].tick)
                    .ok()
            });
        let positions = self.showing(panels::View::Positions);
        let meter = &mut self.playback.meter;
        let before = meter.last;
        let count = meter.dropped;
        meter.observe(self.cursor, displayed, direction);
        if direction != Some(false) || self.speed != 1. || !positions
            || self.playback.pause_for.is_some() || self.audio.waiting()
        {
            meter.cadence.stop();
        } else if let Some((shown, false)) = meter.last
            && displayed == Some(shown)
        {
            let hud_list = self.world.open && self.world.hud_tab && !self.world.sound_tab;
            meter.cadence.advance(info, &self.indices, shown, hud_list, Instant::now());
        }
        if let (Some((previous, dir)), Some((shown, _)), Some(now)) = (before, meter.last, direction)
            && dir == now
        {
            if meter.dropped != count {
                meter.timing.skip(info, &self.indices, previous, shown, self.playing && self.speed <= 1.);
            }
            if shown != previous {
                meter.timing.shown(shown, dir);
            }
            if displayed != Some(self.cursor) && self.cursor != shown {
                meter.timing.wait(self.cursor);
            }
        } else {
            meter.timing.clear_waits();
        }
        if displayed != Some(self.cursor) {
            return;
        }
        if self.playing && self.cursor + 1 == self.indices.len() && !self.audio.waiting() {
            self.playing = false;
            self.playback.pause();
            return;
        }
        if let Some(reverse) = prefetch {
            self.playback.fill(&self.indices, self.cursor, reverse, &self.tx);
        }
    }
    pub(super) fn dropped_readout(&mut self, ui: &mut egui::Ui) {
        let m = &mut self.playback.meter;
        let text = egui::RichText::new(format!("Dropped frames  {}", m.dropped)).monospace();
        let text = if m.dropped > 0 {
            text.color(ui.visuals().warn_fg_color)
        } else {
            text
        };
        let left = ui.cursor().left();
        ui.label(text).on_hover_ui(|ui| {
            ui.label(format!("{} frames advanced on screen. Counts recorded ticks skipped during playback or held arrows. Manual seeks, repeat redraws and gaps in the recording are excluded.", m.shown));
            m.cadence.explain(ui);
            if m.dropped > 0 { m.timing.explain(ui); }
        });
        let sample = ui.painter().layout_no_wrap(
            "Dropped frames  00000000".into(),
            egui::TextStyle::Monospace.resolve(ui.style()),
            ui.visuals().text_color(),
        );
        ui.add_space((left + sample.size().x - ui.cursor().left()).max(0.));
        if ui
            .small_button(crate::gui::i18n::tr("Reset counter"))
            .on_hover_text(crate::gui::i18n::tr("Reset the dropped frame counter"))
            .clicked()
        {
            m.dropped = 0;
            m.shown = 0;
            m.timing = Default::default();
            m.cadence = Default::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn issue_010_resuming_inside_a_pause_does_not_rewind_or_advance_twice() {
        let tick = |context, tick, qpc, scene: &str| session::Tick {
            context, tick, qpc,
            snapshot: Some(Arc::new(session::Snapshot { scene: scene.into(), ..Default::default() })),
            ..Default::default()
        };
        let info = Info {
            ticks: vec![tick(4, 25, 833, "pause"), tick(4, 26, 866, "pause"),
                tick(10, 14015, 0, "level15"), tick(10, 14016, 1636, "level15")],
            frequency: 1000, ..Default::default()
        };
        let mut playback = Playback::default();
        let at = Instant::now();
        assert_eq!(playback.origin(&info, 2, at), 0);
        playback.pause_for = Some((10, 14015));
        let menu = |tick| Detail {
            context: 4, tick, records: vec![], rng: vec![], state: None, state_phase: String::new(),
        };
        playback.pause_pending = Some(0);
        playback.accept_pause(0, Some(menu(25)));
        assert_eq!(playback.origin(&info, 2, at), 0);
        let resumed = at + Duration::from_secs(1);
        assert_eq!(playback.origin(&info, 2, resumed), 833);
        playback.pause_pending = Some(1);
        playback.accept_pause(1, Some(menu(26)));
        assert_eq!(playback.origin(&info, 2, resumed), 833);
        assert_eq!(playback.origin(&info, 3, resumed), 1636);
    }

    #[test]
    fn only_recorded_pause_frames_overlap_the_frozen_gameplay_tick() {
        let tick = |context, tick, qpc, scene: &str| session::Tick {
            context, tick, qpc,
            snapshot: Some(Arc::new(session::Snapshot { scene: scene.into(), ..Default::default() })),
            ..Default::default()
        };
        let mut info = Info::default();
        info.frequency = 1000;
        info.ticks = vec![tick(4, 1, 1033, "pause"), tick(4, 2, 1066, "pause"),
            tick(11, 416, 1000, "level18"), tick(11, 417, 1100, "level18")];
        let pauses = [(1033, 0), (1066, 1)];
        let lookup = |i: usize, t| menu_at(&info, &pauses, &info.ticks[i], t);
        assert_eq!(lookup(2, 1010), None);
        assert_eq!(lookup(2, 1040), Some(0));
        assert_eq!(lookup(2, 1080), Some(1));
        assert_eq!(lookup(2, 1340), None);
        assert_eq!(lookup(3, 1100), None);
        assert_eq!(lookup(0, 1070), None);
        assert_eq!(menu_at(&info, &[], &info.ticks[2], 1040), None);
    }

    #[test]
    fn counts_skipped_presentations_not_redraws_or_seeks() {
        let mut m = Meter::default();
        for (cursor, shown) in [
            (10, 10),
            (11, 10),
            (12, 10),
            (12, 11),
            (12, 12),
            (16, 12),
            (16, 16),
            (16, 16),
        ] {
            m.observe(cursor, Some(shown), Some(false));
        }
        assert_eq!((m.dropped, m.shown), (3, 3));
        m.observe(1000, Some(16), None);
        m.observe(1000, Some(16), Some(false));
        m.observe(1001, Some(1001), Some(false));
        m.observe(1000, Some(1001), Some(true));
        m.observe(997, Some(997), Some(true));
        assert_eq!(m.dropped, 5);
    }
}
