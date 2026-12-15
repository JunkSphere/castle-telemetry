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

pub(super) fn refresh(
    ctx: &egui::Context,
    handle: &mut egui::TextureHandle,
    accent: Color32,
    panel: Color32,
) {
    handle.set(
        egui::ColorImage::from_rgba_unmultiplied([112, 112], &tint(HOME, accent, panel)),
        egui::TextureOptions::LINEAR,
    );
    let icon = egui::IconData {
        rgba: tint(WINDOW, accent, panel),
        width: 64,
        height: 64,
    };
    ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(Arc::new(icon))));
}

#[cfg(test)]
mod tests {
    use super::*;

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
