//! Window state belongs to Studio, never to a saved profile or recording.
use super::*;

#[derive(Default)]
pub(super) struct Fullscreen {
    pub(super) application: bool,
    // Playback temporarily uses Positions, even when entered from a data tab.
    previous_tab: Option<usize>,
    native: bool,
}

impl Fullscreen {
    pub(super) fn playback(&self) -> bool {
        self.previous_tab.is_some()
    }

    pub(super) fn active(&self) -> bool {
        self.application || self.playback()
    }
}

impl App {
    pub(super) fn can_expand_playback(&self) -> bool {
        self.info.is_some() && !self.indices.is_empty() && !self.caching_art
            && !self.prefs.open && !self.show_help && self.split.is_none()
            && !self.log_browser.is_open() && !self.recorder.open && self.guide.is_none()
            && self.artwork_notice.is_none() && self.pack_form.is_none() && !self.updates.visible()
    }

    pub(super) fn sync_fullscreen(&mut self, ctx: &egui::Context) {
        // Native transitions can take several frames. Only a change reported
        // by the window manager should override our last request.
        if let Some(full) = ctx.input(|i| i.viewport().fullscreen)
            && self.fullscreen.native != full
        {
            self.fullscreen.native = full;
            if !full {
                self.restore_tab();
            }
            if !self.fullscreen.playback() {
                self.fullscreen.application = full;
            }
        }
        if self.fullscreen.playback() && !self.can_expand_playback() {
            self.exit_playback(ctx);
        }
    }

    fn restore_tab(&mut self) {
        if let Some(tab) = self.fullscreen.previous_tab.take() {
            self.tab = tab;
        }
    }

    pub(super) fn exit_playback(&mut self, ctx: &egui::Context) {
        if self.fullscreen.playback() {
            self.restore_tab();
            if !self.fullscreen.application {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            }
            ctx.request_repaint();
        }
    }

    pub(super) fn toggle_fullscreen(&mut self, ctx: &egui::Context, playback: bool) {
        let was_full = self.fullscreen.active();
        if playback {
            if self.fullscreen.playback() {
                self.exit_playback(ctx);
                return;
            }
            if !self.can_expand_playback() {
                return;
            }
            self.fullscreen.previous_tab = Some(std::mem::take(&mut self.tab));
        } else {
            self.restore_tab();
            self.fullscreen.application ^= true;
        }
        if was_full != self.fullscreen.active() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!was_full));
        }
        ctx.request_repaint();
    }
}
