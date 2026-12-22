//! Issue 001. Inno owns installed files. Studio owns a small allowlist of
//! per-user files and knows how to recognise recording and cache formats.
use super::{LOCAL, PROFILE, maintain, saved};
use anyhow::{Context, Result, ensure};
use castle_telemetry_studio::{artwork::cache, demo};
use std::{
    fs,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
};

#[derive(serde::Deserialize)]
struct Receipt {
    studio: PathBuf,
    recordings: Option<PathBuf>,
}

fn folder(dir: &Path) -> bool {
    dir.file_name().is_some() && cache::check_local_folder(dir, false).unwrap_or(false)
}

fn regular(path: &Path) -> bool {
    let Ok(meta) = path.symlink_metadata() else { return false };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    meta.is_file() && !meta.is_symlink()
}

// A familiar extension alone isn't evidence of a recording. Match both the
// version and the header length without decoding a large or interrupted file.
fn recording(path: &Path) -> bool {
    let part = path.extension().is_some_and(|s| s.eq_ignore_ascii_case("cctpart"));
    if !part && !demo::is_recording(path) {
        return false;
    }
    let mut header = [0; 16];
    if fs::File::open(path).and_then(|mut f| f.read_exact(&mut header)).is_err() {
        return false;
    }
    if part {
        &header == b"CCTPART1\x01\0\0\0\x80\0\0\0"
    } else {
        matches!(&header, b"CCTLOG01\x01\0\0\0\x10\0\0\0" | b"CCTLOG02\x02\0\0\0\x10\0\0\0")
    }
}

pub(super) fn remove_if_empty(dir: &Path) -> Result<()> {
    if folder(dir) && let Err(error) = fs::remove_dir(dir)
        && !matches!(error.kind(), ErrorKind::NotFound | ErrorKind::DirectoryNotEmpty)
    {
        return Err(error.into());
    }
    Ok(())
}

fn remove_recordings(receipt: &Receipt, confirmed: Option<&Path>) -> Result<()> {
    // A custom recording location might be Documents or another shared
    // folder. Never recurse or infer ownership from the extension alone.
    let Some(dir) = confirmed else { return Ok(()) };
    ensure!(receipt.recordings.as_deref() == Some(dir), "Recording folder changed");
    ensure!(folder(dir), "Unsafe or missing recording folder");
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if folder(dir) && regular(&path) && recording(&path) && folder(dir) && regular(&path) {
            fs::remove_file(&path)?;
        }
    }
    if dir.file_name().is_some_and(|s| s.eq_ignore_ascii_case("telemetry-logs")) {
        remove_if_empty(dir)?;
    }
    Ok(())
}

// The updater keeps a single verified download alongside the Studio
// settings folder. Never target installers in Downloads or other folders.
fn remove_setup_download(local: &Path) -> Result<()> {
    if !local.file_name().is_some_and(|s| s.eq_ignore_ascii_case("CastleTelemetryStudio")) {
        return Ok(());
    }
    let dir = local.with_file_name("CastleTelemetrySetup");
    #[cfg(all(windows, ct_default_move))]
    let _ = super::migration::remove_cached(&dir);
    let file = dir.join("castle-telemetry-setup.exe");
    if folder(&dir) && regular(&file) && let Err(error) = fs::remove_file(&file) {
        // The cached installer may itself be running the maintenance wizard.
        if cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33)) {
            return Ok(());
        }
        if error.kind() != ErrorKind::NotFound {
            return Err(error.into());
        }
    }
    remove_if_empty(&dir)?;
    Ok(())
}

fn remove_setting(dir: &Path, name: &str) -> Result<()> {
    let path = dir.join(name);
    if folder(dir) && regular(&path) {
        fs::remove_file(path)?;
    }
    Ok(())
}

