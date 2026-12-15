//! Local two-ink artwork. Red is the accent weight, alpha is coverage.
//! Store the artwork alone so a shared profile can be recoloured at any time.
use super::*;
use anyhow::{Result, ensure};
use image::imageops::FilterType;
use image::{ImageDecoder, ImageEncoder, RgbaImage};
use std::io::Cursor;

const EDITOR: &[u8] = include_bytes!("../../../tools/logo-editor.html");
const SIDE: u32 = 256;
const PNG_LIMIT: u64 = 512 * 1024;

fn read_png(bytes: &[u8]) -> Result<RgbaImage> {
    let decoder = image::codecs::png::PngDecoder::new(Cursor::new(bytes))?;
    ensure!(
        decoder.dimensions() == (SIDE, SIDE),
        "Choose the 256 × 256 mask from Save for Studio"
    );
    let image = image::DynamicImage::from_decoder(decoder)?.to_rgba8();
    ensure!(image.pixels().any(|p| p[3] != 0), "The logo is empty");
    ensure!(
        image
            .pixels()
            .all(|p| p[3] == 0 || (p[1] == 0 && p[2] == 0)),
        "Choose the mask from Save for Studio, rather than the colour preview"
    );
    Ok(image)
}

pub(super) fn decode(encoded: &str) -> Result<RgbaImage> {
    ensure!(
        encoded.len() <= PNG_LIMIT as usize * 2
            && encoded.len().is_multiple_of(2)
            && encoded.is_ascii(),
        "Invalid logo"
    );
    let mut bytes = Vec::with_capacity(encoded.len() / 2);
    for i in (0..encoded.len()).step_by(2) {
        bytes.push(u8::from_str_radix(&encoded[i..i + 2], 16)?);
    }
    read_png(&bytes)
}

fn import(bytes: &[u8]) -> Result<String> {
    // Only persist colour weights and coverage. Drop metadata and private paths.
    let image = read_png(bytes)?;
    let mut clean = Vec::new();
    image::codecs::png::PngEncoder::new(&mut clean).write_image(
        &image,
        SIDE,
        SIDE,
        image::ExtendedColorType::Rgba8,
    )?;
    Ok(container::hex(&clean))
}

fn tint(source: &mut [u8], accent: Color32, panel: Color32) {
    for p in source.chunks_exact_mut(4) {
        let weight = u32::from(p[0]);
        for channel in 0..3 {
            p[channel] = ((u32::from(accent[channel]) * weight
                + u32::from(panel[channel]) * (255 - weight)
                + 127)
                / 255) as u8;
        }
    }
}

pub(super) fn refresh(
    ctx: &egui::Context,
    handle: &mut egui::TextureHandle,
    encoded: &str,
    accent: Color32,
    panel: Color32,
) {
    let custom = (!encoded.is_empty())
        .then(|| decode(encoded).ok())
        .flatten();
    let output = |side: u32, template: &[u8]| {
        if let Some(src) = &custom {
            // Resample premultiplied coverage so transparent edges do not darken.
            let mut img = src.clone();
            for p in img.pixels_mut() {
                p[0] = ((p[0] as u16 * p[3] as u16 + 127) / 255) as u8;
            }
            let mut resized = image::imageops::resize(&img, side, side, FilterType::Triangle);
            for p in resized.pixels_mut() {
                if p[3] > 0 {
                    p[0] = ((p[0] as u32 * 255 + p[3] as u32 / 2) / p[3] as u32).min(255) as u8;
                }
            }
            let mut pixels = resized.into_raw();
            tint(&mut pixels, accent, panel);
            pixels
        } else {
            let mut out = template.to_vec();
            for px in out.chunks_exact_mut(4) {
                px[..3].copy_from_slice(&accent.to_array()[..3]);
            }
            out
        }
    };
    let home = output(
        112,
        include_bytes!(concat!(env!("OUT_DIR"), "/studio-home.rgba")),
    );
    handle.set(
        egui::ColorImage::from_rgba_unmultiplied([112, 112], &home),
        egui::TextureOptions::LINEAR,
    );
    let icon = egui::IconData {
        rgba: output(64, include_bytes!(concat!(env!("OUT_DIR"), "/studio.rgba"))),
        width: 64,
        height: 64,
    };
    ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(Arc::new(icon))));
}
fn open_editor() -> Result<()> {
    let path = settings_path()
        .ok_or_else(|| anyhow::anyhow!("No settings directory"))?
        .with_file_name("castle-logo-editor.html");
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(&path, EDITOR)?;
    #[cfg(windows)]
    std::process::Command::new("explorer.exe")
        .arg(path)
        .spawn()?;
    #[cfg(not(windows))]
    std::process::Command::new("xdg-open").arg(path).spawn()?;
    Ok(())
}

