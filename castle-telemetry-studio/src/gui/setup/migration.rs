//! Retarget the receipt and optional handoffs after Setup moves the default
//! Studio folder. The caller wraps these writes and the Shell link in rollback.
use super::{saved, write_json};
use anyhow::{Context, Result, ensure};
use castle_telemetry_studio::{artwork::cache, update};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub(super) fn retarget(exe: &Path, local: &Path) -> Result<()> {
    // local is the fixed parent of update::game_check_path(), never a folder
    // supplied on the command line or read from the receipt.
    let base = local.parent().context("Missing local application data")?;
    let old = base.join("Programs").join("Castle Telemetry Studio");
    let new = base.join("Programs").join("Castle-Telemetry-Studio");
    ensure!(local == base.join("CastleTelemetryStudio") && exe == new.join(update::STUDIO_EXE)
        && cache::check_local_folder(&new, false)? && !cache::check_local_folder(&old, false)?
        && exe.symlink_metadata()?.is_file(), "Expected the relocated default Studio installation");
    let receipt = local.join("installation.json");
    let mut install: Value = serde_json::from_slice(
        &saved(&receipt)?.context("Missing Studio installation receipt")?,
    )?;
    let path = |key: &str| install[key].as_str().map(Path::new);
    ensure!(path("studio") == Some(old.as_path()), "Another Studio owns the installation receipt");
    let packs = old.join("resource_packs");
    let move_packs = path("packs") == Some(packs.as_path());
    ensure!(!path("recordings").is_some_and(|p| p.starts_with(&old))
        && (move_packs || !path("packs").is_some_and(|p| p.starts_with(&old))),
        "A custom data folder is inside the old Studio folder");
    if move_packs {
        install["packs"] = json!(new.join("resource_packs"));
    }
    install["studio"] = json!(new);
    write_json(&receipt, &serde_json::to_vec(&install)?)?;

    // A portable copy may have registered itself with the helper. Leave its
    // paths, disabled features, and unrecognised handoffs untouched.
    for (name, before, after) in [
        ("update-studio.json", old.join(update::STUDIO_EXE), exe.to_owned()),
        ("cache-art-on-exit.json", old, new),
    ] {
        let file = local.join(name);
        if let Some(bytes) = saved(&file)?
            && let Ok(target) = serde_json::from_slice::<PathBuf>(&bytes)
            && target == before
        {
            write_json(&file, &serde_json::to_vec(&after)?)?;
        }
    }
    Ok(())
}

#[cfg(all(windows, ct_default_move))]
pub(super) fn remove_cached(folder: &Path) -> Result<()> {
    let helper = folder.join(concat!("move-default-", env!("CARGO_PKG_VERSION"), ".exe"));
    if cache::check_local_folder(folder, false)?
        && saved(&helper)?.as_deref() == Some(include_bytes!(concat!(env!("OUT_DIR"), "/move-default.exe")).as_slice())
    {
        std::fs::remove_file(helper)?;
    }
    // Studio 1.0.3 may already have removed the helper but left its folder.
    super::uninstall::remove_if_empty(folder)
}

