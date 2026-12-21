//! Local analysis preferences. A choice belongs to the complete set of
//! recorded PAK revisions, independent of the path, preview and open tab.
use crate::gui::{preferences, settings_path};
use anyhow::{Context, Result, ensure};
use castle_telemetry_studio::{
    container::hex, pack_info::digest, reference::Select, session::Info, vanilla::Edition,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::File,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
    sync::Mutex,
};

const MAX_CHOICES: usize = 256;
const MAX_BYTES: u64 = 64 * 1024;
static WRITE: Mutex<()> = Mutex::new(());

fn fingerprint(info: &Info) -> Option<String> {
    let mut sources = BTreeSet::new();
    let mut add = |movie: &str, hash: &str| -> Option<()> {
        // Match the recorder's movie stems. Never truncate a signature or
        // silently use a subset if the source evidence is malformed.
        if movie.is_empty() || movie.len() > 100 || matches!(movie, "." | "..")
            || movie.chars().any(|c| c.is_control() || r#"\/:"*?<>|"#.contains(c))
        {
            return None;
        }
        sources.insert((movie.to_ascii_lowercase(), digest(hash)?));
        (sources.len() <= 2048).then_some(())
    };
    for row in &info.metadata {
        let field = match row["event"].as_str() {
            Some("art_source") => "scene",
            Some("actor_source") => "pak",
            _ => continue,
        };
        // Missing PAKs produce a status record with no fingerprint.
        let Some(hash) = row.get("sha256") else { continue };
        add(row[field].as_str()?, hash.as_str()?)?;
    }
    // Collector qualifies multiple captured revisions with @<PAK SHA>.
    // Keep each digest separately, and deduplicate matching source rows.
    for (key, doc) in &info.recorded_scripts.scripts {
        let movie = key.strip_suffix(&format!("@{}", doc.pak_sha256)).unwrap_or(key);
        add(movie, &doc.pak_sha256)?;
    }
    if sources.is_empty() { return None; }
    let mut hash = Sha256::new();
    hash.update(b"CastleTelemetryStudio/recorded-paks/v1");
    for (movie, pak) in sources {
        hash.update([movie.len() as u8]);
        hash.update(movie.as_bytes());
        hash.update(pak);
    }
    Some(hex(&hash.finalize()))
}

// Compare only to the verified editions in this Log's reference menu.
// A label, installation path or menu position cannot identify a release.
fn edition_key(id: Edition) -> String {
    let mut hash = Sha256::new();
    hash.update(b"CastleTelemetryStudio/analysis-pack/v1");
    match id {
        Edition::Vanilla0614 => hash.update(b"Vanilla0614"),
        Edition::Troll512v0614 => hash.update(b"Troll512v0614"),
        Edition::Mod(index) => hash.update(index),
    }
    hex(&hash.finalize())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    sources: String,
    pack: String,
}

fn load(path: &Path) -> Result<Vec<Entry>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut data = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= MAX_BYTES, "Remembered mod list is too large");
    let entries: Vec<Entry> = serde_json::from_slice(&data).context("Invalid remembered mod list")?;
    let mut seen = BTreeSet::new();
    ensure!(entries.len() <= MAX_CHOICES && entries.iter().all(|entry| {
        digest(&entry.sources).is_some() && digest(&entry.pack).is_some()
            && seen.insert(entry.sources.as_str())
    }), "Invalid or duplicate remembered mod");
    Ok(entries)
}

fn lookup(path: &Path, sources: &str, mut installed: impl Iterator<Item = Edition>) -> Select {
    let Some(entry) = load(path).ok().and_then(|entries| {
        entries.into_iter().find(|entry| entry.sources == sources)
    }) else { return Select::Auto };
    installed.find(|&id| edition_key(id) == entry.pack)
        .map_or(Select::Auto, Select::Installed)
}

fn store(path: &Path, sources: String, choice: Select, mut installed: impl Iterator<Item = Edition>) -> Result<()> {
    let _guard = WRITE.lock().map_err(|_| anyhow::anyhow!("Could not update remembered mods"))?;
    let mut entries = load(path)?;
    let previous = entries.len();
    entries.retain(|entry| entry.sources != sources);
    if let Select::Installed(id) = choice {
        ensure!(installed.any(|pack| pack == id), "This mod is no longer installed");
        if entries.len() == MAX_CHOICES { entries.remove(0); }
        entries.push(Entry { sources, pack: edition_key(id) });
    } else if entries.len() == previous {
        return Ok(());
    }
    // Same-directory temporary file, sync and atomic replacement. This
    // file never forms part of a shared profile, exported Log or Demo.
    preferences::write_json(path, &serde_json::to_vec(&entries)?)
}

