// A mod pack carries only differences from the base. Neither the recording
// nor an embedded label is allowed to supply a directory to search.
use crate::{
    artwork,
    container::hex,
    pack_info,
    playback_pages::{MovieIndex, supplement_key},
    vanilla::{Edition, Pack},
};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};
// The game-exit helper and its worker threads must see Studio's installation.
static HELPER_INSTALLATION: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

pub(crate) fn use_helper_installation(dir: PathBuf) -> Result<()> {
    HELPER_INSTALLATION.set(dir).map_err(|_| anyhow::anyhow!("Pack location already set"))
}

pub(crate) fn studio_dir() -> Result<PathBuf> {
    if let Some(dir) = HELPER_INSTALLATION.get() {
        return Ok(dir.clone());
    }
    Ok(std::env::current_exe()?.parent().context("No Studio directory")?.to_owned())
}

fn custom_folder(dir: &Path, prefs: &Path) -> Option<PathBuf> {
    use std::io::Read;
    #[derive(serde::Deserialize)]
    struct Installation { studio: PathBuf, packs: Option<PathBuf> }
    let file = fs::File::open(prefs).ok()?;
    let installed: Installation = serde_json::from_reader(file.take(65536)).ok()?;
    let path = installed.packs?;
    if installed.studio != dir || path.file_name().is_none() || !path.is_absolute()
        || path.components().any(|c| c == std::path::Component::ParentDir) {
        return None;
    }
    #[cfg(windows)]
    if !matches!(path.components().next(), Some(std::path::Component::Prefix(p))
        if matches!(p.kind(), std::path::Prefix::Disk(_))) { return None; }
    Some(path)
}

#[cfg(not(windows))]
fn bundle_contents(dir: &Path) -> Option<&Path> {
    let contents = dir.parent()?;
    (dir.ends_with("Contents/MacOS") && contents.parent()?.extension()? == "app")
        .then_some(contents)
}

#[cfg(not(windows))]
fn native_pack_directory(
    dir: &Path, explicit: Option<PathBuf>, user: Option<PathBuf>, macos: bool,
) -> PathBuf {
    // An explicit destination can be new. Never resolve it against the launch
    // directory, which may be the directory of a recording opened in Studio.
    if let Some(path) = explicit.filter(|p| p.is_absolute() && p.file_name().is_some()
        && !p.components().any(|c| c == std::path::Component::ParentDir))
    {
        return path;
    }
    if let Some(path) = &user && path.is_dir() {
        return path.clone();
    }
    if macos && let Some(contents) = bundle_contents(dir) {
        let bundled = contents.join("Resources/resource_packs");
        if bundled.is_dir() { return bundled; }
    }
    let adjacent = dir.join("resource_packs");
    // Keep the old per-file fallback beside a portable executable, even if
    // its resource_packs subdirectory has not yet been created.
    if adjacent.is_dir() || [Edition::Vanilla0614, Edition::Troll512v0614]
        .iter().any(|id| dir.join(id.name()).is_file())
    {
        return adjacent;
    }
    user.unwrap_or(adjacent)
}

pub(crate) fn pack_directory_for(dir: &Path) -> PathBuf {
    // Read once per process. A portable copy in another directory must keep
    // using its own packs, including when opened after an installed copy.
    static FOLDERS: std::sync::OnceLock<(PathBuf, PathBuf)> = std::sync::OnceLock::new();
    if cfg!(windows) && !cfg!(test) {
        let (studio, packs) = FOLDERS.get_or_init(|| {
            let folder = std::env::var_os("LOCALAPPDATA")
                .map(|base| PathBuf::from(base).join("CastleTelemetryStudio/installation.json"))
                .and_then(|file| custom_folder(dir, &file))
                .unwrap_or_else(|| dir.join("resource_packs"));
            (dir.to_owned(), folder)
        });
        if studio == dir { return packs.clone(); }
    }
    #[cfg(not(windows))]
    if !cfg!(test) && HELPER_INSTALLATION.get().is_none() {
        let user = directories::ProjectDirs::from("org", "CastleCrashersCommunity", "CastleTelemetryStudio")
            .map(|p| p.data_dir().join("resource_packs"));
        return native_pack_directory(
            dir, std::env::var_os("CT_PACK_DIR").map(PathBuf::from), user, cfg!(target_os = "macos"),
        );
    }
    dir.join("resource_packs")
}

