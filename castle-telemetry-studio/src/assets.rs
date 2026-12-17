//! Capture-specific static artwork. Source paths are stripped from shared bundles.
use crate::container::{CHUNK, Container, Writer, hex};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
    sync::Arc,
};
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub art_pack: Option<crate::vanilla::Edition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playback: Option<crate::artwork::Playback>,
    pub version: u32,
    // Only localization IDs actually observed in live text fields.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub field_strings: BTreeMap<u16, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen_font: Option<crate::artwork::ScreenFont>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub scripts: BTreeMap<String, crate::artwork::scripts::Archive>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub script_gaps: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fx_bounds: BTreeMap<u16, [f64; 4]>,
    #[serde(default)]
    pub fx_frames: usize,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub movies: BTreeMap<String, crate::artwork::World>,
    #[serde(default)]
    pub images: Vec<Image>,
    #[serde(default)]
    pub scenes: Vec<Scene>,
    #[serde(default)]
    pub sprites: Vec<Sprite>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub animations: Vec<crate::animation::Animation>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Image {
    pub id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file: String,
    #[serde(default)]
    pub offset: u64,
    #[serde(default)]
    pub length: u64,
    #[serde(default)]
    pub sha256: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub name: String,
    // A local pack preview can supply visuals but cannot establish recorded hitbox geometry.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub substitute: bool,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub layers: Vec<Layer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world: Option<crate::artwork::World>,
    #[serde(default)]
    pub lines: Vec<Line>,
    #[serde(default)]
    pub points: Vec<Point>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    pub image: String,
    /// Left, top, right, bottom in game coordinates, positive Y down.
    pub rect: [f64; 4],
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Line {
    pub a: [f64; 2],
    pub b: [f64; 2],
    #[serde(default)]
    pub kind: i32,
    #[serde(default)]
    pub label: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub xy: [f64; 2],
    #[serde(default)]
    pub label: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sprite {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation: Option<usize>,
    pub image: String,
    pub role: String,
    #[serde(default)]
    pub scene: String,
    /// Exact appearance property values. First matching rule wins.
    #[serde(default)]
    pub properties: BTreeMap<String, Value>,
    pub size: [f64; 2],
    /// Foot pivot, normalized image coordinates. Typically [0.5, 1.0].
    pub pivot: [f64; 2],
}
impl Sprite {
    pub fn orb_shadow(&self, record: &Value) -> bool {
        self.role == "orb_shadow"
            && record["role"] == "animal"
            && ["frame", "frames"].iter().all(|&k| {
                self.properties
                    .get(k)
                    .is_some_and(|v| v.as_u64().is_some_and(|x| x > 0) && *v == record[k])
            })
    }
    // A manually combined manifest qualifies image IDs with its numeric
    // source index. Keep this qualifier for texture lookup, not PAK names.
    pub fn source_id(&self) -> &str {
        let mut id = self.image.as_str();
        while let Some((prefix, name)) = id.split_once(':') {
            if prefix.is_empty() || !prefix.bytes().all(|c| c.is_ascii_digit()) {
                break;
            }
            id = name;
        }
        id
    }
}
fn coords(v: &[f64]) -> bool {
    v.iter().all(|n| n.is_finite() && n.abs() <= 1e9)
}
pub fn field_id(row: &Value) -> Option<u16> {
    let cell = &row["ntext"];
    if cell["status"] != "ok" {
        return None;
    }
    let number = cell["value"].as_f64()?;
    (number >= 1. && number <= u16::MAX as f64 && number.fract() == 0.).then_some(number as u16)
}
impl Manifest {
    pub fn validate(&self) -> Result<()> {
        ensure!(self.version == 1, "Unsupported asset manifest version");
        if self.playback.is_some() {
            ensure!(
                self.art_pack.is_none() && self.field_strings.is_empty()
                    && self.screen_font.is_none() && self.scripts.is_empty()
                    && self.script_gaps.is_empty() && self.fx_bounds.is_empty()
                    && self.fx_frames == 0 && self.movies.is_empty()
                    && self.images.is_empty() && self.scenes.is_empty()
                    && self.sprites.is_empty() && self.animations.is_empty(),
                "Cannot mix pack playback instructions with embedded artwork"
            );
        }
        for (name, movie) in &self.movies {
            ensure!(
                !name.is_empty() && name.len() <= 128,
                "Invalid screen movie name"
            );
            movie.validate()?;
        }
        let mut ids = BTreeSet::new();
        for image in &self.images {
            ensure!(
                !image.id.is_empty() && image.id.len() <= 128 && ids.insert(&image.id),
                "Duplicate/invalid image ID"
            );
        }
        let mut names = BTreeSet::new();
        for s in &self.scenes {
            ensure!(
                s.name.len() <= 1024 && !s.name.is_empty() && names.insert(&s.name),
                "Duplicate/invalid scene name"
            );
            if let Some(w) = &s.world {
                w.validate()?;
            }
            for l in &s.layers {
                ensure!(
                    ids.contains(&l.image)
                        && coords(&l.rect)
                        && l.rect[2] > l.rect[0]
                        && l.rect[3] > l.rect[1],
                    "Invalid level image placement"
                );
            }
            for l in &s.lines {
                ensure!(
                    coords(&l.a) && coords(&l.b) && l.label.len() <= 1024,
                    "Invalid geometry"
                );
            }
            for p in &s.points {
                ensure!(coords(&p.xy) && p.label.len() <= 1024, "Invalid waypoint");
            }
        }
        crate::animation::validate(&self.animations, &ids)?;
        for s in &self.sprites {
            ensure!(
                s.animation.is_none_or(|id| id < self.animations.len()),
                "Invalid sprite animation index"
            );
            ensure!(
                ids.contains(&s.image)
                    && matches!(
                        s.role.as_str(),
                        "player"
                            | "enemy"
                            | "ally"
                            | "animal"
                            | "orb_shadow"
                            | "drop"
                            | "projectile"
                            | "splash"
                            | "boomerang_trail"
                            | "explosion"
                            | "aura"
                            | "magic_jump"
                            | "impact"
                            | "fx"
                            | "dust"
                    )
                    && coords(&s.size)
                    && s.size.iter().all(|v| *v > 0. && *v <= 10000.)
                    && coords(&s.pivot)
                    && s.pivot.iter().all(|v| (0. ..=1.).contains(v)),
                "Invalid sprite rule"
            );
            ensure!(s.scene.len() <= 1024, "Sprite selector limit exceeded");
        }
        Ok(())
    }
    pub fn sprite(&self, role: &str, scene: &str, appearance: &Value) -> Option<&Sprite> {
        self.sprite_with_record(role, scene, appearance, appearance)
    }
    pub fn sprite_with_record(
        &self,
        role: &str,
        scene: &str,
        appearance: &Value,
        record: &Value,
    ) -> Option<&Sprite> {
        Self::best_match(self.sprites.iter(), role, scene, appearance, record)
    }
    fn best_match<'a>(
        rules: impl Iterator<Item = &'a Sprite>,
        role: &str,
        scene: &str,
        appearance: &Value,
        record: &Value,
    ) -> Option<&'a Sprite> {
        let mut candidates = rules.filter(|s| {
            s.role == role
                && (s.scene.is_empty() || s.scene == scene)
                && s.properties.iter().all(|(k, v)| {
                    if matches!(
                        k.as_str(),
                        "@context" | "@uid" | "@frame" | "@frames" | "@body_frame" | "@body_frames"
                    ) {
                        return v.as_u64().is_some() && appearance[&k[1..]] == *v;
                    }
                    if matches!(k.as_str(), "@no_weapon" | "@no_emblem" | "@no_shield") {
                        let cell = &appearance["properties"][&k[4..]];
                        return v == true
                            && (cell["status"] != "ok"
                                || cell["value"].as_f64().is_none_or(|n| n <= 0.));
                    }
                    if k == "@flag" || k == "@wings" {
                        let key = &k[1..];
                        return crate::session::property(record, key)
                            .or_else(|| crate::session::property(appearance, key))
                            == v.as_f64();
                    }
                    if k == "@beefy" {
                        let cell = &appearance["properties"]["beefy"];
                        let enabled = cell["status"] == "ok"
                            && (cell["value"] == true
                                || cell["value"].as_f64().is_some_and(|n| n != 0.));
                        return v.as_bool() == Some(enabled);
                    }
                    appearance["properties"][k]["status"] == "ok"
                        && (appearance["properties"][k]["value"] == *v
                            || (v.is_number()
                                && appearance["properties"][k]["value"].as_f64() == v.as_f64()))
                })
        });
        // The first match is sufficient unless this actor requests a cosmetic.
        if !matches!(role, "player" | "ally" | "enemy")
            || !["flag", "wings"].iter().any(|k| {
                crate::session::property(record, k)
                    .or_else(|| crate::session::property(appearance, k))
                    .is_some_and(|n| n > 1.)
            })
        {
            return candidates.next();
        }
        candidates.min_by_key(|s| {
            2 - u8::from(s.properties.contains_key("@flag"))
                - u8::from(s.properties.contains_key("@wings"))
        })
    }
}
#[derive(Clone, Debug, Default)]
pub struct Bundle {
    pub manifest: Manifest,
    pub png: BTreeMap<String, Vec<u8>>,
}

