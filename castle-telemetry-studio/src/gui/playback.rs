//! Advance by the recording clock. A prepared frame is displayed only
//! when the clock reaches it, and never replaces a manual seek.
use super::*;

#[derive(Default)]
pub(super) struct Playback {
    ahead: Option<(usize, Detail, pages::Textures)>,
    fetching: Option<usize>,
    missed: Option<usize>,
    meter: Meter,
}

#[derive(Default)]
struct Meter {
    dropped: u64,
    shown: u64,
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

impl Playback {
    pub(super) fn pause(&mut self) {
        self.meter.last = None;
    }
}
impl App {
    fn direction(&self) -> Option<bool> {
        if self.tab == 5 {
            return None;
        }
        if self.playing {
            Some(false)
        } else {
            self.held.map(|h| h.reverse)
        }
    }

    pub(super) fn clock(&mut self, ctx: &egui::Context, info: &Info) {
        if !self.playing {
            return;
        }
        let Some(&first) = self.indices.get(self.play_cursor) else {
            self.playing = false;
            return;
        };
        let target = info.ticks[first].qpc as f64
            + self.play_at.elapsed().as_secs_f64() * self.speed * info.frequency as f64;
        let next = self
            .indices
            .partition_point(|i| info.ticks[*i].qpc as f64 <= target)
            .saturating_sub(1);
        self.cursor = next.max(self.play_cursor).min(self.indices.len() - 1);
        if self.sync_playback_mute() {
            self.audio.play(
                info,
                self.context,
                info.ticks[self.indices[self.cursor]].tick,
                self.settings.audio_gain,
                &self.settings.muted_sounds,
            );
        }
        // Wake in time for the next deadline. While waiting, a ready worker
        // reply may also trigger a repaint without advancing the timeline.
        let delay = self.indices.get(self.cursor + 1).map_or(0.008, |&index| {
            (info.ticks[index].qpc as f64 - target) / (self.speed * info.frequency.max(1) as f64)
        });
        ctx.request_repaint_after(Duration::from_secs_f64(delay.clamp(0.001, 0.016)));
    }

    pub(super) fn accept_ahead(&mut self, index: usize, result: Option<(Detail, pages::Textures)>) {
        if self.playback.fetching != Some(index) {
            return;
        }
        self.playback.fetching = None;
        if let Some((d, textures)) = result {
            if d.context == self.context {
                self.playback.ahead = Some((index, d, textures));
            }
        } else {
            // Read again normally if selected so an error is reported only
            // for a frame the viewer actually requested.
            self.playback.missed = Some(index);
        }
    }

    pub(super) fn present(&mut self, info: &Info) {
        let Some(&idx) = self.indices.get(self.cursor) else {
            return;
        };
        if self.tab == 5 {
            if self.cursor + 1 == self.indices.len() {
                self.playing = false;
            }
            self.playback.meter.last = None;
            return;
        }
        if !self.busy && self.requested != Some(idx) {
            if let Some((_, detail, textures)) = self.playback.ahead.take_if(|(i, _, _)| *i == idx)
            {
                self.detail = Some(detail);
                self.textures = textures;
                self.requested = Some(idx);
            } else if self.playback.fetching != Some(idx) {
                self.playback.ahead = None;
                self.requested = Some(idx);
                self.work(Work::Seek(idx));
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
        let direction = self.direction();
        self.playback
            .meter
            .observe(self.cursor, displayed, direction);
        if displayed != Some(self.cursor) {
            return;
        }
        if self.playing && self.cursor + 1 == self.indices.len() {
            self.playing = false;
            self.playback.meter.last = None;
        }
        // Keep a single, cancellable frame ahead of normal-speed playback.
        // Fast shuttling already jumps over frames, so request its target only.
        let Some(reverse) = direction else {
            return;
        };
        if self.busy || self.speed > 1. || self.playback.fetching.is_some() {
            return;
        }
        let next = if reverse {
            self.cursor.checked_sub(1)
        } else {
            self.cursor.checked_add(1)
        };
        let Some(&index) = next.and_then(|pos| self.indices.get(pos)) else {
            return;
        };
        if self.playback.missed != Some(index)
            && self
                .playback
                .ahead
                .as_ref()
                .is_none_or(|(i, _, _)| *i != index)
            && self.tx.try_send(Work::Ahead(index)).is_ok()
        {
            self.playback.ahead = None;
            self.playback.fetching = Some(index);
            self.playback.missed = None;
        }
    }
    pub(super) fn dropped_readout(&mut self, ui: &mut egui::Ui) {
        let m = &mut self.playback.meter;
        let text = egui::RichText::new(format!("Dropped frames  {}", m.dropped)).monospace();
        let text = if m.dropped > 0 {
            text.color(Color32::from_rgb(255, 197, 110))
        } else {
            text
        };
        ui.label(text).on_hover_text(format!(
            "{} frames advanced on screen. Counts recorded frames skipped during playback or held arrows, including at high speeds. Manual seeks, repeat redraws and gaps in the recording are excluded. Resets on context change.",m.shown));
        if ui
            .small_button("Reset counter")
            .on_hover_text("Reset the dropped frame counter")
            .clicked()
        {
            m.dropped = 0;
            m.shown = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