pub fn folder() -> Result<PathBuf> {
    Ok(pack_directory_for(&studio_dir()?))
}

#[test]
fn setup_pack_choice_is_isolated_to_the_installed_copy() {
    let tmp = tempfile::tempdir().unwrap();
    let install = tmp.path().join("Studio");
    let packs = tmp.path().join("Shared packs");
    let file = tmp.path().join("installation.json");
    for choice in [packs.clone(), PathBuf::from("relative"), packs.join("../other")] {
        let json = serde_json::json!({"studio":install, "packs":choice});
        fs::write(&file, json.to_string()).unwrap();
        assert_eq!(custom_folder(&install, &file), (choice == packs).then(|| packs.clone()));
        assert_eq!(custom_folder(tmp.path(), &file), None);
    }
}
// The two distributed add-ons have readable names. Pin each to its full
// index digest. Locally built packs carry the digest in the filename.
const PUBLISHED: [(&str, &str, &str); 2] = [
    (
        "castle-crusades-2.1.cctpack",
        "Crusades 2.1",
        "c7c49454f6f3de5a62945a97b0495da95ffa9907a378b70a267f89a9b2bd9867",
    ),
    (
        "castle-bossr-2.0.cctpack",
        "BossR 2.0",
        "13f1e1f526ba8ad16435cc1f1160605600aaded45969582cb46173a027b97690",
    ),
];
fn published(file: &str) -> Option<(&'static str, &'static str)> {
    PUBLISHED.iter().find(|p| p.0 == file).map(|p| (p.1, p.2))
}
// Only used for pre-metadata files. All new display names come from the file.
pub(crate) fn legacy_identity(path: &Path) -> Option<(Edition, String)> {
    let file = path.file_name()?.to_str()?;
    let (label, h) = if let Some(pair) = published(file) {
        pair
    } else {
        file.strip_prefix("castle-mod-")?
            .strip_suffix(".cctpack")?
            .rsplit_once("--")?
    };
    Some((Edition::Mod(crate::pack_info::digest(h)?), label.into()))
}
/// The mod selector, audio and compact-copy targets all use regular packs.
/// Playback supplements are listed independently, including flat installs.
pub fn regular_packs() -> Vec<pack_info::Item> {
    folder().map_or_else(|_| Vec::new(), |dir| regular_in(&dir))
}
fn regular_in(dir: &Path) -> Vec<pack_info::Item> {
    let mut items = pack_info::scan(dir);
    items.retain(|item| supplement_key(item).is_none());
    items
}
pub(crate) fn discover(dir: &Path) -> BTreeMap<Edition, PathBuf> {
    regular_in(dir)
        .into_iter()
        .filter(|r| matches!(r.id, Edition::Mod(_)))
        .map(|r| (r.id, r.path))
        .collect()
}
pub fn available() -> Vec<(Edition, String)> {
    regular_packs()
        .into_iter()
        .filter(|r| matches!(r.id, Edition::Mod(_)))
        .map(|r| (r.id, r.label))
        .collect()
}
fn same(actual: &[u8], candidate: &[u8]) -> Result<()> {
    ensure!(
        actual == candidate,
        "Digest collision. Resources contain different bytes and cannot be shared."
    );
    Ok(())
}
fn add(
    pages: &mut BTreeMap<[u8; 32], Vec<u8>>,
    base: &Pack,
    sources: Option<&mut crate::playback_pages::Pages>,
    bytes: &[u8],
) -> Result<(bool, String)> {
    let id: [u8; 32] = Sha256::digest(bytes).into();
    let key = hex(&id);
    if let Some(old) = pages.get(&id) {
        same(old, bytes)?;
        return Ok((false, key));
    }
    if let Some(size) = base.size(&key) {
        same(&base.read(&key, size)?, bytes)?;
        return Ok((false, key));
    }
    if let Some(sources) = sources
        && let Some((_, page)) = sources.lookup(&key, bytes.len())
    {
        same(&page, bytes)?;
        return Ok((false, key));
    }
    pages.insert(id, bytes.to_vec());
    Ok((true, key))
}

