//! Explicit Windows Setup handoff. Normal launches, repairs and unattended
//! restarts never enter the fresh-settings path.
use super::{Settings, preferences::write_json, recording_folder, update_view::set_marker};
use anyhow::{Context, Result, ensure};
use castle_telemetry_studio::{artwork::cache, update};
use serde_json::json;
use std::{fs, path::{Path, PathBuf}};

#[cfg(any(windows, test))]
mod uninstall;
mod migration;
#[cfg(all(windows, ct_default_move))]
pub(crate) use migration::finish_patch;

#[derive(clap::Args)]
pub(crate) struct Options {
    #[arg(long, conflicts_with = "uninstall")]
    repair: bool,
    /// Setup moved the previous default folder before handing off maintenance.
    #[arg(long, hide = true, conflicts_with = "uninstall")]
    migrate_default: bool,
    #[arg(long)]
    pub(crate) uninstall: bool,
    /// Exact folder confirmed in the uninstaller. Absence always keeps recordings.
    #[arg(long, requires = "uninstall", hide = true)]
    delete_recordings: Option<PathBuf>,
    /// Setup 0.9.0 removed the program but kept its cache and settings.
    /// A newer Setup runs its own bundled cleanup worker after that uninstall.
    #[arg(long, requires = "uninstall", hide = true)]
    removed_studio_090: Option<PathBuf>,
    #[arg(long, requires_all = ["plugins", "recordings"], conflicts_with_all = ["repair", "uninstall"])]
    add_recorder: bool,
    #[arg(long)]
    plugins: Option<PathBuf>,
    #[arg(long, requires = "plugins", conflicts_with_all = ["repair", "uninstall"])]
    demo: bool,
    #[arg(long, requires = "plugins", conflicts_with_all = ["repair", "uninstall", "demo"])]
    reduced_demo: bool,
    #[arg(long)]
    recordings: Option<PathBuf>,
    #[arg(long)]
    cache: Option<PathBuf>,
    #[arg(long)]
    packs: Option<PathBuf>,
    #[arg(long, default_value = "en-GB", value_parser = [
        "en-GB", "en-US", "es", "pt", "fr", "de", "ru", "zh-CN",
        "it", "ja", "ko", "zh-TW", "pt-BR", "es-419"
    ])]
    language: String,
    #[arg(long)]
    start_menu: bool,
    #[arg(long)]
    check_studio: bool,
    #[arg(long, requires = "plugins")]
    check_game: bool,
    #[arg(long, requires = "plugins")]
    cache_on_exit: bool,
    #[arg(long)]
    no_reopen: bool,
    #[arg(long)]
    no_cached_art: bool,
    #[arg(long)]
    no_plugin_updates: bool,
    #[arg(long)]
    keep_backups: bool,
}

const PROFILE: &[&str] = &[
    "settings.json", "updates.json", "recording-folders.json", "recording-names.json", "studio-taskbar.ico",
];
const LOCAL: &[&str] = &[
    "installation.json", "recorder-folders.txt", "skip-shortcut-prompt",
    "game-update-check.enabled", "update-studio.json",
    "artwork-cache-location.json", "cache-art-on-exit.json",
];

fn saved(path: &Path) -> Result<Option<Vec<u8>>> {
    let meta = match path.symlink_metadata() {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    ensure!(meta.is_file(), "Expected a settings file at {}", path.display());
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(meta.file_attributes() & 0x400 == 0, "Redirected setting at {}", path.display());
    }
    ensure!(meta.len() <= 32 * 1024 * 1024, "Unexpectedly large setting at {}", path.display());
    Ok(Some(fs::read(path)?))
}

// Only known individual preferences are replaced. Do not move, clear or
// enumerate cached art, profiles, recordings or third-party content.
fn with_rollback(
    profile: &Path,
    local: &Path,
    demo_ini: Option<&Path>,
    apply: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let mut before = Vec::new();
    for (dir, names) in [(profile, PROFILE), (local, LOCAL)] {
        cache::check_local_folder(dir, true)?;
        for name in names {
            let file = dir.join(name);
            before.push((file.clone(), saved(&file)?));
        }
    }
    if let Some(ini) = demo_ini {
        before.push((ini.to_owned(), saved(ini)?));
    }
    if let Err(failure) = apply() {
        let mut errors = Vec::new();
        for (path, bytes) in before.into_iter().rev() {
            let restore = || -> Result<()> {
                if saved(&path)? != bytes {
                    if let Some(data) = &bytes {
                        write_json(&path, data)?;
                    } else {
                        fs::remove_file(&path)?;
                    }
                }
                Ok(())
            };
            if let Err(error) = restore() {
                errors.push(format!("{} ({error})", path.display()));
            }
        }
        if !errors.is_empty() {
            anyhow::bail!("{failure:#}. Could not restore {}", errors.join(", "));
        }
        return Err(failure);
    }
    Ok(())
}

