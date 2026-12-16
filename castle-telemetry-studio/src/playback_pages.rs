//! Verified playback inputs. The helper lives in the game's plugins folder,
//! while the packs live beside Studio. Recordings supply hashes only.
use crate::{
    pack_info,
    vanilla::{Edition, Pack},
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
};

fn local_path(path: &Path) -> bool {
    #[cfg(windows)]
    if !matches!(
        path.components().next(),
        Some(Component::Prefix(p)) if matches!(
            p.kind(),
            std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)
        )
    ) {
        return false;
    }
    path.is_absolute() && !path.components().any(|part| part == Component::ParentDir)
}

fn hint_file() -> Option<PathBuf> {
    if !cfg!(windows) || cfg!(test) {
        return None;
    }
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    local_path(&root).then(|| root.join("CastleTelemetryStudio/resource-packs.json"))
}

fn remembered(file: &Path) -> Option<PathBuf> {
    if !file.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let bytes = crate::assets::read_limited(file, 128 * 1024).ok()?;
    let folder: PathBuf = serde_json::from_slice(&bytes).ok()?;
    (local_path(&folder) && folder.ends_with("resource_packs")).then_some(folder)
}

fn remember(file: &Path, folder: &Path) -> Result<()> {
    ensure!(
        local_path(folder) && folder.ends_with("resource_packs"),
        "Expected a local resource_packs folder"
    );
    if remembered(file).as_deref() == Some(folder) {
        return Ok(());
    }
    let parent = file.parent().context("Missing Studio settings folder")?;
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer(&mut tmp, folder)?;
    tmp.flush()?;
    tmp.persist(file)?;
    Ok(())
}

/// Called by Studio, never by the helper. A missing hint only disables linking.
pub fn remember_studio_folder() -> Result<()> {
    if let Some(file) = hint_file() {
        remember(&file, &crate::mod_pack::folder()?)?;
    }
    Ok(())
}

// Playback supplements keep existing pack identities and old recordings valid.
fn folders() -> impl Iterator<Item = PathBuf> {
    crate::mod_pack::folder().ok().into_iter()
        .chain(hint_file().as_deref().and_then(remembered))
        .filter(|root| root.is_dir())
}

pub(crate) fn supplemental() -> Vec<pack_info::Item> {
    folders().next().map_or_else(Vec::new, |root| {
        pack_info::scan(&root.join("playback")).into_iter().filter(|item| item.present).collect()
    })
}

pub(crate) struct Pages {
    files: Vec<(Edition, PathBuf)>,
    // A failed index is also cached. A damaged unrelated pack must not block
    // playback when a different installed pack has an identical, valid page.
    opened: BTreeMap<Edition, Option<Pack>>,
}

impl Pages {
    pub(crate) fn installed() -> Self {
        let mut files = folders().next().map_or_else(Vec::new, |root| {
            let mut files = pack_info::scan(&root);
            files.extend(pack_info::scan(&root.join("playback")));
            files
        });
        files.retain(|item| item.present);
        Self::new(files)
    }

    fn new(files: Vec<pack_info::Item>) -> Self {
        Self {
            files: files
                .into_iter()
                .filter(|item| item.present)
                .map(|item| (item.id, item.path))
                .collect(),
            opened: BTreeMap::new(),
        }
    }

    #[cfg(test)]
    pub(crate) fn from_pack(id: Edition, pack: Pack) -> Self {
        Self {
            files: vec![(id, PathBuf::new())],
            opened: BTreeMap::from([(id, Some(pack))]),
        }
    }

    pub(crate) fn find(&mut self, digest: &str, limit: usize) -> Result<(Edition, Vec<u8>)> {
        ensure!(pack_info::digest(digest).is_some(), "Invalid artwork digest");
        if let Some(page) = self.lookup(digest, limit) {
            return Ok(page);
        }
        bail!(
            "Missing or damaged artwork page {}. Install the matching resource packs or open a self-contained copy.",
            &digest[..12]
        )
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    // A missing optional page is normal when comparing a large shape library.
    pub(crate) fn lookup(&mut self, digest: &str, limit: usize) -> Option<(Edition, Vec<u8>)> {
        for (id, path) in &self.files {
            let pack = self
                .opened
                .entry(*id)
                .or_insert_with(|| Pack::open_edition(path, *id).ok());
            if let Some(pack) = pack
                && let Some(len) = pack.size(digest)
                && len <= limit
                && let Ok(page) = pack.read(digest, len)
            {
                return Some((*id, page));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container::hex;
    use sha2::{Digest, Sha256};

    #[test]
    fn only_local_pack_folders_are_remembered() {
        let root = tempfile::tempdir().unwrap();
        let hint = root.path().join("settings/resource-packs.json");
        let packs = root.path().join("Studio édition/resource_packs");
        remember(&hint, &packs).unwrap();
        assert_eq!(remembered(&hint), Some(packs));
        let moved = root.path().join("Moved/resource_packs");
        remember(&hint, &moved).unwrap();
        assert_eq!(remembered(&hint), Some(moved));
        for invalid in [
            PathBuf::from("resource_packs"),
            root.path().join("../resource_packs"),
            root.path().join("plugins"),
        ] {
            assert!(remember(&hint, &invalid).is_err());
            fs::write(&hint, serde_json::to_vec(&invalid).unwrap()).unwrap();
            assert!(remembered(&hint).is_none());
        }
    }

    #[test]
    fn pack_lookup_checks_the_index_page_and_size_before_use() {
        let root = tempfile::tempdir().unwrap();
        let data = b"movie input";
        let id = Sha256::digest(data);
        let mut bytes = b"CCTVAN01".to_vec();
        bytes.extend(1u32.to_le_bytes());
        bytes.extend(id);
        bytes.extend((data.len() as u32).to_le_bytes());
        let edition = Edition::Mod(Sha256::digest(&bytes).into());
        bytes.extend_from_slice(data);
        let make = |name: &str, id, payload: &[u8]| {
            let path = root.path().join(name);
            fs::write(&path, payload).unwrap();
            pack_info::Item { id, label: name.into(), path, present: true }
        };
        let bad_index = make("invalid", Edition::Vanilla0614, &bytes);
        let good = make("valid", edition, &bytes);
        *bytes.last_mut().unwrap() ^= 1;
        let damaged = make("corrupt", edition, &bytes);
        let mut broken = Pages::new(vec![bad_index.clone(), damaged]);
        assert!(broken.find(&hex(&id), data.len()).is_err());
        let mut pages = Pages::new(vec![bad_index, good]);
        assert!(pages.opened.is_empty());
        assert!(pages.find(&hex(&id), data.len() - 1).is_err());
        let (found, page) = pages.find(&hex(&id), data.len()).unwrap();
        assert_eq!(found, edition);
        assert_eq!(page, data);
        assert_eq!(pages.opened.len(), 2);
    }
}
