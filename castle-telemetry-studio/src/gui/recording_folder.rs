//! Folder choices stay local to this computer, outside shareable profiles.
//! Remember the recording itself only when reopening the previous file is enabled.
use super::{Deserialize, PathBuf, Serialize, defaults, preferences, settings_path};
use std::path::Path;

const LOGS: &str = "telemetry-logs";
const ART: &str = "with-artwork";

#[derive(Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
struct History {
    #[serde(default)]
    last_file: Option<PathBuf>,
    #[serde(default)]
    opening: Opening,
    // Explicitly chosen during Setup. Opening a shared recording must not
    // redirect subsequent browsing to someone else's game folder.
    preferred: Option<PathBuf>,
    logs: Option<PathBuf>,
    last_folder: Option<PathBuf>,
}

fn history_file() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    settings_path().map(|p| p.with_file_name("recording-folders.json"))
}

impl History {
    fn load() -> Self {
        history_file()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn observe(&mut self, path: &Path) {
        let Ok(path) = std::path::absolute(path) else {
            return;
        };
        let Some(folder) = path.parent() else { return };
        self.last_folder = Some(folder.to_owned());
        // A file from Downloads must not replace the last known game folder.
        let logs = if folder
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case(ART) || n.eq_ignore_ascii_case("ready"))
        {
            folder.parent()
        } else {
            Some(folder)
        };
        if let Some(logs) = logs
            && logs
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case(LOGS))
        {
            self.logs = Some(logs.to_owned());
        }
    }

    fn choose(
        &self,
        plugins: Option<&Path>,
        steam_games: impl IntoIterator<Item = PathBuf>,
    ) -> Option<PathBuf> {
        // Start at the gameplay logs. The browser includes older artwork
        // subfolders in this view, even when they no longer receive new files.
        self.preferred.iter().cloned()
            .chain(plugins.and_then(Path::parent).map(|dir| dir.join(LOGS)))
            .chain(self.logs.iter().cloned())
            .chain(steam_games.into_iter().map(|game| game.join(LOGS)))
            .chain(self.last_folder.iter().cloned())
            .find(|p| p.is_dir())
    }
}

#[cfg(any(windows, test))]
pub(super) fn fresh_settings(preferred: Option<PathBuf>, opening: Opening) -> anyhow::Result<Vec<u8>> {
    Ok(serde_json::to_vec(&History { preferred, opening, ..History::default() })?)
}

pub(super) fn remember(path: &Path) {
    let Some(file) = history_file() else { return };
    let previous = History::load();
    let mut history = previous.clone();
    history.observe(path);
    history.last_file = history
        .opening
        .reopen
        .then(|| std::path::absolute(path).ok())
        .flatten();
    if history != previous
        && let Ok(data) = serde_json::to_vec(&history)
    {
        let _ = preferences::write_json(&file, &data);
    }
}

#[cfg(not(windows))]
fn steam_roots() -> impl Iterator<Item = PathBuf> {
    std::iter::empty()
}

#[cfg(windows)]
fn steam_roots() -> impl Iterator<Item = PathBuf> {
    ["ProgramFiles(x86)", "ProgramFiles"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .chain([PathBuf::from(r"C:\Program Files (x86)")])
        .map(|base| base.join("Steam/steamapps/common/CastleCrashers"))
}

pub(super) fn game_plugins() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let history = History::load();
    history
        .logs
        .as_deref()
        .and_then(Path::parent)
        .map(Path::to_owned)
        .into_iter()
        .chain(steam_roots())
        .find(|p| p.join("castle.exe").is_file() && p.join("plugins").is_dir())
        .map(|p| p.join("plugins"))
}

pub(super) fn initial(plugins: Option<&Path>, _recovery: bool) -> Option<PathBuf> {
    History::load().choose(plugins, steam_roots())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn setup_folder_wins_over_stale_or_shared_log_locations() {
        let tmp = tempfile::tempdir().unwrap();
        let custom = tmp.path().join("My replays");
        let game = tmp.path().join("CastleCrashers");
        fs::create_dir_all(game.join(LOGS)).unwrap();
        fs::create_dir(&custom).unwrap();
        let setup = fresh_settings(Some(custom.clone()), Opening::default()).unwrap();
        let mut history: History = serde_json::from_slice(&setup).unwrap();
        history.observe(&game.join(LOGS).join("shared.cctlog"));
        assert_eq!(history.choose(Some(&game.join("plugins")), []), Some(custom));
        assert!(history.last_file.is_none());
    }

    #[test]
    fn open_at_gameplay_logs_even_if_older_artwork_exists() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path().join("CastleCrashers");
        let plugins = game.join("plugins");
        let logs = game.join(LOGS);
        let art = logs.join(ART);
        let history = History::default();
        let open = || history.choose(Some(&plugins), []);
        assert_eq!(open(), None);
        fs::create_dir_all(&logs).unwrap();
        assert_eq!(open(), Some(logs.clone()));
        fs::create_dir(&art).unwrap();
        assert_eq!(open(), Some(logs.clone()));
        assert_eq!(history.choose(None, [game.clone()]), Some(logs.clone()));
        fs::remove_dir(art).unwrap();
        assert_eq!(open(), Some(logs));
    }

    #[test]
    fn remembers_custom_install_after_opening_a_shared_recording() {
        let tmp = tempfile::tempdir().unwrap();
        let logs = tmp.path().join("another drive").join(LOGS);
        let art = logs.join(ART);
        fs::create_dir_all(&art).unwrap();
        let mut history = History::default();
        history.observe(&art.join("session-art.cctlog"));
        history.observe(&tmp.path().join("shared.cctpart"));
        let bytes = serde_json::to_vec(&history).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains(".cct"));
        let restored: History = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(restored.choose(None, []), Some(logs));
        let configured = tmp.path().join("configured");
        let preferred = configured.join(LOGS);
        fs::create_dir_all(preferred.join(ART)).unwrap();
        assert_eq!(
            restored.choose(Some(&configured.join("plugins")), []),
            Some(preferred)
        );
    }
}

