//! Read only the saved UI swatches. Never load an icon path from a profile.
#[path = "../src/palette.rs"]
mod palette;
#[path = "ico.rs"]
mod ico;
#[path = "icon.rs"]
mod icon;

use serde::Deserialize;
use std::{fs::File, io::Read, path::Path};

type Rgb = [u8; 3];
type Colours = (Rgb, Rgb);

#[derive(Deserialize)]
struct Settings {
    ui: Layout,
}

#[derive(Deserialize)]
struct Layout {
    light: bool,
    custom: bool,
    colour_preset: Option<String>,
    panel: Rgb,
    window: Rgb,
    text: Rgb,
    accent: Rgb,
    canvas: Rgb,
    grid: Rgb,
    plot: Rgb,
    inactive: Rgb,
}

fn load(path: &Path) -> Option<Colours> {
    const LIMIT: u64 = 8 * 1024 * 1024;
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > LIMIT {
        return None;
    }
    let mut data = Vec::new();
    File::open(path).ok()?.take(LIMIT + 1).read_to_end(&mut data).ok()?;
    let Settings { ui } = serde_json::from_slice(&data).ok()?;
    let swatches = [ui.panel, ui.window, ui.text, ui.accent, ui.canvas, ui.grid, ui.plot, ui.inactive];
    let preset = palette::preset(ui.custom, ui.light, ui.colour_preset.as_deref(), swatches);
    Some(palette::icon_colours(preset, ui.accent, ui.panel))
}

#[cfg(windows)]
pub(super) fn saved() -> Option<Colours> {
    let dirs = directories::ProjectDirs::from("org", "CastleCrashersCommunity", "CastleTelemetryStudio")?;
    load(&dirs.config_dir().join("settings.json"))
}

// CreateIconFromResourceEx expects the DIB, without the ICO header and directory.
pub(super) fn dib(size: i32, colours: Option<Colours>) -> Vec<u8> {
    let side = size.clamp(16, *ico::SHELL_SIZES.last().unwrap() as i32) as usize;
    let mut bytes = ico::encode(&[side], |n| match colours {
        Some((shell, visor)) => palette::tint(&icon::mask(n), shell, visor),
        None => icon::rgba(n),
    });
    bytes.split_off(6 + 16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_or_invalid_settings_use_the_default_helmet() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        assert_eq!(load(&path), None);
        for bad in ["{", "{}", r#"{"ui":{"panel":[300,0,0]}}"#] {
            std::fs::write(&path, bad).unwrap();
            assert_eq!(load(&path), None);
        }
        for size in [16, 32, 48] {
            assert_eq!(dib(size, None), dib(size, Some(([99, 173, 246], [27; 3]))));
        }
    }

    #[test]
    fn ordinary_presets_and_light_theme_keep_their_saved_accent_and_panel() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut settings = serde_json::json!({"ui": {
            "light": false, "custom": true, "colour_preset": "Abyss",
            "panel": [3,28,48], "accent": [52,250,203], "window": [9,43,68],
            "text": [220,255,246], "canvas": [3,15,33], "grid": [11,51,74],
            "plot": [19,90,179], "inactive": [17,60,80]
        }});
        std::fs::write(&path, settings.to_string()).unwrap();
        assert_eq!(load(&path), Some(([52,250,203], [3,28,48])));
        let ui = settings["ui"].as_object_mut().unwrap();
        ui.remove("colour_preset");
        ui.insert("light".to_owned(), true.into());
        ui.insert("custom".to_owned(), false.into());
        ui.insert("panel".to_owned(), serde_json::json!([240,240,240]));
        ui.insert("accent".to_owned(), serde_json::json!([0,90,160]));
        std::fs::write(&path, settings.to_string()).unwrap();
        assert_eq!(load(&path), Some(([0,90,160], [240,240,240])));
    }

    #[test]
    fn prompt_uses_saved_preset_and_individually_edited_inks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut settings = serde_json::json!({"ui": {
            "light": false, "custom": true, "colour_preset": "Lethal",
            "panel": [49,4,13], "accent": [237,139,164], "window": [86,4,29],
            "text": [255,255,255], "canvas": [8,1,1], "grid": [62,0,19],
            "plot": [194,53,90], "inactive": [111,5,39], "zoom": 1.0
        }});
        std::fs::write(&path, settings.to_string()).unwrap();
        assert_eq!(load(&path), Some(([217,91,125], [39,7,19])));
        settings["ui"]["accent"] = serde_json::json!([4, 12, 27]);
        std::fs::write(&path, settings.to_string()).unwrap();
        assert_eq!(load(&path), Some(([4,12,27], [49,4,13])));
        for side in [16, 32] {
            let data = dib(side, load(&path));
            // Opaque pixels are stored BGRA in the native icon.
            let pixels = &data[40..40 + 4 * side as usize * side as usize];
            assert!(pixels.chunks_exact(4).any(|p| p == [27,12,4,255]));
            assert!(pixels.chunks_exact(4).any(|p| p == [13,4,49,255]));
        }
    }
}
