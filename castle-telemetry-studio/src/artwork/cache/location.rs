//! A machine-local preference shared by Studio and the game-exit helper.
//! Changing it never moves, clears or scans the previously selected cache.
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
};

const CACHE: &str = "artwork-cache";
const SETTING: &str = "artwork-cache-location.json";
const MAX_SETTING: u64 = 256 * 1024;

fn app() -> Result<PathBuf> {
    #[cfg(windows)]
    let root = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let root = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".cache")));
    Ok(root.context("Missing local cache folder")?.join("CastleTelemetryStudio"))
}

fn local(path: &Path) -> Result<()> {
    ensure!(
        path.is_absolute()
            && !path.as_os_str().as_encoded_bytes().starts_with(b"//")
            && !path.components().any(|part| part == Component::ParentDir),
        "Choose an absolute local folder without parent references."
    );
    #[cfg(windows)]
    {
        use std::path::Prefix;
        let Some(Component::Prefix(prefix)) = path.components().next() else {
            anyhow::bail!("Choose a local drive.");
        };
        let Prefix::Disk(letter) = prefix.kind() else {
            anyhow::bail!("Choose a local drive, such as C: or D:.");
        };
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetDriveTypeW(root: *const u16) -> u32;
        }
        let root = [u16::from(letter), b':' as u16, b'\\' as u16, 0];
        // SAFETY: root is a live, NUL-terminated drive root. A drive letter
        // alone cannot rule out Windows network shares mapped to a letter.
        let kind = unsafe { GetDriveTypeW(root.as_ptr()) };
        ensure!(matches!(kind, 2 | 3 | 6), "Choose a local drive for the artwork cache.");
        for part in path.components() {
            if let Component::Normal(name) = part {
                let name = name.as_encoded_bytes();
                ensure!(!name.contains(&b':') && !name.ends_with(b" ") && !name.ends_with(b"."),
                    "Invalid Windows cache folder.");
            }
        }
    }
    Ok(())
}

pub(super) fn metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    let meta = match path.symlink_metadata() {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    ensure!(!meta.is_symlink(), "Cannot use a redirected artwork cache path.");
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(meta.file_attributes() & 0x400 == 0, "Cannot use a redirected artwork cache path.");
    }
    Ok(Some(meta))
}

// Check each ancestor before descending into it. Merely looking up a log or
// displaying its cache location must never create directories.
pub(super) fn directory(path: &Path, create: bool) -> Result<bool> {
    local(path)?;
    let mut current = PathBuf::new();
    for component in path.components() {
        current.push(component);
        if !matches!(component, Component::Normal(_)) {
            continue;
        }
        if let Some(meta) = metadata(&current)? {
            ensure!(meta.is_dir(), "Expected a folder at {}", current.display());
        } else if create {
            match fs::create_dir(&current) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                result => result?,
            }
            super::check_directory(&current)?;
        } else {
            return Ok(false);
        }
    }
    Ok(true)
}

fn cache_path(parent: &Path) -> PathBuf {
    if parent.file_name().is_some_and(|name| name.eq_ignore_ascii_case(CACHE)) {
        parent.to_owned()
    } else {
        parent.join(CACHE)
    }
}

fn preference(app: &Path) -> Result<Option<PathBuf>> {
    if !directory(app, false)? {
        return Ok(None);
    }
    let path = app.join(SETTING);
    let Some(meta) = metadata(&path)? else { return Ok(None) };
    ensure!(meta.is_file(), "Invalid artwork cache setting.");
    Ok(Some(path))
}

fn selected(app: &Path) -> Result<PathBuf> {
    let dir = if let Some(file) = preference(app)? {
        let input = File::open(file)?;
        ensure!(input.metadata()?.len() <= MAX_SETTING, "Artwork cache setting is too large.");
        let path: PathBuf = serde_json::from_reader(input.take(MAX_SETTING))
            .context("Cannot read the artwork cache location. Choose a folder or restore the default.")?;
        // A malformed setting must never direct eviction into an arbitrary folder.
        ensure!(cache_path(&path) == path, "Expected an artwork-cache folder.");
        path
    } else {
        app.join(CACHE)
    };
    directory(&dir, false)?;
    Ok(dir)
}