// A manifest or a single PNG may span many frames. Keep the container's
// per-read limit and assemble only the range validated by the asset reader.
pub(crate) fn read_asset(container: &mut Container, offset: u64, len: usize) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    while data.len() < len {
        let size = CHUNK.min(len - data.len());
        container.append_stream(2, offset + data.len() as u64, size, &mut data)?;
    }
    Ok(data)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Linked {
    pub packs: std::collections::BTreeSet<crate::vanilla::Edition>,
    pub count: usize,
    pub bytes: usize,
    pub playback_inputs: usize,
}
// Keep the verified cache handle alive for lazy texture reads even after a
// cache clear. Its offsets have no relation to the open gameplay file.
struct Cached(std::sync::Mutex<Container>);
impl std::fmt::Debug for Cached {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Cached artwork")
    }
}
/// The viewer retains only verified logical byte locations. These work for
/// a single recording and for a reader spanning many split files.
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    /// A locally approved visual substitute. Never export it as captured art.
    pub pack_preview: Option<String>,
    pub manifest: Manifest,
    pub sources: BTreeMap<String, (u64, usize)>,
    shared: Option<crate::vanilla::Pack>,
    generated: Option<Arc<std::sync::Mutex<tempfile::SpooledTempFile>>>,
    cached: Option<Arc<Cached>>,
    pub linked: Linked,
    by_id: BTreeMap<String, usize>,
    by_role: BTreeMap<String, Vec<usize>>,
}
impl Catalog {
    pub fn new(manifest: Manifest) -> Self {
        let mut by_role = BTreeMap::<String, Vec<usize>>::new();
        for (i, rule) in manifest.sprites.iter().enumerate() {
            by_role.entry(rule.role.clone()).or_default().push(i);
        }
        let by_id = manifest
            .images
            .iter()
            .enumerate()
            .map(|(i, a)| (a.id.clone(), i))
            .collect();
        Self {
            manifest,
            by_id,
            by_role,
            ..Self::default()
        }
    }
    pub fn sprite_with_record(
        &self,
        role: &str,
        scene: &str,
        appearance: &Value,
        record: &Value,
    ) -> Option<&Sprite> {
        let indices = self.by_role.get(role)?;
        Manifest::best_match(
            indices.iter().map(|&i| &self.manifest.sprites[i]),
            role,
            scene,
            appearance,
            record,
        )
    }
    pub fn image(&self, id: &str) -> Option<&Image> {
        self.manifest.images.get(*self.by_id.get(id)?)
    }
    pub(crate) fn generated(manifest: Manifest, blobs: Blobs, linked: Linked) -> Result<Self> {
        manifest.validate()?;
        let mut catalog = Self::new(manifest);
        for image in &catalog.manifest.images {
            ensure!(
                image.length > 0 && image.offset.checked_add(image.length).is_some_and(|end| end <= blobs.length),
                "Invalid generated image range"
            );
            catalog.sources.insert(image.sha256.clone(), (image.offset, usize::try_from(image.length)?));
        }
        catalog.linked = linked;
        catalog.generated = Some(Arc::new(std::sync::Mutex::new(blobs.file)));
        Ok(catalog)
    }
    pub(crate) fn write_cache<W: Write + Seek>(&self, writer: &mut Writer<W>) -> Result<()> {
        let mut images = self.generated.as_ref().context("Expected generated artwork")?
            .lock().map_err(|_| anyhow::anyhow!("Generated artwork unavailable"))?;
        writer.manifest(&self.manifest)?;
        images.rewind()?;
        writer.stream(3, &mut *images)
    }
    pub(crate) fn cached(mut c: Container, linked: Linked) -> Result<Self> {
        let mut catalog = catalog_inner(&mut c, true)?.context("Missing cached artwork")?;
        catalog.linked = linked;
        catalog.cached = Some(Arc::new(Cached(std::sync::Mutex::new(c))));
        Ok(catalog)
    }
    pub fn load(&self, c: &mut Container, hash: &str) -> Result<Vec<u8>> {
        let &(offset, length) = self.sources.get(hash).context("Missing artwork source")?;
        if let Some(file) = &self.cached {
            let mut cache = file.0.lock().map_err(|_| anyhow::anyhow!("Cached artwork unavailable"))?;
            return checked_image(&mut cache, hash, offset, length);
        }
        if let Some(file) = &self.generated {
            let mut file = file.lock().map_err(|_| anyhow::anyhow!("Generated artwork unavailable"))?;
            file.seek(SeekFrom::Start(offset))?;
            let mut bytes = vec![0; length];
            file.read_exact(&mut bytes)?;
            return verify_image(bytes, hash);
        }
        if offset == crate::vanilla::SHARED {
            return self
                .shared
                .as_ref()
                .context("Resource pack unavailable")?
                .read(hash, length);
        }
        checked_image(c, hash, offset, length)
    }
}
fn checked_image(c: &mut Container, hash: &str, offset: u64, length: usize) -> Result<Vec<u8>> {
    verify_image(read_asset(c, offset, length)?, hash)
}
fn verify_image(data: Vec<u8>, hash: &str) -> Result<Vec<u8>> {
    ensure!(
        (data.starts_with(b"\x89PNG\r\n\x1a\n") || data.starts_with(SHEET))
            && hex(&Sha256::digest(&data)) == hash,
        "Artwork hash or format signature mismatch"
    );
    Ok(data)
}
// A range reader never allocates from a file-supplied manifest length.
// Physical frames are decoded and CRC checked by Container as usual.
struct ManifestInput<'a> {
    c: &'a mut Container,
    at: u64,
    remaining: u64,
}
impl Read for ManifestInput<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self
            .remaining
            .min(buf.len() as u64)
            .min(crate::container::MAX_FRAME as u64) as usize;
        if n == 0 {
            return Ok(0);
        }
        let part = self
            .c
            .read_stream(2, self.at, n)
            .map_err(std::io::Error::other)?;
        buf[..n].copy_from_slice(&part);
        self.at += n as u64;
        self.remaining -= n as u64;
        Ok(n)
    }
}
pub fn catalog(c: &mut Container) -> Result<Option<Catalog>> {
    catalog_inner(c, false)
}
fn catalog_inner(c: &mut Container, embedded_only: bool) -> Result<Option<Catalog>> {
    if c.lengths[2] == 0 {
        return Ok(None);
    }
    let (manifest, start) = read_manifest(c)?;
    if embedded_only {
        ensure!(
            manifest.playback.is_none() && manifest.art_pack.is_none()
                && manifest.images.iter().all(|i| i.offset != crate::vanilla::SHARED)
                && manifest.movies.values().chain(manifest.scenes.iter().filter_map(|s| s.world.as_ref()))
                    .all(|w| w.shared_shapes.is_empty()),
            "Expected self-contained cached artwork"
        );
    }
    unpack_catalog(c, manifest, start).map(Some)
}

