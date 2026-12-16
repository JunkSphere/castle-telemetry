//! Only the worker opens the playback packs, verifies digests and parses clips.
//! Requests carry a recorded digest, never a path, event or playback command.
use super::{Bank, Clip, Result};
use std::{collections::BTreeMap, sync::mpsc};

const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_ENTRIES: usize = 96;

type Loaded = Result<Clip, String>;

struct Worker {
    ask: mpsc::SyncSender<String>,
    reply: mpsc::Receiver<Loaded>,
    pending: Option<String>,
}

impl Worker {
    fn open() -> std::io::Result<Self> {
        let mut bank = None;
        Self::spawn(move |digest| {
            if bank.is_none() {
                bank = Some(Bank::installed()?);
            }
            bank.as_ref().unwrap().load(digest)
        })
    }

    fn spawn(mut load: impl FnMut(&str) -> Result<Clip> + Send + 'static) -> std::io::Result<Self> {
        let (ask, jobs) = mpsc::sync_channel::<String>(1);
        let (send, reply) = mpsc::sync_channel(1);
        std::thread::Builder::new().name("audio-assets".into()).spawn(move || {
            while let Ok(id) = jobs.recv() {
                if send.send(load(&id).map_err(|e| e.to_string())).is_err() {
                    break;
                }
            }
        })?;
        Ok(Self { ask, reply, pending: None })
    }
}

struct Entry {
    loaded: Loaded,
    bytes: usize,
    used: u64,
}

#[derive(Default)]
pub(super) struct Cache {
    worker: Option<Worker>,
    entries: BTreeMap<String, Entry>,
    bytes: usize,
    clock: u64,
    large: Option<String>,
}

impl Cache {
    pub(super) fn reset_source(&mut self) {
        self.worker = None;
        // A previously missing pack may now be available. Valid clips are
        // immutable by digest, including those currently playing.
        self.entries.retain(|_, entry| entry.loaded.is_ok());
    }

    fn insert(&mut self, id: String, loaded: Loaded) {
        if let Some(old) = self.entries.remove(&id) {
            self.bytes -= old.bytes;
        }
        let bytes = loaded.as_ref().map_or(0, |clip| {
            clip.samples.capacity() + clip.packets.capacity() * std::mem::size_of::<u32>()
        });
        // A large future song could otherwise evict a nearer effect, which
        // in turn evicts the song again on each paused repaint.
        if bytes > MAX_BYTES / 2 {
            self.large = Some(id.clone());
        }
        // Keep at most one oversized track. The native backend copies samples
        // at start, so evicting a clip cannot interrupt a live voice.
        while !self.entries.is_empty()
            && (self.bytes.saturating_add(bytes) > MAX_BYTES || self.entries.len() >= MAX_ENTRIES)
        {
            let oldest = self.entries.iter().min_by_key(|(_, e)| e.used).unwrap().0.clone();
            self.bytes -= self.entries.remove(&oldest).unwrap().bytes;
        }
        self.clock += 1;
        self.bytes += bytes;
        self.entries.insert(id, Entry { loaded, bytes, used: self.clock });
    }

    pub(super) fn poll(&mut self) {
        let Some(worker) = &mut self.worker else { return };
        let Some(id) = worker.pending.take() else { return };
        let loaded = match worker.reply.try_recv() {
            Ok(loaded) => loaded,
            Err(mpsc::TryRecvError::Empty) => {
                worker.pending = Some(id);
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.worker = None;
                Err("Audio preparation stopped unexpectedly.".into())
            }
        };
        self.insert(id, loaded);
    }