fn configure(app: &Path, parent: Option<&Path>) -> Result<()> {
    let current = preference(app)?;
    let Some(parent) = parent else {
        directory(&app.join(CACHE), false)?;
        if let Some(file) = current {
            fs::remove_file(file)?;
        }
        return Ok(());
    };
    let dir = cache_path(parent);
    let bytes = serde_json::to_vec(&dir)?;
    ensure!(bytes.len() as u64 <= MAX_SETTING, "Artwork cache path is too long.");
    directory(&dir, true)?;
    // Check writability before replacing a working preference.
    tempfile::NamedTempFile::new_in(&dir)?.close()?;
    directory(app, true)?;
    let mut temp = tempfile::NamedTempFile::new_in(app)?;
    temp.write_all(&bytes)?;
    temp.persist(app.join(SETTING))?;
    Ok(())
}

pub fn default_folder() -> Result<PathBuf> {
    let dir = app()?.join(CACHE);
    directory(&dir, false)?;
    Ok(dir)
}

pub fn folder() -> Result<PathBuf> {
    selected(&app()?)
}

/// Choose a parent or its dedicated artwork-cache folder. None restores the default.
pub fn set_folder(parent: Option<&Path>) -> Result<()> {
    configure(&app()?, parent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choose_reopen_clear_and_reset_only_use_the_selected_cache() -> Result<()> {
        let root = tempfile::tempdir()?;
        let app = root.path().join("app");
        let original = app.join(CACHE);
        let custom = root.path().join("Another drive");
        let dir = custom.join(CACHE);
        let key = format!("studio-art-{}.ctcache", "a".repeat(64));
        assert_eq!(selected(&app)?, original);
        assert!(!app.exists());
        fs::create_dir_all(&original)?;
        fs::write(original.join(&key), b"old")?;
        configure(&app, Some(&custom))?;
        assert_eq!(selected(&app)?, dir);
        assert!(app.join(SETTING).is_file());
        fs::write(dir.join(&key), b"new")?;
        fs::write(custom.join(&key), b"outside")?;
        fs::write(dir.join("session.cctlog"), b"original")?;
        fs::create_dir(dir.join("nested"))?;
        fs::write(dir.join("nested").join(&key), b"nested")?;
        configure(&app, None)?;
        assert_eq!(selected(&app)?, original);
        assert!(!app.join(SETTING).exists());
        assert_eq!(fs::read(dir.join(&key))?, b"new");
        configure(&app, Some(&dir))?;
        assert_eq!(selected(&app)?, dir);
        assert_eq!(super::super::prune(&selected(&app)?, 0)?, 1);
        assert!(!dir.join(&key).exists());
        assert!(original.join(&key).exists());
        assert!(custom.join(&key).exists());
        assert!(dir.join("session.cctlog").exists());
        assert!(dir.join("nested").join(&key).exists());
        Ok(())
    }

    #[test]
    fn invalid_preferences_do_not_redirect_cache_operations() -> Result<()> {
        let root = tempfile::tempdir()?;
        let app = root.path().join("app");
        let good = root.path().join("good");
        configure(&app, Some(&good))?;
        for path in [
            PathBuf::from("relative"),
            PathBuf::from("//server/share"),
            root.path().join("bad/../escape"),
        ] {
            assert!(configure(&app, Some(&path)).is_err());
            assert_eq!(selected(&app)?, good.join(CACHE));
        }
        fs::write(app.join(SETTING), serde_json::to_vec(&good)?)?;
        assert!(selected(&app).is_err());
        fs::write(app.join(SETTING), b"bad json")?;
        assert!(selected(&app).is_err());
        configure(&app, None)?;
        assert_eq!(selected(&app)?, app.join(CACHE));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn redirected_parent_and_preference_are_rejected() -> Result<()> {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir()?;
        let app = root.path().join("app");
        let target = root.path().join("target");
        let link = root.path().join("link");
        fs::create_dir(&target)?;
        symlink(&target, &link)?;
        assert!(configure(&app, Some(&link.join("child"))).is_err());
        assert!(!target.join("child").exists());
        fs::create_dir(&app)?;
        fs::write(app.join(SETTING), serde_json::to_vec(&link.join(CACHE))?)?;
        assert!(selected(&app).is_err());
        fs::remove_file(app.join(SETTING))?;
        symlink(target.join("missing"), app.join(SETTING))?;
        assert!(selected(&app).is_err());
        assert!(configure(&app, Some(&target)).is_err());
        Ok(())
    }
}
