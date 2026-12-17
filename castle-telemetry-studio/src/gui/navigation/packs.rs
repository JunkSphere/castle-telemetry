//! Combine the regular and playback files for display only. The updater and
//! the playback engine still verify the two files independently.
use super::{Color32, Edition, egui};
use castle_telemetry_studio::pack_info::{Item, Meta};
use std::{collections::BTreeSet, sync::Arc};

#[derive(Debug)]
pub(super) struct Row {
    label: String,
    pub(super) regular: Option<Item>,
    playback: Option<Item>,
    // Locally built packs can contain their own playback pages. No companion
    // is required and their user-chosen label is not an edition identifier.
    separate: bool,
}

type Key = (String, String);

fn key(slug: &str, version: &str) -> Key {
    // The published Troll Mod companion uses the older, shorter key.
    let slug = if slug == "troll-mod" { "troll" } else { slug };
    let version = version.strip_prefix(['v', 'V'])
        .filter(|v| v.starts_with(|c: char| c.is_ascii_digit()))
        .unwrap_or(version);
    (slug.to_owned(), version.to_owned())
}

fn metadata(item: &Item) -> Option<Meta> {
    Meta::open(&item.path).ok()?.filter(|m| m.edition() == Some(item.id))
}

fn regular_key(item: &Item) -> Option<Key> {
    if let Some(meta) = metadata(item) {
        return (!meta.key.starts_with("custom-")).then(|| key(&meta.key, &meta.version));
    }
    // Built-in placeholders and legacy files can predate the metadata footer.
    match item.id {
        Edition::Vanilla0614 => Some(key("vanilla", "3.3")),
        Edition::Troll512v0614 => Some(key("troll", "5.1.2")),
        Edition::Mod(_) => match item.label.as_str() {
            "Crusades 2.1" => Some(key("crusades", "2.1")),
            "BossR 2.0" => Some(key("bossr", "2.0")),
            _ => None,
        },
    }
}

fn group(regular: Vec<Item>, playback: Vec<Item>) -> Vec<Row> {
    let mut extra: Vec<_> = playback.into_iter().map(|item| {
        let meta = metadata(&item);
        let id = meta.as_ref().and_then(|m| {
            m.key.strip_prefix("playback-").map(|slug| key(slug, &m.version))
        });
        (id, item, meta)
    }).collect();
    let mut rows = Vec::new();
    for item in regular {
        let id = regular_key(&item);
        let playback = id.as_ref()
            .and_then(|id| extra.iter().position(|(k, _, _)| k.as_ref() == Some(id)))
            .map(|pos| extra.remove(pos).1);
        rows.push(Row {
            label: item.label.clone(),
            regular: Some(item),
            playback,
            separate: id.is_some(),
        });
    }
    // An orphan companion is useful information, including an older version
    // with the same mod name. Don't hide it or pair it with the wrong release.
    for (_, item, meta) in extra {
        let label = meta.map(|mut m| {
            if let Some(name) = m.name.strip_suffix(" playback") {
                m.name = name.to_owned();
            }
            m.label()
        }).unwrap_or_else(|| item.label.clone());
        rows.push(Row { label, regular: None, playback: Some(item), separate: true });
    }
    rows.sort_by_cached_key(|row| {
        let item = row.regular.as_ref().or(row.playback.as_ref()).unwrap();
        super::pack_menu_key(item.id, &row.label)
    });
    rows
}

pub(super) type Inventory = Arc<Vec<Row>>;

// Read pack metadata once when the menu opens, rather than accessing every
// file on every rendered frame. Closing the menu discards this snapshot.
pub(super) fn inventory(ui: &egui::Ui, id: egui::Id) -> Inventory {
    if let Some(rows) = ui.ctx().data(|d| d.get_temp::<Inventory>(id)) {
        return rows;
    }
    let rows = Arc::new(group(
        castle_telemetry_studio::mod_pack::regular_packs(),
        castle_telemetry_studio::playback_pages::supplements(),
    ));
    ui.ctx().data_mut(|d| d.insert_temp(id, rows.clone()));
    rows
}

