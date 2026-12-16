//! Theme the two inks of the same helmet that Explorer displays.
use super::*;

const HOME: &[u8; 112 * 112 * 2] = include_bytes!(concat!(env!("OUT_DIR"), "/studio-home.mask"));
const WINDOW: &[u8; 64 * 64 * 2] = include_bytes!(concat!(env!("OUT_DIR"), "/studio.mask"));

fn tint(mask: &[u8], accent: Color32, panel: Color32) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(mask.len() * 2);
    for pair in mask.chunks_exact(2) {
        let a = u32::from(pair[0]);
        for k in 0..3 {
            pixels.push(
                ((u32::from(accent[k]) * a + u32::from(panel[k]) * (255 - a) + 127) / 255) as u8,
            );
        }
        pixels.push(pair[1]);
    }
    pixels
}

pub(super) struct StudioIcon {
    home: egui::TextureHandle,
    colours: Option<(Color32, Color32)>,
    #[cfg(any(windows, test))]
    taskbar: Option<Arc<egui::IconData>>,
}

impl StudioIcon {
    pub(super) fn new(ctx: &egui::Context) -> Self {
        Self {
            home: ctx.load_texture(
                "studio-icon",
                egui::ColorImage::from_rgba_unmultiplied(
                    [112, 112],
                    include_bytes!(concat!(env!("OUT_DIR"), "/studio-home.rgba")),
                ),
                egui::TextureOptions::LINEAR,
            ),
            colours: None,
            #[cfg(any(windows, test))]
            taskbar: None,
        }
    }

    pub(super) fn id(&self) -> egui::TextureId {
        self.home.id()
    }

    pub(super) fn refresh(&mut self, ctx: &egui::Context, accent: Color32, panel: Color32) {
        // Other appearance settings, such as UI scale, leave both inks unchanged.
        if self.colours == Some((accent, panel)) {
            return;
        }
        self.colours = Some((accent, panel));
        self.home.set(
            egui::ColorImage::from_rgba_unmultiplied([112, 112], &tint(HOME, accent, panel)),
            egui::TextureOptions::LINEAR,
        );
        let icon = Arc::new(egui::IconData {
            rgba: tint(WINDOW, accent, panel),
            width: 64,
            height: 64,
        });
        #[cfg(any(windows, test))]
        {
            self.taskbar = Some(Arc::clone(&icon));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(icon)));
    }

    // The viewport command sets ICON_SMALL. Windows uses ICON_BIG for the
    // running application's taskbar button and Alt+Tab. Winit owns both handles.
    #[cfg(windows)]
    pub(super) fn apply_taskbar(&mut self, frame: &eframe::Frame) {
        use winit::platform::windows::WindowExtWindows;

        if let Some(window) = frame.winit_window()
            && let Some(icon) = self.taskbar.take()
            && let Ok(native) =
                winit::window::Icon::from_rgba(icon.rgba.clone(), icon.width, icon.height)
        {
            window.set_taskbar_icon(Some(native));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taskbar_and_title_bar_share_one_update_per_colour_change() {
        let ctx = egui::Context::default();
        let mut logo = StudioIcon::new(&ctx);
        let a = Color32::from_rgb(120, 30, 220);
        let b = Color32::from_rgb(210, 100, 20);
        for (accent, panel, changed) in [
            (a, Color32::BLACK, true),
            (a, Color32::BLACK, false),
            (b, Color32::BLACK, true),
            (b, Color32::WHITE, true),
            (b, Color32::WHITE, false),
        ] {
            let mut output = ctx.run_ui(Default::default(), |ui| {
                logo.refresh(ui.ctx(), accent, panel);
            });
            output.textures_delta.clear();
            let mut icons = output.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .iter()
                .filter_map(|cmd| match cmd {
                    egui::ViewportCommand::Icon(Some(icon)) => Some(icon),
                    _ => None,
                });
            let pending = logo.taskbar.take();
            assert_eq!(pending.is_some(), changed);
            if let Some(taskbar) = pending {
                assert!(Arc::ptr_eq(&taskbar, icons.next().unwrap()));
                assert_eq!(taskbar.rgba, tint(WINDOW, accent, panel));
            }
            assert!(icons.next().is_none());
        }
    }

    #[test]
    fn default_palette_matches_startup_images() {
        let accent = Color32::from_rgb(99, 173, 246);
        let panel = Color32::from_gray(27);
        for (mask, image) in [
            (
                &HOME[..],
                &include_bytes!(concat!(env!("OUT_DIR"), "/studio-home.rgba"))[..],
            ),
            (
                &WINDOW[..],
                &include_bytes!(concat!(env!("OUT_DIR"), "/studio.rgba"))[..],
            ),
        ] {
            assert_eq!(tint(mask, accent, panel), image);
        }
    }

    #[test]
    fn palette_preserves_the_silhouette_and_recolours_both_inks() {
        let accent = Color32::from_rgb(90, 20, 64);
        let panel = Color32::from_rgb(16, 66, 81);
        let pixels = tint(WINDOW, accent, panel);
        let at = |x: usize, y: usize| {
            let i = (y * 64 + x) * 4;
            &pixels[i..i + 4]
        };
        assert_eq!(at(0, 0)[3], 0);
        assert_eq!(at(32, 8), accent.to_array()); // centre of the V
        assert_eq!(at(26, 8), panel.to_array());
        assert_eq!(at(13, 37), accent.to_array());
        assert_eq!(at(13, 45), panel.to_array()); // crossbar
        assert_eq!(at(23, 55), accent.to_array());
        assert_eq!(at(32, 56), panel.to_array());
        assert_eq!(at(32, 62), accent.to_array()); // connected chin
        assert_eq!(at(17, 62)[3], 0);
    }
}
