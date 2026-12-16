//! Verified playback inputs. The helper lives in the game's plugins folder,
//! while the packs live beside Studio. Recordings supply hashes only.
use crate::{
    pack_info,
    vanilla::{Edition, Pack},
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
};

pub(crate) const INDEX_MAGIC: &[u8; 8] = b"CTPLAY01";
pub(crate) const INDEX_LIMIT: usize = 256 * 1024;

/// Names identify movies within an edition, never filesystem paths. The
/// actual page is still verified by digest before any bytes reach playback.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MovieIndex {
    pub movies: BTreeMap<String, String>,
    pub labels: Option<String>,
    pub font: Option<String>,
}

impl MovieIndex {
    pub(crate) fn valid_stem(name: &str) -> bool {
        !name.is_empty()
            && name.len() <= 100
            && name.trim() == name
            && !matches!(name, "." | "..")
            && !name.ends_with(".pak")
            && !name.chars().any(|c| {
                c.is_control() || c.is_uppercase() || r#"\/:"*?<>|"#.contains(c)
            })
    }

    fn valid(&self) -> bool {
        self.movies.len() <= 1024
            && self.movies.keys().all(|name| Self::valid_stem(name))
            && self.movies.values().chain(&self.labels).chain(&self.font).all(|key| {
                key.len() == 64 && key.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
            })
    }

    pub(crate) fn page(&self) -> Result<Vec<u8>> {
        ensure!(self.valid(), "Invalid playback movie index");
        let mut bytes = INDEX_MAGIC.to_vec();
        serde_json::to_writer(&mut bytes, self)?;
        ensure!(bytes.len() <= INDEX_LIMIT, "Playback movie index is too large");
        Ok(bytes)
    }

    fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > INDEX_LIMIT {
            return None;
        }
        let index: Self = serde_json::from_slice(bytes.strip_prefix(INDEX_MAGIC)?).ok()?;
        index.valid().then_some(index)
    }
}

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

// A helper can have an empty or partial local install. Search its own packs
// first, then Studio's. scan() also handles legacy packs beside the EXE when
// the resource_packs directory itself doesn't exist.
fn scan(roots: impl IntoIterator<Item = PathBuf>) -> Vec<pack_info::Item> {
    let mut seen = BTreeSet::new();
    let mut files = Vec::new();
    for root in roots {
        if !seen.insert(root.clone()) {
            continue;
        }
        files.extend(pack_info::scan(&root));
        let extra = root.join("playback");
        if extra.is_dir() {
            // Ignore the legacy fallback paths in the parent: those were
            // already handled by the regular scan above.
            files.extend(pack_info::scan(&extra).into_iter().filter(|item| {
                item.path.parent() == Some(extra.as_path())
            }));
        }
    }
    files.retain(|item| item.present);
    files
}

pub(crate) fn available() -> Vec<pack_info::Item> {
    let local = crate::mod_pack::folder().ok();
    let studio = hint_file().as_deref().and_then(remembered);
    scan(local.into_iter().chain(studio))
}

/// Playback-only supplements have no independent mod profile or sound bank.
/// Display them with the installed packs but omit them from mod selection.
pub fn supplements() -> Vec<pack_info::Item> {
    available().into_iter()
        .filter(|item| item.path.parent().is_some_and(|dir| dir.ends_with("playback")))
        .collect()
}

pub(crate) struct Pages {
    files: Vec<pack_info::Item>,
    // Cache per file, not per edition: a damaged local copy and a verified
    // Studio copy can advertise the same index.
    opened: BTreeMap<usize, Option<Pack>>,
}

impl Pages {
    pub(crate) fn installed() -> Self {
        Self::new(available())
    }

    // Only the shared base can replace a page in a newly built mod. Never
    // create a dependency on whichever unrelated mods happen to be present.
    pub(crate) fn vanilla_sources() -> Self {
        Self::base_only(available())
    }

    fn base_only(mut files: Vec<pack_info::Item>) -> Self {
        files.retain(|item| {
            item.path.parent().is_some_and(|dir| dir.ends_with("playback"))
                && matches!(pack_info::Meta::open(&item.path), Ok(Some(meta)) if meta.key == "playback-vanilla")
        });
        Self::new(files)
    }

