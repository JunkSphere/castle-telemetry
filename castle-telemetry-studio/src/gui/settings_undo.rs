//! Local to this Studio session. Hold one snapshot across a pointer drag.
//! File operations, playback position and the recorder's INI are outside it.
use super::*;
use std::collections::VecDeque;

const CAPACITY: usize = 48;

struct Before {
    settings: Settings,
    opening: recording_folder::Opening,
    recording: Option<PathBuf>,
}

enum Change {
    Profile(Box<Before>),
    Cache(cache_location::Change),
    Updates(update_view::Change),
    #[cfg(windows)]
    Shortcut(shortcut::Change),
}

#[derive(Default)]
pub(super) struct History {
    stack: VecDeque<Change>,
    before: Option<Box<Before>>,
    requested: bool,
}

impl History {
    fn push(&mut self, change: Change) {
        if self.stack.len() == CAPACITY { self.stack.pop_front(); }
        self.stack.push_back(change);
    }

    pub(super) fn button(&mut self, ui: &mut egui::Ui, enabled: bool) {
        self.requested |= ui.add_enabled(enabled && !self.stack.is_empty(), egui::Button::new(crate::gui::i18n::tr("Undo")))
            .on_hover_text(crate::gui::i18n::tr("Undo the last Studio settings change (Ctrl+Z)")).clicked();
    }
}

impl App {
    pub(super) fn start_settings_frame(&mut self, ctx: &egui::Context) {
        let h = &mut self.prefs.history;
        if !h.stack.is_empty() && !self.updates.working() && self.prefs.listen.is_none()
            && !self.recorder.open && !ctx.text_edit_focused() && !self.log_browser.is_open()
            && (self.prefs.open || !self.settings.ui.bindings.values().any(|v| v == "Ctrl+Z"))
            // egui's consume_key also accepts extra Shift/Alt. Those chords
            // can have their own assignments and must reach the dispatcher.
            && ctx.input_mut(|i| {
                let count = i.events.len();
                i.events.retain(|e| !matches!(e,
                    egui::Event::Key { key: egui::Key::Z, pressed: true, modifiers, .. }
                    if (modifiers.command || modifiers.ctrl) && !modifiers.alt && !modifiers.shift
                ));
                count != i.events.len()
            })
        {
            h.requested = true;
        }
        // Do not clone the profile on playback or on pointer motion alone.
        if h.before.is_some() || h.requested || !ctx.input(|i| i.pointer.any_down()
            || i.events.iter().any(|e| matches!(e, egui::Event::PointerButton { .. }
                | egui::Event::Key { .. } | egui::Event::MouseWheel { .. }
                | egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Cut))) {
            return;
        }
        self.sync_layout();
        self.prefs.history.before = Some(Box::new(Before {
            settings: self.settings.clone(),
            opening: self.opening,
            recording: self.info.as_ref().map(|i| i.path.clone()),
        }));
    }