// Compact copy must see the original recipe and attachments before they
// become a generated catalog. Share the exact bounds and validation here.
pub(crate) fn read_manifest(c: &mut Container) -> Result<(Manifest, u64)> {
    let len = c.lengths[2];
    ensure!(len >= 4, "Incomplete asset stream");
    let short = crate::container::u32le(&c.read_stream(2, 0, 4)?, 0);
    let (at, n) = if short == 0 {
        ensure!(len >= 12, "Incomplete extended manifest header");
        (12u64, crate::container::u64le(&c.read_stream(2, 4, 8)?, 0))
    } else {
        (4u64, u64::from(short))
    };
    ensure!(n > 0 && n <= len - at, "Invalid asset manifest length");
    let start = at + n;
    let manifest: Manifest = serde_json::from_reader(std::io::BufReader::with_capacity(
        CHUNK,
        ManifestInput {
            c,
            at,
            remaining: n,
        },
    ))?;
    if manifest.playback.is_some() {
        ensure!(n <= 1024 * 1024, "Invalid pack-backed artwork manifest");
        manifest.validate()?;
    }
    Ok((manifest, start))
}

pub(crate) fn unpack_catalog(
    c: &mut Container,
    mut manifest: Manifest,
    start: u64,
) -> Result<Catalog> {
    let len = c.lengths[2];
    if let Some(playback) = manifest.playback.take() {
        return playback.open(c, start);
    }
    let counters = crate::vanilla::resolve(&mut manifest)?;
    manifest.validate()?;
    let mut catalog = Catalog::new(manifest);
    catalog.linked = counters;
    let mut ranges = BTreeMap::new();
    for img in &catalog.manifest.images {
        if img.offset == crate::vanilla::SHARED {
            ensure!(
                img.file.is_empty() && img.sha256.len() == 64 && img.length > 0,
                "Invalid shared image"
            );
            if catalog.shared.is_none() {
                catalog
                    .linked
                    .packs
                    .insert(catalog.manifest.art_pack.context("Missing pack identity")?);
                catalog.shared = Some(crate::vanilla::Pack::installed(
                    catalog.manifest.art_pack.context("Missing pack identity")?,
                )?);
            }
            let size = usize::try_from(img.length)?;
            catalog.shared.as_ref().unwrap().read(&img.sha256, size)?;
            catalog
                .sources
                .insert(img.sha256.clone(), (crate::vanilla::SHARED, size));
            continue;
        }
        ensure!(
            img.file.is_empty()
                && img.sha256.len() == 64
                && img.length > 0
                && img
                    .offset
                    .checked_add(img.length)
                    .is_some_and(|end| end <= len - start),
            "Invalid bundled image location"
        );
        let pos = (start + img.offset, usize::try_from(img.length)?);
        if let Some(old) = ranges.insert(pos.0, (pos.1, &img.sha256)) {
            ensure!(
                old == (pos.1, &img.sha256),
                "Conflicting duplicate artwork location"
            );
        }
    }
    // Verify unique ranges in file order. Legacy bundles can have identical
    // content stored at separate offsets. Check both before sharing the handle.
    let mut end = start;
    for (offset, (size, hash)) in ranges {
        ensure!(offset >= end, "Overlapping artwork ranges");
        checked_image(c, hash, offset, size)?;
        end = offset + size as u64;
        catalog
            .sources
            .entry(hash.clone())
            .or_insert((offset, size));
    }
    Ok(catalog)
}
/// Explicit in-memory export for clients that want all PNGs. Studio and the
/// automatic importer use the streaming catalog instead.
pub fn read(container: &mut Container) -> Result<Option<Bundle>> {
    let Some(index) = catalog(container)? else {
        return Ok(None);
    };
    let mut png = BTreeMap::new();
    for hash in index.sources.keys() {
        png.insert(hash.clone(), index.load(container, hash)?);
    }
    Ok(Some(Bundle {
        manifest: index.manifest,
        png,
    }))
}

