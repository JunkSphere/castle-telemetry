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

fn window_icon(accent: Color32, panel: Color32) -> egui::IconData {
    egui::IconData {
        rgba: tint(WINDOW, accent, panel),
        width: 64,
        height: 64,
    }
}

pub(super) fn startup_icon(settings: &Settings) -> egui::IconData {
    window_icon(preferences::rgb(settings.ui.accent), preferences::rgb(settings.ui.panel))
}

// Windows can use the taskbar group's resource even when the window's two
// HICONs are correct. Store a single PNG-backed ICO beside the local settings.
#[cfg(any(windows, test))]
fn save_icon(path: &std::path::Path, icon: &egui::IconData) -> anyhow::Result<bool> {
    use image::{ImageEncoder, codecs::png::PngEncoder};
    // ICONDIR + one ICONDIRENTRY, followed by the 64px image at byte 22.
    let mut bytes = vec![0, 0, 1, 0, 1, 0, 64, 64, 0, 0, 1, 0, 32, 0, 0, 0, 0, 0, 22, 0, 0, 0];
    PngEncoder::new(&mut bytes).write_image(
        &icon.rgba, icon.width, icon.height, image::ExtendedColorType::Rgba8,
    )?;
    let length = (bytes.len() - 22) as u32;
    bytes[14..18].copy_from_slice(&length.to_le_bytes());
    if let Ok(meta) = path.symlink_metadata() {
        anyhow::ensure!(meta.is_file(), "Invalid Studio icon file");
        if meta.len() == bytes.len() as u64 && std::fs::read(path)? == bytes {
            return Ok(false);
        }
    }
    preferences::write_json(path, &bytes)?;
    Ok(true)
}

#[cfg(windows)]
pub(super) fn icon_path() -> Option<PathBuf> {
    settings_path().map(|p| p.with_file_name("studio-taskbar.ico"))
}

#[cfg(windows)]
fn shell_icon(window: &winit::window::Window, icon: Option<&egui::IconData>) {
    use std::os::windows::ffi::OsStrExt;
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::HWND;
    unsafe extern "C" {
        fn ct_studio_taskbar(hwnd: HWND, icon: *const u16, changed: i32);
    }
    let Ok(handle) = window.window_handle() else { return };
    let RawWindowHandle::Win32(win) = handle.as_raw() else { return };
    let hwnd = win.hwnd.get() as HWND;
    // The window and UTF-16 strings remain live throughout these synchronous calls.
    let Some(icon) = icon else {
        unsafe { ct_studio_taskbar(hwnd, std::ptr::null(), 0) };
        return;
    };
    let Some(path) = icon_path() else { return };
    let Ok(changed) = save_icon(&path, icon) else { return };
    let resource: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe { ct_studio_taskbar(hwnd, resource.as_ptr(), i32::from(changed)) };
}

pub(super) struct StudioIcon {
    home: egui::TextureHandle,
    colours: Option<(Color32, Color32)>,
    #[cfg(any(windows, test))]
    taskbar: Option<Arc<egui::IconData>>,
    #[cfg(windows)]
    window: std::sync::Weak<winit::window::Window>,
    #[cfg(windows)]
    pending: Option<(Instant, Arc<egui::IconData>)>,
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
            #[cfg(windows)]
            window: Default::default(),
            #[cfg(windows)]
            pending: None,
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
        let icon = Arc::new(window_icon(accent, panel));
        #[cfg(any(windows, test))]
        {
            self.taskbar = Some(Arc::clone(&icon));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(icon)));
    }

    // Update the window immediately. Only ask Explorer to refresh its group
    // icon once the colour picker stops moving.
    #[cfg(windows)]
    pub(super) fn apply_taskbar(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        use winit::platform::windows::WindowExtWindows;

        let Some(window) = frame.winit_window() else { return };
        let first = self.window.as_ptr() != Arc::as_ptr(window);
        if first {
            self.window = Arc::downgrade(window);
            if self.taskbar.is_none() && let Some((accent, panel)) = self.colours {
                self.taskbar = Some(Arc::new(window_icon(accent, panel)));
            }
        }
        let now = Instant::now();
        if let Some(icon) = self.taskbar.take() {
            if let Ok(native) = winit::window::Icon::from_rgba(icon.rgba.clone(), icon.width, icon.height) {
                window.set_taskbar_icon(Some(native));
            }
            let delay = if first { Duration::ZERO } else { Duration::from_millis(250) };
            self.pending = Some((now + delay, icon));
        }
        if let Some((due, icon)) = &self.pending {
            if *due <= now {
                shell_icon(window, Some(icon));
                self.pending = None;
            } else {
                ctx.request_repaint_after(*due - now);
            }
        }
    }

    #[cfg(windows)]
    pub(super) fn close_taskbar(&mut self) {
        if let Some(window) = self.window.upgrade() {
            if let Some((_, icon)) = self.pending.take() {
                shell_icon(&window, Some(&icon));
            }
            shell_icon(&window, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_palette_supplies_first_window_and_shell_icon() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("studio-taskbar.ico");
        let mut settings = Settings::default();
        settings.ui.custom = true;
        settings.ui.panel = [241, 230, 231];
        for accent in [[84, 12, 52], [27, 90, 14]] {
            settings.ui.accent = accent;
            let icon = startup_icon(&settings);
            assert_eq!(icon.rgba, tint(WINDOW, preferences::rgb(accent), preferences::rgb(settings.ui.panel)));
            assert!(save_icon(&path, &icon)?);
            assert!(!save_icon(&path, &icon)?);
            let bytes = std::fs::read(&path)?;
            assert_eq!(&bytes[..8], &[0, 0, 1, 0, 1, 0, 64, 64]);
            let length = u32::from_le_bytes(bytes[14..18].try_into()?) as usize;
            let offset = u32::from_le_bytes(bytes[18..22].try_into()?) as usize;
            assert_eq!(length + offset, bytes.len());
            let png = image::load_from_memory(&bytes[offset..])?.into_rgba8();
            assert_eq!(png.dimensions(), (64, 64));
            assert_eq!(png.as_raw(), &icon.rgba);
        }
        Ok(())
    }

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
