//! Theme the two inks of the same helmet that Explorer displays.
use super::*;

#[cfg(any(windows, test))]
mod associations;
#[cfg(any(windows, test))]
#[path = "../../windows/ico.rs"]
mod ico;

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
    let (shell, visor) = settings.ui.icon_colours();
    window_icon(shell, visor)
}

// Explorer caches by resource name and index. Give each palette its own
// file and provide each shell size without resampling the 64px window icon.
#[cfg(any(windows, test))]
fn encode_icon((shell, visor): (Color32, Color32)) -> Vec<u8> {
    let mut masks = include_bytes!(concat!(env!("OUT_DIR"), "/studio-shell.mask")).as_slice();
    ico::encode(ico::SHELL_SIZES, |n| {
        let (mask, rest) = masks.split_at(n * n * 2);
        masks = rest;
        tint(mask, shell, visor)
    })
}

#[cfg(any(windows, test))]
pub(super) fn icon_name(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(bytes);
    let [a, b, c, d, e, f] = [hash[0], hash[1], hash[2], hash[3], hash[4], hash[5]];
    format!("studio-{a:02x}{b:02x}{c:02x}{d:02x}{e:02x}{f:02x}.ico")
}

#[cfg(any(windows, test))]
fn save_icon(dir: &std::path::Path, colours: (Color32, Color32)) -> anyhow::Result<(PathBuf, bool)> {
    let bytes = encode_icon(colours);
    std::fs::create_dir_all(dir)?;
    let folder = dir.symlink_metadata()?;
    anyhow::ensure!(folder.is_dir(), "Invalid Studio icon directory");
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        anyhow::ensure!(folder.file_attributes() & 0x400 == 0, "Redirected Studio icon directory");
    }
    let path = dir.join(icon_name(&bytes));
    if let Ok(meta) = path.symlink_metadata() {
        anyhow::ensure!(meta.is_file(), "Invalid Studio icon file");
        if meta.len() == bytes.len() as u64 && std::fs::read(&path)? == bytes {
            return Ok((path, false));
        }
    }
    preferences::write_json(&path, &bytes)?;
    Ok((path, true))
}

// Avoid collecting a new permanent file for every stop in the colour picker.
// Keep recent resources around for asynchronous shell reads. Never follow a
// link or remove an unrelated file, even one with a plausible-looking name.
#[cfg(any(windows, test))]
fn prune_icons(current: &std::path::Path) {
    let Some(dir) = current.parent() else { return };
    let Ok(files) = std::fs::read_dir(dir) else { return };
    let mut older = Vec::new();
    for entry in files.flatten() {
        let path = entry.path();
        if path == current || !associations::managed_name(&path) { continue; }
        let Ok(meta) = path.symlink_metadata() else { continue };
        if !meta.is_file() || meta.len() > 64 * 1024 { continue; }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 { continue; }
        }
        if let Ok(time) = meta.modified() { older.push((time, path)); }
    }
    older.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in older.into_iter().skip(63) {
        if let Ok(bytes) = std::fs::read(&path)
            && path.file_name() == Some(std::ffi::OsStr::new(&icon_name(&bytes)))
        {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(windows)]
static CURRENT_ICON: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

#[cfg(windows)]
pub(super) fn icon_path() -> Option<PathBuf> {
    if let Some(path) = CURRENT_ICON.lock().ok()?.as_ref()
        && path.is_file()
    {
        return Some(path.clone());
    }
    // Setup and repair can create the link before Studio has a window.
    let dir = settings_path()?.with_file_name("studio-icons");
    save_icon(&dir, Settings::load().ui.icon_colours()).ok().map(|(path, _)| path)
}

#[cfg(windows)]
fn shell_icon(window: &winit::window::Window, colours: Option<(Color32, Color32)>) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::HWND;
    unsafe extern "C" {
        fn ct_studio_taskbar(hwnd: HWND, icon: *const u16, changed: i32) -> i32;
    }
    let Ok(handle) = window.window_handle() else { return false };
    let RawWindowHandle::Win32(win) = handle.as_raw() else { return false };
    let hwnd = win.hwnd.get() as HWND;
    // The window and UTF-16 strings remain live throughout these synchronous calls.
    let Some(colours) = colours else {
        return unsafe { ct_studio_taskbar(hwnd, std::ptr::null(), 0) != 0 };
    };
    let Some(dir) = settings_path().map(|p| p.with_file_name("studio-icons")) else { return false };
    let Ok((path, created)) = save_icon(&dir, colours) else { return false };
    let previous = CURRENT_ICON.lock().ok().and_then(|mut p| p.replace(path.clone()));
    let changed = created || previous.is_some_and(|p| p != path);
    let associations_changed = associations::refresh(&path);
    let resource: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    // The bridge sends a separate SHCNE_ASSOCCHANGED only after a real write.
    let flags = i32::from(changed) | (i32::from(associations_changed) << 1);
    let refreshed = unsafe { ct_studio_taskbar(hwnd, resource.as_ptr(), flags) != 0 };
    if refreshed && created { prune_icons(&path); }
    refreshed
}

