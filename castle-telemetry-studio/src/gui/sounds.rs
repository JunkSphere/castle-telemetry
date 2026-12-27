use super::*;
mod preload;
use anyhow::{Result, ensure};
use castle_telemetry_studio::audio::{Bank, Clip, Cue};

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::c_void;
    type Handle = *mut c_void;
    unsafe extern "C" {
        fn ct_audio_open() -> Handle;
        fn ct_audio_close(d: Handle);
        fn ct_audio_pump(d: Handle, gain: f32, rate: f32);
        fn ct_audio_control(d: Handle, id: u64, action: i32, x: f32);
        fn ct_audio_start(
            d: Handle,
            id: u64,
            fmt: *const u8,
            data: *const u8,
            len: u32,
            packets: *const u32,
            n: u32,
            volume: f32,
            pan: f32,
            repeat: i32,
            asset: u64,
        ) -> i32;
    }
    pub(super) struct Output(Handle);
    impl Drop for Output {
        fn drop(&mut self) {
            unsafe { ct_audio_close(self.0) }
        }
    }
    impl Output {
        pub fn open() -> Result<Self> {
            let d = unsafe { ct_audio_open() };
            ensure!(
                !d.is_null(),
                "Could not open XAudio2 2.9 or a stereo output device"
            );
            Ok(Self(d))
        }
        pub fn control(&self, id: u64, op: i32, x: f32) {
            unsafe { ct_audio_control(self.0, id, op, x) }
        }
        pub fn pump(&self, volume: f32, rate: f32) {
            unsafe { ct_audio_pump(self.0, volume, rate) }
        }
        pub fn start(&self, id: u64, c: &Cue, s: &Clip, looping: bool, asset: u64) -> Result<()> {
            // The backend takes its own copy before returning.
            let hr = unsafe {
                ct_audio_start(
                    self.0,
                    id,
                    s.format.as_ptr(),
                    s.samples.as_ptr(),
                    s.samples.len().try_into()?,
                    s.packets.as_ptr(),
                    s.packets.len().try_into()?,
                    c.volume,
                    c.pan,
                    i32::from(looping),
                    asset,
                )
            };
            ensure!(hr == 0, "Audio start failed (0x{hr:08x})");
            Ok(())
        }
    }
}
#[cfg(windows)]
use win::Output;
#[cfg(not(windows))]
struct Output;
#[cfg(not(windows))]
impl Output {
    fn open() -> Result<Self> {
        anyhow::bail!("Sound output requires Windows")
    }
    fn control(&self, _: u64, _: i32, _: f32) {}
    fn pump(&self, _: f32, _: f32) {}
    fn start(&self, _: u64, _: &Cue, _: &Clip, _: bool, _: u64) -> Result<()> {
        anyhow::bail!("Sound output requires Windows")
    }
}

// Resume directly from the immutable audio index instead of retaining or
// forwarding a queue of events that could outlive a stop, seek or tab switch.
#[derive(Clone, Copy)]
struct Pending {
    context: u32,
    target: u64,
    restart: bool,
    consumed: usize,
}

#[derive(Default)]
pub(super) struct Player {
    bank: Option<Bank>, // manual previews only
    cache: preload::Cache,
    pending: Option<Pending>,
    output: Option<Output>,
    // A token identifies a cached clip throughout this device's lifetime.
    // Never truncate the SHA-256 or derive it from the game object handle.
    tokens: BTreeMap<String, u64>,
    silenced: BTreeSet<String>,
    rate: Option<f32>,
    last: Option<(u32, u64)>,
    notice: String,
    disabled: bool,
    library: SoundList,
    requests: visibility_filter::Filter<String>,
    selected_request: Option<(u32, u64, usize)>,
}
fn id(c: &Cue) -> u64 {
    if c.music() {
        0
    } else {
        u32::from_str_radix(c.object.trim_start_matches("0x"), 16).unwrap_or(0) as u64 + 1
    }
}
fn cues_between(
    info: &Info,
    context: u32,
    previous: Option<u64>,
    tick: u64,
) -> impl Iterator<Item = &Cue> {
    let first = previous.map_or(tick, |t| t.saturating_add(1)).min(tick);
    info.audio
        .range((context, first)..=(context, tick))
        .filter(move |((_, t), _)| Some(*t) != previous)
        .flat_map(|(_, v)| v)
}

// A loop can outlive its starting scene. Recover only the active loop in
// this gameplay context. There is no recorded sample position.
fn music_loop_request(info: &Info, context: u32, tick: u64) -> Option<(u64, &Cue)> {
    let mut removed = BTreeSet::new();
    for (&(_, t), cues) in info.audio.range((context, 0)..=(context, tick)).rev() {
        for cue in cues.iter().rev() {
            match cue.action.as_str() {
                "music_clear" | "music_stop" => return None,
                "music_unregister" => {
                    removed.insert(cue.track?);
                }
                "music_start" => {
                    return (cue.repeat && !removed.contains(&cue.track?)).then_some((t, cue));
                }
                _ => {}
            }
        }
    }
    None
}

