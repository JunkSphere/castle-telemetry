//! A small recording can identify the verified inputs instead of storing the
//! entire render result. Never read paths or execute code from a recording.
use super::{ScreenFont, auto, locate, pak, shapes};
use crate::{
    assets::{self, Catalog, Linked, Manifest},
    container::{Container, hex},
    playback_pages::Pages,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path};

pub(super) enum Inputs<'a> {
    Folder(&'a Path),
    Installed(Option<&'a super::PackPreview>),
    Packed {
        revision: u8,
        movies: BTreeMap<String, Vec<u8>>,
        strings: BTreeMap<u16, String>,
        font: Option<ScreenFont>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Playback {
    revision: u8,
    automatic: bool,
    movies: BTreeMap<String, String>,
    font: Option<String>,
    labels: Option<String>,
    // Older installations may not have the verified English table in a pack.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    labels_inline: BTreeMap<u16, String>,
    // Only missing input pages, in stream order. Locations are never paths.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    attached: BTreeMap<String, u32>,
    result: String,
}

// Hash the logical result, including every generated sheet's SHA-256, without
// allocating a second copy of a potentially large serialized manifest.
fn signature(manifest: &Manifest) -> Result<String> {
    struct Sink(Sha256);
    impl std::io::Write for Sink {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.update(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }
    let mut sink = Sink(Sha256::new());
    serde_json::to_writer(&mut sink, manifest)?;
    Ok(hex(&sink.0.finalize()))
}

// Older pack links contain no paint-order flag. Retry at most once, only
// when a stroke preceded a later fill and the full manifest differs.
// Both callers still require verify_result before accepting the candidate.
fn prepare_for_signature<T>(
    expected: &str,
    mut prepare: impl FnMut() -> Result<(auto::Builder, T)>,
) -> Result<(auto::Builder, T)> {
    let (current, changed) = shapes::rebuild_order(false, &mut prepare);
    let current = current?;
    if changed && signature(&current.0.manifest)? != expected {
        drop(current);
        return shapes::rebuild_order(true, prepare).0;
    }
    Ok(current)
}

impl Playback {
    pub(super) fn from_index(index: crate::playback_pages::MovieIndex) -> Self {
        Self {
            revision: 3, automatic: true, movies: index.movies, font: index.font,
            labels: index.labels, labels_inline: BTreeMap::new(), attached: BTreeMap::new(), result: String::new(),
        }
    }

    pub(super) fn inputs(&self, pages: &mut Pages) -> Result<(Inputs<'static>, Linked)> {
        self.with_attached(pages, &BTreeMap::new())
    }

    fn with_attached(&self, pages: &mut Pages, extra: &BTreeMap<String, Vec<u8>>) -> Result<(Inputs<'static>, Linked)> {
        ensure!(extra.len() == self.attached.len() && extra.iter().all(|(digest, bytes)| {
            self.attached.get(digest).is_some_and(|len| *len as usize == bytes.len())
                && hex(&Sha256::digest(bytes)) == *digest
        }), "Missing or corrupt supplemental artwork");
        ensure!((1..=4).contains(&self.revision) && (1..=1024).contains(&self.movies.len()),
            "Unsupported playback resource list");
        ensure!(self.labels_inline.len() <= 1214 && (self.labels.is_none() || self.labels_inline.is_empty()),
            "Invalid playback text table");
        let mut linked = Linked::default();
        let mut total = 0usize;
        let mut read = |hash: &str, limit| -> Result<Vec<u8>> {
            let bytes = if let Some(bytes) = extra.get(hash) {
                ensure!(bytes.len() <= limit, "Oversized supplemental page");
                bytes.clone()
            } else {
                let (pack, bytes) = pages.find(hash, limit)?;
                linked.packs.insert(pack);
                linked.playback_inputs += 1;
                linked.bytes += bytes.len();
                bytes
            };
            total += bytes.len();
            ensure!(total <= 512 * 1024 * 1024, "Playback resources exceed the session limit");
            Ok(bytes)
        };
        let mut movies = BTreeMap::new();
        for (name, digest) in &self.movies {
            ensure!(locate::key(name), "Invalid movie identifier");
            movies.insert(name.clone(), read(digest, pak::LIMIT)?);
        }
        let font = self.font.as_ref().map(|key| -> Result<ScreenFont> {
            let font: ScreenFont = serde_json::from_slice(&read(key, 12 * 1024 * 1024)?)?;
            ensure!(font.unpack().is_some(), "Invalid packed font");
            Ok(font)
        }).transpose()?;
        let strings = if let Some(key) = &self.labels {
            serde_json::from_slice(&read(key, 1024 * 1024)?)?
        } else {
            self.labels_inline.clone()
        };
        Ok((Inputs::Packed { revision: self.revision, movies, strings, font }, linked))
    }

    fn match_pages(
        builder: &auto::Builder,
        data: &locate::Library,
        strings: &BTreeMap<u16, String>,
        automatic: bool,
        pages: &mut Pages,
    ) -> Result<(Self, Linked, assets::Blobs)> {
        let hash = |bytes: Vec<u8>| hex(&Sha256::digest(bytes));
        let mut playback = Self {
            revision: if builder.needs_frost_poses { 4 } else if builder.needs_actor_movies { 3 }
                else if builder.needs_stage_scan { 2 } else { 1 },
            automatic,
            movies: data.inputs()?,
            font: builder.manifest.screen_font.as_ref().map(serde_json::to_vec).transpose()?.map(hash),
            labels: None,
            labels_inline: BTreeMap::new(),
            attached: BTreeMap::new(), result: String::new(),
        };
        if !strings.is_empty() {
            let key = hash(serde_json::to_vec(strings)?);
            if pages.lookup(&key, 1024 * 1024).is_some() {
                playback.labels = Some(key);
            } else {
                playback.labels_inline = strings.clone();
            }
        }
        // Missing pages must be the very bytes used during generation. Resolve
        // duplicate names by captured digest, never from a path supplied by a log.
        let mut extra = BTreeMap::new();
        let mut size = 0usize;
        for (stem, digest) in &playback.movies {
            if !extra.contains_key(digest) && pages.lookup(digest, pak::LIMIT).is_none() {
                let mut target = locate::Target::default();
                target.hashes.insert(digest.clone());
                let (bytes, actual) = data.read(stem, &target, false)?;
                ensure!(actual == *digest, "Movie changed during generation");
                size += bytes.len();
                ensure!(size <= 512 * 1024 * 1024, "Supplemental resources exceed the session limit");
                extra.insert(digest.clone(), bytes);
            }
        }
        if let Some(key) = &playback.font
            && pages.lookup(key, 12 * 1024 * 1024).is_none()
        {
            let font = builder.manifest.screen_font.as_ref().context("Missing screen font")?;
            extra.insert(key.clone(), serde_json::to_vec(font)?);
        }
        let mut blobs = assets::Blobs::default();
        for (key, bytes) in &extra {
            playback.attached.insert(key.clone(), u32::try_from(bytes.len())?);
            blobs.push(bytes)?;
        }
        // Also verify the exact pack indexes, sizes, digests and bounds as a reader.
        let (_, linked) = playback.with_attached(pages, &extra)?;
        ensure!(linked.playback_inputs > 0, "No matching playback resources");
        playback.result = signature(&builder.manifest)?;
        ensure!(serde_json::to_vec(&playback)?.len() < 1000 * 1024, "Playback resource list too large");
        Ok((playback, linked, blobs))
    }

    pub(super) fn compact(
        builder: &mut auto::Builder,
        data: &locate::Library,
        strings: &BTreeMap<u16, String>,
        automatic: bool,
    ) -> Result<()> {
        let mut pages = Pages::installed();
        builder.manifest.validate()?;
        if !pages.is_empty()
            && let Ok((playback, linked, blobs)) = Self::match_pages(builder, data, strings, automatic, &mut pages)
        {
            builder.report.details.push(format!(
                "Linked {} verified pack resources and included {} missing resources. Share this copy with people who have the same packs.",
                linked.playback_inputs, playback.attached.len() + usize::from(!playback.labels_inline.is_empty())
            ));
            builder.manifest = Manifest { version: 1, playback: Some(playback), ..Default::default() };
            builder.blobs = blobs;
        } else {
            let links = crate::vanilla::link_available_shapes(&mut builder.manifest, &mut pages);
            builder.report.details.push(if links.count > 0 {
                format!("Linked {} verified shapes. Other artwork is embedded. Keep matching packs installed.", links.count)
            } else {
                "No matching pack resources. Saved self-contained artwork.".into()
            });
        }
        Ok(())
    }

    fn attachments(&self, c: &mut Container, start: u64) -> Result<BTreeMap<String, Vec<u8>>> {
        let mut at = start;
        let mut extra = BTreeMap::new();
        let required = self.movies.values().chain(self.font.iter()).collect::<std::collections::BTreeSet<_>>();
        for (digest, &len) in &self.attached {
            ensure!(required.contains(digest) && len > 0 && (len as usize) <= pak::LIMIT.max(12 << 20),
                "Unexpected supplemental resource");
            let end = at.checked_add(u64::from(len)).context("Supplemental range overflow")?;
            ensure!(end <= c.lengths[2] && end - start <= 512 << 20, "Invalid supplemental artwork range");
            extra.insert(digest.clone(), assets::read_asset(c, at, len as usize)?);
            at = end;
        }
        ensure!(at == c.lengths[2], "Unreferenced supplemental data");
        Ok(extra)
    }

    fn rebuild(
        &self,
        c: &mut Container,
        extra: &BTreeMap<String, Vec<u8>>,
        mut progress: impl FnMut(&str),
    ) -> Result<Catalog> {
        let (rebuilt, linked) = prepare_for_signature(&self.result, || {
            let (inputs, linked) = self.with_attached(&mut Pages::installed(), extra)
                .context("This recording requires matching resource packs with playback data")?;
            Ok((auto::prepare(c, inputs, self.automatic, false, &mut progress)?, linked))
        })?;
        self.verify_result(&rebuilt.manifest)?;
        Catalog::generated(rebuilt.manifest, rebuilt.blobs, linked)
    }

    fn verify_result(&self, rebuilt: &Manifest) -> Result<()> {
        ensure!(signature(rebuilt)? == self.result,
            "Rebuilt artwork differs from the original. Use the matching Studio version and packs or a self-contained copy.");
        Ok(())
    }

    pub(crate) fn open(self, c: &mut Container, start: u64) -> Result<Catalog> {
        let extra = self.attachments(c, start)?;
        self.rebuild(c, &extra, |_| {})
    }

    // An existing recipe may use just a few custom movie pages. Unmatched
    // pages stay inline, in digest order. Even a damaged attachment cannot
    // silently be replaced with a different page carrying its claimed hash.
    fn link_matching(
        &mut self,
        extra: &mut BTreeMap<String, Vec<u8>>,
        pages: &mut Pages,
    ) -> Result<bool> {
        let before = extra.len();
        extra.retain(|digest, bytes| {
            pages.lookup(digest, bytes.len()).is_none_or(|(_, page)| page != *bytes)
        });
        self.attached.retain(|digest, _| extra.contains_key(digest));
        if self.labels.is_none() && (1..=1214).contains(&self.labels_inline.len()) {
            let bytes = serde_json::to_vec(&self.labels_inline)?;
            let digest = hex(&Sha256::digest(&bytes));
            if pages.lookup(&digest, 1024 * 1024).is_some_and(|(_, page)| page == bytes) {
                self.labels_inline.clear();
                self.labels = Some(digest);
                return Ok(true);
            }
        }
        Ok(before != extra.len())
    }

    /// Produce a regular, versioned playback recipe. No game folder fallback,
    /// mod estimates or visual substitutions are allowed here. Compare the
    /// complete result, including scripts, geometry and every image digest.
    pub(crate) fn compact_demo(
        c: &mut Container,
        mut progress: impl FnMut(&str),
    ) -> Result<(Manifest, Vec<Vec<u8>>)> {
        let (mut source, start) = assets::read_manifest(c)?;
        let (recipe, remaining) = if let Some(mut recipe) = source.playback.take() {
            let mut extra = recipe.attachments(c, start)?;
            ensure!(recipe.link_matching(&mut extra, &mut Pages::installed())?,
                "No additional artwork matches the installed packs.");
            recipe.rebuild(c, &extra, progress)?;
            (recipe, extra.into_values().collect())
        } else {
            // Validate all original images before releasing the large catalog.
            let original = assets::unpack_catalog(c, source, start)?;
            let expected = signature(&original.manifest)?;
            drop(original);
            let (rebuilt, mut recipe) = prepare_for_signature(&expected, || {
                let mut rebuilt = auto::prepare(c, Inputs::Installed(None), true, false, &mut progress)?;
                let recipe = rebuilt.installed_recipe.take().context("No verified playback recipe")?;
                Ok((rebuilt, recipe))
            })?;
            recipe.result = expected;
            match recipe.verify_result(&rebuilt.manifest) {
                Ok(()) if rebuilt.needs_frost_poses => recipe.revision = 4,
                Err(_) if rebuilt.needs_frost_poses => {
                    // A pre-0.9.5 embedded Demo may omit the inactive poses.
                    // Only link it if revision 3 reproduces its entire catalog.
                    drop(rebuilt);
                    recipe.rebuild(c, &BTreeMap::new(), progress)?;
                }
                result => result?,
            }
            (recipe, Vec::new())
        };
        let manifest = Manifest { version: 1, playback: Some(recipe), ..Default::default() };
        manifest.validate()?;
        // Writer::manifest adds eight leading whitespace bytes to short headers.
        ensure!(serde_json::to_vec(&manifest)?.len() + 8 <= 1024 * 1024,
            "Playback resource list too large");
        Ok((manifest, remaining))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{container::Writer, vanilla::{Edition, Pack}};
    use std::{fs, io::Cursor};

    #[test]
    fn linked_images_accept_only_an_exact_current_or_legacy_match() -> Result<()> {
        use crate::artwork::{movie::Movie, render};
        let draw = || -> Result<(auto::Builder, ())> {
            let mut movie = Movie::default();
            movie.shapes.insert(1, shapes::overlapping_styles());
            let mut builder = auto::Builder::default();
            builder.manifest.version = 1;
            builder.sheet("motion-0".into(), render::sprite(&movie, 1, 0, 98)?.png)?;
            Ok((builder, ()))
        };
        let current = signature(&draw()?.0.manifest)?;
        let (legacy, _) = shapes::rebuild_order(true, draw);
        let legacy = signature(&legacy?.0.manifest)?;
        assert_ne!(current, legacy);
        let mut recipe = Playback::from_index(Default::default());
        for (expected, attempts, accepted) in [
            (current, 1, true),
            (legacy, 2, true),
            ("00".repeat(32), 2, false),
        ] {
            recipe.result = expected;
            let mut calls = 0;
            let (candidate, ()) = prepare_for_signature(&recipe.result, || {
                calls += 1;
                draw()
            })?;
            assert_eq!(calls, attempts);
            assert_eq!(recipe.verify_result(&candidate.manifest).is_ok(), accepted);
        }
        Ok(())
    }

    #[test]
    fn playback_recipe_requires_a_verified_movie_and_preserves_both_streams() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let data = dir.path().join("data");
        fs::create_dir_all(data.join("levels"))?;
        let movie = b"synthetic movie input";
        fs::write(data.join("levels/map.pak"), movie)?;
        let targets = BTreeMap::from([("map".to_owned(), locate::Target::default())]);
        let library = locate::Library::open(&data, &targets)?;
        let (_, key) = library.read("map", &targets["map"], false)?;
        let mut index = b"CCTVAN01".to_vec();
        index.extend(1u32.to_le_bytes());
        index.extend(Sha256::digest(movie));
        index.extend((movie.len() as u32).to_le_bytes());
        let hash = Sha256::digest(&index);
        index.extend(movie);
        let pack_path = dir.path().join("test.cctpack");
        fs::write(&pack_path, index)?;
        let mut pages = Pages::from_pack(Edition::Mod(hash.into()), Pack::open(&pack_path, &hex(&hash))?);
        let mut builder = auto::Builder::default();
        builder.manifest.version = 1;
        let mut pixels = b"CTPIX001".to_vec();
        pixels.extend([1, 0, 1, 0, 4]);
        pixels.extend(zstd::bulk::compress(&[10, 20, 30, 255], 5)?);
        builder.sheet("motion-0".into(), pixels.clone())?;
        let (recipe, linked, _) = Playback::match_pages(&builder, &library, &BTreeMap::new(), true, &mut pages)?;
        assert_eq!(linked.playback_inputs, 1);
        assert_eq!(recipe.movies["map"], key);
        assert_eq!(recipe.revision, 1);
        builder.needs_stage_scan = true;
        let (mut expanded, _, _) = Playback::match_pages(&builder, &library, &BTreeMap::new(), true, &mut pages)?;
        assert!(matches!(expanded.inputs(&mut pages)?.0, Inputs::Packed { revision: 2, .. }));
        builder.needs_actor_movies = true;
        let (current, _, _) = Playback::match_pages(&builder, &library, &BTreeMap::new(), true, &mut pages)?;
        assert!(matches!(current.inputs(&mut pages)?.0, Inputs::Packed { revision: 3, .. }));
        builder.needs_frost_poses = true;
        let (frost, _, _) = Playback::match_pages(&builder, &library, &BTreeMap::new(), true, &mut pages)?;
        assert!(matches!(frost.inputs(&mut pages)?.0, Inputs::Packed { revision: 4, .. }));
        builder.needs_frost_poses = false;
        builder.needs_actor_movies = false;
        expanded.revision = 5;
        assert!(expanded.inputs(&mut pages).is_err());
        builder.needs_stage_scan = false;
        let unique = b"extra mod movie".to_vec();
        fs::write(data.join("levels/level1.pak"), &unique)?;
        let mut targets = targets;
        targets.insert("level1".into(), locate::Target::default());
        let both = locate::Library::open(&data, &targets)?;
        both.read("map", &targets["map"], false)?;
        let (_, hash) = both.read("level1", &locate::Target::default(), false)?;
        let (mixed, links, _) = Playback::match_pages(&builder, &both, &BTreeMap::new(), true, &mut pages)?;
        assert_eq!(links.playback_inputs, 1);
        assert_eq!(mixed.attached, BTreeMap::from([(hash.clone(), unique.len() as u32)]));
        assert!(mixed.inputs(&mut pages).is_err());
        let mut supplied = BTreeMap::from([(hash.clone(), unique)]);
        assert!(mixed.with_attached(&mut pages, &supplied).is_ok());
        supplied.get_mut(&hash).unwrap()[0] ^= 1;
        assert!(mixed.with_attached(&mut pages, &supplied).is_err());
        fs::remove_dir_all(data)?;
        let (Inputs::Packed { movies, .. }, _) = recipe.inputs(&mut pages)? else { panic!() };
        let restored = locate::Library::from_pack(movies);
        assert_eq!(restored.read("map", &targets["map"], true)?.0, movie);
        let mut mismatch = locate::Target::default();
        mismatch.hashes.insert("11".repeat(32));
        assert!(restored.read("map", &mismatch, true).is_err());
        let mut invalid = recipe.clone();
        invalid.movies = BTreeMap::from([("../map".into(), key)]);
        assert!(invalid.inputs(&mut pages).is_err());
        invalid.movies = BTreeMap::from([("map".into(), "aa".repeat(32))]);
        assert!(invalid.inputs(&mut pages).is_err());

        let mut writer = Writer::new(Vec::new())?;
        writer.frame(1, b"events")?;
        writer.frame(2, b"random")?;
        let raw = writer.finish()?;
        let size = raw.len();
        let mut source = Container::from_source(Box::new(Cursor::new(raw)))?;
        let compact = dir.path().join("small.cctlog");
        let manifest = Manifest { version: 1, playback: Some(recipe), ..Default::default() };
        assets::write_embedded(&mut source, &manifest, &mut assets::Blobs::default(), &compact)?;
        let mut small = Container::open(&compact)?;
        assert!(compact.metadata()?.len() < size as u64 + 1024);
        assert_eq!(small.read_stream(0, 0, 6)?, b"events");
        assert_eq!(small.read_stream(1, 0, 6)?, b"random");
        let sheet_hash = builder.manifest.images[0].sha256.clone();
        let cat = Catalog::generated(builder.manifest, builder.blobs, linked)?;
        assert_eq!(cat.load(&mut small, &sheet_hash)?, pixels);
        Ok(())
    }

    #[test]
    fn demo_only_replaces_identical_pages_and_checks_the_whole_result() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let bytes = b"known terrain".to_vec();
        let custom = b"custom enemy".to_vec();
        let key = hex(&Sha256::digest(&bytes));
        let other = hex(&Sha256::digest(&custom));
        let mut raw = b"CCTVAN01".to_vec();
        raw.extend(1u32.to_le_bytes());
        raw.extend(Sha256::digest(&bytes));
        raw.extend((bytes.len() as u32).to_le_bytes());
        let hash = Sha256::digest(&raw);
        raw.extend(&bytes);
        let path = dir.path().join("terrain.cctpack");
        fs::write(&path, raw)?;
        let pack = Pack::open(&path, &hex(&hash))?;
        let mut pages = Pages::from_pack(Edition::Mod(hash.into()), pack);
        let mut result = Manifest { version: 1, ..Default::default() };
        let mut recipe = Playback::from_index(crate::playback_pages::MovieIndex {
            movies: BTreeMap::from([
                ("level".into(), key.clone()), ("enemy".into(), other.clone()),
            ]),
            ..Default::default()
        });
        recipe.result = signature(&result)?;
        recipe.attached = BTreeMap::from([
            (key.clone(), bytes.len() as u32), (other.clone(), custom.len() as u32),
        ]);
        let mut extra = BTreeMap::from([(key.clone(), bytes), (other.clone(), custom)]);
        extra.get_mut(&key).unwrap()[0] ^= 1;
        assert!(!recipe.link_matching(&mut extra, &mut pages)?);
        assert!(recipe.with_attached(&mut pages, &extra).is_err());
        extra.get_mut(&key).unwrap()[0] ^= 1;
        assert!(recipe.link_matching(&mut extra, &mut pages)?);
        assert_eq!(extra.len(), 1);
        assert!(recipe.attached.contains_key(&other) && extra.contains_key(&other));
        assert_eq!(recipe.with_attached(&mut pages, &extra)?.1.playback_inputs, 1);
        assert!(!recipe.link_matching(&mut extra, &mut pages)?);
        recipe.verify_result(&result)?;
        result.script_gaps.push("custom".into());
        assert!(recipe.verify_result(&result).is_err());
        Ok(())
    }

    #[test]
    #[ignore = "Set CT_PACK_DIR to the official resource_packs directory"]
    fn compact_demo_with_vanilla_packs() -> Result<()> {
        let packs = std::path::PathBuf::from(std::env::var_os("CT_PACK_DIR").context("Missing CT_PACK_DIR")?);
        crate::mod_pack::use_helper_installation(packs.parent().context("Invalid pack folder")?.into())?;
        let (_, _, index) = Pages::installed().indexes().into_iter()
            .find(|(_, vanilla, _)| *vanilla).context("Missing Vanilla playback index")?;
        let main = &index.movies["main"];
        let map = &index.movies["map"];
        let mut writer = Writer::new(Vec::new())?;
        writer.frame(1, format!(
            "{{\"event\":\"session\",\"schema\":1,\"demo\":true}}\n\
             {{\"event\":\"actor_source\",\"pak\":\"main\",\"sha256\":\"{main}\"}}\n\
             {{\"event\":\"art_source\",\"scene\":\"map\",\"sha256\":\"{map}\"}}\n\
             {{\"event\":\"tick_end\",\"scene\":\"map\",\"tick\":1}}\n\
             {{\"event\":\"stopped\"}}\n"
        ).as_bytes())?;
        let raw = writer.finish()?;
        let size = raw.len();
        let mut c = Container::from_source(Box::new(Cursor::new(raw)))?;
        let (catalog, _) = crate::artwork::from_packs(&mut c, |_| {})?;
        let dir = tempfile::tempdir()?;
        let input = dir.path().join("bundled.cctlog");
        let output = dir.path().join("linked.cctlog");
        let mut writer = Writer::with_assets(fs::File::create(&input)?)?;
        writer.copy_recording(&mut c)?;
        catalog.write_cache(&mut writer)?;
        writer.finish()?;
        let expected = signature(&catalog.manifest)?;
        drop(catalog);
        let report = crate::compact::copy(&input, &output, |_| {})?;
        eprintln!("Bundled Demo {} bytes, pack-linked Demo {} bytes", input.metadata()?.len(), report.bytes);
        assert!(report.pack_artwork && report.bytes < input.metadata()?.len());
        assert_eq!(report.skipped, 0);
        assert_eq!(report.rng_markers, 0);
        assert_eq!(&fs::read(&input)?[16..size - 32], &fs::read(&output)?[16..size - 32]);
        let mut linked = Container::open(&output)?;
        let restored = assets::catalog(&mut linked)?.context("Missing rebuilt artwork")?;
        assert_eq!(signature(&restored.manifest)?, expected);
        Ok(())
    }

}