fn checked(path: &Path, max: usize) -> Result<PathBuf> {
    let path: PathBuf = path.components().collect();
    let text = path.to_str().context("Invalid folder path")?;
    ensure!(path.file_name().is_some() && !text.contains(['\r', '\n'])
        && text.encode_utf16().count() <= max, "Invalid or overly long folder: {text}");
    ensure!(cache::check_local_folder(&path, false)?, "Folder unavailable: {text}");
    Ok(path)
}

fn versioned_name(path: &Path) -> Option<[u32; 3]> {
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    update::version(name.strip_prefix("castle-telemetry-studio-v")?.strip_suffix(".exe")?).ok()
}

fn replaces_target(previous: &Path, exe: &Path) -> bool {
    if previous.parent() != exe.parent() {
        return false;
    }
    // Migrate a pre-0.9.4 target once. Patches keep the same installed
    // executable path, so later repairs need not rewrite the handoff.
    let Some(old) = versioned_name(previous) else { return false };
    if exe.file_name().is_some_and(|name| name.eq_ignore_ascii_case(update::STUDIO_EXE)) {
        return old < update::FIRST_PATCH;
    }
    versioned_name(exe).is_some_and(|next| old < next)
}

// The game helper can be associated with a different Studio copy. Its
// update target is a file, whereas its artwork target is the Studio folder.
fn maintain(exe: &Path, marker: &Path, uninstall: bool) -> Result<()> {
    let local = marker.parent().context("Missing local settings folder")?;
    if !cache::check_local_folder(local, false)? {
        return Ok(());
    }
    let owner = |name: &str| -> Result<Option<PathBuf>> {
        Ok(saved(&local.join(name))?.and_then(|b| serde_json::from_slice(&b).ok()))
    };
    let previous = owner("update-studio.json")?;
    if uninstall {
        if previous.as_deref() == Some(exe) {
            set_marker(marker, false)?;
            update::remember_studio(marker, None)?;
        }
        if owner("cache-art-on-exit.json")?.as_deref() == exe.parent() {
            set_marker(&local.join("cache-art-on-exit.json"), false)?;
        }
    } else if let Some(previous) = previous
        && replaces_target(&previous, exe)
        && saved(marker)?.is_some()
    {
        update::remember_studio(marker, Some(exe))?;
    }
    Ok(())
}

impl Options {
    // Log is the shipped INI. Both Demo presets modify that template inside
    // the same rollback transaction as the rest of the installation.
    fn demo_ini(&self, plugins: Option<&Path>) -> Result<Option<PathBuf>> {
        if self.demo || self.reduced_demo {
            Ok(Some(plugins.context("Demo requires the recorder")?.join("castle-telemetry.ini")))
        } else {
            Ok(None)
        }
    }

    // Setup has installed the recorder and helper. Keep the existing viewer
    // profile, including the user's recording folder, shortcuts and language.
    fn attach_recorder(
        &self, profile: &Path, local: &Path, finish: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        ensure!(self.add_recorder && !self.repair && !self.uninstall, "Expected Add recorder");
        let plugins = checked(self.plugins.as_deref().context("Missing plugin folder")?, 205)?;
        let logs = checked(self.recordings.as_deref().context("Missing recordings folder")?, 190)?;
        update::plugin_pair(&plugins)?;
        let ini = self.demo_ini(Some(&plugins))?;
        with_rollback(profile, local, ini.as_deref(), || {
            let path = profile.join("updates.json");
            let mut updates = match saved(&path)? {
                Some(bytes) => serde_json::from_slice::<serde_json::Map<String, serde_json::Value>>(&bytes)?,
                None => Default::default(),
            };
            updates.insert("plugins".into(), json!(plugins));
            updates.insert("update_plugins".into(), json!(!self.no_plugin_updates));
            if let Some(path) = &ini {
                super::recorder::install_demo(path, self.reduced_demo)?;
            }
            write_json(&path, &serde_json::to_vec(&updates)?)?;
            let redirect = format!("{}\n{}\n", plugins.display(), logs.display());
            write_json(&local.join("recorder-folders.txt"), redirect.as_bytes())?;
            finish()
        })
    }