impl Player {
    pub(super) fn active(&self) -> bool {
        self.last.is_some() || self.waiting()
    }
    pub(super) fn waiting(&self) -> bool {
        self.pending.is_some()
    }
    pub(super) fn stop(&mut self) {
        if let Some(d) = &self.output {
            d.control(0, 0, 0.)
        }
        self.pending = None;
        self.last = None;
    }
    fn apply(&mut self, c: &Cue, gain: f32, playback: Option<&BTreeSet<String>>) -> Result<()> {
        let key = id(c);
        if !c.start() {
            if let Some(d) = &self.output {
                match c.action.as_str() {
                    "music_stop" | "music_clear" | "stop" => d.control(key, 1, 0.),
                    "pan" | "volume" => {
                        if let Some(v) = c.arg {
                            let pan = c.action == "pan";
                            d.control(
                                key,
                                if pan { 3 } else { 2 },
                                (v as f32 / 100.).clamp(if pan { -1. } else { 0. }, 1.),
                            );
                        }
                    }
                    _ => {}
                }
            }
            return Ok(());
        }
        if (c.repeat || c.music())
            && let Some(d) = &self.output
        {
            d.control(key, 1, 0.)
        }
        // A muted loop or music replacement still ends the previous voice on
        // this object. Pan, volume and stop events always go through as recorded.
        if playback.is_some_and(|m| m.contains(&c.id)) {
            return Ok(());
        }
        ensure!(c.linked, "Sound object had no confirmed attachment");
        ensure!(identified(c), "No recorded asset hash for {}", c.asset);
        if playback.is_none() {
            self.cache.preview(&c.id, &mut self.bank)?;
        }
        let clip = self.cache.get(&c.id)?;
        if self.output.is_none() {
            match Output::open() {
                Ok(d) => self.output = Some(d),
                Err(e) => {
                    self.disabled = true;
                    return Err(e);
                }
            }
        }
        let out = self.output.as_ref().unwrap();
        out.pump(gain, self.rate.unwrap_or(1.));
        // Live voices retain their token even when the prepared clip is evicted.
        let asset = if playback.is_some() {
            let next = self.tokens.len() as u64 + 1;
            *self.tokens.entry(c.id.clone()).or_insert(next)
        } else {
            0
        };
        out.start(key, c, clip, playback.is_some() && c.repeat, asset)
    }
    fn silence_new_mutes(&mut self, muted: &BTreeSet<String>) {
        if self.silenced == *muted {
            return;
        }
        if let Some(out) = &self.output {
            for name in muted.difference(&self.silenced) {
                if let Some(&token) = self.tokens.get(name) {
                    out.control(token, 4, 0.);
                }
            }
        }
        self.silenced.clone_from(muted);
    }
    fn warm(&mut self, info: &Info, ctx: u32, tick: u64, settings: &Settings) {
        if self.disabled || self.waiting() {
            return;
        }
        // Inspect a short range in this context only. Loading a digest
        // never schedules a voice or infers a song from a level name.
        let ids = info.audio.range((ctx, tick)..=(ctx, tick.saturating_add(180)))
            .flat_map(|(_, cues)| cues)
            .take(256)
            .filter(|cue| identified(cue) && !settings.muted_sounds.contains(&cue.id))
            .map(|cue| cue.id.as_str());
        self.cache.warm(ids);
    }
    fn dispatch(&mut self, cue: &Cue, settings: &Settings) -> bool {
        // Output setup can fail halfway through a batch. Never park the
        // clock on a later clip if the device is already unavailable.
        if self.disabled {
            return true;
        }
        let muted = &settings.muted_sounds;
        // Do not stop or replace an existing voice until we can dispatch
        // this cue. Failures are reported once at its recorded position.
        if identified(cue) && !muted.contains(&cue.id) && !self.cache.ready(&cue.id) {
            return false;
        }
        if let Err(err) = self.apply(cue, settings.audio_gain, Some(muted)) {
            self.notice = err.to_string();
        }
        true
    }
    pub(super) fn play(&mut self, info: &Info, ctx: u32, tick: u64, settings: &Settings) {
        if self.disabled {
            return;
        }
        if self.last.is_some_and(|(last, t)| ctx != last || tick < t)
            || self.pending.is_some_and(|p| ctx != p.context || tick < p.target)
        {
            self.stop();
        }
        self.cache.poll();
        if let Some(d) = &self.output {
            d.pump(settings.audio_gain, self.rate.unwrap_or(1.))
        }
        while self.last != Some((ctx, tick)) {
            let previous = self.last.map(|(_, t)| t);
            let mut batch = self.pending.take().unwrap_or(Pending {
                context: ctx,
                target: tick,
                restart: previous.is_none() && settings.restart_music_mid_level,
                consumed: 0,
            });
            if batch.restart && settings.restart_music_mid_level
                && let Some((start, cue)) = music_loop_request(info, ctx, batch.target)
                && start < batch.target
                && !self.dispatch(cue, settings)
            {
                self.pending = Some(batch);
                return;
            }
            batch.restart = false;
            for cue in cues_between(info, ctx, previous, batch.target).skip(batch.consumed) {
                if !self.dispatch(cue, settings) {
                    self.pending = Some(batch);
                    return;
                }
                batch.consumed += 1;
            }
            self.last = Some((ctx, batch.target));
        }
        self.warm(info, ctx, tick.saturating_add(1), settings);
    }
}
// A preference belongs to the exact audio asset. Two versions can share
// a name, and the script can reuse the same object for unrelated sounds.
fn identified(c: &Cue) -> bool {
    c.start() && c.linked && c.id.len() == 64 && c.id.bytes().all(|b| b.is_ascii_hexdigit())
}
fn set_audible(muted: &mut BTreeSet<String>, c: &Cue, enabled: bool) {
    if !identified(c) {
        return;
    }
    if enabled {
        muted.remove(&c.id);
    } else if !muted.contains(&c.id) {
        muted.insert(c.id.clone());
    }
}
fn matches_visibility(filter: &visibility_filter::Filter<String>, c: &Cue) -> bool {
    !filter.active() || (identified(c) && filter.includes(&c.id))
}
fn sound_switch(ui: &mut egui::Ui, muted: &mut BTreeSet<String>, c: &Cue) -> bool {
    let available = identified(c);
    let mut enabled = available && !muted.contains(&c.id);
    let changed = ui.add_enabled(available, egui::Checkbox::new(&mut enabled, ""))
        .on_hover_text(crate::gui::i18n::tr("Include this sound in playback for every recording. Preview once works even when muted."))
        .on_disabled_hover_text(crate::gui::i18n::tr("No matching audio reference was recorded."))
        .changed();
    if changed {
        set_audible(muted, c, enabled);
    }
    if defaults::compact(ui, available && !enabled, crate::gui::i18n::tr("Unmute this sound in every recording.")) {
        set_audible(muted, c, true);
        return true;
    }
    changed
}
fn all_switch<'a>(
    ui: &mut egui::Ui,
    muted: &mut BTreeSet<String>,
    cues: impl Iterator<Item = &'a Cue> + Clone,
) {
    let available = cues.filter(|c| identified(c));
    let mut on = false;
    let mut off = false;
    for c in available.clone() {
        if muted.contains(&c.id) {
            off = true
        } else {
            on = true
        }
        if on && off {
            break;
        }
    }
    let mut enabled = on && !off;
    if ui.add_enabled(on||off,egui::Checkbox::new(&mut enabled,crate::gui::i18n::tr("All")).indeterminate(on&&off))
        .on_hover_text(crate::gui::i18n::tr("Change only the sounds in this filtered list. The choice applies wherever the same audio appears."))
        .on_disabled_hover_text(crate::gui::i18n::tr("No identified sounds in this list."))
        .changed() {
        for cue in available { set_audible(muted,cue,enabled); }
    }
}
impl App {
    // Check before dispatch and again after the UI, since the speed selector
    // and imported preferences can change the rate after the clock has run.
    pub(super) fn sync_playback_mute(&mut self) -> bool {
        // A Windows profile may request audio. Skip both dispatch and paused
        // preloading when the viewer has no output backend.
        if !self.windows_integration {
            return false;
        }
        // An uncached visual frame sets busy while the worker reads it.
        // The indexed audio timeline can keep playing during that read.
        let audible = self.playing
            && self.settings.play_sounds
            && (self.speed <= 1. || self.settings.match_sound_speed);
        let rate = audible.then_some(if self.settings.match_sound_speed {
            self.speed.clamp(0.25, 8.) as f32
        } else {
            1.
        });
        if audible {
            self.audio.silence_new_mutes(&self.settings.muted_sounds);
            // Move existing voices to the new rate without replaying a start
            // event, even if the clock still points at the same tick.
            if rate != self.audio.rate
                && let (Some(output), Some(ratio)) = (&self.audio.output, rate)
            {
                output.pump(self.settings.audio_gain, ratio);
            }
        }
        self.audio.rate = rate;
        if !audible && self.audio.active() {
            // Destroy all queued voices and forget the last audible tick.
            // A later resume can restart a loop only when opted in.
            // Explicit previews have no playback cursor and stay independent.
            self.audio.stop();
        }
        if !self.playing && self.settings.play_sounds
            && (self.speed <= 1. || self.settings.match_sound_speed)
            && let Some(info) = self.info.as_ref()
            && let Some(t) = self.indices.get(self.cursor).and_then(|&i| info.ticks.get(i))
        {
            // Prepare the selected tick and nearby requests while paused.
            self.audio.cache.poll();
            self.audio.warm(info, self.context, t.tick, &self.settings);
        }
        audible
    }

    fn sound_controls(&mut self, ui: &mut egui::Ui, compact: bool) {
        if self.windows_integration {
            self.sound_playback_controls(ui, compact);
        } else {
            ui.weak(crate::gui::i18n::tr("Sound output requires Windows"));
        }
        if self.info.as_ref().is_some_and(|info| info.audio.is_empty()) {
            ui.label(crate::gui::i18n::tr("This recording has no tick-scoped sound events. Enable sounds=1 for a new recording."));
        }
    }