    fn new(files: Vec<pack_info::Item>) -> Self {
        Self {
            files,
            opened: BTreeMap::new(),
        }
    }

    #[cfg(test)]
    pub(crate) fn from_pack(id: Edition, pack: Pack) -> Self {
        Self {
            files: vec![pack_info::Item {
                id,
                path: PathBuf::new(),
                label: pack_info::fallback(id),
                present: true,
            }],
            opened: BTreeMap::from([(0, Some(pack))]),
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

    /// A missing or corrupt directory does not invalidate other packs or
    /// prevent previously recorded exact-hash references from resolving.
    pub(crate) fn indexes(&mut self) -> Vec<(String, bool, MovieIndex)> {
        let mut seen = BTreeSet::new();
        let mut indexes = Vec::new();
        for (i, item) in self.files.iter().enumerate() {
            if seen.contains(&item.id) {
                continue;
            }
            let pack = self.opened.entry(i)
                .or_insert_with(|| Pack::open_edition(&item.path, item.id).ok());
            let Some(index) = pack.as_ref()
                .and_then(|pack| pack.first_page(INDEX_MAGIC).ok().flatten())
                .and_then(|bytes| MovieIndex::parse(&bytes))
            else {
                continue;
            };
            let vanilla = item.id == Edition::Vanilla0614
                || matches!(pack_info::Meta::open(&item.path), Ok(Some(meta)) if meta.key == "playback-vanilla");
            seen.insert(item.id);
            indexes.push((item.label.clone(), vanilla, index));
        }
        indexes
    }

    // A missing optional page is normal when comparing a large shape library.
    pub(crate) fn lookup(&mut self, digest: &str, limit: usize) -> Option<(Edition, Vec<u8>)> {
        self.lookup_in(None, digest, limit)
    }

    pub(crate) fn lookup_in(
        &mut self,
        edition: Option<Edition>,
        digest: &str,
        limit: usize,
    ) -> Option<(Edition, Vec<u8>)> {
        for (index, item) in self.files.iter().enumerate() {
            if edition.is_some_and(|required| required != item.id) {
                continue;
            }
            let pack = self
                .opened
                .entry(index)
                .or_insert_with(|| Pack::open_edition(&item.path, item.id).ok());
            if let Some(pack) = pack
                && let Some(len) = pack.size(digest)
                && len <= limit
                && let Ok(page) = pack.read(digest, len)
            {
                return Some((item.id, page));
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
    fn movie_index_rejects_paths_bad_hashes_and_unbounded_directories() {
        let mut index = MovieIndex::default();
        let key = "ab".repeat(32);
        for name in ["", ".", "..", "../map", "x\\map", "c:main", "menu.pak", "MAIN"] {
            index.movies = BTreeMap::from([(name.into(), key.clone())]);
            assert!(index.page().is_err());
        }
        index.movies = BTreeMap::from([("level18".into(), key.clone())]);
        for bad in [key.to_uppercase(), "ff".repeat(31), "xx".repeat(32)] {
            index.font = Some(bad);
            assert!(index.page().is_err());
        }
        index.font = None;
        index.movies = (0..1025).map(|n| (format!("level{n}"), key.clone())).collect();
        assert!(index.page().is_err());
        assert!(MovieIndex::parse(&vec![0; INDEX_LIMIT + 1]).is_none());
    }

    #[test]
    fn index_pages_are_verified_in_supplements_and_custom_packs() -> Result<()> {
        let root = tempfile::tempdir()?;
        let packs = root.path().join("resource_packs");
        fs::create_dir_all(packs.join("playback"))?;
        let mut directory = MovieIndex::default();
        let key = hex(&Sha256::digest(b"movie"));
        directory.movies.insert("map".into(), key.clone());
        let page = directory.page()?;
        assert_eq!(
            std::str::from_utf8(&page)?,
            format!(r#"CTPLAY01{{"movies":{{"map":"{key}"}},"labels":null,"font":null}}"#)
        );
        for (name, profile) in [("vanilla", false), ("custom", true), ("damaged", true)] {
            let mut rows = vec![page.as_slice(), b"movie".as_slice()];
            if profile {
                rows.insert(0, b"CTREF001{}");
            }
            if name == "damaged" {
                rows.push(b"distinct index");
            }
            let mut file = b"CCTVAN01".to_vec();
            file.extend((rows.len() as u32).to_le_bytes());
            for row in &rows {
                file.extend(Sha256::digest(row));
                file.extend((row.len() as u32).to_le_bytes());
            }
            let index = hex(&Sha256::digest(&file));
            for row in rows {
                let start = file.len();
                file.extend_from_slice(row);
                if name == "damaged" && row.starts_with(INDEX_MAGIC) {
                    // Still valid JSON, but the recorded page digest is wrong.
                    let at = row.windows(3).position(|w| w == b"map").unwrap();
                    file[start + at] = b'n';
                }
            }
            pack_info::Meta {
                key: format!("playback-{name}"),
                name: name.to_owned(),
                version: "1".into(),
                index,
            }.write(&mut file)?;
            let dir = if profile { packs.clone() } else { packs.join("playback") };
            fs::write(dir.join(format!("{name}.cctpack")), file)?;
        }
        let files = scan([packs]);
        assert_eq!(files.len(), 3);
        let custom = files.iter().find(|item| item.label == "custom 1").unwrap();
        let pack = Pack::open_edition(&custom.path, custom.id)?;
        assert_eq!(pack.first_page(b"CTREF001")?.unwrap(), b"CTREF001{}");
        let mut pages = Pages::new(files);
        let indexes = pages.indexes();
        assert_eq!(indexes.len(), 2);
        for (name, vanilla, index) in indexes {
            assert_eq!(name, if vanilla { "vanilla 1" } else { "custom 1" });
            assert_eq!(index.movies["map"], key);
        }
        assert_eq!(pages.find(&key, 16)?.1, b"movie");
        Ok(())
    }

    #[test]
    fn helper_and_studio_packs_combine_without_hiding_a_good_copy() -> Result<()> {
        let root = tempfile::tempdir()?;
        let helper = root.path().join("plugins/resource_packs");
        let studio = root.path().join("Studio/resource_packs");
        let hint = root.path().join("settings/resource-packs.json");
        fs::create_dir_all(&helper)?;
        fs::create_dir_all(studio.join("playback"))?;
        remember(&hint, &studio)?;
        let inventory = || scan([helper.clone(), remembered(&hint).unwrap(), studio.clone()]);
        let write = |path: &Path, name: &str, page: &[u8]| -> Result<Edition> {
            let mut bytes = b"CCTVAN01".to_vec();
            bytes.extend(1u32.to_le_bytes());
            bytes.extend(Sha256::digest(page));
            bytes.extend((page.len() as u32).to_le_bytes());
            let index = Sha256::digest(&bytes);
            bytes.extend_from_slice(page);
            pack_info::Meta {
                key: format!("playback-{name}"),
                name: name.to_string(),
                version: String::new(),
                index: hex(&index),
            }
            .write(&mut bytes)?;
            fs::write(path, bytes)?;
            Ok(Edition::Mod(index.into()))
        };
        let page = b"verified base labels";
        let hash = hex(&Sha256::digest(page));
        let shared = studio.join("playback/base.cctpack");
        let edition = write(&shared, "vanilla", page)?;
        assert_eq!(inventory().len(), 1);
        assert_eq!(Pages::new(inventory()).find(&hash, 100)?.1, page);

        let other = b"mod-specific movie";
        let other_hash = hex(&Sha256::digest(other));
        let id = write(&helper.join("mod.cctpack"), "custom", other)?;
        let mut damaged = fs::read(&shared)?;
        damaged[48] ^= 1;
        fs::write(helper.join("damaged.cctpack"), damaged)?;
        let mut pages = Pages::new(inventory());
        assert_eq!(pages.find(&other_hash, 100)?.0, id);
        assert!(pages.lookup_in(Some(id), &hash, 100).is_none());
        assert_eq!(pages.lookup_in(Some(edition), &hash, 100).unwrap().1, page);
        let mut base = Pages::base_only(inventory());
        assert!(base.find(&other_hash, 100).is_err());
        assert_eq!(base.find(&hash, 100)?.1, page);

        // Older installations put Vanilla beside the executable.
        let legacy = root.path().join(Edition::Vanilla0614.name());
        fs::write(&legacy, b"old")?;
        let old = scan([root.path().join("resource_packs")]);
        assert_eq!(old.len(), 1);
        assert_eq!(old[0].path, legacy);
        Ok(())
    }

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