// Query the destination volume before creating a second recording. The
// plugin uses the same reserve. Fail closed if Windows cannot report space.
#[cfg(windows)]
pub(crate) fn room(dir: &Path, bytes: u64) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(
            dir: *const u16,
            available: *mut u64,
            total: *mut u64,
            free: *mut u64,
        ) -> i32;
    }
    let path: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    // SAFETY: the path is NUL terminated, available points to a live u64
    // and both unused out parameters are optional.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    ensure!(ok != 0, "Could not check free space for artwork");
    ensure!(
        free >= bytes.saturating_add(1 << 30),
        "Insufficient space for artwork and the 1 GiB reserve"
    );
    Ok(())
}
#[cfg(not(windows))]
pub(crate) fn room(_dir: &Path, _bytes: u64) -> Result<()> {
    Ok(())
}

/// Keep small imports in RAM, then spool to an automatically removed temporary
/// file. PNG offsets are 64-bit and never depend on the output buffer size.
pub(crate) struct Blobs {
    file: tempfile::SpooledTempFile,
    length: u64,
}
impl Default for Blobs {
    fn default() -> Self {
        Self {
            file: tempfile::spooled_tempfile(4 * 1024 * 1024),
            length: 0,
        }
    }
}
impl Blobs {
    pub(crate) fn push(&mut self, data: &[u8]) -> Result<u64> {
        ensure!(!data.is_empty(), "Invalid individual PNG size");
        let offset = self.length;
        let end = offset
            .checked_add(data.len() as u64)
            .context("Artwork offset overflow")?;
        if end > 4 * 1024 * 1024
            && (offset <= 4 * 1024 * 1024 || offset / (8 << 20) != end / (8 << 20))
        {
            room(&std::env::temp_dir(), end - offset + (8 << 20))?;
        }
        self.file.seek(SeekFrom::Start(offset))?;
        self.file
            .write_all(data)
            .context("Could not spool artwork, check free disk space")?;
        self.length = end;
        Ok(offset)
    }
}
/// Create a new session without changing the original gameplay/RNG stream bytes.
pub fn bundle(input: &Path, manifest: &Path, output: &Path) -> Result<()> {
    bundle_many(input, &[manifest], output)
}
pub fn bundle_many(input: &Path, manifests: &[&Path], output: &Path) -> Result<()> {
    ensure!(!manifests.is_empty(), "Select at least one manifest");
    let mut combined = Manifest {
        version: 1,
        ..Default::default()
    };
    let mut blobs = Blobs::default();
    let mut unique = BTreeMap::new();
    for (index, manifest) in manifests.iter().enumerate() {
        let mut m: Manifest =
            serde_json::from_reader(std::io::BufReader::new(File::open(manifest)?))?;
        m.validate()?;
        let parent = manifest.parent().unwrap_or(Path::new(".")).canonicalize()?;
        for image in &mut m.images {
            image.id = format!("{index}:{}", image.id);
        }
        for scene in &mut m.scenes {
            for layer in &mut scene.layers {
                layer.image = format!("{index}:{}", layer.image);
            }
        }
        for sprite in &mut m.sprites {
            sprite.image = format!("{index}:{}", sprite.image);
            if let Some(id) = &mut sprite.animation {
                *id += combined.animations.len();
            }
        }
        for film in &mut m.animations {
            for pose in film.poses.values_mut() {
                for tile in pose
                    .tiles
                    .values_mut()
                    .chain(
                        pose.layers
                            .values_mut()
                            .flatten()
                            .flat_map(|l| l.images.values_mut()),
                    )
                    .chain(pose.bursts.values_mut().flatten())
                    .chain(pose.left_buttons.values_mut())
                {
                    tile.sheet = format!("{index}:{}", tile.sheet);
                }
            }
        }
        for image in &mut m.images {
            ensure!(
                !image.file.is_empty(),
                "Input manifest requires PNG file paths"
            );
            let path = parent.join(&image.file).canonicalize()?;
            ensure!(
                path.starts_with(&parent),
                "Artwork must be inside the manifest folder"
            );
            let b = std::fs::read(&path)?;
            ensure!(
                b.starts_with(b"\x89PNG\r\n\x1a\n"),
                "Only static PNG artwork is supported"
            );
            image.sha256 = hex(&Sha256::digest(&b));
            image.length = b.len() as u64;
            image.offset = if let Some(&pos) = unique.get(&image.sha256) {
                pos
            } else {
                let pos = blobs.push(&b)?;
                unique.insert(image.sha256.clone(), pos);
                pos
            };
            image.file.clear();
        }

        if let Some(font) = m.screen_font {
            ensure!(combined.screen_font.as_ref().is_none_or(|old| old == &font), "Different screen fonts");
            combined.screen_font = Some(font);
        }
        for (key, value) in m.field_strings {
            if let Some(old) = combined.field_strings.insert(key, value.clone()) {
                ensure!(old == value, "Conflicting localization records");
            }
        }
        combined.images.extend(m.images);
        combined.sprites.extend(m.sprites);
        combined.animations.extend(m.animations);
        for scene in m.scenes {
            if let Some(existing) = combined.scenes.iter_mut().find(|s| s.name == scene.name) {
                existing.layers.extend(scene.layers);
                existing.lines.extend(scene.lines);
                existing.points.extend(scene.points);
                existing.source = format!("{}; {}", existing.source, scene.source);
            } else {
                combined.scenes.push(scene);
            }
        }
    }
    let mut container = Container::open(input)?;
    if combined.scenes.is_empty()
        && !combined.sprites.is_empty()
        && let Some(mut existing) = catalog(&mut container)?
    {
        // A sprite-only import replaces sprite rules while preserving all
        // embedded backgrounds and geometry, including automated imports.
        combined.scenes = std::mem::take(&mut existing.manifest.scenes);
        let ids: BTreeMap<_, _> = existing.manifest
            .images
            .iter()
            .map(|i| (i.id.as_str(), i.sha256.as_str()))
            .collect();
        for scene in &mut combined.scenes {
            for layer in &mut scene.layers {
                let hash = ids[layer.image.as_str()];
                let &(_, length) = existing.sources.get(hash).context("Missing embedded layer")?;
                let offset = if let Some(&pos) = unique.get(hash) {
                    pos
                } else {
                    let image = existing.load(&mut container, hash)?;
                    let pos = blobs.push(&image)?;
                    unique.insert(hash.to_owned(), pos);
                    pos
                };
                layer.image = format!("scene-{hash}");
                if !combined.images.iter().any(|image| image.id == layer.image) {
                    combined.images.push(Image {
                        id: layer.image.clone(),
                        offset,
                        length: length as u64,
                        sha256: hash.into(),
                        file: String::new(),
                    });
                }
            }
        }
    }
    write_embedded(&mut container, &combined, &mut blobs, output)
}
pub(crate) fn write_embedded(
    container: &mut Container,
    m: &Manifest,
    blobs: &mut Blobs,
    output: &Path,
) -> Result<()> {
    ensure!(
        container.clean,
        "Close the game before bundling a complete recording"
    );
    ensure!(!output.exists(), "Output must be a new file");
    m.validate()?;
    let dir = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let recording_size = container.recording_size();
    if let Some(size) = recording_size {
        let art = blobs.length;
        room(
            dir,
            size.saturating_add(art)
                .saturating_add(art.div_ceil(CHUNK as u64) * 32 + 128),
        )?;
    }
    let mut temp = tempfile::Builder::new()
        .prefix(".cct-art-")
        .tempfile_in(dir)?;
    {
        let mut w = Writer::with_assets(std::io::BufWriter::new(temp.as_file_mut()))?;
        if recording_size.is_some() {
            w.copy_recording(container)?;
        } else {
            for stream in 0..2 {
                let mut pos = 0;
                while pos < container.lengths[stream] {
                    let n = (container.lengths[stream] - pos)
                        .min(crate::container::MAX_FRAME as u64)
                        as usize;
                    w.frame_at_level(
                        stream as u32 + 1,
                        &container.read_stream(stream, pos, n)?,
                        5,
                    )?;
                    pos += n as u64;
                }
            }
        }
        w.manifest(m)?;
        room(dir, blobs.length)?;
        blobs.file.rewind()?;
        w.stream(3, (&mut blobs.file).take(blobs.length))?;
        w.finish()?;
    }
    temp.persist_noclobber(output)
        .context("Cannot publish artwork copy")?;
    Ok(())
}
pub fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let f = File::open(path)?;
    ensure!(
        f.metadata()?.len() <= limit,
        "File exceeds import size limit"
    );
    let mut b = Vec::new();
    f.take(limit + 1).read_to_end(&mut b)?;
    ensure!(b.len() as u64 <= limit, "File grew beyond limit");
    Ok(b)
}
/// Read decrypted native PDAG/GADP collision data. Child indices are retained in source only;
/// the viewer draws each segment once and never executes collision or ActionScript logic.
pub fn pdag(bytes: &[u8], name: String) -> Result<Scene> {
    ensure!(
        bytes.len() >= 20 && matches!(&bytes[..4], b"GADP" | b"PDAG"),
        "Expected decrypted PDAG/GADP"
    );
    let be = &bytes[..4] == b"PDAG";
    let word = |at: usize| {
        let b: [u8; 4] = bytes[at..at + 4].try_into().unwrap();
        if be {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        }
    };
    let count = word(16) as usize;
    ensure!(
        count.is_multiple_of(8) && 20 + count * 4 <= bytes.len(),
        "Invalid BSP length"
    );
    let f = |at| f32::from_bits(word(at)) as f64;
    let mut s = Scene {
        name,
        source: "native PDAG collision geometry".into(),
        ..Default::default()
    };
    for i in 0..count / 8 {
        let p = 20 + i * 32;
        let values: Vec<_> = (0..8).map(|j| f(p + j * 4)).collect();
        ensure!(coords(&values), "Invalid BSP values");
        s.lines.push(Line {
            a: [values[1], values[2]],
            b: [values[3], values[4]],
            kind: values[5] as i32,
            label: format!("BSP {}", values[0]),
        });
    }
    for p in (20 + count * 4..bytes.len().saturating_sub(11)).step_by(12) {
        let xy = [f(p), f(p + 4)];
        let state = f(p + 8);
        if xy == [0., 0.] && state == 0. {
            return Ok(s);
        }
        ensure!(coords(&xy) && state.is_finite(), "Invalid waypoint");
        s.points.push(Point {
            xy,
            label: format!("Waypoint {}", s.points.len()),
        });
    }
    anyhow::bail!("BSP waypoint terminator missing")
}
pub fn import_pdag(path: &Path, scene: String, output: &Path) -> Result<()> {
    let s = pdag(&read_limited(path, 16 * 1024 * 1024)?, scene)?;
    let m = Manifest {
        version: 1,
        scenes: vec![s],
        ..Default::default()
    };
    m.validate()?;
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?;
    f.write_all(&serde_json::to_vec_pretty(&m)?)?;
    Ok(())
}

