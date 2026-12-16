//! Optional immutable vanilla art set. Only an exact digest can supply a page.
//! No file name, directory or network address is taken from an untrusted recording.
use crate::{
    assets::{self, Blobs},
    container::{Container, hex},
};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Ord, PartialOrd, serde::Serialize, serde::Deserialize,
)]
pub enum Edition {
    Vanilla0614,
    Troll512v0614,
    Mod([u8; 32]),
}
impl Edition {
    pub fn name(self) -> &'static str {
        match self {
            Self::Vanilla0614 => "castle-vanilla-3.3.cctpack",
            Self::Mod(_) => "matching mod pack",
            Self::Troll512v0614 => "castle-troll-mod-5.1.2.cctpack",
        }
    }
    /// Shared by the viewer, save dialog and command-line tools. Only a
    /// compiled-in edition can supply the filename, never the recording.
    pub fn location(self) -> Result<PathBuf> {
        let exe = std::env::current_exe().context("Cannot locate the Studio executable")?;
        Ok(self.location_in(exe.parent().context("Cannot locate the Studio folder")?))
    }
    pub(crate) fn location_in(self, dir: &Path) -> PathBuf {
        if let Self::Mod(id) = self {
            let folder = dir.join("resource_packs");
            return crate::mod_pack::discover(&folder)
                .remove(&self)
                .unwrap_or_else(|| {
                    folder.join(format!("castle-mod-missing--{}.cctpack", hex(&id)))
                });
        }
        let bundled = dir.join("resource_packs").join(self.name());
        let legacy = dir.join(self.name());
        if self == Self::Troll512v0614 && !bundled.exists() {
            let previous = dir.join("resource_packs/castle-cctrollmod-5.1.2.cctpack");
            if previous.is_file() {
                return previous;
            }
        }
        // Choose each pack independently. A bad or inaccessible bundled file
        // must produce an error rather than silently selecting another copy.
        if matches!(bundled.try_exists(), Ok(false)) && legacy.is_file() {
            legacy
        } else {
            bundled
        }
    }
    pub(crate) fn index(self) -> &'static str {
        match self {
            Self::Vanilla0614 => "bf7f91f96217b6ce69032b00a18dd41a6698a9414d299c8071d2249371c35ebf",
            Self::Mod(_) => unreachable!("custom index has its own digest"),
            Self::Troll512v0614 => {
                "7ede854a2625d6ec80910436e942452c3d4a9b2be89cb2ce01c62dcb937e2733"
            }
        }
    }
    pub fn display_name(self) -> String {
        crate::playback_pages::available()
            .into_iter()
            .find(|x| x.id == self)
            .map(|x| x.label)
            .unwrap_or_else(|| crate::pack_info::fallback(self))
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Vanilla0614 => "Vanilla 3.3",
            Self::Mod(_) => "Mod",
            Self::Troll512v0614 => "Troll Mod 5.1.2",
        }
    }
}
pub(crate) const SHARED: u64 = u64::MAX;

