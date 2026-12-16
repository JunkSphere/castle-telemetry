//! Disposable local art for complete raw logs. No gameplay frames are copied.
use super::Report;
use crate::{
    assets::{self, Catalog, Linked},
    container::{Container, LoadControl, Writer, hex},
};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, BufWriter, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::Duration,
};

const BUDGET: u64 = 512 << 20;
const MAX_AGE: Duration = Duration::from_secs(30 * 86400);
const HEADER_LIMIT: u64 = 256 << 10;
const PREFIX: &str = "studio-art-";
const EXT: &str = ".ctcache";

fn check_directory(path: &Path) -> Result<()> {
    let meta = path.symlink_metadata()?;
    ensure!(meta.is_dir(), "Invalid artwork cache folder");
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(meta.file_attributes() & 0x400 == 0, "Cannot use a redirected cache folder");
    }
    Ok(())
}

fn folder() -> Result<PathBuf> {
    #[cfg(windows)]
    let root = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let root = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".cache")));
    let root = root.filter(|p| p.is_absolute()).context("Missing local cache folder")?;
    let app = root.join("CastleTelemetryStudio");
    let dir = app.join("artwork-cache");
    for part in [&app, &dir] {
        if part.try_exists()? {
            check_directory(part)?;
        }
    }
    Ok(dir)
}

// Only our exact filenames directly in the cache folder. Never recurse or
// follow links. Open tabs keep their original read handles across eviction.
fn prune(dir: &Path, budget: u64) -> Result<usize> {
    if !dir.try_exists()? {
        return Ok(0);
    }
    check_directory(dir)?;
    let mut entries = vec![];
    for item in fs::read_dir(dir)? {
        let item = item?;
        let name = item.file_name();
        let Some(key) = name.to_str().and_then(|s| s.strip_prefix(PREFIX))
            .and_then(|s| s.strip_suffix(EXT)) else { continue };
        if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            || !item.file_type()?.is_file()
        {
            continue;
        }
        let metadata = item.metadata()?;
        entries.push((metadata.modified()?, metadata.len(), item.path()));
    }
    entries.sort_unstable();
    let mut remaining = budget;
    let mut removed = 0;
    for (modified, bytes, path) in entries.into_iter().rev() {
        if budget == 0 || bytes > remaining || modified.elapsed().unwrap_or_default() > MAX_AGE {
            match fs::remove_file(path) {
                Ok(()) => removed += 1,
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
        } else {
            remaining -= bytes;
        }
    }
    Ok(removed)
}

pub fn clear() -> Result<usize> {
    prune(&folder()?, 0)
}

fn key(c: &mut Container) -> Result<String> {
    let mut packs = Vec::new();
    for pack in crate::playback_pages::available() {
        let metadata = pack.path.metadata()?;
        packs.push((pack.id, pack.label, metadata.len(), metadata.modified()?));
    }
    packs.sort_unstable();
    // Bump the revision for any rendering change within one Studio release.
    let mut digest = Sha256::new();
    digest.update(b"studio-art-v2\0");
    digest.update(env!("CARGO_PKG_VERSION").as_bytes());
    digest.update(c.recording_sha256()?);
    digest.update(serde_json::to_vec(&packs)?);
    Ok(hex(&digest.finalize()))
}

fn read(path: &Path, key: &str) -> Result<(Catalog, Report)> {
    let meta = path.symlink_metadata()?;
    ensure!(meta.is_file() && meta.len() <= BUDGET && meta.modified()?.elapsed().unwrap_or_default() <= MAX_AGE,
        "Invalid cache entry");
    // Open just this file. A cache entry cannot reference split parts.
    let mut c = Container::from_source(Box::new(File::open(path)?))?;
    let [header, rng, art] = c.lengths;
    ensure!(c.clean && (1..=HEADER_LIMIT).contains(&header) && rng == 0 && art <= 2 * BUDGET,
        "Invalid cache container");
    let (stored, linked, mut report): (String, Linked, Report) =
        serde_json::from_slice(&c.read_stream(0, 0, header as usize)?)?;
    ensure!(stored == key, "Wrong cached recording");
    let catalog = Catalog::cached(c, linked)?;
    report.details.push("Loaded verified artwork from the local cache.".into());
    Ok((catalog, report))
}

// Bound temporary writes too, including the final manifest length patch.
struct Limited<'a>(&'a mut File, u64, &'a LoadControl);
impl Write for Limited<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if self.2.cancelled() {
            return Err(io::Error::other("Loading cancelled"));
        }
        if data.len() as u64 > self.1 {
            return Err(io::Error::other("Artwork exceeds the cache budget"));
        }
        let n = self.0.write(data)?;
        self.1 -= n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> { self.0.flush() }
}
impl Seek for Limited<'_> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> { self.0.seek(pos) }
}

fn save(path: &Path, key: &str, catalog: &Catalog, report: &Report, load: &LoadControl) -> Result<()> {
    let dir = path.parent().context("Missing cache directory")?;
    let header = serde_json::to_vec(&(key, &catalog.linked, report))?;
    ensure!(header.len() as u64 <= HEADER_LIMIT, "Cache header is too large");
    if let Some(parent) = dir.parent() {
        fs::create_dir_all(parent)?;
        check_directory(parent)?;
    }
    if !dir.try_exists()? {
        fs::create_dir(dir)?;
    }
    check_directory(dir)?;
    assets::room(dir, BUDGET)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    {
        let mut writer = Writer::with_assets(BufWriter::new(Limited(temp.as_file_mut(), BUDGET, load)))?;
        writer.frame(1, &header)?;
        catalog.write_cache(&mut writer)?;
        writer.finish()?;
    }
    load.check()?;
    temp.persist(path)?;
    prune(dir, BUDGET)?;
    Ok(())
}