/// Independent, lossless pages. The straight-alpha conversion is identical
/// to Pixmap::into_png, so old and new pages produce the same RGBA in Studio.
const SHEET: &[u8; 8] = b"CTPIX001";
pub(crate) fn encode_sheet(p: vello_cpu::Pixmap) -> Result<Vec<u8>> {
    let mut data = SHEET.to_vec();
    data.extend(p.width().to_le_bytes());
    data.extend(p.height().to_le_bytes());
    let (channels, bytes) = match p.try_take_rgb8(vello_cpu::peniko::ImageAlphaType::Alpha) {
        vello_cpu::Pixels::Rgb8(b) => (3, b),
        vello_cpu::Pixels::Rgba8(b) => (4, b),
    };
    data.push(channels);
    data.extend(zstd::bulk::compress(&bytes, 5)?);
    Ok(data)
}
pub fn unpack_sheet(data: &[u8]) -> Result<Option<(u32, u32, Vec<u8>)>> {
    if !data.starts_with(SHEET) {
        return Ok(None);
    }
    ensure!(data.len() > 13, "Truncated animation page");
    let w = u16::from_le_bytes([data[8], data[9]]) as u32;
    let h = u16::from_le_bytes([data[10], data[11]]) as u32;
    let channels = data[12] as usize;
    ensure!(
        w > 0 && h > 0 && w <= 1024 && h <= 1024 && matches!(channels, 3 | 4),
        "Invalid animation dimensions"
    );
    let n = w as usize * h as usize * channels;
    let bytes = zstd::bulk::decompress(&data[13..], n)?;
    ensure!(bytes.len() == n, "Truncated animation pixels");
    let pixels = if channels == 3 {
        bytes
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect()
    } else {
        bytes
    };
    Ok(Some((w, h, pixels)))
}
#[cfg(test)]
#[test]
fn pages_keep_rgba_and_check_lengths() {
    let mut pix = vello_cpu::Pixmap::new(3, 2);
    pix.data_mut()[1] = vello_cpu::peniko::color::PremulRgba8 {
        r: 44,
        g: 1,
        b: 17,
        a: 77,
    };
    let mut page = encode_sheet(pix).unwrap();
    let (w, h, rgba) = unpack_sheet(&page).unwrap().unwrap();
    assert_eq!((w, h, rgba.len()), (3, 2, 24));
    assert_eq!(rgba[7], 77);
    page.pop();
    assert!(unpack_sheet(&page).is_err());
    page[9] = 255;
    assert!(unpack_sheet(&page).is_err());
}

