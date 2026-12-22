//! 008. Dialog destinations are local and independent of shareable profiles.
//! Opening a picker only reads history. The operation's success path commits it.
use super::{preferences, recording_folder, settings_path};
use std::{collections::BTreeMap, fs, path::{Path, PathBuf}, sync::Mutex};

#[derive(Clone, Copy, Debug)]
pub(super) enum Operation {
    Open, BrowseFolder, Convert, RecoveryInput, RecoveryOutput, ArtData, ArtOutput,
    OpenIni, SaveIni, RecorderFolder, Vanilla, ExportSettings, ImportSettings,
    SaveAnalysis, OpenAnalysis, Cleanup, CacheFolder, Extract, Demo, Compress, Compact,
    Manifest, Bundle, PackData, Split, Selection, SelectionDemo, ScriptExport,
    PlaybackInput, PlaybackOutput,
}

type History = BTreeMap<String, PathBuf>;
static WRITE: Mutex<()> = Mutex::new(());

fn history_path() -> Option<PathBuf> {
    if cfg!(test) { return None; }
    settings_path().map(|p| p.with_file_name("dialog-history.json"))
}

fn load(path: &Path) -> History {
    use std::io::Read;
    fs::File::open(path).ok().and_then(|file|
        serde_json::from_reader(file.take(2 * 1024 * 1024)).ok()
    ).unwrap_or_default()
}

impl Operation {
    fn default_dir(self) -> Option<PathBuf> {
        use Operation::*;
        let plugins = recording_folder::game_plugins();
        let game = || plugins.as_deref().and_then(Path::parent).map(Path::to_owned);
        let dir = match self {
            OpenIni | SaveIni => plugins.clone().filter(|p| p.is_dir()).or_else(game),
            RecorderFolder => game(),
            ArtData | PackData => game().map(|p| p.join("data")).filter(|p| p.is_dir()).or_else(game),
            ImportSettings | ExportSettings | SaveAnalysis | OpenAnalysis | CacheFolder => None,
            _ => recording_folder::initial(plugins.as_deref(), false),
        };
        dir.filter(|p| p.is_dir()).or_else(|| directories::UserDirs::new()
            .and_then(|u| u.document_dir().map(Path::to_owned)).filter(|p| p.is_dir()))
    }

    fn choose(self, path: Option<&Path>, hint: Option<&Path>, fallback: impl FnOnce() -> Option<PathBuf>) -> Option<PathBuf> {
        path.and_then(|p| load(p).remove(&format!("{self:?}")))
            .filter(|p| p.is_absolute() && p.is_dir())
            .or_else(|| hint.filter(|p| p.is_dir()).map(Path::to_owned))
            .or_else(fallback)
    }

    pub(super) fn dialog(self, hint: Option<&Path>) -> rfd::FileDialog {
        let dialog = rfd::FileDialog::new();
        match self.choose(history_path().as_deref(), hint, || self.default_dir()) {
            Some(folder) => dialog.set_directory(folder),
            None => dialog,
        }
    }

    fn save(self, history: &Path, folder: &Path) {
        let Ok(dir) = std::path::absolute(folder) else { return };
        if !dir.is_dir() { return; }
        // Several tabs can finish exports at the same time.
        let Ok(_guard) = WRITE.lock() else { return };
        let mut entries = load(history);
        let key = format!("{self:?}");
        if entries.get(&key) == Some(&dir) { return; }
        entries.insert(key, dir);
        if let Ok(data) = serde_json::to_vec(&entries) {
            let _ = preferences::write_json(history, &data);
        }
    }

    pub(super) fn folder(self, folder: &Path) {
        if let Some(path) = history_path() { self.save(&path, folder); }
    }

    pub(super) fn file(self, path: &Path) {
        if let Some(parent) = path.parent() { self.folder(parent); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn issue_008_success_only_per_operation_across_restarts() {
        let root = tempfile::tempdir().unwrap();
        let [logs, a, b, c] = ["My recordings", "A", "B", "C"].map(|n| root.path().join(n));
        for folder in [&logs, &a, &b, &c] { fs::create_dir(folder).unwrap(); }
        let path = root.path().join("dialog-history.json");
        let initial = |op: Operation| op.choose(Some(&path), None, || Some(logs.clone())).unwrap();
        assert_eq!(initial(Operation::Compress), logs);
        Operation::Compress.save(&path, &a);
        let bytes = fs::read(&path).unwrap();
        assert_eq!(Operation::Compress.choose(Some(&path), Some(&b), || None), Some(a.clone()));
        Operation::Compress.save(&path, &b.join("failed"));
        assert_eq!(fs::read(&path).unwrap(), bytes);
        Operation::Demo.save(&path, &c);
        assert_eq!(initial(Operation::Demo), c);
        assert_eq!(initial(Operation::Compress), a);
        assert_eq!(initial(Operation::SelectionDemo), logs);
        fs::remove_dir(&a).unwrap();
        assert_eq!(initial(Operation::Compress), logs);
        assert_eq!(initial(Operation::Demo), c);
        fs::write(path.clone(), b"incomplete").unwrap();
        assert_eq!(initial(Operation::Demo), logs);
    }
}