// Local file choices must never travel with a shared theme or keyboard profile.
#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub(super) struct Opening {
    #[serde(rename = "use_art_cache")]
    pub(super) artwork: bool,
    pub(super) reopen: bool,
    pub(super) ask_name: bool,
}
impl Default for Opening {
    fn default() -> Self {
        Self {
            artwork: true,
            reopen: true,
            ask_name: true,
        }
    }
}
impl Opening {
    pub(super) fn load() -> Self {
        History::load().opening
    }
    pub(super) fn reopen_options(
        &mut self,
        ui: &mut super::egui::Ui,
        current: Option<&Path>,
    ) {
        let old = *self;
        defaults::checkbox(
            ui,
            &mut self.reopen,
            Self::default().reopen,
            crate::gui::i18n::tr("Reopen the previous recording when Studio starts"),
        );
        defaults::checkbox(
            ui,
            &mut self.ask_name,
            Self::default().ask_name,
            crate::gui::i18n::tr("Offer to name each Log the first time it opens"),
        );
        self.save_if_changed(old, ui, current);
    }
    pub(super) fn options(
        &mut self,
        ui: &mut super::egui::Ui,
        prompt: bool,
        current: Option<&Path>,
    ) {
        let old = *self;
        if prompt {
            ui.strong(crate::gui::i18n::tr("For future recordings"));
        }
        defaults::checkbox(
            ui,
            &mut self.artwork,
            Self::default().artwork,
            crate::gui::i18n::tr("Use cached artwork when opening recordings"),
        );
        ui.small(crate::gui::i18n::tr("Reopen cached recordings without a prompt. Open original skips artwork for that recording."));
        self.save_if_changed(old, ui, current);
    }
    fn save_if_changed(
        &self,
        old: Self,
        ui: &mut super::egui::Ui,
        current: Option<&Path>,
    ) {
        if *self != old && self.persist(current).is_err() {
            ui.colored_label(ui.visuals().error_fg_color, crate::gui::i18n::tr("Could not save the opening preferences."));
        }
    }
    pub(super) fn persist(&self, current: Option<&Path>) -> anyhow::Result<()> {
        let Some(file) = history_file() else { return Ok(()) };
        let mut history = History::load();
        history.opening = *self;
        if !self.reopen {
            history.last_file = None;
        } else if let Some(path) = current {
            history.last_file = std::path::absolute(path).ok();
        }
        preferences::write_json(&file, &serde_json::to_vec(&history)?)
    }
}
pub(super) fn resume() -> Option<PathBuf> {
    let history = History::load();
    history
        .last_file
        .filter(|p| history.opening.reopen && p.is_file())
}
pub(super) fn clear_previous() {
    let Some(file) = history_file() else { return };
    let mut h = History::load();
    if h.last_file.take().is_some()
        && let Ok(bytes) = serde_json::to_vec(&h)
    {
        let _ = preferences::write_json(&file, &bytes);
    }
}
#[test]
fn local_defaults_and_history_migration() {
    let h: History = serde_json::from_str(r#"{"last_folder":"logs"}"#).unwrap();
    assert!(h.opening.reopen && h.opening.artwork && h.last_file.is_none());
    let h: History = serde_json::from_str(r#"{"opening":{"reopen":false}}"#).unwrap();
    assert!(!h.opening.reopen && h.opening.artwork);
    let h: History = serde_json::from_str(r#"{"opening":{"use_art_cache":false}}"#).unwrap();
    assert!(h.opening.reopen && !h.opening.artwork);
    let o = Opening {
        artwork: true,
        reopen: false,
        ask_name: false,
    };
    let restored: Opening = serde_json::from_slice(&serde_json::to_vec(&o).unwrap()).unwrap();
    assert!(restored.artwork && !restored.reopen);
}
