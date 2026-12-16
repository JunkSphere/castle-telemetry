use super::*;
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
        fn ct_audio_pump(d: Handle, gain: f32);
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
        pub fn pump(&self, volume: f32) {
            unsafe { ct_audio_pump(self.0, volume) }
        }
        pub fn start(&self, id: u64, c: &Cue, s: &Clip, looping: bool) -> Result<()> {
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
    fn pump(&self, _: f32) {}
    fn start(&self, _: u64, _: &Cue, _: &Clip, _: bool) -> Result<()> {
        anyhow::bail!("Sound output requires Windows")
    }
}

#[derive(Default)]
pub(super) struct Player {
    bank: Option<Bank>,
    output: Option<Output>,
    cache: BTreeMap<String, Clip>,
    last: Option<(u32, u64)>,
    notice: String,
    disabled: bool,
    library: SoundList,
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

// A music loop is requested once. The log has no playback offset, so link
// to that exact request without restarting it at an arbitrary later tick.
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
        self.last.is_some()
    }
    pub(super) fn stop(&mut self) {
        if let Some(d) = &self.output {
            d.control(0, 0, 0.)
        }
        self.last = None
    }
    fn apply(&mut self, c: &Cue, gain: f32, preview: bool) -> Result<()> {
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
        ensure!(c.linked, "Sound object had no confirmed attachment");
        ensure!(c.id.len() == 64, "No recorded asset hash for {}", c.asset);
        if self.bank.is_none() {
            self.bank = Some(Bank::installed()?);
        }
        if !self.cache.contains_key(&c.id) {
            let clip = self.bank.as_ref().unwrap().load(&c.id)?;
            self.cache.insert(c.id.clone(), clip);
        }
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
        out.pump(gain);
        out.start(key, c, &self.cache[&c.id], !preview && c.repeat)
    }
    pub(super) fn play(&mut self, info: &Info, ctx: u32, tick: u64, gain: f32) {
        if self.disabled {
            return;
        }
        if let Some((last, t)) = self.last
            && (ctx != last || tick < t)
        {
            self.stop();
        }
        if let Some(d) = &self.output {
            d.pump(gain)
        }
        let previous = self.last.map(|(_, t)| t);
        if previous != Some(tick) {
            for cue in cues_between(info, ctx, previous, tick) {
                if let Err(err) = self.apply(cue, gain, false) {
                    self.notice = err.to_string();
                }
            }
            self.last = Some((ctx, tick));
        }
    }
}
impl App {
    // Check before dispatch and again after the UI, since the speed selector
    // and imported preferences can change the rate after the clock has run.
    pub(super) fn sync_playback_mute(&mut self) -> bool {
        // An uncached visual frame sets busy while the worker reads it.
        // The indexed audio timeline can keep playing during that read.
        let audible = self.playing && self.settings.play_sounds && self.speed <= 1.;
        if !audible && self.audio.active() {
            // Destroy all queued voices and forget the last audible tick.
            // On resuming, only cues on the current tick are eligible.
            // Explicit previews have no playback cursor and stay independent.
            self.audio.stop();
        }
        audible
    }