    fn fresh(
        &self, studio: &Path, profile: &Path, local: &Path, finish: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        ensure!(!self.repair && !self.uninstall && !self.add_recorder, "Maintenance cannot reset settings");
        let plugins = self.plugins.as_deref().map(|p| checked(p, 205)).transpose()?;
        let recordings = self.recordings.clone().or_else(|| {
            Some(plugins.as_ref()?.parent()?.join("telemetry-logs"))
        });
        let logs = recordings.as_deref().map(|p| checked(p, 190)).transpose()?;
        let packs = self.packs.as_deref().map(|p| checked(p, 32767)).transpose()?;
        let opening = recording_folder::Opening {
            artwork: !self.no_cached_art,
            reopen: !self.no_reopen,
            ..Default::default()
        };
        let install = json!({
            "studio": studio, "language": self.language, "recordings": logs, "packs": packs,
        });
        let updates = json!({
            "startup": self.check_studio, "plugins": plugins, "keep_backups": self.keep_backups,
            "update_plugins": plugins.is_some() && !self.no_plugin_updates,
        });
        let demo_ini = self.demo_ini(plugins.as_deref())?;
        with_rollback(profile, local, demo_ini.as_deref(), || {
            if let Some(path) = &demo_ini {
                super::recorder::install_demo(path, self.reduced_demo)?;
            }
            write_json(&local.join("installation.json"), &serde_json::to_vec(&install)?)?;
            write_json(&profile.join("settings.json"), &serde_json::to_vec(&Settings::default())?)?;
            write_json(&profile.join("updates.json"), &serde_json::to_vec(&updates)?)?;
            write_json(&profile.join("recording-folders.json"),
                &recording_folder::fresh_settings(logs.clone(), opening)?)?;
            set_marker(&profile.join("studio-taskbar.ico"), false)?;
            let redirect = local.join("recorder-folders.txt");
            if let (Some(plugins), Some(logs)) = (&plugins, &logs) {
                let data = format!("{}\n{}\n", plugins.display(), logs.display());
                write_json(&redirect, data.as_bytes())?;
            } else {
                set_marker(&redirect, false)?;
            }
            set_marker(&local.join("skip-shortcut-prompt"), true)?;
            set_marker(&local.join("game-update-check.enabled"), self.check_game)?;
            finish()
        })
    }