/// Released clients up to 1.0.2 patch files in place. At ordinary GUI
/// shutdown let a small, bundled build of Setup refresh the uninstall log.
/// No network, installer download, plugin change or extra prompt is needed.
#[cfg(all(windows, ct_default_move))]
pub(crate) fn finish_patch() -> Result<()> {
    use std::{env, fs, io::Write, process::Command};
    let local = PathBuf::from(env::var_os("LOCALAPPDATA").context("Missing local app data")?);
    let exe = env::current_exe()?;
    let folder = local.join("CastleTelemetrySetup");
    let helper = folder.join(concat!("move-default-", env!("CARGO_PKG_VERSION"), ".exe"));
    let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/move-default.exe"));
    if !update::previous_default(&exe, &local)? {
        // Only the new default installation retires the migration cache.
        if exe == local.join("Programs/Castle-Telemetry-Studio").join(update::STUDIO_EXE)
        {
            remove_cached(&folder)?;
        }
        return Ok(());
    }
    cache::check_local_folder(&folder, true)?;
    if saved(&helper)?.is_none() {
        let mut file = tempfile::NamedTempFile::new_in(&folder)?;
        file.write_all(bytes)?;
        file.as_file().sync_all()?;
        file.persist_noclobber(&helper)?;
    }
    // Keep the verified contents pinned until Windows starts Setup.
    use std::os::windows::fs::OpenOptionsExt;
    let _guard = fs::OpenOptions::new().read(true).share_mode(1).open(&helper)?;
    ensure!(saved(&helper)?.as_deref() == Some(bytes.as_slice()), "Unexpected migration file");
    Command::new(&helper).current_dir(&folder)
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CTSkipPlugins=1"])
        .spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::setup::with_rollback;
    use std::fs;

    #[cfg(all(windows, ct_default_move))]
    #[test]
    fn default_move_removes_only_its_helper_and_empty_folder() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let folder = tmp.path().join("CastleTelemetrySetup");
        let helper = folder.join(concat!("move-default-", env!("CARGO_PKG_VERSION"), ".exe"));
        let installer = folder.join("castle-telemetry-setup.exe");
        fs::create_dir(&folder)?;
        remove_cached(&folder)?;
        assert!(!folder.exists());

        fs::create_dir(&folder)?;
        fs::write(&helper, b"other")?;
        remove_cached(&folder)?;
        assert_eq!(fs::read(&helper)?, b"other");
        let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/move-default.exe"));
        fs::write(&helper, bytes)?;
        fs::write(&installer, b"keep")?;
        remove_cached(&folder)?;
        assert!(!helper.exists());
        assert_eq!(fs::read(&installer)?, b"keep");
        fs::remove_file(&installer)?;
        fs::write(&helper, bytes)?;
        remove_cached(&folder)?;
        assert!(!folder.exists());
        remove_cached(&folder)?;
        Ok(())
    }

    #[test]
    fn default_move_rewrites_only_owned_paths_and_rolls_back() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let base = tmp.path();
        let local = base.join("CastleTelemetryStudio");
        let profile = base.join("profile");
        let old = base.join("Programs").join("Castle Telemetry Studio");
        let new = base.join("Programs").join("Castle-Telemetry-Studio");
        let exe = new.join(update::STUDIO_EXE);
        fs::create_dir_all(&new)?;
        fs::create_dir(&local)?;
        fs::write(&exe, b"test")?;
        let receipt = local.join("installation.json");
        let launch = local.join("update-studio.json");
        let cache = local.join("cache-art-on-exit.json");
        let original = json!({
            "studio": old, "packs": old.join("resource_packs"),
            "recordings": base.join("sessions"), "language": "es", "future": 17,
        });
        fs::write(&receipt, serde_json::to_vec(&original)?)?;
        fs::write(&launch, serde_json::to_vec(&old.join(update::STUDIO_EXE))?)?;
        fs::write(&cache, serde_json::to_vec(&old)?)?;
        let read = |file: &Path| -> Value { serde_json::from_slice(&fs::read(file).unwrap()).unwrap() };
        assert!(with_rollback(&profile, &local, None, || {
            retarget(&exe, &local)?;
            assert_eq!(read(&receipt)["packs"], json!(new.join("resource_packs")));
            assert_eq!(read(&launch), json!(exe));
            assert_eq!(read(&cache), json!(new));
            anyhow::bail!("shortcut failed")
        }).is_err());
        assert_eq!(read(&receipt), original);
        assert_eq!(read(&launch), json!(old.join(update::STUDIO_EXE)));
        assert_eq!(read(&cache), json!(old));
        let mut custom = original;
        custom["packs"] = json!(base.join("other packs"));
        fs::write(&receipt, serde_json::to_vec(&custom)?)?;
        let portable = base.join("portable").join(update::STUDIO_EXE);
        fs::write(&launch, serde_json::to_vec(&portable)?)?;
        fs::remove_file(&cache)?;
        assert!(retarget(&portable, &local).is_err());
        retarget(&exe, &local)?;
        custom["studio"] = json!(new);
        assert_eq!(read(&receipt), custom);
        assert_eq!(read(&launch), json!(portable));
        assert!(!cache.exists());
        assert!(retarget(&exe, &local).is_err());
        Ok(())
    }
}