pub(super) fn controls(
    ui: &mut egui::Ui,
    encoded: &mut String,
    handle: &egui::TextureHandle,
    notice: &mut String,
) -> bool {
    let mut changed = false;
    ui.strong("Studio logo");
    ui.horizontal_wrapped(|ui| {
        ui.image((handle.id(), Vec2::splat(34.)));
        if ui.button("Open logo editor").clicked() {
            *notice = match open_editor() {
                Ok(_) => "Choose Save for Studio in the editor, then import the mask here.".into(),
                Err(e) => format!("Could not open the editor · {e}"),
            };
        }
        if ui.button("Import logo…").clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("Studio logo mask", &["png"])
                .pick_file()
        {
            match assets::read_limited(&path, PNG_LIMIT).and_then(|v| import(&v)) {
                Ok(data) => {
                    *encoded = data;
                    changed = true;
                    notice.clear();
                }
                Err(e) => *notice = format!("Could not import logo · {e}"),
            }
        }
        if ui
            .add_enabled(!encoded.is_empty(), egui::Button::new("Reset logo"))
            .clicked()
        {
            encoded.clear();
            notice.clear();
            changed = true;
        }
    });
    ui.small("Use Save for Studio in the editor. Studio applies the Accent and Panels colours to your design. The icon stored in the EXE stays blue.");
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_inks_keep_opacity_and_swap_with_the_palette() {
        let mut p = [255, 0, 0, 128, 0, 0, 0, 255, 128, 0, 0, 0];
        tint(
            &mut p,
            Color32::from_rgb(245, 222, 10),
            Color32::from_rgb(5, 10, 30),
        );
        assert_eq!(p, [245, 222, 10, 128, 5, 10, 30, 255, 125, 116, 20, 0]);
    }
    #[test]
    #[ignore = "Requires a mask from the standalone editor in CT_LOGO_MASK"]
    fn editor_mask_import_and_profile() {
        let png = std::fs::read(std::env::var_os("CT_LOGO_MASK").unwrap()).unwrap();
        let mut s = Settings::default();
        s.ui.logo = import(&png).unwrap();
        let mut restored: Settings = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
        restored.sanitize().unwrap();
        let mut img = decode(&restored.ui.logo).unwrap().into_raw();
        assert_eq!(&img[..], read_png(&png).unwrap().as_raw());
        let first = Color32::from_rgb(201, 87, 81);
        let second = Color32::from_rgb(45, 27, 128);
        tint(&mut img, first, second);
        assert!(img.chunks_exact(4).any(|p| p == first.to_array()));
        assert!(img.chunks_exact(4).any(|p| p == second.to_array()));
    }
    #[test]
    fn studio_mask_round_trip_rejects_coloured_export() {
        let mut pixels = vec![0u8; 256 * 256 * 4];
        pixels[0..4].copy_from_slice(&[255, 0, 0, 120]);
        let png = |pixels: &[u8]| {
            let mut b = vec![];
            image::codecs::png::PngEncoder::new(&mut b)
                .write_image(pixels, 256, 256, image::ExtendedColorType::Rgba8)
                .unwrap();
            b
        };
        let encoded = import(&png(&pixels)).unwrap();
        assert_eq!(decode(&encoded).unwrap().as_raw(), &pixels);
        pixels[1] = 100;
        assert!(import(&png(&pixels)).is_err());
        assert!(decode("xx").is_err());
    }
}
