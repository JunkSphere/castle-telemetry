//! Verified playback inputs from the packs beside Studio. Recordings supply hashes only.
use crate::{
    pack_info,
    vanilla::{Edition, Pack},
};
use anyhow::{Result, bail, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

pub(crate) const INDEX_MAGIC: &[u8; 8] = b"CTPLAY01";
pub(crate) const INDEX_LIMIT: usize = 256 * 1024;

// The corrected Troll Mod 5.1.2 pack retains the previous map page. Pin the
// two verified pack indexes, not their mutable filenames or display labels.
const TROLL_PACK: &str = "1efa37a5768debe6553d5b0e461dff27ca067c8cebd9850039b93ebf4caf04ae";
const OLD_TROLL_PACK: &str = "64f8bfd77675a5ff4e75a6863197210f8354e46bcafc175eccdd9c582b86d9df";
pub(crate) const TROLL_MAP: &str = "0d77544021e1b40ff32dd4f4ce65fbb4e61371555ee742cb57a913661be93006";
pub(crate) const OLD_TROLL_MAP: &str = "290175a897210af43f1a3ce02c0d5e2a6c58cf5c7153faf034e496930427c723";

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

pub(crate) fn corrected_troll_pack() -> Edition {
    Edition::Mod(pack_info::digest(TROLL_PACK).unwrap())
}

fn select_troll_map(files: &mut Vec<(&pack_info::Item, MovieIndex)>, recorded: Option<&str>) {
    let updated = corrected_troll_pack();
    let Some((_, index)) = files.iter_mut().find(|(item, _)| item.id == updated) else { return };
    // Only the recorded digest can select the old map. The usual page read
    // still verifies the selected bytes. An unknown edit gets no exception.
    if recorded == Some(OLD_TROLL_MAP) {
        index.movies.insert("map".into(), OLD_TROLL_MAP.into());
    }
    // A pre-update copy in resource_packs/playback must not tie with its
    // replacement when no map was recorded. Keep both files for page reads.
    let old = Edition::Mod(pack_info::digest(OLD_TROLL_PACK).unwrap());
    files.retain(|(item, _)| item.id != old);
}

// Include legacy packs beside Studio when resource_packs does not exist.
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
    scan(crate::mod_pack::folder().ok())
}

// The updater installs every official pack directly in resource_packs.
// Preview installations may also have a copy in resource_packs/playback.
// A renamed pack keeps its role. A custom mod with its own movie index
// remains selectable as a mod, regardless of its filename.
pub(crate) fn supplement_key(item: &pack_info::Item) -> Option<String> {
    if !item.present || !matches!(item.id, Edition::Mod(_)) {
        return None;
    }
    let meta = pack_info::Meta::open(&item.path).ok()??;
    (meta.edition() == Some(item.id) && meta.key.starts_with("playback-")).then_some(meta.key)
}

// Regular packs and their playback companions have different index IDs.
// Only pair them by exact key and version, never a display name or filename.
fn companion(item: &pack_info::Item) -> Option<(String, String)> {
    match item.id {
        Edition::Vanilla0614 => return Some(("playback-vanilla".into(), "3.3".into())),
        Edition::Troll512v0614 => return Some(("playback-troll".into(), "5.1.2".into())),
        Edition::Mod(_) => (),
    }
    let meta = pack_info::Meta::open(&item.path).ok()??;
    if meta.edition() != Some(item.id) || meta.version.is_empty() || meta.key.starts_with("custom-") {
        return None;
    }
    let key = match meta.key.as_str() {
        "troll-mod" => "playback-troll".into(),
        key if key.starts_with("playback-") => key.to_owned(),
        key => format!("playback-{key}"),
    };
    let version = meta.version.strip_prefix(['v', 'V'])
        .filter(|s| s.starts_with(|c: char| c.is_ascii_digit())).unwrap_or(&meta.version);
    Some((key, version.to_owned()))
}

/// Playback-only supplements have no independent mod profile or sound bank.
/// Display them with the installed packs but omit them from mod selection.
pub fn supplements() -> Vec<pack_info::Item> {
    supplement_rows(available())
}

