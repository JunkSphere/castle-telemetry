//! One per-user opt-in. The DLL checks only the marker's presence. The
//! separate cache helper uses its value solely to locate installed packs.
use super::{check_directory, entry, read, save};
use crate::container::Container;
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Component, Path, PathBuf},
};

fn marker() -> Result<PathBuf> {
    Ok(crate::update::game_check_path()
        .context("Cannot locate your Windows settings folder")?
        .with_file_name("cache-art-on-exit.json"))
}

fn enabled(file: &Path) -> Result<bool> {
    let parent = file.parent().context("Missing settings folder")?;
    if parent.try_exists()? {
        check_directory(parent)?;
    }
    match file.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
        Ok(meta) => {
            ensure!(meta.is_file(), "Unexpected cache setting file");
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                ensure!(meta.file_attributes() & 0x400 == 0, "Redirected cache setting");
            }
            Ok(true)
        }
    }
}

fn check_source(dir: &Path) -> Result<()> {
    ensure!(dir.is_absolute() && !dir.components().any(|c| c == Component::ParentDir),
        "Expected the absolute path to a Studio installation");
    #[cfg(windows)]
    ensure!(matches!(dir.components().next(), Some(Component::Prefix(p))
        if matches!(p.kind(), std::path::Prefix::Disk(_))), "Studio must be on a local drive");
    check_directory(dir)?;
    check_directory(&crate::mod_pack::pack_directory_for(dir))
        .context("Cannot access the resource pack folder selected for Studio")
}

fn configure(file: &Path, studio: Option<&Path>) -> Result<()> {
    let active = enabled(file)?;
    let Some(dir) = studio else {
        if active { fs::remove_file(file)?; }
        return Ok(());
    };
    check_source(dir)?;
    let parent = file.parent().context("Missing settings directory")?;
    fs::create_dir_all(parent)?;
    check_directory(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer(&mut tmp, dir)?;
    tmp.persist(file)?;
    Ok(())
}

fn source(file: &Path) -> Result<PathBuf> {
    ensure!(enabled(file)?, "Artwork caching on exit is disabled");
    let dir: PathBuf = serde_json::from_reader(File::open(file)?.take(65536))?;
    check_source(&dir)?;
    Ok(dir)
}

pub fn on_exit_enabled() -> Result<bool> {
    enabled(&marker()?)
}

pub fn set_on_exit(on: bool) -> Result<()> {
    let file = marker()?;
    if on {
        configure(&file, Some(&crate::mod_pack::studio_dir()?))
    } else {
        configure(&file, None)
    }
}

/// One finished recording per helper process. The regular Studio cache key
/// incorporates the same version, pack inventory and recording digest.
pub fn after_exit(original: &Path) -> Result<()> {
    #[cfg(windows)]
    let load = crate::container::LoadControl::with_stop_event(crate::update::automatic_helper_stop()?);
    #[cfg(not(windows))]
    let load = crate::container::LoadControl::default();
    let file = marker()?;
    let dir = source(&file)?;
    crate::mod_pack::use_helper_installation(dir.clone())?;
    // Never follow a recording's references to additional files or game data.
    let mut c = Container::from_source_with_load(Box::new(File::open(original)?), load)?;
    ensure!(c.clean && c.lengths[0] > 0 && c.lengths[2] == 0, "Expected a complete gameplay recording");
    let (path, key) = entry(&mut c, original).context("Artwork cache unavailable")?;
    if read(&path, &key).is_ok() { return Ok(()); }
    c.load.check()?;
    let (catalog, report) = crate::artwork::from_packs(&mut c, |_| {})?;
    c.load.check()?;
    ensure!(source(&file)? == dir, "Cache preference changed while preparing artwork");
    save(&path, &key, &catalog, &report, &c.load)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opt_in_is_separate_from_game_checks_and_remembers_the_pack_installation() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path().join("Studio with spaces");
        let file = tmp.path().join("local/cache-art-on-exit.json");
        configure(&file, None)?;
        assert!(!file.exists());
        assert!(source(&file).is_err());
        assert!(configure(&file, Some(&dir)).is_err());
        fs::create_dir_all(dir.join("resource_packs"))?;
        configure(&file, Some(&dir))?;
        assert_eq!(source(&file)?, dir);
        let update = file.with_file_name("game-update-check.enabled");
        fs::write(&update, b"")?;
        fs::remove_dir(dir.join("resource_packs"))?;
        assert!(source(&file).is_err());
        configure(&file, None)?;
        assert!(!enabled(&file)? && update.is_file());
        fs::write(&file, br#""../relative""#)?;
        assert!(source(&file).is_err());
        Ok(())
    }
}