#[cfg(test)]
mod long_session_tests {
    use super::*;
    use std::io::Cursor;
    #[test]
    fn large_manifest_round_trip_without_large_game_files() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("long.cctlog");
        let mut writer = Writer::new(Vec::new()).unwrap();
        writer
            .frame(1, b"{\"event\":\"tick_end\",\"context\":1,\"tick\":1}\n")
            .unwrap();
        let mut src =
            Container::from_source(Box::new(Cursor::new(writer.finish().unwrap()))).unwrap();
        let manifest = Manifest {
            version: 1,
            script_gaps: vec!["x".repeat(1 << 20); 129],
            ..Default::default()
        };
        write_embedded(&mut src, &manifest, &mut Blobs::default(), &out).unwrap();
        drop(manifest);
        let mut loaded = Container::open(&out).unwrap();
        assert!(loaded.lengths[2] > 128 << 20);
        let c = catalog(&mut loaded).unwrap().unwrap();
        assert_eq!(c.manifest.script_gaps.len(), 129);
        assert!(
            c.manifest
                .script_gaps
                .iter()
                .all(|s| s.len() == 1 << 20 && s.bytes().all(|x| x == b'x'))
        );
    }
    #[test]
    fn extended_manifest_must_fit_verified_stream() {
        let valid = br#"{"version":1}"#;
        for n in [u64::MAX, 0, valid.len() as u64, valid.len() as u64 + 1] {
            let mut w = Writer::with_assets(Vec::new()).unwrap();
            w.frame(1, b"{}\n").unwrap();
            w.frame(3, &[0u8; 4]).unwrap();
            w.frame(3, &n.to_le_bytes()).unwrap();
            w.frame(3, valid).unwrap();
            let mut c = Container::from_source(Box::new(Cursor::new(w.finish().unwrap()))).unwrap();
            assert_eq!(catalog(&mut c).is_ok(), n == valid.len() as u64);
        }
    }
}
