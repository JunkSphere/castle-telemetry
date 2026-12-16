//! A small recording can identify the verified inputs instead of storing the
//! entire render result. Never read paths or execute code from a recording.
use super::{ScreenFont, auto, locate, pak};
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
    Installed,
    Packed {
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

impl Playback {
    pub(super) fn from_index(index: crate::playback_pages::MovieIndex, pages: &mut Pages) -> Result<(Inputs<'static>, Linked)> {
        Self {
            revision: 1, automatic: true, movies: index.movies, font: index.font,
            labels: index.labels, labels_inline: BTreeMap::new(), result: String::new(),
        }.inputs(pages)
    }

    fn inputs(&self, pages: &mut Pages) -> Result<(Inputs<'static>, Linked)> {
        ensure!(self.revision == 1 && (1..=1024).contains(&self.movies.len()),
            "Unsupported playback resource list");
        ensure!(self.labels_inline.len() <= 1214 && (self.labels.is_none() || self.labels_inline.is_empty()),
            "Invalid playback text table");
        let mut linked = Linked::default();
        let mut read = |hash: &str, limit| -> Result<Vec<u8>> {
            let (pack, bytes) = pages.find(hash, limit)?;
            linked.packs.insert(pack);
            linked.playback_inputs += 1;
            linked.bytes += bytes.len();
            ensure!(linked.bytes <= 512 * 1024 * 1024, "Playback resources exceed the session limit");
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
        Ok((Inputs::Packed { movies, strings, font }, linked))
    }

    fn match_pages(
        builder: &auto::Builder,
        data: &locate::Library,
        strings: &BTreeMap<u16, String>,
        automatic: bool,
        pages: &mut Pages,
    ) -> Result<(Self, Linked)> {
        let hash = |bytes: Vec<u8>| hex(&Sha256::digest(bytes));
        let mut playback = Self {
            revision: 1,
            automatic,
            movies: data.inputs()?,
            font: builder.manifest.screen_font.as_ref().map(serde_json::to_vec).transpose()?.map(hash),
            labels: None,
            labels_inline: BTreeMap::new(),
            result: String::new(),
        };
        if !strings.is_empty() {
            let key = hash(serde_json::to_vec(strings)?);
            if pages.lookup(&key, 1024 * 1024).is_some() {
                playback.labels = Some(key);
            } else {
                playback.labels_inline = strings.clone();
            }
        }
        // Check the same pack indexes, sizes, digests and bounds as a reader.
        // A missing movie, ambiguous source or unavailable font means fallback.
        let (_, linked) = playback.inputs(pages)?;
        playback.result = signature(&builder.manifest)?;
        ensure!(serde_json::to_vec(&playback)?.len() < 1000 * 1024, "Playback resource list too large");
        Ok((playback, linked))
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
            && let Ok((playback, linked)) = Self::match_pages(builder, data, strings, automatic, &mut pages)
        {
            builder.report.details.push(format!(
                "Rebuild artwork on open from {} verified pack resources. Keep matching packs installed.",
                linked.playback_inputs
            ));
            builder.manifest = Manifest { version: 1, playback: Some(playback), ..Default::default() };
            builder.blobs = assets::Blobs::default();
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

    pub(crate) fn open(self, c: &mut Container) -> Result<Catalog> {
        let (inputs, linked) = self.inputs(&mut Pages::installed())
            .context("This recording requires matching resource packs with playback data")?;
        let rebuilt = auto::prepare(c, inputs, self.automatic, false, |_| {})?;
        ensure!(signature(&rebuilt.manifest)? == self.result,
            "Rebuilt artwork differs from the original. Use the matching Studio version and packs or a self-contained copy.");
        Catalog::generated(rebuilt.manifest, rebuilt.blobs, linked)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{container::Writer, vanilla::{Edition, Pack}};
    use std::{fs, io::Cursor};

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
        let (recipe, linked) = Playback::match_pages(&builder, &library, &BTreeMap::new(), true, &mut pages)?;
        assert_eq!(linked.playback_inputs, 1);
        assert_eq!(recipe.movies["map"], key);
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
}
