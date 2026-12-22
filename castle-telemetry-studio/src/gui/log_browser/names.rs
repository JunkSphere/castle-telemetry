//! Local display names never enter a recording, export or shared settings profile.
use super::{Browser, egui};
use crate::gui::{i18n::tr, preferences, settings_path};
use anyhow::{Context, Result};
use castle_telemetry_studio::parts;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{ErrorKind, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

// A hint for the picker, never used to verify a recording or choose artwork.
// Bound the work even for multi-gigabyte files. Both callers run on workers.
pub(super) fn identity(path: &Path) -> Option<String> {
    let ext = path.extension()?;
    if ext.eq_ignore_ascii_case("cctpart") {
        return parts::recording_hash(path).ok().map(|digest| format!("part-{digest}"));
    }
    if !ext.eq_ignore_ascii_case("cctlog") {
        return None;
    }
    let mut file = File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    let mut hash = Sha256::new();
    hash.update(size.to_le_bytes());
    let mut block = [0; 4096];
    let len = size.min(block.len() as u64);
    let last = size - len;
    for offset in [0, last / 2, last] {
        file.seek(SeekFrom::Start(offset)).ok()?;
        let bytes = &mut block[..len as usize];
        file.read_exact(bytes).ok()?;
        hash.update(&*bytes);
        if last == 0 { break; }
    }
    Some(format!("log-{:x}", hash.finalize()))
}

#[derive(Default)]
pub(super) struct Names {
    file: Option<PathBuf>,
    // An empty value remembers Skip and Clear without prompting again.
    values: BTreeMap<String, String>,
}

impl Names {
    fn read(path: &Path) -> Result<BTreeMap<String, String>> {
        match fs::read(path) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(e) => Err(e.into()),
        }
    }

    pub(super) fn load(&mut self) {
        if !cfg!(test) {
            self.file = settings_path().map(|p| p.with_file_name("recording-names.json"));
        }
        if let Some(file) = &self.file && let Ok(values) = Self::read(file) {
            self.values = values;
        }
    }

    fn save(&mut self, key: &str, value: &str) -> Result<()> {
        let path = self.file.as_deref().context("No configuration directory")?;
        // Read again to retain changes made in another Studio window. Never
        // overwrite a file we could not read.
        let mut values = Self::read(path)?;
        values.insert(key.to_owned(), value.trim().to_owned());
        preferences::write_json(path, &serde_json::to_vec(&values)?)?;
        self.values = values;
        Ok(())
    }

    pub(super) fn get(&self, key: Option<&str>) -> Option<&str> {
        self.values.get(key?).map(String::as_str).filter(|s| !s.is_empty())
    }
}

pub(super) struct Editor {
    key: String,
    filename: String,
    value: String,
    first: bool,
    focus: bool,
    failed: bool,
}

impl Editor {
    pub(super) fn new(path: &Path, key: &str, name: Option<&str>, first: bool) -> Self {
        Self {
            key: key.to_owned(),
            filename: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            value: name.unwrap_or_default().to_owned(),
            first,
            focus: true,
            failed: false,
        }
    }
}

impl Browser {
    pub(in crate::gui) fn title(&self, key: Option<&str>) -> Option<&str> {
        self.names.get(key)
    }

    pub(in crate::gui) fn opened(&mut self, path: &Path, key: Option<&str>, ask: bool) {
        let Some(key) = key else { return };
        self.names.load();
        if ask && !self.names.values.contains_key(key) {
            self.editor = Some(Editor::new(path, key, None, true));
        }
    }

    pub(super) fn edit_name(&mut self, ctx: &egui::Context) {
        let Some(mut edit) = self.editor.take() else { return };
        let mut save = false;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::unique("recording_name")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 64.).clamp(140., 430.));
            ui.heading(if edit.first { tr("Name this Log?") } else { tr("Rename Log") });
            ui.label(&edit.filename);
            ui.small(tr("Only Studio on this computer will show this name. The filename stays the same."));
            let field = ui.add(egui::TextEdit::singleline(&mut edit.value)
                .hint_text(tr("Display name")).char_limit(80).desired_width(f32::INFINITY));
            if std::mem::take(&mut edit.focus) { field.request_focus(); }
            let valid = !edit.value.trim().is_empty();
            save = valid && field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if edit.failed {
                ui.colored_label(ui.visuals().error_fg_color, tr("Could not save the display name. Try again or cancel."));
            }
            ui.horizontal_wrapped(|ui| {
                save |= ui.add_enabled(valid, egui::Button::new(tr("Save"))).clicked();
                if self.names.get(Some(&edit.key)).is_some() && ui.button(tr("Clear name")).clicked() {
                    edit.value.clear();
                    save = true;
                }
                cancel = ui.button(if edit.first && !edit.failed { tr("Skip") } else { tr("Cancel") }).clicked();
            });
        });
        if cancel || modal.should_close() {
            if !edit.first || edit.failed { return; }
            edit.value.clear();
            save = true;
        }
        if save {
            if self.names.save(&edit.key, &edit.value).is_ok() {
                self.rebuild_matches();
                self.selected = self.selected.min(self.matches.len().saturating_sub(1));
                self.focus_search = true;
                return;
            }
            edit.failed = true;
        }
        self.editor = Some(edit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_name_survives_move_and_clear_without_touching_logs() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let original = dir.path().join("original.cctlog");
        let moved = dir.path().join("moved.CCTLOG");
        let bytes = vec![17; 30000];
        fs::write(&original, &bytes)?;
        let key = identity(&original).unwrap();
        let file = dir.path().join("names.json");
        let mut browser = Browser::default();
        browser.names.file = Some(file.clone());
        browser.opened(&original, Some(&key), false);
        assert!(browser.editor.is_none());
        browser.opened(&original, Some(&key), true);
        assert!(browser.editor.take().unwrap().first);
        browser.names.save(&key, "  My run  ")?;
        fs::rename(&original, &moved)?;
        assert_eq!(identity(&moved).as_ref(), Some(&key));
        browser.rows = super::super::scan(dir.path(), &Default::default())?;
        for query in ["MY RUN", "moved.cctlog"] {
            browser.query = query.into();
            browser.rebuild_matches();
            assert_eq!(browser.matches.len(), 1);
        }
        browser.names.save(&key, "")?;
        browser.names.values.clear();
        browser.opened(&moved, Some(&key), true);
        assert!(browser.editor.is_none() && browser.title(Some(&key)).is_none());
        assert_eq!(fs::read(&moved)?, bytes);
        fs::write(&file, b"invalid")?;
        assert!(browser.names.save(&key, "new").is_err());
        assert_eq!(fs::read(file)?, b"invalid");
        Ok(())
    }

    #[test]
    fn display_name_split_parts_share_name_and_skip() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("run.cctlog");
        let mut bytes = vec![42; 4096];
        bytes[..8].copy_from_slice(b"CCTLOG02");
        fs::write(&source, bytes)?;
        let parts = parts::split(&source, &dir.path().join("parts"), 2048)?;
        let first = identity(&parts[0]).unwrap();
        let last = identity(parts.last().unwrap()).unwrap();
        assert_eq!(first, last);
        let mut browser = Browser::default();
        browser.names.file = Some(dir.path().join("names.json"));
        browser.names.save(&first, "")?;
        browser.opened(parts.last().unwrap(), Some(&last), true);
        assert!(browser.editor.is_none());
        browser.names.save(&last, "Split run")?;
        assert_eq!(browser.title(Some(&first)), Some("Split run"));
        Ok(())
    }
}
