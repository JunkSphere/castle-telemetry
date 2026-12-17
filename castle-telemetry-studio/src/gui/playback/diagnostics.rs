//! Classify only observed skips. A short recorded interval and a late
//! reader reply can coincide, so they are independent measurements.
use super::*;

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