// Looking up a cache entry must never generate artwork or modify the log.
pub fn lookup(c: &mut Container, original: &Path) -> Option<(Catalog, Report)> {
    let (path, id) = entry(c, original)?;
    read(&path, &id).ok()
}

fn entry(c: &mut Container, original: &Path) -> Option<(PathBuf, String)> {
    let dir = folder().ok()?;
    if original.starts_with(&dir) { return None; }
    prune(&dir, BUDGET).ok()?;
    let id = key(c).ok()?;
    Some((dir.join(format!("{PREFIX}{id}{EXT}")), id))
}

pub fn load(
    c: &mut Container,
    original: &Path,
    mut progress: impl FnMut(&str),
) -> Result<(Catalog, Report)> {
    progress("Checking for cached artwork…");
    let entry = entry(c, original);
    if let Some((path, id)) = &entry
        && let Ok(result) = read(path, id)
    {
        progress("Loaded cached artwork");
        return Ok(result);
    }
    c.load.check()?;
    let mut result = super::from_packs(c, &mut progress)?;
    c.load.check()?;
    if let Some((path, id)) = entry {
        progress("Caching artwork for next time…");
        // Cache unavailability must never prevent a session from opening.
        if let Err(e) = save(&path, &id, &result.0, &result.1, &c.load) {
            c.load.check()?;
            result.1.details.push(format!("Artwork loaded but could not be cached. {e:#}"));
        } else {
            result.1.details.push("Saved the artwork to the local cache.".into());
        }
    } else {
        result.1.details.push("Artwork loaded but could not be cached. Cache folder unavailable.".into());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::{Blobs, Image, Manifest};
    use std::{io::Cursor, time::SystemTime};

    fn raw(data: &[u8]) -> Result<Container> {
        let mut writer = Writer::new(Vec::new())?;
        writer.frame(1, data)?;
        Container::from_source(Box::new(Cursor::new(writer.finish()?)))
    }

    #[test]
    fn cache_is_art_only_and_open_tabs_survive_clearing() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut original = raw(b"first gameplay")?;
        let id = key(&mut original)?;
        assert_eq!(id, key(&mut raw(b"first gameplay")?)?);
        assert_ne!(id, key(&mut raw(b"other gameplay")?)?);
        let path = dir.path().join(format!("{PREFIX}{id}{EXT}"));
        let image = b"\x89PNG\r\n\x1a\nexample";
        let hash = hex(&Sha256::digest(image));
        let mut blobs = Blobs::default();
        blobs.push(image)?;
        let manifest = Manifest {
            version: 1,
            images: vec![Image {
                id: "sample".into(),
                sha256: hash.clone(),
                length: image.len() as u64,
                ..Default::default()
            }],
            ..Default::default()
        };
        let linked = Linked {
            packs: [crate::vanilla::Edition::Vanilla0614].into(),
            playback_inputs: 12,
            ..Default::default()
        };
        let catalog = Catalog::generated(manifest, blobs, linked)?;
        let report = Report { images: 1, ..Default::default() };
        save(&path, &id, &catalog, &report, &LoadControl::default())?;
        assert!(read(&path, "different recording").is_err());
        let (hit, report) = read(&path, &id)?;
        assert_eq!(report.images, 1);
        assert_eq!(hit.linked.packs, catalog.linked.packs);
        assert_eq!(hit.linked.playback_inputs, 12);
        assert_eq!(prune(dir.path(), 0)?, 1);
        assert_eq!(hit.load(&mut original, &hash)?, image);
        drop(hit);
        assert_eq!(original.lengths[2], 0);
        assert_eq!(original.read_stream(0, 0, 14)?, b"first gameplay");

        save(&path, &id, &catalog, &report, &LoadControl::default())?;
        let mut corrupt = fs::read(&path)?;
        let last_payload = corrupt.len() - 33;
        corrupt[last_payload] ^= 1;
        fs::write(&path, corrupt)?;
        assert!(read(&path, &id).is_err());
        Ok(())
    }

    #[test]
    fn expiry_budget_and_clear_only_affect_owned_files() -> Result<()> {
        let root = tempfile::tempdir()?;
        let entry = |n: u8| root.path().join(format!("{PREFIX}{n:064x}{EXT}"));
        let other = root.path().join("my-log.cctlog");
        let unrelated = root.path().join("studio-art-unrelated.ctcache");
        for path in [entry(1), entry(2), entry(3), other.clone(), unrelated.clone()] {
            fs::write(path, b"abcd")?;
        }
        let now = SystemTime::now();
        File::options().write(true).open(entry(1))?.set_modified(now - MAX_AGE - Duration::from_secs(2))?;
        File::options().write(true).open(entry(2))?.set_modified(now - Duration::from_secs(10))?;
        assert_eq!(prune(root.path(), BUDGET)?, 1);
        assert!(!entry(1).exists());
        assert_eq!(prune(root.path(), 4)?, 1);
        assert!(entry(3).exists());
        assert_eq!(prune(root.path(), 0)?, 1);
        assert!(other.exists() && unrelated.exists());
        Ok(())
    }
}