fn remove_icons(dir: &Path) -> Result<()> {
    if !folder(dir) {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let name = entry?.file_name();
        let Some(name) = name.to_str() else { continue };
        if let Some(key) = name.strip_prefix("studio-").and_then(|s| s.strip_suffix(".ico"))
            && key.len() == 12
            && key.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            && folder(dir)
            && regular(&dir.join(name))
            && let Some(bytes) = saved(&dir.join(name))?
            && crate::gui::logo::icon_name(&bytes) == name
        {
            remove_setting(dir, name)?;
        }
    }
    if folder(dir) {
        let _ = fs::remove_dir(dir);
    }
    Ok(())
}

pub(super) fn remove(
    exe: &Path,
    marker: &Path,
    profile: &Path,
    installed_cache: Option<&Path>,
    confirmed: Option<&Path>,
) -> Result<()> {
    let local = marker.parent().context("Missing local settings folder")?;
    if !folder(local) {
        ensure!(confirmed.is_none(), "Cannot confirm the installation folder");
        return Ok(());
    }
    let receipt = saved(&local.join("installation.json"))?
        .and_then(|bytes| serde_json::from_slice::<Receipt>(&bytes).ok())
        .filter(|receipt| Some(receipt.studio.as_path()) == exe.parent());
    let Some(receipt) = receipt else {
        // A second copy must not clear another installation's preferences.
        ensure!(confirmed.is_none(), "This copy does not own the recording folder");
        return Ok(());
    };
    remove_recordings(&receipt, confirmed)?;
    maintain(exe, marker, true)?;
    cache::clear_setup_caches(installed_cache)?;
    remove_setup_download(local)?;
    // The game helper may be associated with another Studio. Only maintain()
    // above may retire those targets. Keep the receipt until cleanup succeeds.
    for name in LOCAL {
        if !matches!(*name, "installation.json" | "game-update-check.enabled"
            | "update-studio.json" | "cache-art-on-exit.json")
        {
            remove_setting(local, name)?;
        }
    }
    if folder(profile) {
        remove_icons(&profile.join("studio-icons"))?;
        remove_setting(profile, "dialog-history.json")?;
        for name in PROFILE {
            remove_setting(profile, name)?;
        }
        if folder(profile) {
            let _ = fs::remove_dir(profile);
        }
        if let Some(parent) = profile.parent()
            && parent.file_name().is_some_and(|s| s.eq_ignore_ascii_case("CastleTelemetryStudio"))
            && folder(parent)
        {
            let _ = fs::remove_dir(parent);
        }
    }
    remove_setting(local, "installation.json")?;
    if folder(local) {
        let _ = fs::remove_dir(local);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issue_001_match_recordings_by_header_and_extension_only() -> Result<()> {
        let root = tempfile::tempdir()?;
        for (name, signature, expected) in [
            ("a.cctlog", b"CCTLOG01\x01\0\0\0\x10\0\0\0", true),
            ("b.CCTDEMO", b"CCTLOG02\x02\0\0\0\x10\0\0\0", true),
            ("c.cctpart", b"CCTPART1\x01\0\0\0\x80\0\0\0", true),
            ("d.jsonl", b"CCTLOG02\x02\0\0\0\x10\0\0\0", false),
            ("e.cctlog", b"CCTPART1\x01\0\0\0\x80\0\0\0", false),
            ("f.cctlog", b"CCTLOG02\x02\0\0\0\x12\0\0\0", false),
        ] {
            let path = root.path().join(name);
            fs::write(&path, signature)?;
            assert_eq!(recording(&path), expected, "{name}");
        }
        Ok(())
    }

    #[test]
    fn issue_001_only_confirmed_empty_telemetry_directory_is_removed() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path().join("telemetry-logs");
        fs::create_dir(&dir)?;
        let receipt = Receipt { studio: root.path().to_owned(), recordings: Some(dir.clone()) };
        let capture = dir.join("run.cctdemo");
        let header = b"CCTLOG02\x02\0\0\0\x10\0\0\0";
        fs::write(&capture, header)?;
        remove_recordings(&receipt, None)?;
        assert_eq!(fs::read(&capture)?, header);
        assert!(remove_recordings(&receipt, Some(root.path())).is_err());
        assert!(capture.exists());
        remove_recordings(&receipt, Some(&dir))?;
        assert!(!dir.exists() && root.path().is_dir());

        let custom = root.path().join("Documents");
        fs::create_dir(&custom)?;
        fs::write(custom.join("run.cctlog"), header)?;
        let receipt = Receipt { recordings: Some(custom.clone()), ..receipt };
        remove_recordings(&receipt, Some(&custom))?;
        assert!(custom.is_dir() && fs::read_dir(&custom)?.next().is_none());
        Ok(())
    }

    #[test]
    fn issue_001_preserve_mixed_contents_and_nested_captures() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path().join("telemetry-logs");
        let subdir = dir.join("with-artwork");
        fs::create_dir_all(&subdir)?;
        let receipt = Receipt { studio: root.path().to_owned(), recordings: Some(dir.clone()) };
        let header = b"CCTLOG01\x01\0\0\0\x10\0\0\0";
        fs::write(dir.join("run.cctlog"), header)?;
        fs::write(dir.join("custom.cctlog"), b"keep")?;
        fs::write(subdir.join("run-art.cctlog"), header)?;
        remove_recordings(&receipt, Some(&dir))?;
        assert!(!dir.join("run.cctlog").exists());
        assert_eq!(fs::read(dir.join("custom.cctlog"))?, b"keep");
        assert_eq!(fs::read(subdir.join("run-art.cctlog"))?, header);
        Ok(())
    }

    #[test]
    fn issue_001_remove_only_the_cached_setup_file() -> Result<()> {
        let root = tempfile::tempdir()?;
        let local = root.path().join("CastleTelemetryStudio");
        let cache = root.path().join("CastleTelemetrySetup");
        let name = "castle-telemetry-setup.exe";
        fs::create_dir(&local)?;
        fs::create_dir(&cache)?;
        fs::write(root.path().join(name), b"keep")?;
        fs::write(cache.join(name), b"installer")?;
        fs::write(cache.join("notes.txt"), b"personal")?;
        remove_setup_download(&local)?;
        assert!(!cache.join(name).exists());
        assert_eq!(fs::read(cache.join("notes.txt"))?, b"personal");
        fs::remove_file(cache.join("notes.txt"))?;
        remove_setup_download(&local)?;
        assert!(!cache.exists());
        assert_eq!(fs::read(root.path().join(name))?, b"keep");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn issue_001_refuse_redirected_recordings_and_downloads() -> Result<()> {
        use std::os::unix::fs::symlink;

        let root = tempfile::tempdir()?;
        let external = root.path().join("external");
        fs::create_dir(&external)?;
        let logs = root.path().join("telemetry-logs");
        let receipt = Receipt { studio: root.path().to_owned(), recordings: Some(logs.clone()) };
        symlink(&external, &logs)?;
        symlink(&external, root.path().join("CastleTelemetrySetup"))?;
        fs::write(external.join("run.cctlog"), b"CCTLOG01\x01\0\0\0\x10\0\0\0")?;
        fs::write(external.join("castle-telemetry-setup.exe"), b"keep")?;
        assert!(remove_recordings(&receipt, Some(&logs)).is_err());
        remove_setup_download(&root.path().join("CastleTelemetryStudio"))?;
        assert!(external.join("run.cctlog").exists());
        assert!(external.join("castle-telemetry-setup.exe").exists());
        Ok(())
    }

    #[test]
    fn issue_001_wrong_owner_or_changed_path_cannot_clear_files() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path();
        let marker = dir.join("game-update-check.enabled");
        let receipt = dir.join("installation.json");
        let profile = dir.join("profile");
        fs::create_dir(&profile)?;
        fs::write(profile.join("settings.json"), b"keep")?;
        fs::write(&receipt, serde_json::to_vec(&serde_json::json!({
            "studio":dir, "recordings":dir.join("saved")
        }))?)?;
        let other = dir.join("other/studio.exe");
        remove(&other, &marker, &profile, None, None)?;
        assert!(remove(&dir.join("studio.exe"), &marker, &profile, None, Some(&profile)).is_err());
        assert!(receipt.is_file());
        assert_eq!(fs::read(profile.join("settings.json"))?, b"keep");
        Ok(())
    }
}
