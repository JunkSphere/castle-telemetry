//! The active document stays in App. Other tabs keep their indexed reader,
//! timeline, selected actors and view. No recursive history is retained.
use super::*;
use std::mem;
use std::path::Path;

#[derive(Default)]
pub(super) struct Tabs {
    others: Vec<App>,
    font: Option<Arc<game_font::Atlas>>,
    slot: usize,
    scroll: bool,
    resume_on_return: bool,
    pub(super) loading: Option<PathBuf>,
    pub(super) name_key: Option<String>,
    // Keep the terminal reply in this tab until it becomes active. Applying
    // it changes the displayed font, opening history and possibly a dialog.
    pub(super) pending: Option<Reply>,
}
fn name(path: &Path) -> String {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    if let Some((stamp, suffix)) = castle_telemetry_studio::recording_name::split_timestamp(&name) {
        return format!("{}   {}{suffix}", stamp[..8].replace('-', ":"), stamp[9..].replace('-', "/"));
    }
    if let Some(stamp) = name
        .strip_prefix("telemetry-")
        .and_then(|s| s.split('-').next())
        && stamp.len() == 15
        && stamp.as_bytes()[8] == b'T'
        && stamp
            .bytes()
            .enumerate()
            .all(|(i, b)| i == 8 || b.is_ascii_digit())
    {
        let suffix = if name.ends_with("-art") {
            format!(" · {}", crate::gui::i18n::tr("Art"))
        } else if let Some((_, suffix @ ("compressed" | "max" | "linked"))) = name.rsplit_once('-') {
            format!(" · {suffix}")
        } else {
            String::new()
        };
        return format!(
            "{}/{}/{}   {}:{}:{}{}",
            &stamp[6..8],
            &stamp[4..6],
            &stamp[..4],
            &stamp[9..11],
            &stamp[11..13],
            &stamp[13..15],
            suffix
        );
    }
    name.into_owned()
}
// Keep the worker's progress counter, with an explanation of the current pass.
fn stage_help(status: &str) -> &'static str {
    if status.starts_with("Indexing gameplay") || status.starts_with("Indexed ") {
        "Studio finds where each tick starts so you can jump straight to it during playback."
    } else if status.contains("RNG") {
        "Studio checks the recorded random numbers and links them to the ticks that used them."
    } else if status.starts_with("Comparing level") || status.starts_with("Checking installed packs") {
        "Studio compares the recorded game files with installed packs to find a match."
    } else if status.starts_with("Checking container") {
        "Studio checks that the recording is readable and all split parts are present."
    } else if status.starts_with("Converting legacy") {
        "Studio saves a compressed copy of the older recording. The original stays unchanged."
    } else if status.starts_with("Checking for cached") {
        "Studio checks whether it can reuse artwork prepared for this recording."
    } else if status.starts_with("Caching artwork") {
        "Studio saves the artwork on this computer so the recording opens faster next time."
    } else if status.starts_with("Reading embedded") {
        "Studio reads the artwork stored inside this recording."
    } else if status.starts_with("Finding recorded") {
        "Studio lists the scenes you visited and the characters and effects to draw."
    } else if status.starts_with("Ordering indexed") {
        "Studio puts the ticks in order to build the playback timeline."
    } else if status == "Ready" || status.starts_with("Preparing playback") || status.starts_with("Loaded cached") {
        "Studio prepares the recording for display."
    } else {
        "Studio prepares artwork for this recording using the installed resource packs."
    }
}

