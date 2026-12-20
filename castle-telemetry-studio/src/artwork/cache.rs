//! Disposable local art for complete raw logs. No gameplay frames are copied.
mod exit;
mod location;
pub use exit::{after_exit, on_exit_enabled, set_on_exit};
pub use location::{default_folder, folder, set_folder};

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

/// Setup uses the same local-drive and redirect checks as the cache picker.
pub fn check_local_folder(path: &Path, create: bool) -> Result<bool> {
    location::directory(path, create)
}
const PREFIX: &str = "studio-art-";
const EXT: &str = ".ctcache";

fn check_directory(path: &Path) -> Result<()> {
    let meta = location::metadata(path)?.context("Missing artwork cache folder")?;
    ensure!(meta.is_dir(), "Invalid artwork cache folder");
    Ok(())
}

// Only our exact filenames directly in the cache folder. Never recurse or
// follow links. Open tabs keep their original read handles across eviction.
fn prune(dir: &Path, budget: u64) -> Result<usize> {
    if !location::directory(dir, false)? {
        return Ok(0);
    }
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
        let Some(metadata) = location::metadata(&item.path())? else { continue };
        if !metadata.is_file() { continue; }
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

/// 001. Reuse exactly the normal eviction rules. The current cache can
/// differ from both the default and the one selected during installation.
pub fn clear_setup_caches(installed: Option<&Path>) -> Result<()> {
    let default = default_folder().ok();
    let selected = folder().ok();
    for dir in [installed, selected.as_deref(), default.as_deref()].into_iter().flatten() {
        if !dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("artwork-cache"))
            || !check_local_folder(dir, false).unwrap_or(false)
        {
            continue;
        }
        prune(dir, 0)?;
        // Preserve pre-existing custom directories even when empty.
        if (installed == Some(dir) || default.as_deref() == Some(dir))
            && check_local_folder(dir, false).unwrap_or(false)
        {
            let _ = fs::remove_dir(dir);
        }
    }
    Ok(())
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
    digest.update(b"studio-art-v3\0");
    digest.update(env!("CARGO_PKG_VERSION").as_bytes());
    digest.update(c.recording_sha256()?);
    digest.update(serde_json::to_vec(&packs)?);
    Ok(hex(&digest.finalize()))
}

// An approved pack substitution belongs to this recording and pack inventory.
// Derive a separate key without reading the recording again, including for parts.
fn preview_entry(path: &Path, id: &str) -> (PathBuf, String) {
    let mut hash = Sha256::new();
    hash.update(b"studio-pack-preview-v2\0");
    hash.update(id.as_bytes());
    let preview = hex(&hash.finalize());
    (path.with_file_name(format!("{PREFIX}{preview}{EXT}")), preview)
}

#[derive(Clone, Copy)]
enum Kind {
    Verified,
    PackPreview,
}

impl Kind {
    fn check(self, report: &Report) -> Result<()> {
        let valid = match (self, report.pack_preview.as_deref()) {
            (Self::Verified, None) => true,
            (Self::PackPreview, Some(name)) => !name.trim().is_empty(),
            _ => false,
        };
        ensure!(valid, "Wrong artwork cache type");
        Ok(())
    }

    fn check_result(self, catalog: &Catalog, report: &Report) -> Result<()> {
        self.check(report)?;
        ensure!(catalog.pack_preview == report.pack_preview, "Inconsistent artwork preview");
        Ok(())
    }
}

fn read(path: &Path, key: &str) -> Result<(Catalog, Report)> {
    read_as(path, key, Kind::Verified)
}

fn read_as(path: &Path, key: &str, kind: Kind) -> Result<(Catalog, Report)> {
    let meta = location::metadata(path)?.context("Missing artwork cache entry")?;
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
    kind.check(&report)?;
    let mut catalog = Catalog::cached(c, linked)?;
    catalog.pack_preview.clone_from(&report.pack_preview);
    report.details.push(match &report.pack_preview {
        Some(pack) => format!("Loaded an artwork preview from the local cache. {pack}"),
        None => "Loaded verified artwork from the local cache.".into(),
    });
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
    save_as(path, key, catalog, report, load, Kind::Verified)
}

