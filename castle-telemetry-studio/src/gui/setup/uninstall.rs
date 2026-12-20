//! Issue 001. Inno owns installed files. Studio owns a small allowlist of
//! per-user files and knows how to recognise recording and cache formats.
use super::{LOCAL, PROFILE, maintain, saved};
use anyhow::{Context, Result, ensure};
use castle_telemetry_studio::{artwork::cache, demo};
use std::{
    fs,
    io::Read,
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

fn remove_recordings(dir: &Path) -> Result<()> {
    // No recursive walk. A recording folder may also be a user's working
    // directory. Never remove the directory, exports, or generic JSONL files.
    ensure!(folder(dir), "Unsafe or missing recording folder");
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if folder(dir) && regular(&path) && recording(&path) && folder(dir) && regular(&path) {
            fs::remove_file(&path)?;
        }
    }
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
    if let Some(path) = confirmed {
        ensure!(receipt.recordings.as_deref() == Some(path), "Recording folder changed");
        remove_recordings(path)?;
    }
    maintain(exe, marker, true)?;
    cache::clear_setup_caches(installed_cache)?;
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