pub(super) fn requirements(rows: &[Row], ids: &BTreeSet<Edition>) -> String {
    let mut remaining = ids.clone();
    let mut labels = Vec::new();
    for row in rows {
        if row.items().any(|file| remaining.contains(&file.id)) {
            labels.push(row.label.clone());
            for file in row.items() {
                remaining.remove(&file.id);
            }
        }
    }
    labels.extend(remaining.into_iter().map(|id| id.display_name()));
    labels.join(" + ")
}

impl Row {
    fn items(&self) -> impl Iterator<Item = &Item> {
        self.regular.iter().chain(&self.playback)
    }

    fn hint(&self) -> String {
        let mut hint = self.label.clone();
        for (name, item) in [("Regular", &self.regular), ("Playback", &self.playback)] {
            if let Some(file) = item {
                let status = if file.present { "" } else { " (missing)" };
                hint.push_str(&format!("\n{name}{status}\n{}", file.path.display()));
            } else if self.separate {
                hint.push_str(&format!("\n{name} missing"));
            } else {
                hint.push_str("\nCustom pack without a separate playback file");
            }
        }
        hint
    }
}

fn status(ui: &mut egui::Ui, item: Option<&Item>, hint: &str) {
    let present = item.is_some_and(|file| file.present);
    let color = if !present {
        ui.visuals().warn_fg_color
    } else if ui.visuals().dark_mode {
        Color32::from_rgb(127, 214, 169)
    } else {
        Color32::from_rgb(20, 109, 68)
    };
    ui.colored_label(color, crate::gui::i18n::tr(if present { "Found" } else { "Missing" })).on_hover_text(hint);
}