impl App {
    pub(super) fn loading_progress(&self, ui: &mut egui::Ui) {
        if let Some(path) = self.doc_path() {
            let file = path.file_name().unwrap_or_default().to_string_lossy();
            ui.add(egui::Label::new(egui::RichText::new(file.as_ref()).strong()).truncate())
                .on_hover_text(path.display().to_string());
        }
        ui.spinner();
        if self.load.cancelled() {
            ui.label(crate::gui::i18n::tr("Cancelling…"));
            return;
        }
        ui.label(crate::gui::i18n::tr(&self.status));
        ui.label(crate::gui::i18n::tr(stage_help(&self.status)));
        ui.add_space(6.);
        if ui.add_sized([112., 28.], egui::Button::new(crate::gui::i18n::tr("Cancel"))).clicked() {
            self.load.cancel();
            ui.ctx().request_repaint();
        }
    }
    pub(super) fn finish_cancellation(&mut self, ctx: &egui::Context) {
        let exporting = self.file_progress.take().is_some();
        self.busy = false;
        self.error = false;
        self.caching_art = false;
        self.guide = None;
        self.documents.loading = None;
        if exporting && (self.info.is_some() || self.documents.others.is_empty()) {
            self.status = crate::gui::i18n::tr("Cancelled").into();
        } else if self.info.is_some() {
            self.status = crate::gui::i18n::tr("Artwork loading cancelled. The recording is still open.").into();
        } else if self.documents.others.is_empty() {
            self.status = crate::gui::i18n::tr("Opening cancelled.").into();
        } else {
            self.close_document(ctx, self.documents.slot);
        }
    }
    pub(super) fn browse_recordings(&mut self) {
        self.playing = false;
        self.held = None;
        self.playback.pause();
        self.audio.stop();
        self.log_browser.launch(recording_folder::initial(
            self.updates.game_plugins(),
            false,
        ));
    }
    fn document(&self, at: usize) -> &Self {
        let tabs = &self.documents;
        if at == tabs.slot {
            self
        } else {
            &tabs.others[at - usize::from(at > tabs.slot)]
        }
    }
    fn doc_path(&self) -> Option<&Path> {
        self.info
            .as_ref()
            .map(|s| s.path.as_path())
            .or(self.documents.loading.as_deref())
    }
    fn indexing(&self) -> bool {
        // Legacy JSONL conversion writes another file. Keep its existing
        // lock, as well as those for exports, repairs and artwork jobs.
        self.busy && (self.caching_art || (self.info.is_none()
            && self.documents.loading.as_deref().is_some_and(|p| {
                !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("jsonl"))
            })))
    }
    pub(super) fn background_progress(&mut self) {
        for doc in &mut self.documents.others {
            if !doc.indexing() || doc.documents.pending.is_some() {
                continue;
            }
            while let Ok(reply) = doc.rx.try_recv() {
                // A cached-art request can follow an outstanding frame
                // prefetch. Neither kind of frame completes the artwork job.
                let reply = match reply {
                    Reply::Progress(message) => {
                        doc.status = message;
                        continue;
                    }
                    Reply::Ahead(index, frame) => {
                        doc.accept_ahead(index, frame);
                        continue;
                    }
                    Reply::PauseFrame(index, frame) => {
                        doc.playback.accept_pause(index, frame);
                        continue;
                    }
                    reply => reply,
                };
                match &reply {
                    Reply::Error(message) | Reply::Interrupted(_, message) => {
                        doc.error = true;
                        doc.status.clone_from(message);
                    }
                    Reply::Unsupported(review) => {
                        doc.error = true;
                        doc.status = review.message().into();
                    }
                    Reply::Cancelled(_) => doc.status = crate::gui::i18n::tr("Cancelled").into(),
                    _ => doc.status = crate::gui::i18n::tr("Ready to view").into(),
                }
                doc.documents.pending = Some(reply);
                break;
            }
        }
    }
    pub(super) fn background_loading(&self) -> bool {
        self.documents.others.iter().any(|doc| doc.indexing() && doc.documents.pending.is_none())
    }
    fn swap_session(&mut self, ctx: &egui::Context, mut other: App) -> App {
        self.playing = false;
        self.held = None;
        self.playback.pause();
        self.audio.stop();
        self.sync_layout();
        self.documents.font = game_font::current(ctx);
        game_font::restore(ctx, other.documents.font.take());
        // The updater, preferences and any live operations belong to Studio.
        mem::swap(&mut self.fullscreen, &mut other.fullscreen);
        mem::swap(&mut self.updates, &mut other.updates);
        self.log_browser.swap_shared(&mut other.log_browser);
        mem::swap(&mut self.opening, &mut other.opening);
        mem::swap(&mut self.settings, &mut other.settings);
        mem::swap(
            &mut self.settings.hidden_types,
            &mut other.settings.hidden_types,
        );
        mem::swap(
            &mut self.settings.hidden_label_types,
            &mut other.settings.hidden_label_types,
        );
        mem::swap(
            &mut self.settings.hidden_placements,
            &mut other.settings.hidden_placements,
        );
        mem::swap(&mut self.recorder, &mut other.recorder);
        mem::swap(&mut self.prefs, &mut other.prefs);
        mem::swap(&mut self.home_icon, &mut other.home_icon);
        mem::swap(&mut self.documents.others, &mut other.documents.others);
        if std::mem::take(&mut other.documents.resume_on_return) {
            other.playing = true;
            other.play_cursor = other.cursor;
            other.play_at = Instant::now();
        }
        other.documents.scroll = true;
        mem::swap(self, &mut other);
        other
    }
    fn select_document(&mut self, ctx: &egui::Context, at: usize, close: bool) {
        let slot = self.documents.slot;
        if at == slot || at > self.documents.others.len() {
            return;
        }
        let to = at - usize::from(at > slot);
        let next = self.documents.others.remove(to);
        let previous = self.swap_session(ctx, next);
        if !close {
            // The selected tab is no longer in others. When it was to our
            // left, the old active tab's insertion point moved left by one.
            let previous_index = slot - usize::from(at < slot);
            self.documents.others.insert(previous_index, previous);
        }
        self.documents.slot = if close { to } else { at };
        if let Some(info) = &self.info {
            recording_folder::remember(&info.path);
        }
        if self.indexing() {
            self.poll();
        }
    }
    fn close_document(&mut self, ctx: &egui::Context, at: usize) {
        let slot = self.documents.slot;
        if at != slot {
            self.documents.others.remove(at - usize::from(at > slot));
            self.documents.slot -= usize::from(at < slot);
        } else if self.documents.others.is_empty() {
            self.swap_session(ctx, Self::create(ctx.clone(), None, false));
            self.restore_layout();
            recording_folder::clear_previous();
        } else {
            self.select_document(
                ctx,
                if slot == self.documents.others.len() {
                    slot - 1
                } else {
                    slot + 1
                },
                true,
            );
        }
        ctx.request_repaint();
    }
    #[cfg(any(windows, test))]
    pub(super) fn open_external(&mut self, ctx: &egui::Context, path: PathBuf) {
        // Manual tab changes still pause. An external open suspends the old
        // clock, then resumes at its exact cursor when the user returns.
        self.documents.resume_on_return = self.playing;
        self.open_tab(ctx, path);
        self.documents.resume_on_return = false;
    }

    pub(super) fn open_tab(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.open_tab_mode(ctx, path, false, log_browser::Source::External);
    }
    pub(super) fn open_tab_mode(&mut self, ctx: &egui::Context, path: PathBuf, original: bool, source: log_browser::Source) {
        self.exit_playback(ctx);
        // A pending load has already chosen whether to consult the cache.
        // Switching to it can immediately apply a reply and show a prompt,
        // so match the requested mode before activating any document.
        if let Some(at) = (0..=self.documents.others.len()).find(|&i| {
            let doc = self.document(i);
            (doc.info.is_some() || doc.indexing())
                && doc.skip_artwork_prompt == original
                && doc.doc_path() == Some(path.as_path())
        }) {
            if self.document(at).info.is_some() {
                source.remember(&path);
            }
            self.select_document(ctx, at, false);
            ctx.request_repaint();
            return;
        }
        if self.info.is_some() || self.indexing() {
            let slot = self.documents.slot;
            let previous = self.swap_session(ctx, Self::create(ctx.clone(), None, false));
            self.documents.others.insert(slot, previous);
            self.documents.slot = self.documents.others.len();
            self.restore_layout();
        }
        self.open_mode(path, original, source);
        ctx.request_repaint();
    }
    pub(super) fn document_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = &ui.ctx().clone();
        self.background_progress();
        if self.doc_path().is_none() && self.documents.others.is_empty() {
            return;
        }
        let count = self.documents.others.len() + 1;
        let slot = self.documents.slot;
        let unlocked = (!self.busy || self.indexing())
            && !self.updates.working()
            && !self.log_browser.is_open()
            && self.split.is_none()
            && self.guide.is_none()
            && self.artwork_notice.is_none()
            && self.playback_offer.is_none()
            && !self.recorder.open;
        let (mut select, mut close, mut add) = (None, None, false);
        // These shortcuts bypass the normal command dispatcher. Respect the
        // same dialog and keyboard focus guards before touching another log.
        if unlocked && !self.prefs.open && !self.show_help && !self.updates.visible()
            && self.pack_form.is_none()
            && !ctx.egui_wants_keyboard_input() && !egui::Popup::is_any_open(ctx)
        {
            ui.input_mut(|input| {
                if !input.focused { return; }
                // A held W must not keep closing the neighbouring recordings.
                let fresh_close = input.events.iter().any(|e| matches!(e,
                    egui::Event::Key { key: egui::Key::W, pressed: true, repeat: false,
                        modifiers, .. } if modifiers.ctrl
                ));
                if !self.busy && fresh_close && input.consume_key(egui::Modifiers::CTRL, egui::Key::W) {
                    close = Some(slot);
                }
                if input.consume_key(
                    egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
                    egui::Key::Tab,
                ) {
                    select = Some((slot + count - 1) % count);
                } else if input.consume_key(egui::Modifiers::CTRL, egui::Key::Tab) {
                    select = Some((slot + 1) % count);
                }
            });
        }
        let scroll = mem::take(&mut self.documents.scroll);
        egui::Panel::top("open_recordings").show(ui, |ui| {
            ui.add_enabled_ui(unlocked, |ui| {
                ui.horizontal(|ui| {
                    add = ui
                        .add_enabled(!self.busy, egui::Button::new("+"))
                        .on_hover_text(crate::gui::i18n::tr("Open another recording in a tab"))
                        .clicked();
                    ui.separator();
                    egui::ScrollArea::horizontal()
                        .id_salt("recording_tabs")
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 3.;
                                for at in 0..count {
                                    let doc = self.document(at);
                                    let path = doc.doc_path();
                                    let mut title = self.log_browser.title(doc.documents.name_key.as_deref())
                                        .map(str::to_owned).or_else(|| path.map(name)).unwrap_or_else(|| crate::gui::i18n::tr("Recording").into());
                                    if doc.skip_artwork_prompt {
                                        title.push_str(" · ");
                                        title.push_str(crate::gui::i18n::tr("Original"));
                                    } else if doc.info.as_ref().and_then(|info| info.assets.as_ref())
                                        .is_some_and(|art| art.pack_preview.is_some())
                                    {
                                        title.push_str(" · ");
                                        title.push_str(crate::gui::i18n::tr("Art preview"));
                                    } else if doc.info.as_ref().is_some_and(|info| info.assets.is_some())
                                        && !title.strip_suffix(crate::gui::i18n::tr("Art")).is_some_and(|s| s.ends_with(" · "))
                                    {
                                        title.push_str(" · ");
                                        title.push_str(crate::gui::i18n::tr("Art"));
                                    }
                                    let loading = doc.indexing() && doc.documents.pending.is_none();
                                    let closable = !doc.busy || doc.documents.pending.is_some();
                                    ui.push_id(at, |ui| {
                                        if loading {
                                            ui.add(egui::Spinner::new().size(12.)).on_hover_text(&doc.status);
                                        } else if doc.error {
                                            ui.colored_label(ui.visuals().error_fg_color, "!").on_hover_text(&doc.status);
                                        }
                                        let label = ui.add(
                                            egui::Button::selectable(at == slot, title).truncate(),
                                        );
                                        if label.clicked() {
                                            select = Some(at);
                                        }
                                        if closable && label.middle_clicked() {
                                            close = Some(at);
                                        }
                                        if scroll && at == slot {
                                            label.scroll_to_me(Some(egui::Align::Center));
                                        }
                                        if let Some(p) = path {
                                            label.on_hover_text(format!("{}\n{}", p.display(), doc.status));
                                        }
                                        if ui
                                            .add_enabled(closable, egui::Button::new("×").small())
                                            .on_hover_text(crate::gui::i18n::tr("Close recording  ·  Ctrl+W"))
                                            .clicked()
                                        {
                                            close = Some(at);
                                        }
                                        ui.separator();
                                    });
                                }
                            });
                        });
                })
            });
        });
        if let Some(at) = close {
            self.close_document(ui.ctx(), at);
        } else if let Some(at) = select {
            self.select_document(ctx, at, false);
            ui.ctx().request_repaint();
        } else if add {
            self.browse_recordings();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn indexing_tab(ctx: &egui::Context) -> (App, mpsc::Sender<Reply>) {
        let mut app = App::from_context(ctx.clone(), None);
        let (tx, rx) = mpsc::channel();
        app.rx = rx;
        app.busy = true;
        app.documents.loading = Some("large.cctlog".into());
        let mut ready = App::create(ctx.clone(), None, false);
        ready.info = Some(Arc::new(Info { path: "ready.cctlog".into(), ..Default::default() }));
        ready.cursor = 27;
        app.documents.others.push(ready);
        (app, tx)
    }

    #[test]
    fn issue_004_external_open_suspends_clock_and_restores_tab() {
        let ctx = egui::Context::default();
        let (mut app, _tx) = indexing_tab(&ctx);
        app.select_document(&ctx, 1, false);
        app.playing = true;
        app.open_external(&ctx, "large.cctlog".into());
        assert_eq!(app.documents.slot, 0);
        assert_eq!(app.documents.others.len(), 1);
        assert!(!app.document(1).playing);
        app.select_document(&ctx, 1, false);
        assert_eq!((app.playing, app.cursor, app.play_cursor), (true, 27, 27));
        app.playing = false;
        app.open_external(&ctx, "another.cctdemo".into());
        assert_eq!(app.documents.slot, 2);
        assert_eq!(app.documents.others.len(), 2);
        assert_eq!(app.document(1).cursor, 27);
        assert!(!app.document(1).documents.resume_on_return);
    }

    #[test]
    fn tab_shortcuts_respect_dialogs_and_close_once_per_press() {
        let ctx = egui::Context::default();
        let (mut app, _tx) = indexing_tab(&ctx);
        app.busy = false;
        let press = |app: &mut App, key, repeat, release| {
            let mut output = ctx.run_ui(egui::RawInput {
                events: [true, false].into_iter().take(if release { 2 } else { 1 }).map(|pressed| egui::Event::Key {
                    key, physical_key: None, pressed, repeat, modifiers: egui::Modifiers::CTRL,
                }).collect(),
                ..Default::default()
            }, |ui| app.document_bar(ui));
            output.textures_delta.clear();
        };
        app.prefs.open = true;
        press(&mut app, egui::Key::Tab, false, true);
        assert_eq!(app.documents.slot, 0);
        app.prefs.open = false;
        app.show_help = true;
        press(&mut app, egui::Key::W, false, false);
        assert_eq!(app.documents.others.len(), 1);
        app.show_help = false;
        press(&mut app, egui::Key::W, true, true);
        assert_eq!(app.documents.others.len(), 1);
        press(&mut app, egui::Key::W, false, true);
        assert!(app.documents.others.is_empty());
        assert_eq!(app.cursor, 27);
    }

    #[test]
    fn cancel_during_indexing_returns_to_the_other_recording() {
        let ctx = egui::Context::default();
        let (mut app, tx) = indexing_tab(&ctx);
        assert!(app.load.begin() && app.load.cancel());
        tx.send(Reply::Progress("Indexed 100000 gameplay records…".into())).unwrap();
        assert!(!app.load.finish());
        tx.send(Reply::Cancelled(ctx.clone())).unwrap();
        app.poll();
        assert!(!app.busy && !app.error && app.documents.others.is_empty());
        assert_eq!(app.doc_path(), Some(Path::new("ready.cctlog")));
        assert_eq!(app.cursor, 27);
        assert!(app.guide.is_none() && app.artwork_notice.is_none());
    }

    #[test]
    fn playback_copy_opens_without_indexing_the_source_and_preserves_existing_tabs() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("input.cctlog");
        let mut file = container::Writer::new(Vec::new()).unwrap();
        file.frame(1, b"{\"event\":\"session\",\"schema\":1}\n{\"event\":\"tick_end\",\"context\":1,\"tick\":1}\n").unwrap();
        let original = file.finish().unwrap();
        std::fs::write(&input, &original).unwrap();
        for loaded in [false, true] {
            let ctx = egui::Context::default();
            let mut app = App::create(ctx.clone(), None, false);
            if loaded {
                app.info = Some(Arc::new(Info { path: input.clone(), ..Default::default() }));
                app.cursor = 27;
            }
            let output = dir.path().join(format!("play-{loaded}.cctlog"));
            app.work(Work::PlaybackCopy {
                input: input.clone(), output: output.clone(), open_after: true, progress: "Extracting recording",
            });
            loop {
                let reply = app.rx.recv_timeout(Duration::from_secs(10)).expect("no playback copy reply");
                match reply {
                    Reply::Progress(_) => continue,
                    Reply::PlaybackReady(..) => app.documents.pending = Some(reply),
                    Reply::Error(error) => panic!("{error}"),
                    _ => panic!("unexpected reply while extracting"),
                }
                break;
            }
            app.poll();
            assert_eq!(app.documents.loading.as_ref(), Some(&output));
            assert_eq!(app.documents.others.len(), usize::from(loaded));
            if loaded {
                assert_eq!(app.document(0).doc_path(), Some(input.as_path()));
                assert_eq!(app.document(0).cursor, 27);
            }
            assert_eq!(std::fs::read(&input).unwrap(), original);
        }
    }

    #[test]
    fn manage_recordings_exports_a_different_log_without_switching_tabs() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("selected.cctlog");
        let mut file = container::Writer::new(Vec::new()).unwrap();
        file.frame(1, b"{\"event\":\"session\",\"schema\":1}\n{\"event\":\"tick_end\",\"context\":1,\"tick\":1}\n").unwrap();
        let original = file.finish().unwrap();
        std::fs::write(&input, &original).unwrap();
        let parts = dir.path().join("parts");
        let output = dir.path().join("playback.cctlog");
        let ctx = egui::Context::default();
        let mut app = App::create(ctx, None, false);
        let current = dir.path().join("different.cctlog");
        app.info = Some(Arc::new(Info { path: current.clone(), ..Default::default() }));
        app.cursor = 27;
        let run = |app: &mut App, job| {
            app.work(job);
            assert!(app.busy && app.file_progress.is_some());
            while app.busy {
                app.documents.pending = Some(app.rx.recv_timeout(Duration::from_secs(10)).unwrap());
                app.poll();
            }
            assert!(!app.error, "{}", app.status);
            assert!(app.documents.others.is_empty() && app.documents.loading.is_none());
            assert!(app.file_progress.is_none() && !app.load.active());
            assert_eq!(app.doc_path(), Some(current.as_path()));
            assert_eq!(app.cursor, 27);
        };
        run(&mut app, Work::Split(input.clone(), parts.clone(), 128 + (original.len() as u64).div_ceil(2)));
        let part = parts.join("session-00002-of-00002.cctpart");
        assert!(part.exists());
        run(&mut app, Work::PlaybackCopy {
            input: part, output: output.clone(), open_after: false, progress: "Extracting recording",
        });
        assert!(output.is_file());
        assert_eq!(std::fs::read(input).unwrap(), original);
        assert!(!current.exists());
    }

    #[test]
    fn cancelled_worker_does_not_offer_recovery_or_attach_stale_artwork() {
        let ctx = egui::Context::default();
        let load = container::LoadControl::default();
        let (tx, rx) = spawn(ctx, load.clone());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("demo.cctlog");
        std::fs::write(&path, b"incomplete file").unwrap();
        let receive = || loop {
            let r = rx.recv_timeout(Duration::from_secs(10)).expect("reader did not reply");
            if !matches!(r, Reply::Progress(_)) { break r; }
        };
        assert!(load.begin() && load.cancel());
        let open = || Work::Open {
            request: OpenRequest { path: path.clone(), use_cache: false, source: log_browser::Source::External },
            suggest_playback: true,
        };
        tx.send(open()).unwrap();
        assert!(matches!(receive(), Reply::Cancelled(_)));
        assert!(!load.active());
        let mut file = container::Writer::new(Vec::new()).unwrap();
        file.frame(1, b"{\"event\":\"tick_end\",\"tick\":1,\"context\":1}\n").unwrap();
        std::fs::write(&path, file.finish().unwrap()).unwrap();
        assert!(load.begin());
        tx.send(open()).unwrap();
        assert!(matches!(receive(), Reply::Loaded(..)));
        assert!(load.begin() && load.cancel());
        tx.send(Work::PackArt(path, None)).unwrap();
        assert!(matches!(receive(), Reply::Cancelled(_)));
        tx.send(Work::Seek(0)).unwrap();
        assert!(matches!(receive(), Reply::Detail(d, _) if d.tick == 1));
    }

    #[test]
    fn ctrl_tab_during_indexing_keeps_progress_and_defers_completion_until_selected() {
        let ctx = egui::Context::default();
        let (mut app, tx) = indexing_tab(&ctx);
        app.settings.show_artwork_notice = false;
        let mut output = ctx.run_ui(egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Tab,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::CTRL,
            }],
            ..Default::default()
        }, |ui| app.document_bar(ui));
        output.textures_delta.clear();
        assert_eq!(app.documents.slot, 1);
        assert!(app.background_loading());
        app.playing = true;
        tx.send(Reply::Progress("Indexing tick 400".into())).unwrap();
        app.background_progress();
        assert_eq!(app.document(0).status, "Indexing tick 400");
        let info = Arc::new(Info { path: "large.cctlog".into(), ..Default::default() });
        tx.send(Reply::Loaded(info, None, ctx.clone(), None)).unwrap();
        app.background_progress();
        assert!(!app.background_loading());
        assert_eq!(app.documents.slot, 1);
        assert!(app.playing && !app.busy && app.guide.is_none());
        assert_eq!(app.cursor, 27);
        assert!(app.document(0).info.is_none());
        app.open_tab(&ctx, "large.cctlog".into());
        assert_eq!(app.documents.others.len(), 1);
        assert_eq!(app.documents.slot, 0);
        assert_eq!(app.info.as_ref().unwrap().path.as_path(), Path::new("large.cctlog"));
        assert!(!app.busy && !app.settings.show_artwork_notice);
        assert!(!app.document(1).playing);
        assert_eq!(app.document(1).cursor, 27);
    }

    #[test]
    fn background_failure_belongs_only_to_its_own_tab() {
        let ctx = egui::Context::default();
        let (mut app, tx) = indexing_tab(&ctx);
        app.select_document(&ctx, 1, false);
        app.status = "Ready".into();
        tx.send(Reply::Error("Cannot index this recording".into())).unwrap();
        app.background_progress();
        assert_eq!(app.status, "Ready");
        assert!(!app.busy && !app.error && app.document(0).error);
        app.select_document(&ctx, 0, false);
        assert!(app.error && !app.busy && app.documents.pending.is_none());
        assert_eq!(app.status, "Cannot index this recording");
        app.select_document(&ctx, 1, false);
        assert_eq!(app.cursor, 27);
        assert!(!app.error && app.document(0).error);
    }

    #[test]
    fn original_and_normal_openings_of_the_same_path_keep_separate_pending_replies() {
        let ctx = egui::Context::default();
        let (mut app, normal) = indexing_tab(&ctx);
        let mut original = App::create(ctx.clone(), None, false);
        let (raw, rx) = mpsc::channel();
        original.rx = rx;
        original.busy = true;
        original.skip_artwork_prompt = true;
        original.documents.loading = app.documents.loading.clone();
        app.documents.others.push(original);
        app.select_document(&ctx, 1, false);
        let path = PathBuf::from("large.cctlog");
        for tx in [normal, raw] {
            let info = Arc::new(Info { path: path.clone(), ..Default::default() });
            tx.send(Reply::Loaded(info, None, ctx.clone(), None)).unwrap();
        }
        app.background_progress();
        app.open_tab_mode(&ctx, path.clone(), true, log_browser::Source::List);
        assert_eq!(app.documents.slot, 2);
        assert!(app.skip_artwork_prompt && app.artwork_notice.is_none());
        assert!(app.document(0).documents.pending.is_some());
        app.open_tab(&ctx, path.clone());
        assert_eq!(app.documents.slot, 0);
        assert!(!app.skip_artwork_prompt && app.artwork_notice.is_some());
        app.artwork_notice = None;
        app.open_tab_mode(&ctx, path, true, log_browser::Source::List);
        assert_eq!(app.documents.slot, 2);
        assert!(app.opening.artwork && app.artwork_notice.is_none());
        assert_eq!(app.documents.others.len(), 2);
    }

    #[test]
    fn opening_original_creates_a_new_tab_if_only_the_normal_mode_exists() {
        let ctx = egui::Context::default();
        let (mut app, _tx) = indexing_tab(&ctx);
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("same.cctlog");
        app.documents.loading = Some(path.clone());
        app.open_tab_mode(&ctx, path.clone(), true, log_browser::Source::List);
        assert_eq!(app.documents.slot, 2);
        assert!(app.skip_artwork_prompt && app.opening.artwork);
        assert_eq!(app.doc_path(), Some(path.as_path()));
        assert!(!app.document(0).skip_artwork_prompt);
        app.open_tab(&ctx, path);
        assert_eq!(app.documents.slot, 0);
        assert!(!app.skip_artwork_prompt && app.opening.artwork);
    }

    #[test]
    fn artwork_caching_can_run_in_an_inactive_recording() {
        let ctx = egui::Context::default();
        let (mut app, tx) = indexing_tab(&ctx);
        app.info = Some(Arc::new(Info { path: "large.cctlog".into(), ..Default::default() }));
        app.documents.loading = None;
        assert!(!app.indexing());
        app.caching_art = true;
        assert!(app.indexing());
        app.select_document(&ctx, 1, false);
        tx.send(Reply::Ahead(0, None)).unwrap();
        tx.send(Reply::PauseFrame(0, None)).unwrap();
        tx.send(Reply::Progress("Caching artwork".into())).unwrap();
        app.background_progress();
        assert!(app.background_loading());
        assert_eq!(app.document(0).status, "Caching artwork");
        assert_eq!(app.cursor, 27);
    }

    #[test]
    fn tab_state_survives_switches_and_closing_neighbours() {
        let ctx = egui::Context::default();
        let mut app = App::from_context(ctx.clone(), None);
        for i in 0..3 {
            let mut doc = App::create(ctx.clone(), None, false);
            doc.cursor = i + 10;
            doc.center = [i as f64, 2.];
            app.documents.others.push(doc);
        }
        app.cursor = 5;
        app.playing = true;
        app.settings.hidden_placements.insert((1, 10));
        app.select_document(&ctx, 2, false);
        assert!(app.settings.hidden_placements.is_empty());
        assert!(app.document(0).settings.hidden_placements.contains(&(1, 10)));
        assert_eq!(app.cursor, 11);
        assert_eq!(app.center, [1., 2.]);
        assert!(!app.document(0).playing);
        assert_eq!(app.document(0).cursor, 5);
        assert!(
            app.documents
                .others
                .iter()
                .all(|d| d.documents.others.is_empty())
        );
        app.close_document(&ctx, 0);
        assert_eq!(app.documents.slot, 1);
        app.close_document(&ctx, 1);
        assert_eq!(app.cursor, 12);
        app.close_document(&ctx, 1);
        assert_eq!(app.cursor, 10);
        assert!(app.documents.others.is_empty());
        assert_eq!(
            name(Path::new("telemetry-20260802T091553-99-art.cctlog")),
            "02/08/2026   09:15:53 · Art"
        );
        assert_eq!(name(Path::new("19-18-55_29-12-2026-2-max.cctlog")), "19:18:55   29/12/2026-2-max");
    }
}
