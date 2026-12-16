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
    pub(super) loading: Option<PathBuf>,
}
fn name(path: &Path) -> String {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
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
        return format!(
            "{}/{}/{}   {}:{}:{}{}",
            &stamp[6..8],
            &stamp[4..6],
            &stamp[..4],
            &stamp[9..11],
            &stamp[11..13],
            &stamp[13..15],
            if name.ends_with("-art") {
                " · Art"
            } else {
                ""
            }
        );
    }
    name.into_owned()
}
impl App {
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
    fn swap_session(&mut self, ctx: &egui::Context, mut other: App) -> App {
        self.playing = false;
        self.held = None;
        self.playback.pause();
        self.audio.stop();
        self.sync_layout();
        self.documents.font = game_font::current(ctx);
        game_font::restore(ctx, other.documents.font.take());
        mem::swap(&mut self.default_search, &mut other.default_search);
        // The updater, preferences and any live operations belong to Studio.
        mem::swap(&mut self.updates, &mut other.updates);
        mem::swap(&mut self.opening, &mut other.opening);
        mem::swap(&mut self.settings, &mut other.settings);
        mem::swap(
            &mut self.settings.hidden_types,
            &mut other.settings.hidden_types,
        );
        mem::swap(&mut self.recorder, &mut other.recorder);
        mem::swap(&mut self.prefs, &mut other.prefs);
        mem::swap(&mut self.documents.others, &mut other.documents.others);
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
            self.documents.others.insert(slot, previous);
        }
        self.documents.slot = if close { to } else { at };
        if let Some(info) = &self.info {
            recording_folder::remember(&info.path);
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
    pub(super) fn open_tab(&mut self, ctx: &egui::Context, path: PathBuf) {
        if let Some(at) = (0..=self.documents.others.len()).find(|&i| {
            self.document(i)
                .info
                .as_ref()
                .is_some_and(|f| f.path == path)
        }) {
            self.select_document(ctx, at, false);
            ctx.request_repaint();
            return;
        }
        if self.info.is_some() {
            let slot = self.documents.slot;
            let previous = self.swap_session(ctx, Self::create(ctx.clone(), None, false));
            self.documents.others.insert(slot, previous);
            self.documents.slot = self.documents.others.len();
            self.restore_layout();
        }
        self.open(path);
        ctx.request_repaint();
    }
    pub(super) fn document_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = &ui.ctx().clone();
        if self.doc_path().is_none() && self.documents.others.is_empty() {
            return;
        }
        let count = self.documents.others.len() + 1;
        let slot = self.documents.slot;
        let unlocked = !self.busy
            && !self.updates.working()
            && !self.log_browser.is_open()
            && self.guide.is_none()
            && self.artwork_notice.is_none()
            && !self.recorder.open;
        let (mut select, mut close, mut add) = (None, None, false);
        if unlocked && !ui.ctx().egui_wants_keyboard_input() {
            ui.input_mut(|input| {
                if input.consume_key(egui::Modifiers::CTRL, egui::Key::W) {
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
                        .button("+")
                        .on_hover_text("Open another recording in a tab")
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
                                    let title =
                                        path.map(name).unwrap_or_else(|| "Recording".into());
                                    ui.push_id(at, |ui| {
                                        let label = ui.add(
                                            egui::Button::selectable(at == slot, title).truncate(),
                                        );
                                        if label.clicked() {
                                            select = Some(at);
                                        }
                                        if label.middle_clicked() {
                                            close = Some(at);
                                        }
                                        if scroll && at == slot {
                                            label.scroll_to_me(Some(egui::Align::Center));
                                        }
                                        if let Some(p) = path {
                                            label.on_hover_text(p.to_string_lossy());
                                        }
                                        if ui
                                            .small_button("×")
                                            .on_hover_text("Close recording  ·  Ctrl+W")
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
        app.select_document(&ctx, 2, false);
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
    }
}