pub(super) fn show(ui: &mut egui::Ui, rows: &[Row]) {
    // Menu labels inherit horizontal justification, which stretches spaces
    // on wrapped lines. Keep both the grid and explanatory text left aligned.
    ui.vertical(|ui| {
        let height = (ui.ctx().content_rect().height() - 284.).clamp(88., 268.);
        egui::ScrollArea::vertical()
            .id_salt("pack-list")
            .max_height(height)
            .show(ui, |ui| {
                let name_width = (ui.available_width() - 154.).max(90.);
                egui::Grid::new("pack-status")
                    .num_columns(3)
                    .spacing([10., 5.])
                    .min_col_width(54.)
                    .show(ui, |ui| {
                        ui.strong(crate::gui::i18n::tr("Game or mod"));
                        ui.strong(crate::gui::i18n::tr("Regular"));
                        ui.strong(crate::gui::i18n::tr("Playback"));
                        ui.end_row();
                        for row in rows {
                            let hint = row.hint();
                            ui.allocate_ui_with_layout(
                                egui::vec2(name_width, 18.),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.add(egui::Label::new(&row.label).wrap()).on_hover_text(&hint);
                                },
                            );
                            status(ui, row.regular.as_ref(), &hint);
                            if row.separate {
                                status(ui, row.playback.as_ref(), &hint);
                            } else {
                                ui.weak("—").on_hover_text(&hint);
                            }
                            ui.end_row();
                        }
                    });
            });
        ui.separator();
        ui.add(egui::Label::new(crate::gui::i18n::tr("Hover over a row to see both file paths.")).wrap());
        ui.add(egui::Label::new(egui::RichText::new(
            format!("Resource packs · {}", castle_telemetry_studio::mod_pack::folder().unwrap_or_default().display())
        ).weak()).wrap());
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs::File, path::Path};

    fn pack(folder: &Path, id: u8, key: &str, name: &str, version: &str) -> Item {
        let path = folder.join(format!("renamed-{id}.cctpack"));
        let meta = Meta {
            key: key.into(),
            name: name.into(),
            version: version.into(),
            index: format!("{id:02x}").repeat(32),
        };
        meta.write(File::create(&path).unwrap()).unwrap();
        Item { id: meta.edition().unwrap(), label: meta.label(), path, present: true }
    }

    #[test]
    fn pair_by_key_and_version_even_after_renaming_the_files() {
        let tmp = tempfile::tempdir().unwrap();
        let regular = pack(tmp.path(), 1, "troll-mod", "Troll Mod", "v5.1.2");
        let playback = pack(tmp.path(), 2, "playback-troll", "Troll playback", "5.1.2");
        let older = pack(tmp.path(), 3, "playback-troll", "Troll playback", "5.1.1");
        let ids = BTreeSet::from([regular.id, playback.id]);
        let rows = group(vec![regular], vec![older, playback]);
        assert_eq!(rows.len(), 2);
        assert_eq!(requirements(&rows, &ids), "Troll Mod v5.1.2");
        let hint = rows.iter().find(|r| r.regular.is_some()).unwrap().hint();
        assert!(hint.contains("renamed-1") && hint.contains("renamed-2"));
        let orphan = rows.iter().find(|r| r.regular.is_none()).unwrap();
        assert_eq!(orphan.label, "Troll 5.1.1");
        assert!(orphan.hint().contains("Regular missing"));
    }

    #[test]
    fn custom_and_incomplete_installs_stay_visible() {
        let tmp = tempfile::tempdir().unwrap();
        let custom = pack(tmp.path(), 1, "custom-a", "Example", "1");
        let official = pack(tmp.path(), 2, "example", "Example", "1");
        let playback = pack(tmp.path(), 3, "playback-example", "Example playback", "1");
        let missing = pack(tmp.path(), 4, "another", "Another", "2");
        let rows = group(vec![custom, official, missing], vec![playback]);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows.iter().filter(|r| !r.separate).count(), 1);
        let paired = rows.iter().find(|r| r.playback.is_some()).unwrap();
        assert!(paired.hint().contains("renamed-2"));
        assert!(rows.iter().any(|r| r.label == "Another 2" && r.hint().contains("Playback missing")));
    }

    #[test]
    fn menu_shows_one_full_name_and_both_statuses_at_narrow_width() {
        let tmp = tempfile::tempdir().unwrap();
        let label = "Industrial Prince Mod";
        let a = pack(tmp.path(), 1, "industrial-prince", label, "v5.1.5");
        let b = pack(tmp.path(), 2, "playback-industrial-prince", "Industrial Prince Mod playback", "5.1.5");
        let rows = group(vec![a], vec![b]);
        let ctx = egui::Context::default();
        let frame = || {
            let mut output = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(280.);
                show(ui, &rows);
            });
            output.textures_delta.clear();
            output
        };
        let _ = frame();
        let out = frame();
        let labels: Vec<_> = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(text) => Some(text.galley.text()),
            _ => None,
        }).collect();
        assert!(labels.contains(&"Industrial Prince Mod v5.1.5"), "{labels:?}");
        assert_eq!(labels.iter().filter(|&&s| s == "Found").count(), 2);
        assert!(!labels.iter().any(|s| s.contains("Mod playback")));
    }

    #[test]
    #[ignore = "needs CT_PACK_DIR with all 18 released files"]
    fn published_regular_and_playback_packs_share_nine_rows() {
        let dir = std::env::var_os("CT_PACK_DIR").unwrap();
        let (playback, regular) = castle_telemetry_studio::pack_info::scan(Path::new(&dir))
            .into_iter()
            .partition(|item| metadata(item).is_some_and(|m| m.key.starts_with("playback-")));
        let rows = group(regular, playback);
        for row in &rows {
            println!("{}", row.hint());
        }
        assert_eq!(rows.len(), 9);
        assert_eq!(rows[0].label, "Vanilla 3.3");
        assert!(rows.iter().all(|row| row.items().filter(|item| item.present).count() == 2));
    }
}