pub(super) struct StudioIcon {
    home: egui::TextureHandle,
    colours: Option<(Color32, Color32)>,
    #[cfg(any(windows, test))]
    taskbar: Option<Arc<egui::IconData>>,
    #[cfg(windows)]
    window: std::sync::Weak<winit::window::Window>,
    #[cfg(windows)]
    pending: Option<(Instant, bool)>, // deadline and whether this is a retry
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
            self.pending = Some((now + delay, false));
        }
        if let Some((due, retry)) = self.pending {
            if due > now {
                ctx.request_repaint_after(due - now);
            } else if shell_icon(window, self.colours) || retry {
                self.pending = None;
            } else {
                // A shell reader can briefly prevent replacing the link.
                // A newer colour change supersedes this single deferred retry.
                let delay = Duration::from_secs(1);
                self.pending = Some((now + delay, true));
                ctx.request_repaint_after(delay);
            }
        }
    }

    #[cfg(windows)]
    pub(super) fn close_taskbar(&mut self) {
        if let Some(window) = self.window.upgrade() {
            if self.pending.take().is_some() || self.taskbar.is_some() {
                shell_icon(&window, self.colours);
            }
            shell_icon(&window, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tapered_helmet_has_clear_margins_and_an_angled_visor() {
        let pixel = |x: usize, y: usize| &WINDOW[(y * 64 + x) * 2..][..2];
        for y in 0..64 {
            for x in 0..32 {
                assert_eq!(pixel(x, y), pixel(63 - x, y));
            }
        }
        // Ink weight, shell coverage. The cross remains opaque in Explorer.
        assert_eq!(pixel(32, 3), [0, 0]);
        assert_eq!(pixel(32, 60), [0, 0]);
        assert_eq!(pixel(32, 10), [255, 255]);
        assert_eq!(pixel(32, 25), [0, 255]);
        assert_eq!(pixel(20, 24), [255, 255]);
        assert_eq!(pixel(32, 56), [255, 255]);
        assert!(pixel(14, 37)[0] < pixel(24, 37)[0]);
    }

    #[test]
    fn issue_006_012_saved_palette_supplies_distinct_reusable_shell_resources() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut paths = Vec::new();
        let mut settings = Settings::default();
        settings.ui.custom = true;
        settings.ui.panel = [241, 230, 231];
        for accent in [[84, 12, 52], [27, 90, 14]] {
            settings.ui.accent = accent;
            let icon = startup_icon(&settings);
            assert_eq!(icon.rgba, tint(WINDOW, preferences::rgb(accent), preferences::rgb(settings.ui.panel)));
            let (path, changed) = save_icon(dir.path(), settings.ui.icon_colours())?;
            assert!(changed);
            assert_eq!(save_icon(dir.path(), settings.ui.icon_colours())?, (path.clone(), false));
            assert!(associations::managed_name(&path));
            paths.push(path.clone());
            let bytes = std::fs::read(&path)?;
            assert_eq!(&bytes[..6], &[0, 0, 1, 0, 7, 0]);
            assert!(bytes.len() <= 64 * 1024); // eligible for managed cleanup
            let mut end = 6 + 16 * ico::SHELL_SIZES.len();
            for (entry, &n) in bytes[6..end].chunks_exact(16).zip(ico::SHELL_SIZES) {
                assert_eq!(&entry[..2], &[n as u8, n as u8]);
                let length = u32::from_le_bytes(entry[8..12].try_into()?) as usize;
                let offset = u32::from_le_bytes(entry[12..16].try_into()?) as usize;
                assert_eq!(offset, end);
                end += length;
                let bgra = &bytes[offset + 40..][..n * n * 4];
                for rgb in [accent, settings.ui.panel] {
                    assert!(bgra.chunks_exact(4).any(|p| p == [rgb[2], rgb[1], rgb[0], 255]));
                }
                if n == 64 {
                    let rgba: Vec<u8> = bgra.chunks_exact(n * 4).rev()
                        .flat_map(|row| row.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]))
                        .collect();
                    assert_eq!(rgba, icon.rgba);
                }
            }
            assert_eq!(end, bytes.len());
        }
        assert_ne!(paths[0], paths[1]);
        settings.ui.accent = [84, 12, 52];
        assert_eq!(save_icon(dir.path(), settings.ui.icon_colours())?, (paths[0].clone(), false));
        settings.ui.panel[1] ^= 1;
        assert_ne!(save_icon(dir.path(), settings.ui.icon_colours())?.0, paths[0]);
        Ok(())
    }

    #[test]
    fn issue_006_icon_cleanup_keeps_the_active_resource_and_unrelated_files() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let keep = dir.path().join("studio-012345abcdef.ico");
        std::fs::write(&keep, b"unrelated")?;
        let current = save_icon(dir.path(), Settings::default().ui.icon_colours())?.0;
        for n in 0..70u8 {
            save_icon(dir.path(), (Color32::from_rgb(n, 117, 34), Color32::BLACK))?;
        }
        prune_icons(&current);
        assert!(current.is_file() && keep.is_file());
        assert!(std::fs::read_dir(dir.path())?.count() <= 65);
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
        // Sample the solid interiors of both inks, clear of the tapered edges.
        assert_eq!(at(32, 10), accent.to_array()); // centre of the V
        assert_eq!(at(27, 12), panel.to_array());
        assert_eq!(at(14, 30), accent.to_array());
        assert_eq!(at(15, 41), panel.to_array()); // crossbar
        assert_eq!(at(20, 49), accent.to_array());
        assert_eq!(at(32, 51), panel.to_array());
        assert_eq!(at(32, 56), accent.to_array()); // connected chin
        assert_eq!(at(17, 56)[3], 0);
    }
}