fn supplement_rows(mut files: Vec<pack_info::Item>) -> Vec<pack_info::Item> {
    // Prefer the updater's copy for display. Keep both physical files in
    // Pages so a damaged page can still be read from a verified second copy.
    let mut seen = BTreeSet::new();
    files.retain(|item| supplement_key(item).is_some() && seen.insert(item.id));
    files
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

    #[cfg(test)]
    pub(crate) fn from_folder(folder: PathBuf) -> Self {
        Self::new(scan([folder]))
    }

    // Only the shared base can replace a page in a newly built mod. Never
    // create a dependency on whichever unrelated mods happen to be present.
    pub(crate) fn vanilla_sources() -> Self {
        Self::base_only(available())
    }

    fn base_only(mut files: Vec<pack_info::Item>) -> Self {
        files.retain(|item| supplement_key(item).as_deref() == Some("playback-vanilla"));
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
        self.indexes_for_map(None)
    }

    pub(crate) fn indexes_for_map(&mut self, recorded: Option<&str>) -> Vec<(String, bool, MovieIndex)> {
        self.indexed_files(recorded).into_iter().map(|(item, index)| {
            let vanilla = item.id == Edition::Vanilla0614
                || supplement_key(item).as_deref() == Some("playback-vanilla");
            (item.label.clone(), vanilla, index)
        }).collect()
    }

    fn indexed_files(&mut self, recorded: Option<&str>) -> Vec<(&pack_info::Item, MovieIndex)> {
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
            seen.insert(item.id);
            indexes.push((item, index));
        }
        select_troll_map(&mut indexes, recorded);
        indexes
    }

    /// User-built packs contain their own movie index. Official releases
    /// may ship a separate playback index with only their overrides.
    pub(crate) fn selected_movies(&mut self, id: Edition) -> Option<BTreeMap<String, String>> {
        let key = companion(self.files.iter().find(|f| f.id == id)?);
        let files = self.indexed_files(None);
        let matching = |id, key: Option<(String, String)>| {
            let mut found = None;
            for (item, index) in &files {
                if item.id != id && !(key.is_some() && supplement_key(item).is_some() && companion(item) == key) {
                    continue;
                }
                if found.is_some_and(|other| other != &index.movies) { return None; }
                found = Some(&index.movies);
            }
            found
        };
        // Never substitute a base-only dictionary for a missing mod.
        let selected = matching(id, key)?;
        let mut movies = if id == Edition::Vanilla0614 { BTreeMap::new() } else {
            matching(Edition::Vanilla0614, Some(("playback-vanilla".into(), "3.3".into())))
                .cloned().unwrap_or_default()
        };
        movies.extend(selected.clone());
        Some(movies)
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
    use std::{fs, path::Path};
    use sha2::{Digest, Sha256};

    #[test]
    fn troll_map_is_selected_by_verified_index_and_exact_recording_only() {
        let item = |index| pack_info::Item {
            id: Edition::Mod(pack_info::digest(index).unwrap()),
            path: PathBuf::new(), label: "Troll Mod playback 5.1.2".into(), present: true,
        };
        let movies = |map: &str| MovieIndex {
            movies: BTreeMap::from([("map".into(), map.into()), ("main".into(), "ab".repeat(32))]),
            ..Default::default()
        };
        let old = item(OLD_TROLL_PACK);
        let corrected = item(TROLL_PACK);
        let unrelated = item(&"fe".repeat(32));
        for (recorded, selected) in [
            (None, TROLL_MAP), (Some(TROLL_MAP), TROLL_MAP),
            (Some(OLD_TROLL_MAP), OLD_TROLL_MAP), (Some("unknown"), TROLL_MAP),
        ] {
            let mut files = vec![
                (&old, movies(OLD_TROLL_MAP)), (&corrected, movies(TROLL_MAP)),
                (&unrelated, movies(TROLL_MAP)),
            ];
            select_troll_map(&mut files, recorded);
            assert_eq!(files.len(), 2);
            assert_eq!(files[0].0.id, corrected.id);
            assert_eq!(files[0].1.movies, movies(selected).movies);
            assert_eq!(files[1].1.movies, movies(TROLL_MAP).movies);
        }
        let mut files = vec![(&old, movies(OLD_TROLL_MAP))];
        select_troll_map(&mut files, Some(TROLL_MAP));
        assert_eq!(files[0].1.movies["map"], OLD_TROLL_MAP);
    }

    #[test]
    #[ignore = "Set CT_PACK_DIR to the folder containing the corrected Troll playback pack"]
    fn troll_playback_pack_verifies_both_map_pages() -> Result<()> {
        let folder = PathBuf::from(std::env::var_os("CT_PACK_DIR").unwrap());
        let mut pages = Pages::from_folder(folder);
        let id = corrected_troll_pack();
        for map in [TROLL_MAP, OLD_TROLL_MAP, TROLL_MAP] {
            let files = pages.indexed_files(Some(map));
            let (_, index) = files.iter().find(|(item, _)| item.id == id).unwrap();
            assert_eq!(index.movies["map"], map);
            let (_, bytes) = pages.find(map, 32 * 1024 * 1024)?;
            assert_eq!(hex(&Sha256::digest(bytes)), map);
        }
        Ok(())
    }

    #[test]
    fn captured_script_paks_manual_choice_uses_only_its_version_and_inherited_movies() -> Result<()> {
        let root = tempfile::tempdir()?;
        let write = |key: &str, version: &str, entries: &[(&str, u8)]| -> Result<Edition> {
            let page = if entries.is_empty() { b"CTREF001{}".to_vec() } else {
                MovieIndex {
                    movies: entries.iter().map(|&(k, id)| (k.into(), hex(&[id; 32]))).collect(),
                    ..Default::default()
                }.page()?
            };
            let mut bytes = b"CCTVAN01".to_vec();
            bytes.extend(1u32.to_le_bytes());
            bytes.extend(Sha256::digest(&page));
            bytes.extend((page.len() as u32).to_le_bytes());
            let id = Sha256::digest(&bytes);
            bytes.extend(page);
            pack_info::Meta {
                key: key.into(), version: version.into(), name: "Same name".into(), index: hex(&id),
            }.write(&mut bytes)?;
            fs::write(root.path().join(format!("{}.cctpack", hex(&id))), bytes)?;
            Ok(Edition::Mod(id.into()))
        };
        let selected = write("example", "v2", &[])?;
        write("playback-vanilla", "3.3", &[("main", 1), ("level1", 2)])?;
        write("playback-example", "1", &[("main", 3)])?;
        let other = write("custom-renamed", "2", &[("main", 4)])?;
        let pages = || Pages::new(scan([root.path().to_owned()]));
        assert!(pages().selected_movies(selected).is_none());
        write("playback-example", "2", &[("main", 5)])?;
        let chosen = pages().selected_movies(selected).unwrap();
        assert_eq!(chosen["main"], hex(&[5; 32]));
        assert_eq!(chosen["level1"], hex(&[2; 32]));
        assert_eq!(pages().selected_movies(other).unwrap()["main"], hex(&[4; 32]));
        write("playback-example", "2", &[("main", 6)])?;
        assert!(pages().selected_movies(selected).is_none());
        Ok(())
    }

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
    fn flat_and_preview_copies_share_a_row_and_a_movie_index() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("resource_packs");
        fs::create_dir_all(root.join("playback"))?;
        let flat = root.join("castle-playback-vanilla-3.3.cctpack");
        let preview = root.join("playback/renamed.cctpack");
        let page = MovieIndex::default().page()?;
        let hash = Sha256::digest(&page);
        let mut file = b"CCTVAN01".to_vec();
        file.extend(1u32.to_le_bytes());
        file.extend_from_slice(&hash);
        file.extend((page.len() as u32).to_le_bytes());
        let index = hex(&Sha256::digest(&file));
        file.extend_from_slice(&page);
        pack_info::Meta {
            key: "playback-vanilla".into(),
            name: "Vanilla playback".into(),
            version: "3.3".into(),
            index,
        }
        .write(&mut file)?;
        fs::write(&flat, &file)?;
        let inventory = || scan([root.clone()]);
        assert_eq!(
            Pages::base_only(inventory()).find(&hex(&hash), INDEX_LIMIT)?.1,
            page
        );
        assert!(crate::mod_pack::discover(&root).is_empty());
        fs::write(&preview, &file)?;
        let rows = supplement_rows(inventory());
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].path, flat);
        assert_eq!(Pages::new(inventory()).indexes().len(), 1);

        // Both paths remain available to the verified reader even if one
        // payload is damaged. Labels and filenames do not prove a match.
        file[48] ^= 1;
        fs::write(&flat, file)?;
        let mut pages = Pages::base_only(inventory());
        assert_eq!(pages.indexes().len(), 1);
        assert_eq!(pages.find(&hex(&hash), INDEX_LIMIT)?.1, page);
        drop(pages);
        fs::remove_file(flat)?;
        assert_eq!(supplement_rows(inventory())[0].path, preview);
        Ok(())
    }

    #[test]
    fn regular_and_playback_packs_combine_without_hiding_a_good_copy() -> Result<()> {
        let root = tempfile::tempdir()?;
        let studio = root.path().join("Studio/resource_packs");
        fs::create_dir_all(studio.join("playback"))?;
        let inventory = || scan([studio.clone(), studio.clone()]);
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
        let id = write(&studio.join("mod.cctpack"), "custom", other)?;
        let mut damaged = fs::read(&shared)?;
        damaged[48] ^= 1;
        fs::write(studio.join("damaged.cctpack"), damaged)?;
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
