//! Native smoke test for the packaged synthetic scene. Exercise the real window,
//! renderer and asynchronous reader. Closing the window early must fail the job.
use super::{App, Settings, egui, native_options};
use anyhow::{Result, ensure};
use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

enum Stage {
    Opening,
    Playing,
    SeekingEnd,
    SeekingBack,
    PlaybackOnly,
    CapturePlayback,
    Restored,
    ReadingFrame(mpsc::Receiver<Arc<egui::ColorImage>>),
}

struct Check {
    app: App,
    stage: Stage,
    start: Instant,
    result: Option<mpsc::Sender<Result<()>>>,
}

impl Check {
    fn advance(&mut self, ctx: &egui::Context) -> Result<bool> {
        let app = &mut self.app;
        ensure!(!app.error, "Studio reported {}", app.status);
        ensure!(self.start.elapsed() < Duration::from_secs(60),
            "Timed out at cursor {} ({})", app.cursor, app.status);
        let tick = app.detail.as_ref().map(|d| d.tick);
        match &self.stage {
            Stage::Opening if tick == Some(1) => {
                ensure!(app.indices.len() == 300 && app.context == 1, "Wrong sample timeline");
                ensure!(app.info.as_ref().is_some_and(|i| i.assets.is_some()), "No sample artwork");
                // A fresh profile offers to name a new Log. Check that it blocks
                // fullscreen, then dismiss it without saving a synthetic Log name.
                if app.log_browser.has_name_editor() {
                    ensure!(!app.can_expand_playback(), "Playback would hide the naming prompt");
                    app.log_browser.reset();
                    println!("Dismissed first-open naming prompt for the synthetic Log");
                }
                ensure!(app.can_expand_playback(), "Playback is still blocked after opening the sample");
                app.assign(super::panels::Side::Left, super::panels::View::Rng);
                app.toggle_play();
                self.stage = Stage::Playing;
            }
            Stage::Playing if tick.is_some_and(|t| t > 1) => {
                if app.playing {
                    app.toggle_play();
                }
                app.cursor = 299;
                self.stage = Stage::SeekingEnd;
            }
            Stage::SeekingEnd if tick == Some(300) => {
                app.cursor = 0;
                self.stage = Stage::SeekingBack;
            }
            Stage::SeekingBack if tick == Some(1) => {
                ensure!(app.showing(super::panels::View::Positions)
                    && app.showing(super::panels::View::Rng), "RNG panel lost during playback");
                println!("Verified RNG on the left beside Positions during playback and seeks");
                ensure!(app.settings.player_inputs, "Fresh profile hid the input readout");
                app.toggle_fullscreen(ctx, false);
                self.stage = Stage::PlaybackOnly;
            }
            Stage::PlaybackOnly => {
                ensure!(app.fullscreen.application, "Studio did not enter full screen");
                app.toggle_fullscreen(ctx, true);
                ensure!(app.fullscreen.playback(), "Playback view did not expand");
                self.stage = Stage::CapturePlayback;
            }
            Stage::CapturePlayback => {
                // app.ui has now drawn the playback-only layout at least once.
                ensure!(app.fullscreen.playback(), "Playback view closed before capture");
                let (tx, rx) = mpsc::channel();
                ctx.request_screenshot(move |image| {
                    let _ = tx.send(image);
                });
                self.stage = Stage::ReadingFrame(rx);
            }
            Stage::ReadingFrame(rx) => {
                if let Ok(image) = rx.try_recv() {
                    let edges = image.pixels().windows(2).filter(|p| p[0] != p[1]);
                    ensure!(
                        image.width() >= 640 && image.height() >= 360 && edges.take(1000).count() == 1000,
                        "Empty or undersized OpenGL frame"
                    );
                    println!("Verified {}x{} Studio frame after playback and seeks to ticks 300 and 1",
                        image.width(), image.height());
                    ensure!(app.fullscreen.playback(), "Full screen playback ended early");
                    app.toggle_fullscreen(ctx, true);
                    self.stage = Stage::Restored;
                }
            }
            Stage::Restored => {
                ensure!(!app.fullscreen.playback() && app.fullscreen.application,
                    "Leaving playback did not restore Studio full screen");
                app.toggle_fullscreen(ctx, false);
                ensure!(!app.fullscreen.active() && tick == Some(1),
                    "Full screen toggles changed the selected tick or window mode");
                println!("Verified both full screen toggles and return to the previous view");
                return Ok(true);
            }
            _ => {}
        }
        Ok(false)
    }
}

impl eframe::App for Check {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.app.ui(ui, frame);
        match self.advance(ui.ctx()) {
            Ok(false) => ui.ctx().request_repaint_after(Duration::from_millis(16)),
            result => {
                if let Some(sender) = self.result.take() {
                    let _ = sender.send(result.map(|_| ()));
                }
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}

pub(crate) fn run(path: PathBuf) -> Result<()> {
    let (tx, rx) = mpsc::channel();
    let settings = Settings::default();
    eframe::run_native(
        "Castle Telemetry Studio",
        native_options(&settings),
        Box::new(move |cc| {
            Ok(Box::new(Check {
                app: App::with_settings(cc.egui_ctx.clone(), Some(path), true, settings),
                stage: Stage::Opening,
                start: Instant::now(),
                result: Some(tx),
            }))
        }),
    ).map_err(|e| anyhow::anyhow!("{e}"))?;
    rx.try_recv().map_err(|_| anyhow::anyhow!("Window closed before completing playback"))?
}
