// A mod pack carries only differences from the base. Neither the recording
// nor an embedded label is allowed to supply a directory to search.
use crate::{
    artwork,
    container::hex,
    vanilla::{Edition, Pack},
};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
pub fn folder() -> Result<PathBuf> {
    Ok(std::env::current_exe()?
        .parent()
        .context("No Studio directory")?
        .join("resource_packs"))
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
pub(crate) fn discover(dir: &Path) -> BTreeMap<Edition, PathBuf> {
    crate::pack_info::scan(dir)
        .into_iter()
        .filter(|r| matches!(r.id, Edition::Mod(_)))
        .map(|r| (r.id, r.path))
        .collect()
}
pub fn available() -> Vec<(Edition, String)> {
    crate::pack_info::installed()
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
) -> Result<bool> {
    let id: [u8; 32] = Sha256::digest(bytes).into();
    if let Some(old) = pages.get(&id) {
        same(old, bytes)?;
        return Ok(false);
    }
    let key = hex(&id);
    if let Some(size) = base.size(&key) {
        same(&base.read(&key, size)?, bytes)?;
        return Ok(false);
    }
    if let Some(sources) = sources
        && let Some((_, page)) = sources.lookup(&key, bytes.len())
    {
        same(&page, bytes)?;
        return Ok(false);
    }
    pages.insert(id, bytes.to_vec());
    Ok(true)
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
    let mut insert = |bytes: &[u8], count: &mut usize, source: bool| -> Result<()> {
        if add(&mut pages, &base, source.then_some(&mut shared), bytes)? {
            *count += 1;
        } else {
            identical += 1;
        }
        Ok(())
    };
    if let Some(font) = artwork::ScreenFont::load(dir) {
        insert(&serde_json::to_vec(&font)?, &mut sources, true)?;
    }
    // Only the parsed labels from a verified game build, never the executable.
    if let Some(strings) = artwork::locale::english(dir)
        && !strings.is_empty()
    {
        insert(&serde_json::to_vec(&strings)?, &mut sources, true)?;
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
            insert(&b, &mut sources, true)?;
            for bytes in shapes {
                insert(&bytes, &mut shape_count, false)?;
            }
        }
    }
    ensure!(
        !pages.is_empty() || profile.has_sources(),
        "No new supported assets found. {identical} were identical and {skipped} files were unsupported."
    );
    let mut index = b"CCTVAN01".to_vec();
    let profile_bytes = profile.page()?;
    let profile_id: [u8; 32] = Sha256::digest(&profile_bytes).into();
    ensure!(!pages.contains_key(&profile_id), "Resource ID conflict");
    index.extend_from_slice(&u32::try_from(pages.len() + 1)?.to_le_bytes());
    index.extend_from_slice(&profile_id);
    index.extend_from_slice(&u32::try_from(profile_bytes.len())?.to_le_bytes());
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
    tmp.write_all(&profile_bytes)?;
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
        same(
            &check.read(&hex(&profile_id), profile_bytes.len())?,
            &profile_bytes,
        )?;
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
    #[test]
    fn reject_inequality_even_when_lookup_matches() {
        assert!(same(b"first", b"other").is_err());
        assert!(same(b"same", b"same").is_ok());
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