    fn sound_controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui
                .checkbox(&mut self.settings.play_sounds, "Sound playback")
                .changed()
            {
                self.audio.stop();
                self.audio.bank = None;
                self.audio.disabled = false;
                self.audio.notice.clear();
            }
            ui.add(
                egui::Slider::new(&mut self.settings.audio_gain, 0.0..=1.0)
                    .text("Volume")
                    .fixed_decimals(2),
            );
            if ui.button("Stop sounds").clicked() {
                self.audio.stop();
                self.playing = false;
            }
        });
        if let Some(d) = &self.audio.output {
            d.pump(self.settings.audio_gain)
        }
        if self.settings.play_sounds && self.speed > 1. {
            ui.label("Muted above 1×. Return to 1× or slower to hear new sounds.");
        } else {
            ui.weak("Audio follows forward playback up to 1×. Seeking starts at the selected tick. Clips play at their original pitch and duration.");
        }
        ui.weak("These are game requests. Speaker output, in-game master settings and mixer limits are unknown. Only matching local pack files can play.");
        if !self.audio.notice.is_empty() {
            ui.colored_label(ui.visuals().warn_fg_color, &self.audio.notice);
        }
        if self.info.as_ref().is_some_and(|info| info.audio.is_empty()) {
            ui.label("This recording has no tick-scoped sound events. Enable sounds=1 for a new recording.");
            return;
        }
    }
    pub(super) fn sounds(&mut self, ui: &mut egui::Ui) {
        self.sound_controls(ui);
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
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("Tick {tick}"));
            for (label, item) in [("Previous sound", prev), ("Next sound", next)] {
                if ui
                    .add_enabled(item.is_some(), egui::Button::new(label))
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
                    && ui.button("Go to music start")
                        .on_hover_text("Seeking past a request skips it. Play from this tick to hear the track.")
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
        let Some(cues) = info.audio.get(&(ctx, tick)) else {
            ui.weak("No audio requests on this tick.");
            return;
        };
        egui::ScrollArea::vertical().show(ui, |ui| {
            for cue in cues {
                ui.horizontal_wrapped(|ui| {
                    ui.monospace(format!("#{}", cue.seq));
                    ui.strong(&cue.action);
                    if let Some(n) = cue.track {
                        ui.label(format!("Track {n}"));
                    }
                    ui.label(&cue.asset).on_hover_text(&cue.id);
                    if cue.start() {
                        if cue.repeat {
                            ui.label("Loop");
                        }
                        if !cue.music() {
                            ui.label(format!(
                                "Volume {:.0}%  ·  Pan {:+.2}",
                                cue.volume * 100.,
                                cue.pan
                            ));
                        }
                        if cue.id.len() != 64 || !cue.linked {
                            ui.weak("Unavailable");
                        } else if ui.button("Preview once").clicked() {
                            self.playing = false;
                            self.audio.stop();
                            self.audio.disabled = false;
                            self.audio.notice = self
                                .audio
                                .apply(cue, self.settings.audio_gain, true)
                                .err()
                                .map(|e| e.to_string())
                                .unwrap_or_default();
                        }
                    } else if !cue.music()
                        && let Some(arg) = cue.arg
                    {
                        ui.label(format!("{arg}"));
                    }
                });
            }
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;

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
    selected: Option<usize>,
    filter: String,
    scope: u8,
}
impl SoundList {
    fn index(&mut self, info: &Info, ctx: u32) {
        if self.context == Some(ctx) {
            return;
        }
        let mut rows = BTreeMap::new();
        for ((_, t), events) in info.audio.range((ctx, 0)..=(ctx, u64::MAX)) {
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
                            c.id,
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
        self.selected = None;
    }
}
impl App {
    pub(super) fn sound_library(&mut self, ui: &mut egui::Ui) {
        if self.info.is_none() || self.indices.get(self.cursor).is_none() {
            ui.weak("Open a recording and choose a tick.");
            return;
        }
        self.sound_controls(ui);
        let info = self.info.as_ref().unwrap();
        if info.audio.is_empty() {
            return;
        }
        let at = |i: usize| info.ticks[self.indices[i]].tick;
        let tick = at(self.cursor);
        let list = &mut self.audio.library;
        list.index(info, self.context);
        ui.separator();
        let requests = info.audio.get(&(self.context, tick)).map_or(0, Vec::len);
        ui.strong(format!("Tick {tick}   ·   {requests} requests")).on_hover_text("Includes controls such as pan and stop. The list counts starts. Open the main Sounds view for the event order.");
        ui.horizontal_wrapped(|ui| {
            for (id, name) in ["Scene", "Tick", "Context"].into_iter().enumerate() {
                ui.selectable_value(&mut list.scope, id as u8, name);
            }
        });
        let scene = self
            .scenes
            .iter()
            .find(|s| s.start <= self.cursor && self.cursor < s.end);
        let span = (at(0), at(self.indices.len() - 1));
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
        ui.add(
            egui::TextEdit::singleline(&mut list.filter)
                .hint_text("Search names, music, effect or SHA-256")
                .desired_width(f32::INFINITY),
        );
        let query = list.filter.trim().to_lowercase();
        let visible: Vec<_> = list
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                if !r.search.contains(&query) {
                    return None;
                }
                let ticks = r.between(lo, hi);
                (!ticks.is_empty()).then_some((i, ticks.len(), ticks.binary_search(&tick).is_ok()))
            })
            .collect();
        let mut preview = None;
        let mut jump = None;
        if let Some(i) = list.selected
            && let Some(r) = list.rows.get(i)
            && visible.iter().any(|v| v.0 == i)
        {
            ui.separator();
            ui.strong(&r.title).on_hover_text(&r.cue.id);
            let ticks = r.between(bounds.0, bounds.1);
            let prev = ticks
                .partition_point(|&t| t < tick)
                .checked_sub(1)
                .map(|n| ticks[n]);
            let next = ticks.get(ticks.partition_point(|&t| t <= tick)).copied();
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        r.cue.linked && r.cue.id.len() == 64,
                        egui::Button::new("Preview once"),
                    )
                    .clicked()
                {
                    preview = Some(r.cue.clone());
                }
                for (name, to) in [("Previous", prev), ("Next", next)] {
                    if ui
                        .add_enabled(to.is_some(), egui::Button::new(name))
                        .clicked()
                    {
                        jump = to;
                    }
                }
            });
            if !r.cue.linked || r.cue.id.len() != 64 {
                ui.weak("Missing audio reference");
            }
        }
        ui.separator();
        if visible.is_empty() {
            ui.weak("No matching starts in this range.");
            return;
        }
        ui.small(format!(
            "{} sounds   ·   Highlighted starts on this tick",
            visible.len()
        ));
        let height = ui.spacing().interact_size.y;
        egui::ScrollArea::vertical()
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
                    if ui
                        .add_sized(
                            [ui.available_width(), height],
                            egui::Button::selectable(list.selected == Some(idx), label).truncate(),
                        )
                        .on_hover_text(format!("{}\n{}", row.title, row.cue.id))
                        .clicked()
                    {
                        list.selected = Some(idx);
                    }
                }
            });
        if jump.is_some() || preview.is_some() {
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
                .apply(&cue, self.settings.audio_gain, true)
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