fn path() -> Option<PathBuf> {
    if cfg!(test) { return None; }
    settings_path().map(|p| p.with_file_name("remembered-mods.json"))
}

pub(crate) fn available(info: &Info) -> bool {
    fingerprint(info).is_some()
}

pub(crate) fn recall(info: &Info) -> Select {
    let (Some(file), Some(key)) = (path(), fingerprint(info)) else { return Select::Auto };
    lookup(&file, &key, info.references.packs.iter().map(|p| p.id))
}

pub(crate) fn save(info: &Info, choice: Select) -> Result<()> {
    let file = path().context("No configuration directory")?;
    let key = fingerprint(info).context("No usable recorded PAK fingerprints")?;
    store(&file, key, choice, info.references.packs.iter().map(|p| p.id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use castle_telemetry_studio::artwork::scripts::Archive;
    use serde_json::json;
    use std::{fs, sync::Arc};

    fn recording() -> Info {
        Info {
            metadata: vec![
                json!({"event":"actor_source", "pak":"MAIN", "sha256":"ba".repeat(32)}),
                json!({"event":"art_source", "scene":"Level14", "sha256":"cd".repeat(32)}),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn exact_source_set_ignores_order_paths_duplicates_and_unrelated_text() {
        let mut info = recording();
        let key = fingerprint(&info).unwrap();
        info.path = "different/location.cctlog".into();
        info.metadata.reverse();
        info.metadata.push(json!({"event":"actor_source", "pak":"main", "sha256":"BA".repeat(32)}));
        info.metadata.push(json!({"event":"actor_source", "pak":"player", "status":"missing"}));
        info.metadata.push(json!({"event":"startup", "pak":"main", "sha256":"dd".repeat(32)}));
        assert_eq!(fingerprint(&info).unwrap(), key);
        info.metadata[0]["scene"] = "level15".into();
        assert_ne!(fingerprint(&info).unwrap(), key);
        info.metadata[0]["scene"] = "level14".into();
        info.metadata[0]["sha256"] = "ce".repeat(32).into();
        assert_ne!(fingerprint(&info).unwrap(), key);
        info.metadata[0]["sha256"] = "broken".into();
        assert!(!available(&info));
        assert!(!available(&Info::default()));
    }

    #[test]
    fn script_headers_share_source_identity_and_distinguish_revisions() {
        let mut info = recording();
        let key = fingerprint(&info).unwrap();
        info.metadata.remove(0);
        let one_level = fingerprint(&info).unwrap();
        for hash in ["ba".repeat(32), "bc".repeat(32)] {
            Arc::make_mut(&mut info.recorded_scripts).scripts.insert(format!("main@{hash}"), Archive {
                pak_sha256: hash.clone(), scope: None, swf_sha256: String::new(), action_sha256: String::new(),
                tags: 1, bytes: 0, packed: String::new(), evidence: String::new(),
            });
            let current = fingerprint(&info).unwrap();
            assert_ne!(current, one_level);
            assert_eq!(current == key, hash == "ba".repeat(32));
        }
    }

    #[test]
    fn persistence_requires_the_same_installed_edition_and_forgets_only_one_set() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("test.json");
        let key = fingerprint(&recording()).unwrap();
        let other = "72".repeat(32);
        let id = Edition::Mod([37; 32]);
        let next = Edition::Mod([38; 32]);
        let packs = || [next, id].into_iter();
        let choice = Select::Installed(id);
        assert_eq!(lookup(&file, &key, packs()), Select::Auto);
        store(&file, other.clone(), Select::Installed(next), packs())?;
        assert_eq!(lookup(&file, &key, packs()), Select::Auto);
        for reset in [Select::Auto, Select::Recorded, Select::Embedded] {
            store(&file, key.clone(), choice, packs())?;
            assert_eq!(lookup(&file, &key, [id, next].into_iter()), choice);
            assert_eq!(lookup(&file, &key, [next].into_iter()), Select::Auto);
            assert!(store(&file, key.clone(), choice, [next].into_iter()).is_err());
            assert_eq!(lookup(&file, &key, packs()), choice);
            store(&file, key.clone(), reset, packs())?;
            assert_eq!(lookup(&file, &key, packs()), Select::Auto);
            assert_eq!(lookup(&file, &other, packs()), Select::Installed(next));
        }
        fs::write(&file, b"broken")?;
        assert_eq!(lookup(&file, &other, packs()), Select::Auto);
        fs::write(&file, vec![b' '; MAX_BYTES as usize + 1])?;
        assert_eq!(lookup(&file, &other, packs()), Select::Auto);
        Ok(())
    }
}