    fn sound_playback_controls(&mut self, ui: &mut egui::Ui, compact: bool) {
        let d = defaults::settings();
        let width = ui.available_width();
        let checkbox = if compact && width < 225. {
            defaults::compact_checkbox
        } else {
            defaults::checkbox
        };
        ui.horizontal_wrapped(|ui| {
            if checkbox(
                ui,
                &mut self.settings.play_sounds,
                d.play_sounds,
                "Sound playback",
            ).changed()
            {
                self.audio.stop();
                self.audio.bank = None;
                self.audio.cache.reset_source();
                self.audio.disabled = false;
                self.audio.notice.clear();
            }
            if ui.available_rect_before_wrap().width() < 258. {
                ui.end_row();
            }
            ui.horizontal(|ui| {
                if compact {
                    ui.spacing_mut().item_spacing.x = 4.;
                    ui.spacing_mut().slider_width = (width - 148.).clamp(28., 100.);
                }
                ui.add(
                    egui::Slider::new(&mut self.settings.audio_gain, 0.0..=1.0)
                        .text(crate::gui::i18n::tr("Volume"))
                        .fixed_decimals(2),
                );
                if defaults::button(
                    ui,
                    self.settings.audio_gain != d.audio_gain,
                    format!("Restore volume to {:.0}%.", d.audio_gain * 100.),
                ) {
                    self.settings.audio_gain = d.audio_gain;
                }
            });
            if ui.button(crate::gui::i18n::tr("Stop sounds")).clicked() {
                self.audio.stop();
                self.playing = false;
            }
            if ui.available_rect_before_wrap().width() < 180. {
                ui.end_row();
            }
            ui.horizontal(|ui| {
                ui.small(format!("Muted sounds ({})", self.settings.muted_sounds.len()));
                if defaults::button(
                    ui,
                    self.settings.muted_sounds != d.muted_sounds,
                    crate::gui::i18n::tr("Unmute every saved sound, including sounds outside this list."),
                ) {
                    self.settings.muted_sounds.clone_from(&d.muted_sounds);
                }
            });
        });
        if let Some(d) = &self.audio.output {
            d.pump(self.settings.audio_gain, self.audio.rate.unwrap_or(1.))
        }
        checkbox(
            ui,
            &mut self.settings.match_sound_speed,
            d.match_sound_speed,
            "Match speed and pitch",
        ).on_hover_text(crate::gui::i18n::tr("Music and effects slow down and sound lower, or speed up and sound higher. Previews stay at 1×."));
        checkbox(
            ui,
            &mut self.settings.restart_music_mid_level,
            d.restart_music_mid_level,
            "Restart music mid-level",
        ).on_hover_text(crate::gui::i18n::tr("When starting or resuming playback after a loop began, play it from the beginning. Studio waits for the track if it is still loading. Leave this off to hear music only when playback reaches a recorded start."));
        if self.settings.play_sounds && self.settings.match_sound_speed {
            ui.weak(format!("Music and effects play at {}× with pitch changes.", self.speed));
        } else if self.settings.play_sounds && self.speed > 1. {
            ui.label(crate::gui::i18n::tr("Muted above 1×. Enable Match speed and pitch to hear fast playback."));
        } else if !compact {
            ui.weak(crate::gui::i18n::tr("By default, clips play at their original speed and mute above 1×. Seeking starts at the selected tick."));
        }
        if !compact {
            ui.weak(crate::gui::i18n::tr("These are game requests. Speaker output, in-game master settings and mixer limits are unknown. Only matching local pack files can play."));
        }
        if !self.audio.notice.is_empty() {
            ui.colored_label(ui.visuals().warn_fg_color, &self.audio.notice);
        }
    }
    pub(super) fn sounds(&mut self, ui: &mut egui::Ui) {
        self.sound_controls(ui, false);
        let can_play = self.windows_integration;
        let Some(info) = self.info.as_ref() else {
            return;
        };
        let Some(&idx) = self.indices.get(self.cursor) else {
            return;
        };
        let tick = info.ticks[idx].tick;
        let ctx = self.context;
        if info.audio.is_empty() {
            return;
        }
        let starts = |(_, v): &(&(u32, u64), &Vec<Cue>)| v.iter().any(|c| c.start());
        let prev = info.audio.range((ctx, 0)..(ctx, tick)).rev().find(starts);
        let next = info
            .audio
            .range((ctx, tick)..=(ctx, u64::MAX))
            .filter(|((_, t), _)| *t > tick)
            .find(starts);
        let last = info.ticks[self.indices.last().copied().unwrap_or(idx)].tick;
        ui.horizontal_wrapped(|ui| {
            // Right-align against this recording's last tick, so the seek
            // buttons keep their position as the tick gains digits.
            let digits = last.to_string().len();
            let label = egui::RichText::new(format!("Tick {tick:>digits$}")).monospace().strong();
            ui.add(egui::Label::new(label).extend());
            for (label, item) in [("Previous sound", prev), ("Next sound", next)] {
                if ui
                    .add_enabled(item.is_some(), egui::Button::new(crate::gui::i18n::tr(label)))
                    .clicked()
                    && let Some(((_, t), _)) = item
                    && let Ok(i) = self
                        .indices
                        .binary_search_by_key(t, |&i| info.ticks[i].tick)
                {
                    self.audio.stop();
                    self.cursor = i;
                    self.held = None;
                    self.playing = false;
                }
            }
        });
        if let Some((start, cue)) = music_loop_request(info, ctx, tick)
            && start < tick
        {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "Music loop requested at tick {start}   ·   Track {}   ·   {}",
                    cue.track.unwrap_or_default(), cue.asset
                )).on_hover_text(&cue.id);
                if let Ok(i) = self.indices.binary_search_by_key(&start, |&i| info.ticks[i].tick)
                    && ui.button(crate::gui::i18n::tr("Go to music start"))
                        .on_hover_text(if can_play {
                            crate::gui::i18n::tr("Jump to the recorded request and press Play to hear the track from the start.")
                        } else {
                            cue.asset.as_str()
                        })
                        .clicked()
                {
                    self.audio.stop();
                    self.cursor = i;
                    self.held = None;
                    self.playing = false;
                }
            });
        }
        ui.separator();
        let reset = can_play
            && self.audio.requests.show(ui, self.settings.muted_sounds.iter().cloned());
        let Some(cues) = info.audio.get(&(ctx, tick)) else {
            ui.weak(crate::gui::i18n::tr("No audio requests on this tick."));
            return;
        };
        let visible: Vec<_> = cues.iter().enumerate()
            .filter(|(_, cue)| matches_visibility(&self.audio.requests, cue))
            .collect();
        if visible.is_empty() {
            ui.weak(crate::gui::i18n::tr("No matching sound starts. Show all includes unavailable sounds and control events."));
            return;
        }
        if can_play && visible.iter().any(|(_, cue)| cue.start()) {
            all_switch(ui, &mut self.settings.muted_sounds, visible.iter().map(|&(_, cue)| cue));
        }
        let selected = visible.iter().position(|&(i, _)| self.audio.selected_request == Some((ctx, tick, i)));
        let moved = list_focus::moved(ui.ctx(), "sound-requests", selected, visible.len());
        if let Some(next) = moved {
            self.audio.selected_request = Some((ctx, tick, visible[next].0));
        }
        // A request stays one row even with a long asset name, sequence,
        // control argument or a very small recorded pan value.
        let mut scroll = egui::ScrollArea::both().auto_shrink([false, true]);
        if reset {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show(ui, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            for (pos, (i, cue)) in visible.into_iter().enumerate() {
                let row = ui.horizontal(|ui| {
                    let changed = can_play
                        && cue.start()
                        && sound_switch(ui, &mut self.settings.muted_sounds, cue);
                    let selected = self.audio.selected_request == Some((ctx, tick, i));
                    let seq = egui::RichText::new(format!("#{}", cue.seq)).monospace();
                    if ui.selectable_label(selected, seq).clicked() || changed {
                        self.audio.selected_request = Some((ctx, tick, i));
                        list_focus::claim(ui.ctx(), "sound-requests");
                    }
                    ui.strong(&cue.action);
                    if let Some(n) = cue.track {
                        ui.label(format!("Track {n}"));
                    }
                    ui.label(&cue.asset).on_hover_text(&cue.id);
                    if cue.start() {
                        if cue.repeat {
                            ui.label(crate::gui::i18n::tr("Loop"));
                        }
                        if !identified(cue) {
                            ui.weak(crate::gui::i18n::tr("Unavailable"));
                        } else if can_play
                            && ui.button(crate::gui::i18n::tr("Preview once")).clicked()
                        {
                            self.audio.selected_request = Some((ctx, tick, i));
                            list_focus::claim(ui.ctx(), "sound-requests");
                            self.held = None;
                            self.playing = false;
                            self.audio.stop();
                            self.audio.disabled = false;
                            self.audio.notice = self
                                .audio
                                .apply(cue, self.settings.audio_gain, None)
                                .err()
                                .map(|e| e.to_string())
                                .unwrap_or_default();
                        }
                        if !cue.music() {
                            ui.monospace(format!("Volume {}  ·  Pan {:+}", cue.volume, cue.pan))
                                .on_hover_text(crate::gui::i18n::tr("Volume runs from 0 to 1. Pan runs from −1 (left) to +1 (right)."));
                        }
                    } else if (!cue.music() || cue.action == "music_fade_out")
                        && let Some(arg) = cue.arg
                    {
                        ui.label(format!("{arg}"));
                    }
                });
                if moved == Some(pos) {
                    row.response.scroll_to_me(None);
                }
            }
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_summary_reserves_the_same_height_for_short_and_long_values() {
        let ctx = egui::Context::default();
        for width in [176., 300., 760.] {
            let height = |tick, requests| {
                let mut used = 0.;
                let mut out = ctx.run_ui(Default::default(), |ui| {
                    ui.set_width(width);
                    let top = ui.cursor().top();
                    request_summary(ui, tick, requests, u64::MAX, 12345);
                    used = ui.cursor().top() - top;
                });
                out.textures_delta.clear();
                used
            };
            let short = height(1, 0);
            assert!(short > 0.);
            assert_eq!(short, height(u64::MAX, 12345), "panel width {width}");
        }
    }

    fn music_session() -> Info {
        let mut info = Info::default();
        info.ticks = (202..=204)
            .map(|tick| session::Tick {
                tick,
                context: 10,
                qpc: tick,
                ..Default::default()
            })
            .collect();
        // Missing digests give a deterministic dispatch signal without a device.
        info.audio.insert((10,202), vec![Cue::parse(&serde_json::json!({
            "action":"music_start", "asset":"selected", "track":10, "args":[{"value":10},{"value":true}]
        }))]);
        info
    }

    #[test]
    fn restart_music_is_opt_in_for_new_and_existing_profiles() {
        let mut settings: Settings = serde_json::from_str(r#"{"play_sounds":true}"#).unwrap();
        assert!(!settings.restart_music_mid_level && !Settings::default().restart_music_mid_level);
        let info = music_session();
        let mut player = Player::default();
        player.play(&info, 10, 203, &settings);
        assert!(player.notice.is_empty() && player.bank.is_none() && player.cache.is_empty());
        player.stop();
        settings.restart_music_mid_level = true;
        let saved = serde_json::to_vec(&settings).unwrap();
        let restored: Settings = serde_json::from_slice(&saved).unwrap();
        player.play(&info, 10, 203, &restored);
        assert!(player.notice.contains("selected"));
    }

    #[test]
    fn default_playback_keeps_music_and_effects_crossed_during_loading() {
        let mut info = music_session();
        info.audio.insert((10, 205), vec![Cue::parse(&serde_json::json!({
            "action":"start", "asset":"effect", "attached":true
        }))]);
        let settings = Settings { play_sounds: true, ..Settings::default() };
        let mut player = Player::default();
        player.play(&info, 10, 201, &settings);
        player.play(&info, 10, 204, &settings);
        assert!(player.notice.contains("selected"));
        player.notice.clear();
        player.play(&info, 10, 204, &settings);
        assert!(player.notice.is_empty());
        player.play(&info, 10, 206, &settings);
        assert!(player.notice.contains("effect"));
        player.stop();
        player.notice.clear();
        player.play(&info, 10, 205, &settings);
        assert!(player.notice.contains("effect"));
    }

    #[test]
    fn opting_in_on_the_map_restores_only_the_active_loop_once() {
        let mut info = Info::default();
        info.audio.insert((11, 16), vec![Cue::parse(&serde_json::json!({
            "action":"music_start", "asset":"FLUTEY.wav", "track":10,
            "args":[{"value":10},{"value":true}]
        }))]);
        info.audio.insert((11, 156), vec![Cue::parse(&serde_json::json!({
            "action":"start", "asset":"old effect", "attached":true
        }))]);
        let mut player = Player::default();
        let mut settings = Settings { restart_music_mid_level: true, ..Settings::default() };
        player.play(&info, 11, 168, &settings);
        assert!(player.notice.contains("FLUTEY.wav"));
        player.notice.clear();
        player.play(&info, 11, 169, &settings);
        assert!(player.notice.is_empty());
        player.stop();
        info.audio.insert((11, 170), vec![Cue::parse(&serde_json::json!({
            "action":"music_stop"
        }))]);
        player.play(&info, 11, 171, &settings);
        assert!(player.notice.is_empty());
        player.play(&info, 11, 168, &settings);
        assert!(player.notice.contains("FLUTEY.wav"));
        player.notice.clear();
        player.stop();
        let cue = &mut info.audio.get_mut(&(11, 16)).unwrap()[0];
        cue.id = "ab".repeat(32);
        settings.muted_sounds.insert(cue.id.clone());
        player.play(&info, 11, 168, &settings);
        assert!(player.notice.is_empty() && player.bank.is_none());
    }

    #[test]
    fn selected_music_start_is_dispatched_once_before_a_slow_first_paint() {
        let ctx = egui::Context::default();
        let mut app = App::from_context(ctx.clone(), None);
        app.settings.play_sounds = true;
        app.speed = 1.;
        app.context = 10;
        app.indices = vec![0, 1, 2];
        let info = Arc::new(music_session());
        app.info = Some(info.clone());
        app.toggle_play();
        assert!(app.audio.notice.contains("selected"));
        assert_eq!(app.audio.last, Some((10, 202)));
        app.audio.notice.clear();
        app.clock(&ctx, &info);
        app.play_cursor = 2;
        app.clock(&ctx, &info);
        assert_eq!(app.audio.last, Some((10, 204)));
        assert!(app.audio.notice.is_empty());
        app.toggle_play();
        assert!(!app.audio.active());
    }

    #[test]
    fn loading_visual_frames_neither_cuts_off_music_nor_skips_audio_cues() {
        let ctx = egui::Context::default();
        let mut app = App::from_context(ctx.clone(), None);
        app.settings.play_sounds = true;
        app.playing = true;
        app.speed = 1.;
        app.context = 10;
        app.indices = vec![0, 1, 2];
        let mut info = music_session();
        info.audio.insert(
            (10, 203),
            vec![Cue::parse(&serde_json::json!({
                "action":"start", "attached":true, "asset":"effect"
            }))],
        );
        app.clock(&ctx, &info);
        assert!(app.audio.notice.contains("selected"));
        app.busy = true; // present() queued a visual seek after clock().
        assert!(app.sync_playback_mute());
        assert_eq!(app.audio.last, Some((10, 202)));
        app.play_cursor = 2;
        app.clock(&ctx, &info);
        assert_eq!(app.audio.last, Some((10, 204)));
        assert!(app.audio.notice.contains("effect"));
        app.audio.notice.clear();
        app.busy = false;
        app.clock(&ctx, &info);
        assert!(app.audio.notice.is_empty());
        app.playing = false;
        assert!(!app.sync_playback_mute());
        assert!(!app.audio.active());
    }

    #[test]
    fn loop_request_tracks_context_order_and_replacement() {
        let mut info = Info::default();
        for (ctx, tick, action, track, repeat) in [
            (10, 202, "music_clear", 0, false),
            (10, 202, "music_start", 10, true),
            (10, 205, "music_unregister", 9, false),
            (11, 206, "music_clear", 0, false),
            (10, 207, "start", 2, false),
            (10, 220, "music_unregister", 10, false),
            (10, 309, "music_start", 10, true),
            (10, 414, "music_start", 50, true),
            (10, 609, "music_stop", 0, false),
            (10, 801, "music_start", 10, true),
            (10, 911, "music_start", 3, false),
            (10, 1591, "music_start", 10, true),
            (10, 1591, "music_clear", 0, false),
        ] {
            info.audio
                .entry((ctx, tick))
                .or_default()
                .push(Cue::parse(&serde_json::json!({
                    "action":action,"track":track,"args":[{"value":track},{"value":repeat}]
                })));
        }
        let start = |ctx, t| music_loop_request(&info, ctx, t).map(|(s, _)| s);
        assert_eq!(start(10, 201), None);
        assert_eq!(start(10, 219), Some(202));
        assert_eq!(start(11, 219), None);
        assert_eq!(start(10, 220), None);
        assert_eq!(start(10, 413), Some(309));
        assert_eq!(start(10, 500), Some(414));
        assert_eq!(start(10, 609), None);
        assert_eq!(start(10, 912), None);
        assert_eq!(start(10, 1591), None);
    }

    #[test]
    fn fast_playback_stops_audio_and_resumes_without_replaying_missed_cues() {
        let ctx = egui::Context::default();
        let mut app = App::from_context(ctx.clone(), None);
        app.settings = Settings::default();
        app.settings.play_sounds = true;
        app.settings.audio_gain = 0.42;
        app.context = 10;
        app.playing = true;
        app.indices = vec![0, 1, 2];
        let mut info = Info::default();
        info.ticks = (1..=3)
            .map(|tick| session::Tick {
                tick,
                context: 10,
                qpc: tick,
                ..Default::default()
            })
            .collect();
        // With a zero test clock frequency, play_cursor selects the exact tick.
        // Unlinked events flag accidental dispatch without opening an audio device.
        info.audio.insert(
            (10, 2),
            vec![Cue::parse(&serde_json::json!({"action":"start"}))],
        );
        app.speed = 1.;
        app.clock(&ctx, &info);
        assert_eq!(app.audio.last, Some((10, 1)));
        app.speed = 2.;
        // A menu change after clock dispatch must silence active voices immediately.
        assert!(!app.sync_playback_mute());
        assert!(!app.audio.active());
        app.play_cursor = 1;
        for speed in [1.01, 2., 4., 8.] {
            app.speed = speed;
            app.clock(&ctx, &info);
            assert!(!app.audio.active());
            assert!(app.audio.notice.is_empty());
        }
        app.speed = 1.;
        app.play_cursor = 2;
        app.clock(&ctx, &info);
        assert_eq!(app.audio.last, Some((10, 3)));
        assert!(app.audio.notice.is_empty());
        assert!(app.settings.play_sounds);
        assert_eq!(app.settings.audio_gain, 0.42);
        app.speed = 0.5;
        assert!(app.sync_playback_mute());
        app.settings.play_sounds = false;
        for speed in [4., 1., 0.25] {
            app.speed = speed;
            app.clock(&ctx, &info);
            assert!(!app.audio.active());
            assert!(!app.settings.play_sounds);
        }
    }

    #[test]
    fn speed_and_pitch_follow_the_clock_without_restarting_music() {
        let ctx = egui::Context::default();
        let mut app = App::from_context(ctx.clone(), None);
        app.settings = Settings::default();
        assert!(!app.settings.match_sound_speed);
        app.settings.play_sounds = true;
        app.settings.match_sound_speed = true;
        app.playing = true;
        app.audio.last = Some((7, 1234));
        for speed in [0.25, 0.5, 1., 2., 4., 8., 0.5] {
            app.speed = speed;
            assert!(app.sync_playback_mute());
            assert_eq!(app.audio.rate, Some(speed as f32));
            assert_eq!(app.audio.last, Some((7, 1234)));
        }
        app.settings.match_sound_speed = false;
        assert!(app.sync_playback_mute());
        assert_eq!(app.audio.rate, Some(1.));
        app.speed = 4.;
        assert!(!app.sync_playback_mute());
        assert_eq!(app.audio.rate, None);
        assert!(!app.audio.active());
        app.settings.match_sound_speed = true;
        app.settings.play_sounds = false;
        assert!(!app.sync_playback_mute());
        app.playing = false;
        app.settings.play_sounds = true;
        assert!(!app.sync_playback_mute());
        assert_eq!(app.audio.rate, None);
    }

    #[test]
    fn sequential_sound_events_include_skipped_frames_once() {
        let mut info = Info::default();
        for (c, t, n) in [(10, 7, 1), (10, 8, 2), (10, 8, 3), (10, 12, 4), (15, 9, 5)] {
            info.audio
                .entry((c, t))
                .or_default()
                .push(Cue::parse(&serde_json::json!({"seq":n,"action":"start"})));
        }
        let run = |lo, hi| {
            cues_between(&info, 10, lo, hi)
                .map(|e| e.seq)
                .collect::<Vec<_>>()
        };
        assert_eq!(run(None, 8), [2, 3]);
        assert_eq!(run(Some(7), 12), [2, 3, 4]);
        assert!(run(Some(8), 8).is_empty());
        assert!(run(None, 11).is_empty());
    }
}

struct SoundRow {
    title: String,
    search: String,
    cue: Cue,
    ticks: Vec<u64>,
}
impl SoundRow {
    fn between(&self, lo: u64, hi: u64) -> &[u64] {
        let left = self.ticks.partition_point(|&t| t < lo);
        let right = self.ticks.partition_point(|&t| t <= hi);
        &self.ticks[left..right]
    }
}
#[derive(Default)]
struct SoundList {
    rows: Vec<SoundRow>,
    context: Option<u32>,
    max_requests: usize,
    selected: Option<usize>,
    filter: String,
    visibility: visibility_filter::Filter<String>,
    scope: u8,
    kind: u8,
    focused: bool,
    list_window: Option<(f32, f32)>,
}

fn request_summary(ui: &mut egui::Ui, tick: u64, requests: usize, last: u64, max_requests: usize) {
    // Measure the context once per layout, not the changing current tick.
    // On narrow panels both lines stay reserved even for a one-digit tick.
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let longest = format!("Tick {last}   ·   {max_requests} requests");
    let stacked = ui.painter().layout_no_wrap(longest, font.clone(), ui.visuals().text_color())
        .size().x > ui.available_width();
    let separator = if stacked { "\n" } else { "   ·   " };
    let widest = format!("Tick {last}{separator}{max_requests} requests");
    let height = ui.painter().layout(widest, font, ui.visuals().text_color(), ui.available_width()).size().y;
    ui.scope(|ui| {
        ui.set_min_height(height);
        let label = egui::RichText::new(format!("Tick {tick}{separator}{requests} requests"))
            .monospace().strong();
        ui.add(egui::Label::new(label).wrap())
            .on_hover_text(crate::gui::i18n::tr("Includes controls such as pan and stop. The list counts starts. Open the main Sounds view for the event order."));
    });
}

impl SoundList {
    fn visible(&self, lo: u64, hi: u64, tick: u64) -> Vec<(usize, usize, bool)> {
        let query = self.filter.to_lowercase();
        self.rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                if !matches_visibility(&self.visibility, &r.cue)
                    || self.kind == 1 && !r.cue.music()
                    || self.kind == 2 && r.cue.music()
                    || !query.split_whitespace().all(|part| r.search.contains(part))
                {
                    return None;
                }
                let ticks = r.between(lo, hi);
                (!ticks.is_empty()).then_some((i, ticks.len(), ticks.binary_search(&tick).is_ok()))
            })
            .collect()
    }

    fn navigate(&mut self, rows: &[(usize, usize, bool)], step: isize) -> Option<usize> {
        if !self.focused || step == 0 {
            return None;
        }
        let selected = self.selected?;
        let current = rows.iter().position(|r| r.0 == selected)?;
        let next = current.saturating_add_signed(step).min(rows.len() - 1);
        if current == next {
            return None;
        }
        self.selected = Some(rows[next].0);
        Some(next)
    }

    fn index(&mut self, info: &Info, ctx: u32) {
        if self.context == Some(ctx) {
            return;
        }
        let mut rows = BTreeMap::new();
        self.max_requests = 0;
        for ((_, t), events) in info.audio.range((ctx, 0)..=(ctx, u64::MAX)) {
            self.max_requests = self.max_requests.max(events.len());
            for c in events.iter().filter(|c| c.start()) {
                let key = (c.music(), c.asset.as_str(), c.id.as_str(), c.track);
                let r = rows.entry(key).or_insert_with(|| {
                    let title = if c.asset.is_empty() {
                        c.track
                            .map_or_else(|| "Unresolved sound".to_owned(), |n| format!("Track {n}"))
                    } else {
                        c.asset.clone()
                    };
                    SoundRow {
                        search: format!(
                            "{} {} {}",
                            title.to_lowercase(),
                            c.id.to_ascii_lowercase(),
                            if c.music() { "music" } else { "effect" }
                        ),
                        title,
                        cue: c.clone(),
                        ticks: Vec::new(),
                    }
                });
                if !r.cue.linked && c.linked {
                    r.cue = c.clone();
                }
                r.ticks.push(*t);
            }
        }
        self.rows = rows.into_values().collect();
        self.context = Some(ctx);
        self.visibility.clear();
        self.selected = None;
        self.focused = false;
        self.list_window = None;
    }
}
impl App {
    pub(super) fn sound_library(&mut self, ui: &mut egui::Ui, command: &str) {
        if self.info.is_none() || self.indices.get(self.cursor).is_none() {
            ui.weak(crate::gui::i18n::tr("Open a recording and choose a tick."));
            return;
        }
        self.sound_controls(ui, true);
        let can_play = self.windows_integration;
        let info = self.info.as_ref().unwrap();
        if info.audio.is_empty() {
            return;
        }
        let at = |i: usize| info.ticks[self.indices[i]].tick;
        let tick = at(self.cursor);
        let list = &mut self.audio.library;
        list.index(info, self.context);
        if ui.input(|i| i.pointer.any_pressed() || !i.focused) || ui.ctx().text_edit_focused() {
            list.focused = false;
        }
        ui.separator();
        let requests = info.audio.get(&(self.context, tick)).map_or(0, Vec::len);
        let last = at(self.indices.len() - 1);
        request_summary(ui, tick, requests, last, list.max_requests);
        let mut reset_scroll = false;
        ui.horizontal_wrapped(|ui| {
            for (id, name) in ["Scene", "Tick", "Context"].into_iter().enumerate() {
                reset_scroll |= ui
                    .selectable_value(&mut list.scope, id as u8, crate::gui::i18n::tr(name))
                    .changed();
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (id, name) in ["All types", "Music", "Effects"].into_iter().enumerate() {
                reset_scroll |= ui
                    .selectable_value(&mut list.kind, id as u8, crate::gui::i18n::tr(name))
                    .changed();
            }
        });
        let scene = self
            .scenes
            .iter()
            .find(|s| s.start <= self.cursor && self.cursor < s.end);
        let span = (at(0), last);
        let bounds = if list.scope == 2 {
            span
        } else {
            scene.map_or(span, |s| (at(s.start), at(s.end - 1)))
        };
        let (lo, hi) = if list.scope == 1 {
            (tick, tick)
        } else {
            bounds
        };
        ui.horizontal(|ui| {
            let spare = if list.filter.is_empty() { 0. } else { 50. };
            reset_scroll |= ui
                .add(
                    egui::TextEdit::singleline(&mut list.filter)
                        .hint_text(crate::gui::i18n::tr("Search names or SHA-256"))
                        .desired_width((ui.available_width() - spare).max(24.)),
                )
                .changed();
            if !list.filter.is_empty() && ui.small_button(crate::gui::i18n::tr("Clear")).clicked() {
                list.filter.clear();
                reset_scroll = true;
            }
        });
        reset_scroll |= can_play
            && list.visibility.show(ui, self.settings.muted_sounds.iter().cloned());
        let visible = list.visible(lo, hi, tick);
        let mut preview = None;
        let mut stop_preview = false;
        let mut jump = None;
        let step = list_focus::step(ui.ctx(), "sound-library");
        if step != 0 {
            list.focused = true;
        }
        let next_row = list.navigate(&visible, step);
        if can_play && defaults::checkbox(
            ui,
            &mut self.settings.sound_key_preview,
            defaults::settings().sound_key_preview,
            crate::gui::i18n::tr("Preview on ↑ / ↓"),
        )
        .on_hover_text(crate::gui::i18n::tr("While paused, select a row and use the list navigation shortcuts to hear the next sound."))
        .changed() && list.selected.is_some() {
            list.focused = true;
            list_focus::claim(ui.ctx(), "sound-library");
        }
        if let Some(i) = list.selected
            && let Some(r) = list.rows.get(i)
            && visible.iter().any(|v| v.0 == i)
        {
            ui.separator();
            ui.add(egui::Label::new(egui::RichText::new(&r.title).strong()).truncate())
                .on_hover_text(format!("{}\n{}", r.title, r.cue.id));
            if can_play && list.focused && command == "art_hide" {
                let audible = self.settings.muted_sounds.contains(&r.cue.id);
                set_audible(&mut self.settings.muted_sounds, &r.cue, audible);
            }
            if can_play
                && !self.playing
                && list.focused
                && (command == "art_play" || next_row.is_some() && self.settings.sound_key_preview)
            {
                // Moving onto an unavailable row must stop the previous preview too.
                stop_preview = true;
                if identified(&r.cue) {
                    preview = Some(r.cue.clone());
                }
            }
            let ticks = r.between(bounds.0, bounds.1);
            let prev = ticks
                .partition_point(|&t| t < tick)
                .checked_sub(1)
                .map(|n| ticks[n]);
            let next = ticks.get(ticks.partition_point(|&t| t <= tick)).copied();
            ui.horizontal_wrapped(|ui| {
                if can_play
                    && ui
                        .add_enabled(
                            identified(&r.cue),
                            egui::Button::new(crate::gui::i18n::tr("Preview once")),
                        )
                        .clicked()
                {
                    preview = Some(r.cue.clone());
                    list.focused = true;
                    list_focus::claim(ui.ctx(), "sound-library");
                }
                for (name, to) in [("Previous", prev), ("Next", next)] {
                    if ui
                        .add_enabled(to.is_some(), egui::Button::new(crate::gui::i18n::tr(name)))
                        .clicked()
                    {
                        jump = to;
                    }
                }
            });
            if !identified(&r.cue) {
                ui.weak(crate::gui::i18n::tr("Missing audio reference"));
            }
        }
        ui.separator();
        if visible.is_empty() {
            ui.weak(crate::gui::i18n::tr("No matching starts in this range."));
            return;
        }
        ui.horizontal(|ui| {
            if can_play {
                all_switch(
                    ui,
                    &mut self.settings.muted_sounds,
                    visible.iter().map(|&(i, _, _)| &list.rows[i].cue),
                );
            }
            ui.small(format!("{} sounds", visible.len()));
        });
        ui.small(crate::gui::i18n::tr("Highlighted sounds start on this tick."));
        let height = ui.spacing().interact_size.y;
        let mut scroll = egui::ScrollArea::vertical().auto_shrink([false, false]);
        if let Some(next) = next_row {
            let pitch = height + ui.spacing().item_spacing.y;
            let (offset, window) = list.list_window.unwrap_or((0., ui.available_height()));
            scroll =
                scroll.vertical_scroll_offset(list_focus::reveal(next, pitch, offset, window));
        } else if reset_scroll {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        let area =
            scroll
                .id_salt("sound-library")
                .show_rows(ui, height, visible.len(), |ui, range| {
                    for &(idx, n, current) in &visible[range] {
                        let row = &list.rows[idx];
                        let label = egui::RichText::new(format!("{n} ×  {}", row.title));
                        let label = if current {
                            label.strong().color(ui.visuals().hyperlink_color)
                        } else {
                            label
                        };
                        ui.push_id(idx, |ui| {
                            ui.horizontal(|ui| {
                                let changed = can_play
                                    && sound_switch(ui, &mut self.settings.muted_sounds, &row.cue);
                                if ui
                                    .add_sized(
                                        [ui.available_width(), height],
                                        egui::Button::selectable(list.selected == Some(idx), label)
                                            .truncate(),
                                    )
                                    .on_hover_text(format!("{}\n{}", row.title, row.cue.id))
                                    .clicked() || changed
                                {
                                    list.selected = Some(idx);
                                    list.focused = true;
                                    list_focus::claim(ui.ctx(), "sound-library");
                                }
                            })
                        });
                    }
                });
        list.list_window = Some((area.state.clamped_offset().y, area.inner_rect.height()));
        if jump.is_some() || preview.is_some() || stop_preview {
            self.audio.stop();
            self.held = None;
            self.playing = false;
        }
        if let Some(t) = jump
            && let Ok(i) = self
                .indices
                .binary_search_by_key(&t, |&i| info.ticks[i].tick)
        {
            self.cursor = i;
        }
        if let Some(cue) = preview {
            self.audio.disabled = false;
            self.audio.notice = self
                .audio
                .apply(&cue, self.settings.audio_gain, None)
                .err()
                .map(|e| e.to_string())
                .unwrap_or_default();
        }
    }
}
#[test]
fn library_respects_context_distinct_versions_and_repeated_starts() {
    let mut info = Info::default();
    for (ctx, t, id, action) in [
        (10, 2, "a", "start"),
        (10, 2, "a", "start"),
        (10, 2, "a", "stop"),
        (10, 3, "a", "start"),
        (10, 4, "b", "start"),
        (11, 3, "b", "start"),
    ] {
        info.audio.entry((ctx, t)).or_default().push(Cue::parse(
            &serde_json::json!({"asset":"hit","action":action,"sha256":id}),
        ));
    }
    let mut list = SoundList::default();
    list.index(&info, 10);
    assert_eq!(list.rows.len(), 2);
    assert_eq!(list.rows[0].between(2, 2), [2, 2]);
    assert_eq!(list.rows[0].between(2, 3), [2, 2, 3]);
    list.index(&info, 11);
    assert_eq!(list.rows.len(), 1);
    assert_eq!(list.rows[0].ticks, [3]);
}

#[cfg(test)]
mod mute_tests {
    use super::*;

    fn cue(digit: char, action: &str) -> Cue {
        Cue::parse(&serde_json::json!({
            "action": action,
            "asset": "same-name",
            "sha256": digit.to_string().repeat(64),
            "attached": true,
            "sound_object": "0x4321"
        }))
    }

    #[test]
    fn resetting_one_muted_sound_keeps_the_other_assets_muted() {
        let ctx = egui::Context::default();
        let a = cue('a', "start");
        let b = cue('b', "start");
        let mut muted = BTreeSet::from([a.id.clone(), b.id.clone()]);
        let frame = |muted: &mut BTreeSet<String>, events| {
            let mut out = ctx.run_ui(
                egui::RawInput { events, ..Default::default() },
                |ui| {
                    ui.horizontal(|ui| sound_switch(ui, muted, &a));
                },
            );
            out.textures_delta.clear();
            out
        };
        let out = frame(&mut muted, vec![]);
        let pos = out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "Default" => Some(t.visual_bounding_rect().center()),
            _ => None,
        }).unwrap();
        for pressed in [true, false] {
            frame(&mut muted, vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        assert_eq!(muted, BTreeSet::from([b.id]));
    }

    #[test]
    fn asset_switch_is_exact_and_saved_in_settings() {
        let a = cue('a', "start");
        let b = cue('b', "start");
        let mut profile: Settings = serde_json::from_str("{}").unwrap();
        assert!(profile.muted_sounds.is_empty());
        set_audible(&mut profile.muted_sounds, &a, false);
        set_audible(&mut profile.muted_sounds, &cue('b', "pan"), false);
        set_audible(&mut profile.muted_sounds, &cue('z', "start"), false);
        let saved = serde_json::to_string(&profile).unwrap();
        let restored: Settings = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.muted_sounds, BTreeSet::from([a.id.clone()]));
        assert!(!restored.muted_sounds.contains(&b.id));
        let mut p = Player::default();
        p.apply(&a, 1., Some(&restored.muted_sounds)).unwrap();
        assert!(p.bank.is_none() && p.output.is_none());
        let mut info = Info::default();
        info.audio
            .insert((3, 45), vec![a, cue('a', "stop"), cue('a', "music_start")]);
        p.play(&info, 3, 45, &restored);
        assert_eq!(p.last, Some((3, 45)));
        assert!(p.bank.is_none() && p.notice.is_empty());
    }

    #[test]
    fn muting_a_checkbox_focuses_the_sound_without_playing_it() {
        let ctx = egui::Context::default();
        let mut app = App::from_context(ctx.clone(), None);
        let mut info = Info::default();
        info.ticks.push(session::Tick {
            tick: 10,
            context: 3,
            ..Default::default()
        });
        let a = cue('a', "start");
        let mut b = cue('b', "start");
        b.asset = "second".into();
        info.audio.insert((3, 10), vec![a.clone(), b]);
        app.context = 3;
        app.indices = vec![0];
        app.audio.library.index(&info, 3);
        app.audio.library.visibility.capture(true, []);
        app.info = Some(Arc::new(info));
        app.settings.muted_sounds.clear();
        app.settings.sound_key_preview = true;
        let frame = |app: &mut App, events| {
            let mut x = 0.;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(720., 900.))),
                    focused: true,
                    events,
                    ..Default::default()
                },
                |ui| {
                    x = ui.max_rect().left() + ui.spacing().interact_size.y * 0.5;
                    app.sound_library(ui, "");
                },
            );
            out.textures_delta.clear();
            (x, out)
        };
        let (x, out) = frame(&mut app, vec![]);
        let pos = out.shapes.iter().find_map(|s| {
            let egui::Shape::Text(t) = &s.shape else { return None };
            t.galley.text().contains("same-name").then(|| {
                Pos2::new(x, t.visual_bounding_rect().center().y)
            })
        }).unwrap();
        for pressed in [true, false] {
            frame(&mut app, vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        assert!(app.settings.muted_sounds.contains(&a.id));
        assert_eq!(app.audio.library.selected, Some(0));
        assert!(app.audio.notice.is_empty() && app.audio.bank.is_none() && app.audio.output.is_none());
        app.settings.sound_key_preview = false;
        frame(&mut app, vec![egui::Event::Key {
            key: egui::Key::ArrowDown,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert_eq!(app.audio.library.selected, Some(1));
    }

    #[test]
    fn library_search_accepts_uppercase_digests_and_invalid_ids_have_no_preview() {
        let mut info = Info::default();
        info.audio.insert((3, 1), vec![cue('A', "start"), cue('z', "start")]);
        let mut list = SoundList::default();
        list.index(&info, 3);
        list.filter = "aAaA".into();
        let rows = list.visible(1, 1, 1);
        assert_eq!(rows.len(), 1);
        assert!(identified(&list.rows[rows[0].0].cue));
        assert!(!identified(&cue('z', "start")));
    }

    #[test]
    fn viewer_keeps_cue_navigation_without_loading_audio_from_a_windows_profile() {
        let ctx = egui::Context::default();
        let mut app = App::from_context(ctx.clone(), None);
        app.windows_integration = false;
        app.settings.play_sounds = true;
        let mut info = Info::default();
        info.ticks.push(session::Tick { tick: 1, context: 3, ..Default::default() });
        info.audio.insert((3, 1), vec![cue('a', "start")]);
        app.info = Some(Arc::new(info));
        app.context = 3;
        app.indices = vec![0];
        assert!(!app.sync_playback_mute());
        app.toggle_play();
        assert!(app.playing && app.settings.play_sounds);
        assert!(!app.audio.active() && app.audio.bank.is_none() && app.audio.output.is_none());
        let mut out = ctx.run_ui(Default::default(), |ui| app.sounds(ui));
        out.textures_delta.clear();
        let visible = |s: &str| out.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Text(t) if t.galley.text() == s)
        });
        assert!(visible("Sound output requires Windows"));
        assert!(visible("same-name") && visible("Previous sound") && visible("Next sound"));
        assert!(!visible("Preview once") && !visible("Sound playback"));
    }

    #[test]
    fn malformed_reference_has_no_preview_action_in_the_requests_view() {
        let ctx = egui::Context::default();
        let mut app = App::from_context(ctx.clone(), None);
        let mut info = Info::default();
        info.ticks.push(session::Tick { tick: 1, context: 3, ..Default::default() });
        let mut event = cue('z', "start");
        event.volume = 0.3456789;
        event.pan = -0.000012345;
        info.audio.insert((3, 1), vec![event]);
        app.info = Some(Arc::new(info));
        app.context = 3;
        app.indices = vec![0];
        let mut out = ctx.run_ui(Default::default(), |ui| app.sounds(ui));
        out.textures_delta.clear();
        let labels: Vec<_> = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some(t.galley.text()),
            _ => None,
        }).collect();
        assert!(labels.contains(&"Unavailable"));
        assert!(!labels.contains(&"Preview once"));
        assert!(labels.contains(&"Volume 0.3456789  ·  Pan -0.000012345"));
    }

    #[test]
    fn sound_snapshot_follows_assets_across_search_and_tick_filters() {
        let a = cue('a', "start");
        let b = cue('b', "music_start");
        let mut info = Info::default();
        info.audio.insert((3, 10), vec![a.clone(), cue('z', "start")]);
        info.audio.insert((3, 11), vec![b.clone()]);
        info.audio.insert((4, 11), vec![a.clone()]);
        let mut list = SoundList::default();
        list.index(&info, 3);
        let mut muted = BTreeSet::from([a.id.clone()]);
        list.kind = 1;
        list.visibility.capture(false, muted.iter().cloned());
        assert!(list.visible(10, 11, 10).is_empty());
        list.kind = 2;
        let visible = list.visible(10, 11, 10);
        assert_eq!(visible.len(), 1);
        assert_eq!(list.rows[visible[0].0].cue.id, a.id);
        set_audible(&mut muted, &a, true);
        set_audible(&mut muted, &b, false);
        list.filter = "same".into();
        assert_eq!(list.visible(10, 11, 10), visible);
        assert!(list.visible(11, 11, 11).is_empty());
        list.visibility.capture(false, muted.iter().cloned());
        list.kind = 0;
        let visible = list.visible(10, 11, 10);
        assert_eq!(visible.len(), 1);
        assert_eq!(list.rows[visible[0].0].cue.id, b.id);
        list.visibility.capture(true, muted.iter().cloned());
        assert_eq!(list.visible(10, 11, 10).len(), 1);
        list.visibility.clear();
        assert_eq!(list.visible(10, 11, 10).len(), 3);
        list.visibility.capture(false, muted);
        list.index(&info, 4);
        assert!(!list.visibility.active());
        assert_eq!(list.visible(11, 11, 11).len(), 1);
    }

    #[test]
    fn sound_navigation_stays_inside_the_filter_and_requires_focus() {
        let mut info = Info::default();
        info.audio.insert(
            (3, 10),
            vec![
                cue('a', "start"),
                cue('b', "music_start"),
                cue('c', "start"),
                cue('d', "music_start"),
            ],
        );
        let mut list = SoundList::default();
        list.index(&info, 3);
        list.kind = 1;
        let music = list.visible(10, 10, 10);
        assert_eq!(music.len(), 2);
        assert!(music.iter().all(|r| list.rows[r.0].cue.music()));
        list.selected = Some(music[0].0);
        assert_eq!(list.navigate(&music, 1), None);
        list.focused = true;
        assert_eq!(list.navigate(&music, 1), Some(1));
        assert_eq!(list.selected, Some(music[1].0));
        assert_eq!(list.navigate(&music, 1), None);
        assert_eq!(list.navigate(&music, -1), Some(0));
        list.kind = 2;
        let effects = list.visible(10, 10, 10);
        assert!(effects.iter().all(|r| !list.rows[r.0].cue.music()));
        assert_eq!(list.navigate(&effects, 1), None);
        list.filter = "EFFECT SAME".into();
        assert_eq!(list.visible(10, 10, 10), effects);
        assert!(list.visible(11, 11, 11).is_empty());
    }

    #[test]
    fn all_switch_changes_only_the_filtered_assets() {
        let rows = [
            cue('a', "start"),
            cue('a', "start"),
            cue('b', "music_start"),
            cue('c', "stop"),
        ];
        let outside = cue('d', "start").id;
        let mut muted = BTreeSet::from([outside.clone(), rows[0].id.clone()]);
        let ctx = egui::Context::default();
        let frame = |events, muted: &mut BTreeSet<String>| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    all_switch(ui, muted, rows.iter());
                },
            );
            out.textures_delta.clear();
            out
        };
        let out = frame(vec![], &mut muted);
        let pos = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "All" => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .unwrap();
        let click = |muted: &mut BTreeSet<String>| {
            for pressed in [true, false] {
                frame(
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    muted,
                );
            }
        };
        click(&mut muted);
        assert_eq!(muted, BTreeSet::from([outside.clone()]));
        click(&mut muted);
        assert_eq!(
            muted,
            BTreeSet::from([outside, rows[0].id.clone(), rows[2].id.clone()])
        );
    }
}
