//! Native screen font for edit fields. Store only the coverage plane, the
//! descriptor and the DDS header, using the same compressed stream as shapes.
use super::{
    locate::{Library, Target},
    movie::{Movie, world::vector_bytes},
};
use crate::assets::{self, Manifest};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path, sync::Arc};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScreenFont {
    #[serde(with = "vector_bytes")]
    metrics: Arc<Vec<u8>>,
    #[serde(with = "vector_bytes")]
    page: Arc<Vec<u8>>,
}

impl ScreenFont {
    pub fn load(root: &Path) -> Option<Self> {
        let dir = root.join("fonts");
        let read = |name: &str, limit| {
            let file = dir.join(name);
            if !file.symlink_metadata().ok()?.is_file() {
                return None;
            }
            assets::read_limited(&file, limit).ok()
        };
        let metrics = read("synjUnicode_20.fnt", 1024 * 1024)?;
        let raw = read("synjUnicode_20_0.dds", 128 + 2048 * 2048 * 4)?;
        if !metrics.starts_with(b"BMF\x03") || !raw.starts_with(b"DDS ") {
            return None;
        }
        let (header, pixels) = raw.split_at_checked(128)?;
        let dim = |i: usize| u32::from_le_bytes(header[i..i + 4].try_into().unwrap()) as usize;
        if dim(88) != 32
            || dim(104) != 0xff000000
            || dim(12).checked_mul(dim(16))?.checked_mul(4)? != pixels.len()
        {
            return None;
        }
        let mut page = header.to_vec();
        page.extend(pixels.chunks_exact(4).map(|px| px[3]));
        Some(Self {
            metrics: metrics.into(),
            page: page.into(),
        })
    }
    pub fn unpack(&self) -> Option<(&[u8], Vec<u8>)> {
        let (header, alpha) = self.page.split_at_checked(128)?;
        if self.metrics.len() > 1024 * 1024 || alpha.len() > 2048 * 2048 {
            return None;
        }
        let mut page = Vec::with_capacity(128 + alpha.len() * 4);
        page.extend_from_slice(header);
        for &a in alpha {
            page.extend_from_slice(&[a; 4])
        }
        Some((&self.metrics, page))
    }
}

// In earlier recordings some fields retained authoring outlines only. Re-read
// the exact same level locally, never a similarly named mod or its scripts.
// This is a viewer-side lookup, with no changes to the recording.
pub fn refresh_text(manifest: &mut Manifest, root: &Path) {
    let mut targets = BTreeMap::<String, Target>::new();
    let mut indices = vec![];
    for (i, scene) in manifest.scenes.iter().enumerate() {
        let Some(w) = &scene.world else { continue };
        if w.art_revision >= 4 || !w.has_edit_text() {
            continue;
        }
        let Some((hash, _)) = scene
            .source
            .strip_prefix("Local PAK SHA-256 ")
            .and_then(|s| s.split_once(", matched capture fingerprint,"))
        else {
            continue;
        };
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let stem = scene.name.to_ascii_lowercase();
        targets
            .entry(stem.clone())
            .or_default()
            .hashes
            .insert(hash.to_owned());
        indices.push((i, stem));
    }
    if targets.is_empty() {
        return;
    }
    let Ok(files) = Library::open(root, &targets) else {
        return;
    };
    let strings = super::locale::english(root).unwrap_or_default();
    for (i, stem) in indices {
        let expected = &targets[&stem];
        let Ok((bytes, actual)) = files.read(&stem, expected, true) else {
            continue;
        };
        if !expected.hashes.contains(&actual) {
            continue;
        }
        let Ok(body) = super::pak::decode(&bytes) else {
            continue;
        };
        let Ok(Ok(movie)) = std::panic::catch_unwind(|| Movie::localised(&body, &strings)) else {
            continue;
        };
        let world = manifest.scenes[i].world.as_mut().unwrap();
        for (id, field) in movie.captions {
            if !field.text.is_empty() && (world.captions.contains_key(&id) || world.edit_shape(id))
            {
                world.captions.insert(id, field);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Needs local matching game data and the level6 recording"]
    fn level6_screen_font_roundtrip() {
        let root = std::path::PathBuf::from(std::env::var_os("CT_GAME_DATA").unwrap());
        let log = std::path::PathBuf::from(std::env::var_os("CT_HUD_SESSION").unwrap());
        let mut container = crate::container::Container::open(&log).unwrap();
        let mut m = assets::catalog(&mut container).unwrap().unwrap().manifest;
        refresh_text(&mut m, &root);
        let level = m
            .scenes
            .iter()
            .find(|s| s.name == "level6")
            .unwrap()
            .world
            .as_ref()
            .unwrap();
        assert_eq!(level.captions[&81].text, "You aren't beefy enough");
        assert_eq!(level.captions[&82].text, "to break this door!");
        let f = ScreenFont::load(&root).unwrap();
        let written = serde_json::to_vec(&f).unwrap();
        let read: ScreenFont = serde_json::from_slice(&written).unwrap();
        assert!(read == f);
        assert_eq!(read.unpack().unwrap().1.len(), 128 + 2048 * 2048 * 4);
        let mut wrong = m.clone();
        let s = wrong
            .scenes
            .iter_mut()
            .find(|s| s.name == "level6")
            .unwrap();
        s.source = format!(
            "Local PAK SHA-256 {}, matched capture fingerprint, game",
            "0".repeat(64)
        );
        s.world.as_mut().unwrap().captions.remove(&82);
        refresh_text(&mut wrong, &root);
        assert!(
            !wrong
                .scenes
                .iter()
                .find(|s| s.name == "level6")
                .unwrap()
                .world
                .as_ref()
                .unwrap()
                .captions
                .contains_key(&82)
        );
    }
}