    pub(super) fn finish_settings_frame(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.prefs.history.requested) {
            self.prefs.history.before = None;
            if let Some(change) = self.prefs.history.stack.pop_back() {
                let result = self.undo_setting(ctx, change);
                match result {
                    Ok(()) => self.prefs.notice = "Undid the last setting change.".into(),
                    Err(e) => {
                        self.prefs.notice = format!("Could not undo this change. {e}");
                        self.status.clone_from(&self.prefs.notice);
                        self.error = true;
                    }
                }
                ctx.request_repaint();
            }
            return;
        }
        if !ctx.input(|i| i.pointer.any_down())
            && let Some(before) = self.prefs.history.before.take()
        {
            self.sync_layout();
            // Changing document tabs isn't an edit to the user's profile.
            if before.recording.as_ref() == self.info.as_ref().map(|i| &i.path)
                && (before.settings != self.settings || before.opening != self.opening)
            {
                self.prefs.history.push(Change::Profile(before));
                ctx.request_repaint();
            }
        }
        if let Some(change) = self.updates.take_undo() {
            self.prefs.history.push(Change::Updates(change));
        }
        if let Some(change) = self.prefs.cache_location.take_undo() {
            self.prefs.history.push(Change::Cache(change));
        }
        #[cfg(windows)]
        if let Some(change) = self.prefs.shortcut.take_undo() {
            self.prefs.history.push(Change::Shortcut(change));
        }
    }

    fn undo_setting(&mut self, ctx: &egui::Context, change: Change) -> Result<(), String> {
        match change {
            Change::Profile(mut before) => {
                if before.recording.as_ref() != self.info.as_ref().map(|i| &i.path) {
                    // Per-recording exclusions and active tab layout never move to another log.
                    std::mem::swap(&mut before.settings.hidden_types, &mut self.settings.hidden_types);
                    std::mem::swap(&mut before.settings.hidden_placements, &mut self.settings.hidden_placements);
                    std::mem::swap(&mut before.settings.hidden_label_types, &mut self.settings.hidden_label_types);
                    before.settings.ui.sides = self.sides;
                    before.settings.ui.speed = self.speed;
                    before.settings.ui.art = self.world.open;
                    before.settings.ui.sound_tab = self.world.sound_tab;
                    before.settings.ui.values = self.live.mode;
                }
                if self.opening != before.opening {
                    before.opening.persist(self.info.as_ref().map(|i| i.path.as_path()))
                        .map_err(|e| e.to_string())?;
                    self.opening = before.opening;
                }
                self.settings = before.settings;
                self.prefs.zoom_preview = None;
                self.prefs.listen = None;
                self.restore_layout();
                self.theme(ctx);
                if !self.settings.play_sounds { self.audio.stop(); }
                self.settings.local_save().map_err(|e| e.to_string())
            }
            Change::Cache(c) => self.prefs.cache_location.undo(c),
            Change::Updates(c) => self.updates.undo(ctx, c),
            #[cfg(windows)]
            Change::Shortcut(c) => self.prefs.shortcut.undo(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn undo_restores_the_entire_edit_and_coalesces_pointer_drags() {
        let ctx = egui::Context::default();
        let mut app = App::from_context(ctx.clone(), None);
        app.prefs.open = true;
        let original = app.settings.clone();
        let frame = |app: &mut App, events, change: fn(&mut App)| {
            let mut out = ctx.run_ui(egui::RawInput { events, focused: true, ..Default::default() }, |ui| {
                app.start_settings_frame(ui.ctx());
                change(app);
                app.finish_settings_frame(ui.ctx());
            });
            out.textures_delta.clear();
        };
        let button = |pressed| egui::Event::PointerButton {
            pos: Pos2::new(30., 40.), pressed, button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut app, vec![button(true)], |a| a.settings.audio_gain = 0.2);
        frame(&mut app, vec![], |a| a.settings.audio_gain = 0.3);
        frame(&mut app, vec![button(false)], |a| a.settings.audio_gain = 0.4);
        assert_eq!(app.prefs.history.stack.len(), 1);
        frame(&mut app, vec![button(true)], |_| {});
        frame(&mut app, vec![button(false)], |a| {
            a.settings.ui.bindings.clear();
            a.settings.ui.accent = [7,22,70];
            a.settings.ui.custom = true;
            a.settings.hidden_label_types.insert("fx".into(), BTreeSet::from(["FX · smokefade".into()]));
            a.settings.hidden_placements.insert((2, 7));
            a.opening.reopen = false;
        });
        assert_eq!(app.prefs.history.stack.len(), 2);
        let z = |modifiers| egui::Event::Key {
            key: egui::Key::Z, physical_key: None, pressed: true, repeat: false, modifiers,
        };
        for extra in [egui::Modifiers::SHIFT, egui::Modifiers::ALT] {
            frame(&mut app, vec![z(egui::Modifiers::CTRL | extra)], |_| {});
            assert_eq!(app.prefs.history.stack.len(), 2);
            assert!(app.settings.ui.bindings.is_empty());
        }
        frame(&mut app, vec![z(egui::Modifiers::CTRL)], |_| {});
        assert_eq!(app.settings.ui, original.ui);
        assert!(app.settings.hidden_label_types.is_empty());
        assert!(app.settings.hidden_placements.is_empty());
        assert!(app.opening.reopen);
        assert_eq!(app.settings.audio_gain, 0.4);
        frame(&mut app, vec![], |a| a.prefs.history.requested = true);
        assert!(app.settings == original);
        assert!(app.prefs.history.stack.is_empty());
    }
}