fn note_movie(index: &mut MovieIndex, ambiguous: &mut BTreeSet<String>, stem: &str, hash: String) {
    let name = stem.to_ascii_lowercase();
    if !MovieIndex::valid_stem(&name) || ambiguous.contains(&name) {
        return;
    }
    if let Some(previous) = index.movies.get(&name)
        && previous != &hash
    {
        index.movies.remove(&name);
        ambiguous.insert(name);
    } else {
        index.movies.insert(name, hash);
    }
}

fn scan(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for e in fs::read_dir(dir)? {
        let entry = e?;
        let ty = entry.file_type()?;
        if ty.is_dir() {
            scan(&entry.path(), out)?
        } else if ty.is_file() {
            let p = entry.path();
            if p.extension()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.eq_ignore_ascii_case("xma") || s.eq_ignore_ascii_case("pak"))
                && !p
                    .parent()
                    .and_then(Path::file_name)
                    .is_some_and(|n| n.eq_ignore_ascii_case("bsps"))
            {
                out.push(p);
            }
        }
    }
    Ok(())
}
pub fn build(
    dir: &Path,
    label: &str,
    target: &Path,
    mut progress: impl FnMut(&str),
) -> Result<String> {
    #[cfg(target_os = "macos")]
    if let Some(contents) = bundle_contents(&studio_dir()?) {
        ensure!(!target.starts_with(contents),
            "Keep the signed app intact. Set CT_PACK_DIR to a writable folder containing your packs.");
    }
    let base = Pack::installed(Edition::Vanilla0614)?;
    let mut pages = BTreeMap::new();
    let mut profile = crate::reference::Profile::default();
    let mut files = Vec::new();
    scan(dir, &mut files)?;
    let mut audio = 0;
    let mut skipped = 0;
    let mut reasons = Vec::new();
    let mut identical = 0;
    let mut sources = 0;
    let mut shape_count = 0;
    let mut shared = crate::playback_pages::Pages::vanilla_sources();
    let mut directory = MovieIndex::default();
    let mut ambiguous = BTreeSet::new();
    let mut insert = |bytes: &[u8], count: &mut usize, source: bool| -> Result<String> {
        let (added, hash) = add(&mut pages, &base, source.then_some(&mut shared), bytes)?;
        if added {
            *count += 1;
        } else {
            identical += 1;
        }
        Ok(hash)
    };
    if let Some(font) = artwork::ScreenFont::load(dir) {
        directory.font = Some(insert(&serde_json::to_vec(&font)?, &mut sources, true)?);
    }
    // Only the parsed labels from a verified game build, never the executable.
    if let Some(strings) = artwork::locale::english(dir)
        && !strings.is_empty()
    {
        directory.labels = Some(insert(&serde_json::to_vec(&strings)?, &mut sources, true)?);
    }
    files.sort();
    for (i, path) in files.iter().enumerate() {
        if i % 5 == 0 {
            progress(&format!(
                "Comparing mod resources  {} / {}",
                i + 1,
                files.len()
            ))
        }
        let audio_file = path.extension().unwrap().eq_ignore_ascii_case("xma");
        if !audio_file && path.metadata()?.len() > 32 * 1024 * 1024 {
            reasons.push(format!("{} (movie exceeds 32 MiB)", path.display()));
            skipped += 1;
            continue;
        }
        let b = fs::read(path)?;
        if audio_file {
            if crate::audio::Clip::parse(&b).is_err() {
                reasons.push(format!("{} (unsupported audio)", path.display()));
                skipped += 1;
                continue;
            }
            insert(&b, &mut audio, false)?;
        } else {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                profile.add(stem, &b);
            }
            let shapes = match artwork::mod_shapes(&b) {
                Ok(v) => v,
                Err(error) => {
                    skipped += 1;
                    reasons.push(format!("{} ({error})", path.display()));
                    continue;
                }
            };
            // Keep the exact input only after the bounded movie decoder accepted
            // it. The capture fingerprint can then recover timelines, scripts
            // and character poses which individual shape pages cannot supply.
            let digest = insert(&b, &mut sources, true)?;
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                note_movie(&mut directory, &mut ambiguous, stem, digest);
            }
            for bytes in shapes {
                insert(&bytes, &mut shape_count, false)?;
            }
        }
    }
    ensure!(
        !pages.is_empty() || profile.has_sources(),
        "No new supported assets found. {identical} were identical and {skipped} files were unsupported."
    );
    // Inherit identical names from Vanilla, but retain aliases that refer to
    // shared bytes under a different movie name.
    for (_, _, vanilla) in shared.indexes() {
        directory.movies.retain(|name, hash| vanilla.movies.get(name) != Some(&*hash));
        if directory.labels == vanilla.labels {
            directory.labels = None;
        }
        if directory.font == vanilla.font {
            directory.font = None;
        }
    }
    let mut headers = vec![profile.page()?];
    if !directory.movies.is_empty() || directory.labels.is_some() || directory.font.is_some() {
        headers.push(directory.page()?);
    }
    let mut index = b"CCTVAN01".to_vec();
    index.extend_from_slice(&u32::try_from(pages.len() + headers.len())?.to_le_bytes());
    for bytes in &headers {
        let id: [u8; 32] = Sha256::digest(bytes).into();
        ensure!(!pages.contains_key(&id), "Resource ID conflict");
        index.extend_from_slice(&id);
        index.extend_from_slice(&u32::try_from(bytes.len())?.to_le_bytes());
    }
    for (id, bytes) in &pages {
        index.extend_from_slice(id);
        index.extend_from_slice(&u32::try_from(bytes.len())?.to_le_bytes());
    }
    let digest = hex(&Sha256::digest(&index));
    let original = label.trim().to_owned();
    let label: String = original
        .chars()
        .map(|ch| {
            if ch.is_alphanumeric() || matches!(ch, '_' | '-' | '.') {
                ch
            } else {
                '-'
            }
        })
        .collect();
    ensure!(!label.is_empty(), "Choose a name for the mod.");
    fs::create_dir_all(target)?;
    let path = target.join(format!("castle-mod-{label}--{digest}.cctpack"));
    ensure!(
        !path.exists(),
        "A pack with this content already exists at {}",
        path.display()
    );
    let mut tmp = tempfile::NamedTempFile::new_in(target)?;
    tmp.write_all(&index)?;
    for bytes in &headers {
        tmp.write_all(bytes)?;
    }
    for raw in pages.values() {
        tmp.write_all(raw)?;
    }
    let (name, version) = original
        .rsplit_once(' ')
        .filter(|(_, v)| {
            v.trim_start_matches(['v', 'V'])
                .starts_with(|c: char| c.is_ascii_digit())
        })
        .unwrap_or((&original, ""));
    crate::pack_info::Meta {
        key: format!("custom-{}", &digest[..32]),
        name: name.trim().to_owned(),
        version: version.to_owned(),
        index: digest.clone(),
    }
    .write(&mut tmp)?;
    tmp.flush()?;
    {
        let check = Pack::open(tmp.path(), &digest)?;
        for bytes in &headers {
            same(&check.read(&hex(&Sha256::digest(bytes)), bytes.len())?, bytes)?;
        }
        for (id, raw) in &pages {
            same(&check.read(&hex(id), raw.len())?, raw)?;
        }
    }
    tmp.persist_noclobber(&path)?;
    let note = if reasons.is_empty() {
        String::new()
    } else {
        let details = reasons.join("\n");
        progress(&details);
        format!(" Skipped files include {}", reasons[0])
    };
    Ok(format!(
        "Saved {shape_count} shapes, {sources} artwork sources and {audio} audio files. Skipped {identical} duplicates and {skipped} unsupported files. {}{note}",
        path.display()
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(not(windows))]
    #[test]
    fn native_pack_locations_and_first_run_fallbacks() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let contents = tmp.path().join("Studio.app/Contents");
        let exe = contents.join("MacOS");
        let adjacent = exe.join("resource_packs");
        let bundled = contents.join("Resources/resource_packs");
        let user = tmp.path().join("User data/resource_packs");
        let resolve = |explicit| native_pack_directory(&exe, explicit, Some(user.clone()), true);
        fs::create_dir_all(&exe)?;
        assert_eq!(native_pack_directory(&exe, None, None, true), adjacent);
        assert_eq!(resolve(None), user);
        assert!(!user.exists());
        fs::write(exe.join(Edition::Vanilla0614.name()), b"old")?;
        assert_eq!(resolve(None), adjacent);
        fs::create_dir(&adjacent)?;
        fs::create_dir_all(&bundled)?;
        assert_eq!(resolve(None), bundled);
        assert_eq!(native_pack_directory(&exe, None, Some(user.clone()), false), adjacent);
        fs::create_dir_all(&user)?;
        assert_eq!(resolve(None), user);
        let explicit = tmp.path().join("Chosen packs");
        assert_eq!(resolve(Some(explicit.clone())), explicit);
        for invalid in [PathBuf::from("relative"), explicit.join("../other"), PathBuf::from("/")] {
            assert_eq!(resolve(Some(invalid)), user);
        }
        // Tests with a temporary installation must ignore the host's pack settings.
        assert_eq!(pack_directory_for(&exe), adjacent);
        assert!(bundle_contents(Path::new("/tmp/Contents/MacOS")).is_none());
        Ok(())
    }

    #[test]
    fn conflicting_movie_names_are_omitted_even_after_a_repeat() {
        let mut index = MovieIndex::default();
        let mut ambiguous = BTreeSet::new();
        for stem in ["MAP", "map", "level18"] {
            note_movie(&mut index, &mut ambiguous, stem, "aa".repeat(32));
        }
        assert_eq!(index.movies.len(), 2);
        note_movie(&mut index, &mut ambiguous, "Level18", "bb".repeat(32));
        note_movie(&mut index, &mut ambiguous, "level18", "aa".repeat(32));
        assert_eq!(index.movies, BTreeMap::from([("map".into(), "aa".repeat(32))]));
    }

    #[test]
    fn reject_inequality_even_when_lookup_matches() {
        assert!(same(b"first", b"other").is_err());
        assert!(same(b"same", b"same").is_ok());
    }
    #[test]
    fn mod_selection_uses_metadata_even_for_renamed_playback_packs() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        for (filename, key, id) in [
            ("castle-playback-mod-1.cctpack", "custom-abc", 1u8),
            ("renamed.cctpack", "playback-mod", 2),
            ("castle-playback-vanilla-3.3.cctpack", "playback-vanilla", 3),
        ] {
            pack_info::Meta {
                key: key.into(),
                name: "Example".into(),
                version: "1".into(),
                index: hex(&[id; 32]),
            }
            .write(fs::File::create(dir.join(filename))?)?;
        }
        let actual = discover(dir);
        assert_eq!(actual.len(), 1);
        assert_eq!(
            actual[&Edition::Mod([1; 32])],
            dir.join("castle-playback-mod-1.cctpack")
        );
        let regular = regular_in(dir);
        assert_eq!(regular.iter().filter(|item| item.present).count(), 1);
        assert!(regular.iter().any(|item| item.id == Edition::Vanilla0614));
        Ok(())
    }
    #[test]
    fn published_names_pin_the_index_and_prefer_the_short_path() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        for (name, _, index) in PUBLISHED {
            let file = root.join(name);
            fs::write(&file, b"not a valid pack").unwrap();
            fs::write(root.join(format!("castle-mod-test--{index}.cctpack")), b"x").unwrap();
            let found = discover(root);
            assert!(
                found
                    .iter()
                    .any(|(id, p)| matches!(id,Edition::Mod(v) if hex(v)==index) && p == &file)
            );
            assert!(Pack::open(&file, index).is_err());
        }
        assert_eq!(discover(root).len(), 2);
    }
    #[test]
    fn discover_local_mods_by_exact_index() {
        let root = tempfile::tempdir().unwrap();
        let file = root
            .path()
            .join(format!("castle-mod-one--{}.cctpack", "33".repeat(32)));
        fs::write(&file, b"x").unwrap();
        fs::write(root.path().join("castle-mod-two--33.cctpack"), b"bad").unwrap();
        assert_eq!(
            discover(root.path()),
            BTreeMap::from([(Edition::Mod([51; 32]), file)])
        )
    }
}
#[test]
#[ignore = "Set CT_MOD_DATA, CT_MOD_LABEL and CT_PACK_OUT to test local pack creation"]
fn local_mod_pack() {
    let data = std::env::var_os("CT_MOD_DATA").unwrap();
    let target = std::env::var_os("CT_PACK_OUT").unwrap();
    let label = std::env::var("CT_MOD_LABEL").unwrap();
    let saved = build(Path::new(&data), &label, Path::new(&target), |s| {
        println!("{s}")
    })
    .unwrap();
    println!("{saved}");
    assert!(
        discover(Path::new(&target))
            .values()
            .any(|p| saved.contains(p.to_string_lossy().as_ref()))
    );
}