    #[cfg(windows)]
    pub(crate) fn run(self) -> Result<()> {
        use super::{settings_path, shortcut};
        ensure!(!self.migrate_default || self.repair || self.add_recorder,
            "Folder migration requires maintenance of an existing installation");
        let exe = std::env::current_exe()?;
        let marker = update::game_check_path().context("Missing local settings path")?;
        if self.uninstall {
            let owner = if let Some(dir) = &self.removed_studio_090 {
                let previous = dir.join("castle-telemetry-studio-v0.9.0.exe");
                ensure!(dir.is_absolute() && dir.file_name().is_some()
                    && !previous.try_exists()? && !dir.join("unins000.exe").try_exists()?,
                    "The previous Studio installation is still present");
                // remove() independently checks the installation receipt and
                // recording folder. Never launch a file from this old location.
                previous
            } else {
                shortcut::uninstall(&exe).map_err(anyhow::Error::msg)?;
                exe
            };
            let settings = settings_path().context("Missing Studio settings path")?;
            let profile = settings.parent().context("Missing settings folder")?;
            return uninstall::remove(&owner, &marker, profile, self.cache.as_deref(),
                self.delete_recordings.as_deref());
        }
        let studio = exe.parent().context("Missing Studio folder")?;
        let settings = settings_path().context("Missing Studio settings path")?;
        let profile = settings.parent().context("Missing settings folder")?;
        let local = marker.parent().context("Missing local settings folder")?;
        let finish_maintenance = || -> Result<()> {
            if self.migrate_default {
                migration::retarget(&exe, local)?;
                shortcut::migrate_default(&exe).map_err(anyhow::Error::msg)?;
            } else {
                maintain(&exe, &marker, false)?;
                shortcut::refresh(&exe).map_err(anyhow::Error::msg)?;
            }
            Ok(())
        };
        if self.repair {
            return if self.migrate_default {
                with_rollback(profile, local, None, finish_maintenance)
            } else {
                finish_maintenance()
            };
        }
        if self.add_recorder {
            return self.attach_recorder(profile, local, finish_maintenance);
        }
        if let Some(plugins) = &self.plugins {
            update::plugin_pair(plugins)?;
        }
        self.fresh(studio, profile, local, || {
            cache::set_folder(self.cache.as_deref())?;
            cache::set_on_exit(self.cache_on_exit)?;
            update::remember_studio(&marker, self.check_game.then_some(exe.as_path()))?;
            // Publish the Shell link last. Its own manager stages changes,
            // verifies ownership and never overwrites an unrelated shortcut.
            shortcut::install(&exe, self.start_menu).map_err(anyhow::Error::msg)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use serde_json::Value;

    #[derive(Parser)]
    struct Command {
        #[command(flatten)]
        options: Options,
    }

    fn options(args: &[&str]) -> Options {
        Command::try_parse_from(std::iter::once("setup").chain(args.iter().copied()))
            .unwrap().options
    }

    fn read(path: PathBuf) -> Value {
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
    }

    #[test]
    fn setup_starts_fresh_and_answers_startup_questions_once() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let studio = tmp.path();
        let local = studio.join("local");
        let profile = studio.join("profile");
        let plugins = studio.join("game/plugins");
        let recordings = studio.join("Mis partidas");
        let packs = studio.join("Packs");
        for p in [&profile, &local, &plugins, &recordings, &packs] {
            fs::create_dir_all(p)?;
        }
        fs::write(profile.join("settings.json"), b"old theme and bindings")?;
        fs::write(profile.join("recording-folders.json"), b"old history")?;
        fs::write(profile.join("custom.json"), b"keep")?;
        fs::write(recordings.join("session.cctlog"), b"keep")?;
        let mut opt = options(&[
            "--plugins", plugins.to_str().unwrap(), "--recordings", recordings.to_str().unwrap(),
            "--packs", packs.to_str().unwrap(), "--language", "es", "--start-menu",
            "--check-studio", "--check-game", "--no-reopen", "--cache-on-exit",
        ]);
        opt.fresh(studio, &profile, &local, || Ok(()))?;
        assert!(local.join("game-update-check.enabled").is_file());
        assert!(local.join("skip-shortcut-prompt").is_file());
        assert_eq!(fs::read(profile.join("settings.json"))?, serde_json::to_vec(&Settings::default())?);
        assert_eq!(read(profile.join("settings.json"))["limit"], 20_971_520);
        assert_eq!(read(profile.join("updates.json")), json!({
            "plugins": plugins, "update_plugins":true, "startup":true, "keep_backups":false
        }));
        let history = read(profile.join("recording-folders.json"));
        assert_eq!(history["opening"], json!({"reopen":false,"use_art_cache":true,"ask_name":true}));
        assert!(history["last_file"].is_null());
        assert_eq!(read(local.join("installation.json")), json!({
            "studio": studio, "recordings":recordings, "packs":packs, "language":"es"
        }));
        assert_eq!(fs::read_to_string(local.join("recorder-folders.txt"))?,
            format!("{}\n{}\n", plugins.display(), recordings.display()));

        // A Studio-only fresh start disables the previous game's settings.
        opt = options(&["--no-cached-art"]);
        opt.fresh(studio, &profile, &local, || Ok(()))?;
        assert!(!local.join("game-update-check.enabled").exists());
        assert!(!local.join("recorder-folders.txt").exists());
        assert_eq!(read(profile.join("updates.json"))["update_plugins"], false);
        assert_eq!(fs::read(profile.join("custom.json"))?, b"keep");
        assert_eq!(fs::read(recordings.join("session.cctlog"))?, b"keep");
        Ok(())
    }

    #[test]
    fn add_recorder_keeps_viewer_settings_and_rolls_back_on_failure() -> Result<()> {
        assert!(Command::try_parse_from(["setup", "--add-recorder"]).is_err());
        let tmp = tempfile::tempdir()?;
        let studio = tmp.path();
        let profile = studio.join("profile");
        let local = studio.join("local");
        let logs = studio.join("My recordings");
        let game = studio.join("CastleCrashers");
        let plugins = game.join("plugins");
        let helper = game.join("CastleTelemetry");
        fs::create_dir_all(&logs)?;
        fs::create_dir_all(&game)?;
        fs::write(game.join("castle.exe"), [])?;
        options(&["--language", "es", "--check-studio", "--recordings", logs.to_str().unwrap()])
            .fresh(studio, &profile, &local, || Ok(()))?;
        assert!(!plugins.exists() && !game.join("dinput8.dll").exists());
        let settings = profile.join("settings.json");
        fs::write(&settings, b"custom settings")?;
        let history = profile.join("recording-folders.json");
        let original_history = fs::read(&history)?;
        let updates = profile.join("updates.json");
        let previous = fs::read(&updates)?;
        let args = options(&["--add-recorder", "--plugins", plugins.to_str().unwrap(),
            "--recordings", logs.to_str().unwrap(), "--demo"]);
        assert!(args.attach_recorder(&profile, &local, || Ok(())).is_err());
        fs::create_dir_all(&plugins)?;
        fs::create_dir_all(&helper)?;
        fs::write(plugins.join("castle-telemetry-v0.9.0.dll"), [])?;
        fs::write(helper.join("castle-telemetry-art-v0.9.0.exe"), [])?;
        let ini = plugins.join("castle-telemetry.ini");
        let template = include_bytes!("../../../castle-telemetry/castle-telemetry.ini");
        fs::write(&ini, template)?;
        let redirect = local.join("recorder-folders.txt");
        assert!(args.attach_recorder(&profile, &local, || anyhow::bail!("failed")).is_err());
        assert_eq!(fs::read(&updates)?, previous);
        assert_eq!(fs::read(&ini)?.as_slice(), template.as_slice());
        assert!(!redirect.exists());
        args.attach_recorder(&profile, &local, || Ok(()))?;
        assert_eq!(read(updates), json!({
            "startup":true, "plugins":plugins, "keep_backups":false, "update_plugins":true
        }));
        assert_eq!(fs::read(settings)?, b"custom settings");
        assert_eq!(fs::read(history)?, original_history);
        assert_eq!(read(local.join("installation.json"))["language"], "es");
        assert_eq!(fs::read_to_string(redirect)?, format!("{}\n{}\n", plugins.display(), logs.display()));
        assert!(fs::read_to_string(ini)?.lines().any(|s| s == "demo=1"));
        Ok(())
    }

    #[test]
    fn demo_requires_fresh_recorder_and_rolls_back_with_setup() -> Result<()> {
        assert!(Command::try_parse_from(["setup", "--plugins", "p", "--demo", "--reduced-demo"]).is_err());
        for flag in ["--demo", "--reduced-demo"] {
            assert!(Command::try_parse_from(["setup", flag]).is_err());
            for mode in ["--repair", "--uninstall"] {
                assert!(Command::try_parse_from(["setup", "--plugins", "p", flag, mode]).is_err());
            }
        }
        let tmp = tempfile::tempdir()?;
        let studio = tmp.path();
        let plugins = studio.join("game/plugins");
        let ini = plugins.join("castle-telemetry.ini");
        let profile = studio.join("profile");
        let local = studio.join("local");
        fs::create_dir_all(&plugins)?;
        fs::create_dir_all(studio.join("game/telemetry-logs"))?;
        let original = include_str!("../../../castle-telemetry/castle-telemetry.ini");
        fs::write(&ini, original)?;
        options(&["--plugins", plugins.to_str().unwrap()]).fresh(studio, &profile, &local, || Ok(()))?;
        assert_eq!(fs::read_to_string(&ini)?, original);
        for expected in ["demo=0", "compact_timing=0", "intra_tick=1", "rng_enabled=1"] {
            assert!(original.lines().any(|line| line == expected));
        }
        for (flag, timing) in [("--demo", "compact_timing=0"), ("--reduced-demo", "compact_timing=1")] {
            let opts = options(&["--plugins", plugins.to_str().unwrap(), flag]);
            fs::write(&ini, "[telemetry]\nmy_setting=1")?;
            assert!(opts.fresh(studio, &profile, &local, || Ok(())).is_err());
            assert_eq!(fs::read_to_string(&ini)?, "[telemetry]\nmy_setting=1");
            fs::write(&ini, original)?;
            assert!(opts.fresh(studio, &profile, &local, || anyhow::bail!("failed")).is_err());
            assert_eq!(fs::read_to_string(&ini)?, original);
            opts.fresh(studio, &profile, &local, || Ok(()))?;
            let result = fs::read_to_string(&ini)?;
            for expected in ["demo=1", timing, "intra_tick=0", "rng_enabled=0", "resistances=1"] {
                assert!(result.lines().any(|line| line == expected), "{flag}: missing {expected}");
            }
        }
        Ok(())
    }

    #[test]
    fn failed_activation_restores_preferences_and_maintenance_never_resets() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let profile = tmp.path().join("profile");
        let local = tmp.path().join("local");
        fs::create_dir_all(&profile)?;
        let file = profile.join("settings.json");
        fs::write(&file, b"old settings")?;
        for mode in ["--repair", "--uninstall"] {
            assert!(options(&[mode]).fresh(tmp.path(), &profile, &local, || Ok(())).is_err());
            assert!(!local.exists());
        }
        let result = options(&[]).fresh(tmp.path(), &profile, &local, || {
            fs::write(local.join("artwork-cache-location.json"), b"new")?;
            anyhow::bail!("Simulated Shell link failure")
        });
        assert!(result.unwrap_err().to_string().contains("Simulated Shell"));
        assert_eq!(fs::read(file)?, b"old settings");
        assert_eq!(fs::read_dir(profile)?.count(), 1);
        assert_eq!(fs::read_dir(local)?.count(), 0);
        for code in ["it", "ja", "ko", "zh-TW", "pt-BR", "es-419"] {
            assert!(Command::try_parse_from(["setup", "--language", code]).is_ok());
        }
        assert!(Command::try_parse_from(["setup", "--language", "unknown"]).is_err());
        assert!(Command::try_parse_from(["setup", "--check-game"]).is_err());
        Ok(())
    }

    #[test]
    fn stable_setup_retargets_only_older_same_folder_handoffs() {
        let old = Path::new("Studio/castle-telemetry-studio-v0.9.3.exe");
        let installed = Path::new("Studio").join(update::STUDIO_EXE);
        let portable = Path::new("Studio/castle-telemetry-studio-v1.0.1.exe");
        assert!(replaces_target(old, &installed));
        assert!(!replaces_target(old, &Path::new("Other").join(update::STUDIO_EXE)));
        assert!(!replaces_target(&installed, &installed));
        assert!(!replaces_target(&installed, portable));
        assert!(!replaces_target(portable, &installed));
        assert!(!replaces_target(Path::new("Studio/other.exe"), &installed));
    }

    #[test]
    fn maintenance_only_retargets_enabled_checks_and_removes_owned_markers() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let local = tmp.path();
        let studio = local.join("Studio");
        fs::create_dir(&studio)?;
        let old = studio.join("castle-telemetry-studio-v98.0.0.exe");
        let new = studio.join("castle-telemetry-studio-v99.0.0.exe");
        let other = local.join("Portable").join(new.file_name().unwrap());
        let marker = local.join("game-update-check.enabled");
        let target = local.join("update-studio.json");
        let cache = local.join("cache-art-on-exit.json");
        let history = local.join("recording-folders.json");
        fs::write(&new, b"Studio")?;
        fs::write(&history, b"keep")?;
        write_json(&target, &serde_json::to_vec(&old)?)?;
        write_json(&cache, &serde_json::to_vec(&studio)?)?;
        maintain(&new, &marker, false)?;
        assert_eq!(read(target.clone()), json!(old));
        assert!(!marker.exists());
        set_marker(&marker, true)?;
        maintain(&other, &marker, false)?;
        maintain(&other, &marker, true)?;
        assert_eq!(read(target.clone()), json!(old));
        assert!(marker.exists() && cache.exists());
        maintain(&new, &marker, false)?;
        assert_eq!(read(target.clone()), json!(new));
        maintain(&old, &marker, false)?;
        assert_eq!(read(target.clone()), json!(new));
        maintain(&new, &marker, true)?;
        assert!(!marker.exists() && !target.exists() && !cache.exists());
        assert_eq!(fs::read(history)?, b"keep");
        Ok(())
    }
}
