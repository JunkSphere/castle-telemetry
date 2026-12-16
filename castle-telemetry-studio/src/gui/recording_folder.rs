//! Folder choices stay local to this computer, outside shareable profiles.
//! Remember directories only, and only after Studio opens a recording.
use super::{Deserialize, PathBuf, Serialize, preferences, settings_path};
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
        recovery: bool,
    ) -> Option<PathBuf> {
        let roots = plugins
            .and_then(Path::parent)
            .map(|dir| dir.join(LOGS))
            .into_iter()
            .chain(self.logs.iter().cloned())
            .chain(steam_games.into_iter().map(|game| game.join(LOGS)))
            .collect::<Vec<_>>();
        // The helper may create the folder after Studio starts. Check again
        // on every click and allow empty folders while processing is in progress.
        if !recovery && let Some(folder) = roots.iter().map(|p| p.join(ART)).find(|p| p.is_dir()) {
            return Some(folder);
        }
        roots
            .into_iter()
            .chain(self.last_folder.iter().cloned())
            .find(|p| p.is_dir())
    }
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

fn steam_roots() -> impl Iterator<Item = PathBuf> {
    ["ProgramFiles(x86)", "ProgramFiles"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .chain([PathBuf::from(r"C:\Program Files (x86)")])
        .map(|base| base.join("Steam/steamapps/common/CastleCrashers"))
}

pub(super) fn game_plugins() -> Option<PathBuf> {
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

pub(super) fn initial(plugins: Option<&Path>, recovery: bool) -> Option<PathBuf> {
    History::load().choose(plugins, steam_roots(), recovery)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn game_folder_preferred_and_art_rechecked_each_time() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path().join("CastleCrashers");
        let plugins = game.join("plugins");
        let logs = game.join(LOGS);
        let art = logs.join(ART);
        let history = History::default();
        let open = || history.choose(Some(&plugins), [], false);
        assert_eq!(open(), None);
        fs::create_dir_all(&logs).unwrap();
        assert_eq!(open(), Some(logs.clone()));
        fs::create_dir(&art).unwrap();
        assert_eq!(open(), Some(art.clone()));
        assert_eq!(
            history.choose(None, [game.clone()], false),
            Some(art.clone())
        );
        assert_eq!(history.choose(Some(&plugins), [], true), Some(logs.clone()));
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
        assert_eq!(restored.choose(None, [], false), Some(art));
        assert_eq!(restored.choose(None, [], true), Some(logs));
        let configured = tmp.path().join("configured");
        let preferred = configured.join(LOGS).join(ART);
        fs::create_dir_all(&preferred).unwrap();
        assert_eq!(
            restored.choose(Some(&configured.join("plugins")), [], false),
            Some(preferred)
        );
    }
}

// Local file choices must never travel with a shared theme or keyboard profile.
#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub(super) struct Opening {
    pub(super) artwork: bool,
    pub(super) reopen: bool,
}
impl Default for Opening {
    fn default() -> Self {
        Self {
            artwork: false,
            reopen: true,
        }
    }
}
impl Opening {
    pub(super) fn load() -> Self {
        History::load().opening
    }
    pub(super) fn options(
        &mut self,
        ui: &mut super::egui::Ui,
        prompt: bool,
        current: Option<&Path>,
    ) {
        let old = *self;
        if !prompt {
            ui.checkbox(
                &mut self.reopen,
                "Reopen the previous recording when Studio starts",
            );
        } else {
            ui.strong("For future recordings");
        }
        ui.checkbox(&mut self.artwork, "Generate missing artwork on first open");
        ui.small("Studio opens an existing artwork copy or loads verified packs into the current tab. This can take a while. Using the game folder needs your confirmation.");
        if !prompt {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !self.reopen,
                        super::egui::Button::new("Reset reopen").small(),
                    )
                    .clicked()
                {
                    self.reopen = true;
                }
                if ui
                    .add_enabled(
                        self.artwork,
                        super::egui::Button::new("Reset artwork").small(),
                    )
                    .clicked()
                {
                    self.artwork = false;
                }
            });
        }
        if *self != old
            && let Some(file) = history_file()
        {
            let mut history = History::load();
            history.opening = *self;
            if !self.reopen {
                history.last_file = None;
            } else if let Some(path) = current {
                history.last_file = std::path::absolute(path).ok();
            }
            if let Ok(bytes) = serde_json::to_vec(&history)
                && preferences::write_json(&file, &bytes).is_err()
            {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    "Could not save the opening preferences.",
                );
            }
        }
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
    assert!(h.opening.reopen && !h.opening.artwork && h.last_file.is_none());
    let o = Opening {
        artwork: true,
        reopen: false,
    };
    let restored: Opening = serde_json::from_slice(&serde_json::to_vec(&o).unwrap()).unwrap();
    assert!(restored.artwork && !restored.reopen);
}