fn save_as(
    path: &Path,
    key: &str,
    catalog: &Catalog,
    report: &Report,
    load: &LoadControl,
    kind: Kind,
) -> Result<()> {
    kind.check_result(catalog, report)?;
    let dir = path.parent().context("Missing cache directory")?;
    let header = serde_json::to_vec(&(key, &catalog.linked, report))?;
    ensure!(header.len() as u64 <= HEADER_LIMIT, "Cache header is too large");
    location::directory(dir, true)?;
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

/// Display only. Prefer verified artwork, then a preview approved for this
/// recording. Export and automatic caching always use the verified path.
pub fn lookup(c: &mut Container, original: &Path) -> Option<(Catalog, Report)> {
    let (path, id) = entry(c, original)?;
    lookup_display(&path, &id)
}

fn lookup_display(path: &Path, id: &str) -> Option<(Catalog, Report)> {
    read(path, id).ok().or_else(|| {
        let (path, id) = preview_entry(path, id);
        read_as(&path, &id, Kind::PackPreview).ok()
    })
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
    let result = super::from_packs(c, &mut progress)?;
    finish(entry, result, Kind::Verified, &c.load, progress)
}

pub fn load_preview(
    c: &mut Container,
    original: &Path,
    approved: &super::PackPreview,
    mut progress: impl FnMut(&str),
) -> Result<(Catalog, Report)> {
    // Revalidate a new approval against the currently installed resources.
    let preview = entry(c, original).map(|(path, id)| preview_entry(&path, &id));
    c.load.check()?;
    let result = super::installed::preview(c, approved, &mut progress)?;
    finish(preview, result, Kind::PackPreview, &c.load, progress)
}

fn finish(
    entry: Option<(PathBuf, String)>,
    mut result: (Catalog, Report),
    kind: Kind,
    load: &LoadControl,
    mut progress: impl FnMut(&str),
) -> Result<(Catalog, Report)> {
    load.check()?;
    kind.check_result(&result.0, &result.1)?;
    if let Some((path, id)) = entry {
        progress(match kind {
            Kind::Verified => "Caching artwork for next time…",
            Kind::PackPreview => "Caching this artwork preview for next time…",
        });
        // Cache unavailability must never prevent a session from opening.
        if let Err(e) = save_as(&path, &id, &result.0, &result.1, load, kind) {
            load.check()?;
            result.1.details.push(format!("Artwork loaded but could not be cached. {e:#}"));
        } else {
            let message = match kind {
                Kind::Verified => "Saved the artwork to the local cache.",
                Kind::PackPreview => "Saved the artwork preview separately for this recording.",
            };
            result.1.details.push(message.into());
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
    fn preview_is_display_only_and_verified_art_takes_priority() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let load = LoadControl::default();
        let id = key(&mut raw(b"one session")?)?;
        let path = dir.path().join(format!("{PREFIX}{id}{EXT}"));
        let (preview, preview_id) = preview_entry(&path, &id);
        assert_ne!(id, preview_id);
        assert_ne!(preview_id, preview_entry(&path, &key(&mut raw(b"another session")?)?).1);
        let verified = Catalog::generated(
            Manifest { version: 1, ..Default::default() },
            Blobs::default(),
            Linked::default(),
        )?;
        let mut art = verified.clone();
        art.pack_preview = Some("Test pack".into());
        let report = Report { pack_preview: art.pack_preview.clone(), ..Default::default() };
        assert!(save(&path, &id, &art, &report, &load).is_err());
        assert!(save(&path, &id, &art, &Report::default(), &load).is_err());
        assert!(save_as(&preview, &preview_id, &verified, &report, &load, Kind::PackPreview).is_err());
        assert!(!path.exists() && !preview.exists());

        finish(Some((preview.clone(), preview_id.clone())), (art, report), Kind::PackPreview, &load, |_| {})?;
        assert!(preview.exists() && !path.exists());
        assert!(read(&preview, &preview_id).is_err());
        let (hit, report) = lookup_display(&path, &id).expect("approved preview");
        assert_eq!(hit.pack_preview.as_deref(), Some("Test pack"));
        assert_eq!(hit.pack_preview, report.pack_preview);
        assert!(report.details.last().unwrap().contains("Test pack"));
        drop(hit);

        save(&path, &id, &verified, &Report::default(), &load)?;
        assert!(read_as(&path, &id, Kind::PackPreview).is_err());
        let (hit, report) = lookup_display(&path, &id).expect("verified cache");
        assert!(hit.pack_preview.is_none() && report.pack_preview.is_none());
        drop(hit);
        assert_eq!(prune(dir.path(), 0)?, 2);
        Ok(())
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