    // Never block the UI or enqueue a backlog on a seek. A result is just
    // cached data, so even a completion from before Stop cannot make sound.
    pub(super) fn ready(&mut self, id: &str) -> bool {
        if self.entries.contains_key(id) {
            return true;
        }
        if self.worker.is_none() {
            match Worker::open() {
                Ok(w) => self.worker = Some(w),
                Err(e) => {
                    self.insert(id.to_owned(), Err(e.to_string()));
                    return true;
                }
            }
        }
        let worker = self.worker.as_mut().unwrap();
        if worker.pending.is_none() {
            if let Err(e) = worker.ask.try_send(id.to_owned()) {
                self.worker = None;
                self.insert(id.to_owned(), Err(e.to_string()));
                return true;
            }
            worker.pending = Some(id.to_owned());
        }
        false
    }

    pub(super) fn warm<'a>(&mut self, ids: impl Iterator<Item = &'a str>) {
        if self.worker.as_ref().is_some_and(|w| w.pending.is_some()) {
            return;
        }
        let mut bytes = 0;
        for id in ids.take(12) {
            if bytes > 0 && self.large.as_deref() == Some(id) {
                break;
            }
            if !self.ready(id) {
                break;
            }
            let entry = self.entries.get_mut(id).unwrap();
            self.clock += 1;
            entry.used = self.clock;
            bytes += entry.bytes;
            if bytes >= MAX_BYTES / 2 {
                break;
            }
        }
    }

    pub(super) fn get(&mut self, id: &str) -> Result<&Clip> {
        let entry = self.entries.get_mut(id)
            .ok_or_else(|| anyhow::anyhow!("Audio clip is not prepared."))?;
        self.clock += 1;
        entry.used = self.clock;
        entry.loaded.as_ref().map_err(|e| anyhow::anyhow!("{e}"))
    }

    // A direct one-shot preview has no running playback clock.
    pub(super) fn preview(&mut self, id: &str, bank: &mut Option<Bank>) -> Result<()> {
        if !self.entries.get(id).is_some_and(|entry| entry.loaded.is_ok()) {
            if bank.is_none() {
                *bank = Some(Bank::installed()?);
            }
            self.insert(id.to_owned(), Ok(bank.as_ref().unwrap().load(id)?));
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.worker.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{Cue, Info, Player, Settings};
    use serde_json::json;
    use std::sync::mpsc::TryRecvError;

    // Controllable completions, with no audio device or installed packs.
    fn player() -> (Player, mpsc::Receiver<String>, mpsc::SyncSender<Loaded>) {
        let (ask, jobs) = mpsc::sync_channel(1);
        let (send, reply) = mpsc::sync_channel(1);
        let mut player = Player::default();
        player.cache.worker = Some(Worker { ask, reply, pending: None });
        (player, jobs, send)
    }

    fn start(name: &str, hash: &str) -> Cue {
        Cue::parse(&json!({
            "action":"start", "attached":true, "asset":name, "sha256":hash
        }))
    }

    #[test]
    fn cold_cues_resume_in_order_without_repeating_the_previous_effect() {
        let (mut p, jobs, send) = player();
        let (a, b) = ("a".repeat(64), "b".repeat(64));
        let mut info = Info::default();
        let settings = Settings { play_sounds: true, ..Default::default() };
        info.audio.insert((4, 8), vec![
            start("first", ""),
            start("second", &a),
            Cue::parse(&json!({"action":"music_start", "track":3, "sha256":b})),
            start("fourth", ""),
        ]);
        p.play(&info, 4, 8, &settings);
        assert_eq!(jobs.try_recv().unwrap(), a);
        assert!(p.waiting() && p.active() && p.notice.contains("first"));
        p.notice.clear();
        p.play(&info, 4, 8, &settings);
        assert!(p.notice.is_empty());
        assert_eq!(jobs.try_recv(), Err(TryRecvError::Empty));
        assert!(send.send(Err("missing effect".into())).is_ok());
        p.play(&info, 4, 8, &settings);
        assert_eq!(p.notice, "missing effect");
        assert_eq!(jobs.try_recv().unwrap(), b);
        assert_eq!(p.pending.unwrap().consumed, 2);
        assert!(send.send(Err("missing song".into())).is_ok());
        p.play(&info, 4, 9, &settings);
        assert_eq!(p.last, Some((4, 9)));
        assert!(!p.waiting() && p.notice.contains("fourth"));
        p.notice.clear();
        p.play(&info, 4, 9, &settings);
        assert!(p.notice.is_empty());
        assert_eq!(jobs.try_recv(), Err(TryRecvError::Empty));
    }

    #[test]
    fn lookahead_uses_only_recorded_audible_starts_and_stop_cancels_pending_play() {
        let (mut p, jobs, send) = player();
        let (a, b) = ("a".repeat(64), "b".repeat(64));
        let mut info = Info::default();
        info.audio.insert((3, 50), vec![start("other context", &a)]);
        info.audio.insert((4, 20), vec![Cue::parse(&json!({
            "action":"music_start", "track":3, "sha256":a, "args":[{"value":3},{"value":true}]
        }))]);
        let mut settings = Settings { play_sounds: true, ..Default::default() };
        settings.muted_sounds.insert(b.clone());
        info.audio.insert((4, 51), vec![start("muted", &b)]);
        info.audio.insert((4, 300), vec![start("too far", &a)]);
        p.play(&info, 4, 50, &settings);
        assert_eq!(jobs.try_recv(), Err(TryRecvError::Empty));
        info.audio.insert((4, 55), vec![start("next", &a)]);
        p.play(&info, 4, 51, &settings);
        assert_eq!(jobs.try_recv().unwrap(), a);
        assert!(!p.waiting() && p.notice.is_empty());
        p.play(&info, 4, 55, &settings);
        assert!(p.waiting());
        p.stop();
        assert!(!p.waiting() && !p.active());
        assert!(send.send(Err("cancelled cue".into())).is_ok());
        p.play(&info, 5, 61, &settings);
        assert!(p.notice.is_empty());
        assert_eq!(p.last, Some((5, 61)));
    }

    #[test]
    fn cold_start_does_not_turn_pack_loading_time_into_dropped_frames() {
        use super::super::{App, egui, session};
        use std::{sync::Arc, time::Duration};

        let (p, jobs, send) = player();
        let mut info = Info { frequency: 1_000, ..Default::default() };
        info.ticks = (1..=3).map(|tick| session::Tick {
            tick, context: 4, qpc: tick * 1_000, ..Default::default()
        }).collect();
        let id = "a".repeat(64);
        info.audio.insert((4, 1), vec![start("cold", &id)]);
        let ctx = egui::Context::default();
        let mut app = App::from_context(ctx.clone(), None);
        let info = Arc::new(info);
        app.info = Some(info.clone());
        app.indices = vec![0, 1, 2];
        app.context = 4;
        app.speed = 1.;
        app.audio = p;
        app.settings.play_sounds = true;
        app.toggle_play();
        assert_eq!(jobs.try_recv().unwrap(), id);
        assert!(app.audio.waiting());
        app.play_at -= Duration::from_secs(5);
        app.clock(&ctx, &info);
        assert_eq!(app.cursor, 0);
        assert!(send.send(Err("missing clip".into())).is_ok());
        app.clock(&ctx, &info);
        assert_eq!(app.cursor, 0);
        assert!(!app.audio.waiting());
        assert_eq!(app.audio.last, Some((4, 1)));
        assert_eq!(app.audio.notice, "missing clip");
    }

    #[test]
    fn cache_is_bounded_and_pack_retry_clears_only_failures() {
        let mut cache = Cache::default();
        for id in 0..MAX_ENTRIES {
            cache.insert(id.to_string(), Err("absent".into()));
        }
        cache.insert("music".into(), Ok(Clip {
            format: [0; 18], packets: Vec::new(), samples: vec![1, 2],
        }));
        assert_eq!(cache.entries.len(), MAX_ENTRIES);
        assert!(!cache.entries.contains_key("0"));
        cache.reset_source();
        assert_eq!(cache.entries.len(), 1);
        assert_eq!(cache.get("music").unwrap().samples, [1, 2]);
    }
}