#[derive(Debug, Clone)]
pub(crate) struct Pack {
    file: Arc<Mutex<File>>,
    offsets: BTreeMap<String, (u64, usize)>,
}
impl Pack {
    pub(crate) fn installed(id: Edition) -> Result<Self> {
        let path = if let Some(row) = crate::pack_info::installed()
            .into_iter()
            .find(|x| x.id == id && x.present)
        {
            row.path
        } else {
            id.location()?
        };
        Self::open_edition(&path, id).with_context(|| {
            format!(
                "Extract {} into resource_packs next to the Studio EXE or ask for a self-contained copy. Cannot use {}",
                id.name(),
                path.display()
            )
        })
    }
    pub(crate) fn open_edition(path: &Path, id: Edition) -> Result<Self> {
        let index = match id {
            Edition::Mod(k) => hex(&k),
            _ => id.index().to_owned(),
        };
        Self::open(path, &index)
    }
    pub(crate) fn first_page(&self, prefix: &[u8]) -> Result<Option<Vec<u8>>> {
        // Supplements begin with their movie index. A custom mod pack must
        // keep its analysis profile first for compatibility with older Studio.
        let movie_index = prefix == crate::playback_pages::INDEX_MAGIC;
        let mut offset = 12 + 36 * self.offsets.len() as u64;
        for slot in 0..2 {
            let Some((id, &(_, len))) = self.offsets.iter().find(|(_, v)| v.0 == offset) else {
                return Ok(None);
            };
            if len < prefix.len() {
                return Ok(None);
            }
            let mut head = vec![0; prefix.len()];
            {
                let mut f = self.file.lock()
                    .map_err(|_| anyhow::anyhow!("Resource pack unavailable"))?;
                f.seek(SeekFrom::Start(offset))?;
                f.read_exact(&mut head)?;
            }
            if head == prefix {
                ensure!(
                    !movie_index || len <= crate::playback_pages::INDEX_LIMIT,
                    "Playback movie index is too large"
                );
                return self.read(id, len).map(Some);
            }
            if !movie_index || slot != 0 || head != b"CTREF001" {
                break;
            }
            offset += len as u64;
        }
        Ok(None)
    }
    pub(crate) fn size(&self, id: &str) -> Option<usize> {
        self.offsets.get(id).map(|e| e.1)
    }
    #[cfg(test)]
    pub(crate) fn ids(&self) -> impl Iterator<Item = &String> {
        self.offsets.keys()
    }
    pub(crate) fn open(path: &Path, digest: &str) -> Result<Self> {
        let mut f = File::open(path)?;
        let mut header = [0; 12];
        f.read_exact(&mut header)?;
        ensure!(
            &header[..8] == b"CCTVAN01",
            "Unrecognised resource pack version"
        );
        let count = u32::from_le_bytes(header[8..].try_into()?) as usize;
        ensure!(
            count > 0 && u64::try_from(count)? <= f.metadata()?.len().saturating_sub(12) / 37,
            "Bad page count"
        );
        let mut index = Vec::new();
        let bytes = count.checked_mul(36).context("Pack index too large")?;
        index.try_reserve_exact(bytes)?;
        index.resize(bytes, 0);
        f.read_exact(&mut index)?;
        ensure!(
            hex(&Sha256::new()
                .chain_update(header)
                .chain_update(&index)
                .finalize())
                == digest,
            "Wrong resource pack index"
        );
        let mut pos = f.stream_position()?;
        let mut offsets = BTreeMap::new();
        for raw in index.as_chunks::<36>().0 {
            let len = u32::from_le_bytes(raw[32..].try_into()?) as usize;
            ensure!(
                len > 0 && offsets.insert(hex(&raw[..32]), (pos, len)).is_none(),
                "Invalid pack page"
            );
            pos += len as u64;
        }
        let (meta, end) = crate::pack_info::Meta::read(&mut f)?;
        ensure!(
            meta.is_none_or(|m| m.index == digest),
            "Pack metadata does not match index"
        );
        ensure!(pos == end, "Truncated resource pack");
        Ok(Self {
            file: Arc::new(Mutex::new(f)),
            offsets,
        })
    }
    pub(crate) fn read(&self, hash: &str, size: usize) -> Result<Vec<u8>> {
        let &(offset, len) = self
            .offsets
            .get(hash)
            .context("Page absent from resource pack")?;
        ensure!(len == size, "Incorrect shared image size");
        let mut page = vec![0; len];
        let mut f = self
            .file
            .lock()
            .map_err(|_| anyhow::anyhow!("Cannot read vanilla artwork"))?;
        f.seek(SeekFrom::Start(offset))?;
        f.read_exact(&mut page)?;
        ensure!(
            hex(&Sha256::digest(&page)) == hash,
            "Corrupt shared image. Replace the matching file in the resource_packs folder next to Studio."
        );
        Ok(page)
    }
}
fn worlds(m: &mut assets::Manifest) -> impl Iterator<Item = &mut crate::artwork::World> {
    m.movies
        .values_mut()
        .chain(m.scenes.iter_mut().filter_map(|s| s.world.as_mut()))
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ShapeRef(Edition, String, usize, bool);

fn shape_body(id: u16, raw: &[u8]) -> Option<(&[u8], bool)> {
    let prefix = raw.starts_with(&id.to_le_bytes());
    let body = if prefix { &raw[2..] } else { raw };
    (body.len() >= 96 && raw.len() <= 16 * 1024 * 1024).then_some((body, prefix))
}

/// Older packs contain shape bodies but no complete movie. Link the exact
/// matches and keep every missing, damaged or different page in the recording.
pub(crate) fn link_available_shapes(
    m: &mut assets::Manifest,
    pages: &mut crate::playback_pages::Pages,
) -> assets::Linked {
    let mut linked = assets::Linked::default();
    if pages.is_empty() {
        return linked;
    }
    for world in worlds(m) {
        for (&id, shape) in &mut world.shapes {
            let Some((data, prefix)) = shape_body(id, &shape.data) else {
                continue;
            };
            let key = hex(&Sha256::digest(data));
            if let Some((edition, bytes)) = pages.lookup(&key, data.len())
                && bytes == data
            {
                world.shared_shapes.insert(id, ShapeRef(edition, key, data.len(), prefix));
                linked.packs.insert(edition);
                linked.count += 1;
                linked.bytes += data.len();
                shape.data = Default::default();
            }
        }
    }
    linked
}

pub(crate) fn resolve(m: &mut assets::Manifest) -> Result<assets::Linked> {
    let mut counts = assets::Linked::default();
    let mut packs = None;
    let mut resolved = BTreeMap::new();
    for w in worlds(m) {
        for (symbol, ShapeRef(id, key, len, prefix)) in std::mem::take(&mut w.shared_shapes) {
            let shape = w.shapes.get_mut(&symbol).context("Unknown linked shape")?;
            ensure!(
                shape.data.is_empty() && key.len() == 64 && (96..=16 * 1024 * 1024).contains(&len),
                "Invalid linked shape"
            );
            // Aliases and revisited levels may share a page. Cache only
            // by verified edition, digest, length and restored symbol prefix.
            let k = (id, key.clone(), len, prefix.then_some(symbol));
            let blob = match resolved.entry(k) {
                std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::btree_map::Entry::Vacant(e) => {
                    let (_, mut bytes) = packs
                        .get_or_insert_with(crate::playback_pages::Pages::installed)
                        .lookup_in(Some(id), &key, len)
                        .filter(|(_, bytes)| bytes.len() == len)
                        .with_context(|| format!(
                            "Missing or damaged artwork in {}. Install the matching pack or ask for a self-contained copy.",
                            id.display_name()
                        ))?;
                    if prefix {
                        bytes.splice(..0, symbol.to_le_bytes());
                    }
                    e.insert(Arc::new(bytes))
                }
            };
            shape.data = blob.clone();
            counts.packs.insert(id);
            counts.count += 1;
            counts.bytes = counts
                .bytes
                .checked_add(len)
                .context("Linked artwork length overflow")?;
        }
    }
    Ok(counts)
}
pub fn copy(
    input: &Path,
    output: &Path,
    selection: Option<Edition>,
    mut progress: impl FnMut(&str),
) -> Result<String> {
    ensure!(!output.exists(), "Choose a new output name");
    let restore = selection.is_none();
    progress("Verifying the recording and comparing artwork hashes…");
    let mut c = Container::open(input)?;
    let catalog = match assets::catalog(&mut c)? {
        Some(existing) => existing,
        None if restore => crate::artwork::cache::load(&mut c, input, &mut progress)?.0,
        None => anyhow::bail!("Open an artwork recording first"),
    };
    let mut packs = Vec::new();
    if let Some(choice) = selection {
        packs.push((Edition::Vanilla0614, Pack::installed(Edition::Vanilla0614)?));
        if choice != Edition::Vanilla0614 {
            packs.push((choice, Pack::installed(choice)?));
        }
    }
    let mut m = catalog.manifest.clone();
    m.art_pack = None;
    let mut blobs = Blobs::default();
    let mut positions = BTreeMap::new();
    let (mut tables, mut bytes) = if restore {
        (catalog.linked.count, catalog.linked.bytes)
    } else {
        (0, 0)
    };
    let mut required = std::collections::BTreeSet::new();
    if !restore {
        for w in worlds(&mut m) {
            for (&id, shape) in &mut w.shapes {
                let Some((data, prefix)) = shape_body(id, &shape.data) else {
                    continue;
                };
                let key = hex(&Sha256::digest(data));
                if let Some((which, pack)) =
                    packs.iter().find(|(_, p)| p.offsets.contains_key(&key))
                {
                    ensure!(
                        pack.read(&key, data.len())? == data,
                        "Mismatched shape in resource pack"
                    );
                    w.shared_shapes
                        .insert(id, ShapeRef(*which, key, data.len(), prefix));
                    required.insert(*which);
                    tables += 1;
                    bytes += data.len();
                    shape.data = Default::default();
                }
            }
        }
    }
    let mut pages = 0;
    for im in &mut m.images {
        if let Some(pos) = positions.get(&im.sha256) {
            im.offset = *pos;
            continue;
        }
        let data = catalog.load(&mut c, &im.sha256)?;
        if let Some((id, pack)) = packs
            .first()
            .filter(|(_, p)| p.offsets.contains_key(&im.sha256))
        {
            m.art_pack = Some(*id);
            required.insert(*id);
            let original = pack.read(&im.sha256, data.len())?;
            ensure!(data == original, "Mismatched image in resource pack");
            im.offset = SHARED;
            pages += 1;
            bytes += data.len();
        } else {
            if restore && im.offset == SHARED {
                pages += 1;
                bytes += data.len();
            }
            im.offset = blobs.push(&data)?;
        }
        positions.insert(im.sha256.clone(), im.offset);
    }
    if restore {
        ensure!(
            tables + pages + catalog.linked.playback_inputs != 0,
            "This copy already contains all its artwork"
        );
    } else {
        ensure!(
            tables + pages != 0,
            "No images matched this resource pack. Keep the original recording."
        );
    }
    progress("Writing verified streams and retained artwork…");
    assets::write_embedded(&mut c, &m, &mut blobs, output)?;
    if restore && catalog.linked.playback_inputs > 0 {
        return Ok(format!(
            "Self-contained. Embedded artwork rebuilt from {} pack resources. Saved {}",
            catalog.linked.playback_inputs,
            output.display()
        ));
    }
    let needs = if required.is_empty() {
        "Self-contained".to_owned()
    } else {
        format!(
            "Requires {}",
            required
                .into_iter()
                .map(Edition::display_name)
                .collect::<Vec<_>>()
                .join(" + ")
        )
    };
    Ok(format!(
        "{needs}. {} {pages} unique images and {tables} vector shapes ({bytes} bytes before compression). Saved {}",
        if restore { "Embedded" } else { "Linked" },
        output.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn automatic_linking_preserves_prefixes_and_keeps_unmatched_shapes() {
        let body = vec![0x34u8; 96];
        let hash = Sha256::digest(&body);
        let mut data = b"CCTVAN01".to_vec();
        data.extend(1u32.to_le_bytes());
        data.extend(hash);
        data.extend((body.len() as u32).to_le_bytes());
        let edition = Edition::Mod(Sha256::digest(&data).into());
        data.extend(&body);
        let mut f = tempfile::NamedTempFile::new().unwrap();
        f.write_all(&data).unwrap();
        let pack = Pack::open_edition(f.path(), edition).unwrap();
        let mut pages = crate::playback_pages::Pages::from_pack(edition, pack);
        let mut m = assets::Manifest::default();
        let world = m.movies.entry("main".to_owned()).or_default();
        for (id, bytes) in [
            (7, [&7u16.to_le_bytes()[..], &body].concat()),
            (8, body.clone()),
            (9, vec![0x35; 96]),
            (10, vec![0x34; 95]),
        ] {
            world.shapes.insert(id, serde_json::from_value(serde_json::json!({
                "tag": 2, "bounds": [0., 0., 1., 1.], "data": bytes,
            })).unwrap());
        }
        let counts = link_available_shapes(&mut m, &mut pages);
        assert_eq!((counts.count, counts.bytes), (2, 192));
        let world = &m.movies["main"];
        for id in [7, 8] {
            let ShapeRef(pack, key, len, prefixed) = &world.shared_shapes[&id];
            assert_eq!((*pack, key, *len, *prefixed), (edition, &hex(&hash), 96, id == 7));
            assert!(world.shapes[&id].data.is_empty());
        }
        assert_eq!(*world.shapes[&9].data, vec![0x35; 96]);
        assert_eq!(*world.shapes[&10].data, vec![0x34; 95]);
    }

    #[test]
    fn portable_paths_use_each_pack_independently() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("Studio édition 15");
        let sub = dir.join("resource_packs");
        let vanilla = Edition::Vanilla0614;
        let troll = Edition::Troll512v0614;
        std::fs::create_dir(&dir).unwrap();
        assert_eq!(vanilla.location_in(&dir), sub.join(vanilla.name()));
        for id in [vanilla, troll] {
            std::fs::write(dir.join(id.name()), b"old").unwrap();
            assert_eq!(id.location_in(&dir), dir.join(id.name()));
        }
        std::fs::create_dir(&sub).unwrap();
        std::fs::write(sub.join(troll.name()), b"new").unwrap();
        assert_eq!(vanilla.location_in(&dir), dir.join(vanilla.name()));
        assert_eq!(troll.location_in(&dir), sub.join(troll.name()));
        std::fs::write(sub.join(vanilla.name()), b"invalid").unwrap();
        for id in [vanilla, troll] {
            assert_eq!(id.location_in(&dir), sub.join(id.name()));
            std::fs::remove_file(dir.join(id.name())).unwrap();
            assert_eq!(id.location_in(&dir), sub.join(id.name()));
        }
    }
    #[test]
    #[ignore = "requires the two distributed packs beside the test executable or in its resource_packs folder"]
    fn verify_distributed_packs() {
        for id in [Edition::Vanilla0614, Edition::Troll512v0614] {
            let pack = Pack::installed(id).unwrap();
            let mut pages: Vec<_> = pack.offsets.iter().collect();
            pages.sort_unstable_by_key(|(_, v)| v.0);
            for (key, item) in &pages {
                pack.read(key, item.1).unwrap();
            }
            eprintln!(
                "{} verified {} pages at {}",
                id.label(),
                pages.len(),
                id.location().unwrap().display()
            );
        }
    }
    #[test]
    fn exact_content_required_at_open_and_on_use() {
        let image = b"test pixels";
        let hash = Sha256::digest(image);
        let mut data = b"CCTVAN01".to_vec();
        data.extend(1u32.to_le_bytes());
        data.extend(hash);
        data.extend((image.len() as u32).to_le_bytes());
        let expected = hex(&Sha256::digest(&data));
        data.extend_from_slice(image);
        let mut f = tempfile::NamedTempFile::new().unwrap();
        f.write_all(&data).unwrap();
        assert!(Pack::open(f.path(), Edition::Vanilla0614.index()).is_err());
        let pack = Pack::open(f.path(), &expected).unwrap();
        assert_eq!(pack.read(&hex(&hash), image.len()).unwrap(), image);
        assert!(pack.read(&hex(&hash), 1).is_err());
        assert!(pack.read("unknown", image.len()).is_err());
        f.seek(SeekFrom::End(-1)).unwrap();
        f.write_all(&[0]).unwrap();
        assert!(pack.read(&hex(&hash), image.len()).is_err());
        f.as_file().set_len(12).unwrap();
        assert!(Pack::open(f.path(), &expected).is_err());
    }
}
