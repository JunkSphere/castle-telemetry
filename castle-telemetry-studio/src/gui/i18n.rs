//! Studio interface strings only. The caller supplies the original human-readable
//! label, never a path, recording value, keyboard binding, script or widget ID.
use super::egui;
use std::{cell::Cell, collections::HashMap, sync::LazyLock};

// The column order matches i18n.tsv. Setup and the GUI use the same stable codes.
const LANGUAGES: [(&str, &str); 14] = [
    ("en-GB", "English (UK)"),
    ("en-US", "English (US)"),
    ("es", "Español (España)"),
    ("pt", "Português (Portugal)"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("ru", "Русский"),
    ("zh-CN", "简体中文 (Chinese, Simplified)"),
    ("it", "Italiano"),
    ("ja", "日本語 (Japanese)"),
    ("ko", "한국어 (Korean)"),
    ("zh-TW", "繁體中文 (Chinese, Traditional)"),
    ("pt-BR", "Português (Brasil)"),
    ("es-419", "Español (Latinoamérica)"),
];
const CATALOGUE: &str = include_str!("i18n.tsv");

type Table = HashMap<&'static str, [&'static str; LANGUAGES.len()]>;
static STRINGS: LazyLock<Table> = LazyLock::new(|| {
    CATALOGUE.lines().filter_map(|line| {
        if line.is_empty() || line.starts_with('#') { return None; }
        let row: [&str; LANGUAGES.len()] = line.split('\t').collect::<Vec<_>>().try_into().ok()?;
        Some((row[0], row))
    }).collect()
});

fn index(code: &str) -> Option<usize> {
    LANGUAGES.iter().position(|&(key, _)| code == key)
}

fn from_installation() -> Option<usize> {
    use std::io::Read;
    if cfg!(test) { return None; }
    let path = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
        .join("CastleTelemetryStudio/installation.json");
    let file = std::fs::File::open(path).ok()?;
    let config: serde_json::Value = serde_json::from_reader(file.take(65536)).ok()?;
    index(config.get("language")?.as_str()?)
}

static INSTALLED: LazyLock<usize> = LazyLock::new(|| from_installation().unwrap_or(0));
thread_local! {
    // Tests use separate GUI threads. Worker threads never change recording data.
    static CURRENT: Cell<usize> = const { Cell::new(0) };
}

fn lookup(key: &str, column: usize) -> &str {
    if column == 0 { return key; }
    STRINGS.get(key).map(|row| row[column]).filter(|s| !s.is_empty()).unwrap_or(key)
}

pub(super) fn english() -> bool { CURRENT.get() < 2 }

pub(super) fn tr(key: &str) -> &str {
    lookup(key, CURRENT.get())
}

fn selected(choice: Option<&str>) -> usize {
    choice.and_then(index).unwrap_or(*INSTALLED)
}

pub(super) fn activate(choice: Option<&str>) {
    CURRENT.set(selected(choice));
}

// Keep Latin and code metrics stable. The bundled UI subsets make the picker
// readable even without Windows language packs. Choose regional Han forms
// first, then allow the other scripts, then the local font for user data.
pub(super) fn install_fonts(ctx: &egui::Context, choice: Option<&str>) {
    let first: usize = match LANGUAGES[selected(choice)].0 {
        "ja" | "ko" => 0,
        "zh-TW" => 2,
        _ => 1,
    };
    let id = egui::Id::unique("studio-font-region");
    if ctx.data(|data| data.get_temp::<usize>(id)) == Some(first) { return; }
    let fonts: [(&str, &[u8]); 3] = [
        ("Studio JP", include_bytes!("fonts/StudioJP.otf")),
        ("Studio SC", include_bytes!("fonts/StudioSC.otf")),
        ("Studio TC", include_bytes!("fonts/StudioTC.otf")),
    ];
    let mut definitions = egui::FontDefinitions::default();
    for offset in 0..fonts.len() {
        let (name, bytes) = fonts[(first + offset) % fonts.len()];
        definitions.font_data.insert(name.into(), egui::FontData::from_static(bytes).into());
        for family in definitions.families.values_mut() {
            family.push(name.into());
        }
    }
    #[cfg(windows)]
    {
        use std::{path::PathBuf, sync::Arc};
        static LOCAL: LazyLock<Option<Arc<egui::FontData>>> = LazyLock::new(|| {
            let dir = PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
            ["msyh.ttc", "msyh.ttf", "simsun.ttc", "simhei.ttf", "msjh.ttc", "mingliu.ttc",
                "meiryo.ttc", "YuGothR.ttc", "malgun.ttf"].iter().find_map(|name| {
                Some(Arc::new(egui::FontData::from_owned(std::fs::read(dir.join(name)).ok()?)))
            })
        });
        if let Some(font) = LOCAL.as_ref() {
            definitions.font_data.insert("System CJK".into(), font.clone());
            for family in definitions.families.values_mut() { family.push("System CJK".into()); }
        }
    }
    ctx.set_fonts(definitions);
    ctx.data_mut(|data| data.insert_temp(id, first));
}

pub(super) fn picker(ui: &mut egui::Ui, choice: &mut Option<String>) {
    let active = selected(choice.as_deref());
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Language"));
        egui::ComboBox::from_id_salt("studio-language")
            .width(235.)
            .selected_text(LANGUAGES[active].1)
            .show_ui(ui, |ui| {
                let mut nav = super::dropdown::Cursor::new(ui);
                let mut next = active;
                for (i, &(_, label)) in LANGUAGES.iter().enumerate() {
                    if nav.select_value(ui, &mut next, i, label) {
                        *choice = (i != *INSTALLED).then(|| LANGUAGES[i].0.to_owned());
                        ui.ctx().request_repaint();
                    }
                }
            });
        if super::defaults::button(ui, active != *INSTALLED, tr("Use the language chosen during installation")) {
            *choice = None;
            ui.ctx().request_repaint();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_columns_are_stable_and_keys_are_unique() {
        let mut seen = std::collections::HashSet::new();
        for line in CATALOGUE.lines().filter(|s| !s.is_empty() && !s.starts_with('#')) {
            let row: Vec<_> = line.split('\t').collect();
            assert_eq!(row.len(), LANGUAGES.len(), "{line}");
            assert!(!row[0].is_empty() && seen.insert(row[0]), "{line}");
        }
        for (i, (code, _)) in LANGUAGES.iter().enumerate() {
            assert_eq!(selected(Some(code)), i);
            assert_eq!(lookup("P1 #7 · player.magic_timer = 99", i), "P1 #7 · player.magic_timer = 99");
        }
        assert_eq!(selected(Some("unknown")), 0);
        assert_eq!(selected(None), 0);
    }

    #[test]
    fn language_picker_can_render_without_system_language_packs() {
        let ctx = egui::Context::default();
        for code in ["en-GB", "ja", "zh-TW", "ko", "zh-CN"] {
            install_fonts(&ctx, Some(code));
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let id = egui::FontId::proportional(16.);
                ui.ctx().fonts_mut(|fonts| {
                    for ch in "简体中文日本語한국어繁體中文".chars() {
                        assert!(fonts.has_glyph(&id, ch), "{code} missing {ch}");
                    }
                });
                ui.label(lookup("Settings", selected(Some(code))));
            });
            out.textures_delta.clear();
        }
    }

    #[test]
    fn languages_apply_immediately_and_restore_english() {
        for &(code, _) in &LANGUAGES[2..] {
            activate(Some(code));
            for key in ["Settings", "Help"] {
                assert_ne!(tr(key), key, "{code}");
            }
        }
        activate(None);
        assert_eq!(tr("File"), "File");
    }
}
