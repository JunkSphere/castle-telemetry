//! Optional CTSD v1 payload inside a script_archive envelope. The surrounding
//! hashes always describe the recorded movie. Only the dictionary comes from
//! an installed playback pack. Its PAK and action hashes fully identify it,
//! including for existing Vanilla links. A recording never supplies a path.
use super::{Archive, capture, gameplay, hex, pak};
use crate::{
    pack_info, playback_pages::{MovieIndex, Pages, TROLL_MAP}, reference::Select, session::Info,
    vanilla::Edition,
};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, btree_map::Entry};
use zstd::zstd_safe::{CParameter, DParameter, find_frame_compressed_size, get_frame_content_size};

const MAGIC: &[u8; 5] = b"CTSD\x01";
const HEADER: usize = 5 + 4 + 32 + 32;
const WINDOW_LOG: u32 = 23;
const BLOCK: usize = 1 << WINDOW_LOG;
const CACHE: usize = 64 << 20;
const WORK: usize = 512 << 20;
type Digest32 = [u8; 32];

struct Base {
    actions: Vec<u8>,
    hash: Digest32,
}

impl Base {
    fn new(actions: Vec<u8>) -> Self {
        Self { hash: Sha256::digest(&actions).into(), actions }
    }
}

// One cache per recording. Failed lookups are cached too, so repeated
// revisions cannot repeatedly trigger an expensive PAK read or decode.
#[derive(Default)]
pub(super) struct Bases {
    pages: Option<Pages>,
    cache: BTreeMap<(Digest32, bool), Option<Base>>,
    cached: usize,
    work: usize,
}

impl Bases {
    fn get(&mut self, digest: Digest32, main: bool) -> Result<&Base> {
        let key = (digest, main);
        if let Entry::Vacant(slot) = self.cache.entry(key) {
            let place = slot.insert(None);
            let pages = self.pages.get_or_insert_with(Pages::installed);
            let (_, bytes) = pages.lookup(&hex(&digest), pak::LIMIT.min(WORK - self.work))
                .context("Install the matching playback pack to restore this script")?;
            // Pack::read has checked the page SHA-256. Bound cumulative input
            // and inflated movies separately from the target archive budget.
            self.work += bytes.len();
            let swf = pak::decode(&bytes)?;
            ensure!(swf.len() <= WORK - self.work, "Script base work limit exceeded");
            self.work += swf.len();
            let actions = capture(&swf, main)?.context("Missing playback pack gameplay block")?;
            ensure!(actions.len() <= BLOCK.min(CACHE - self.cached), "Oversized script base");
            self.cached += actions.len();
            *place = Some(Base::new(actions));
        }
        self.cache[&key].as_ref().context("Script base unavailable")
    }

    pub(super) fn restore(&mut self, bytes: &[u8], main: bool, budget: &mut usize) -> Result<Vec<u8>> {
        let patch = Patch::parse(bytes)?;
        ensure!(patch.size <= *budget, "Linked script budget exceeded");
        *budget -= patch.size;
        patch.apply(self.get(patch.pak, main)?)
    }
}

struct Patch<'a> {
    size: usize,
    pak: Digest32,
    action: Digest32,
    frame: &'a [u8],
}

impl<'a> Patch<'a> {
    fn parse(bytes: &'a [u8]) -> Result<Self> {
        ensure!((HEADER..=BLOCK).contains(&bytes.len()) && bytes.starts_with(MAGIC),
            "Invalid linked script header");
        let size = u32::from_le_bytes(bytes[5..9].try_into()?) as usize;
        ensure!((26..=BLOCK).contains(&size), "Invalid linked script size");
        let frame = &bytes[HEADER..];
        if !frame.is_empty() {
            ensure!(frame.len() >= 6 && frame.starts_with(&[0x28, 0xb5, 0x2f, 0xfd])
                && get_frame_content_size(frame).ok().flatten() == Some(size as u64)
                && find_frame_compressed_size(frame) == Ok(frame.len()),
                "Invalid linked script frame");
            // A single-segment frame has window size equal to its content
            // size. Otherwise the window descriptor follows the flags byte.
            ensure!(frame[4] & 32 != 0 || frame[5] <= ((WINDOW_LOG - 10) << 3) as u8,
                "Oversized linked script window");
        }
        Ok(Self { size, pak: bytes[9..41].try_into()?, action: bytes[41..HEADER].try_into()?, frame })
    }

    fn apply(&self, base: &Base) -> Result<Vec<u8>> {
        ensure!(self.action == base.hash, "Script base action digest mismatch");
        if self.frame.is_empty() {
            ensure!(base.actions.len() == self.size, "Wrong script base action size");
            return Ok(base.actions.clone());
        }
        let mut decoder = zstd::bulk::Decompressor::with_dictionary(&base.actions)?;
        decoder.set_parameter(DParameter::WindowLogMax(WINDOW_LOG))?;
        let data = decoder.decompress(self.frame, self.size)?;
        ensure!(data.len() == self.size, "Wrong linked script length");
        Ok(data)
    }
}

type Index = (String, bool, MovieIndex);
type Movies = BTreeMap<String, String>;

fn stem<'a>(movie: &'a str, doc: &Archive) -> &'a str {
    movie.strip_suffix(&format!("@{}", doc.pak_sha256)).unwrap_or(movie)
}

// Include archive-only Logs, but never use one revision to identify another.
fn recorded_map(info: &Info) -> Option<&str> {
    let sources = info.references.recorded_sources().get("map").into_iter().flatten();
    let archives = info.recorded_scripts.scripts.iter()
        .filter(|(name, doc)| stem(name, doc) == "map").map(|(_, doc)| &doc.pak_sha256);
    let mut hashes = sources.chain(archives);
    let first = hashes.next()?;
    hashes.all(|h| h == first).then_some(first.as_str())
}

fn indexed(indexes: &[Index], name: &str, hash: &str) -> bool {
    indexes.iter().any(|(_, _, index)| index.movies.get(name).is_some_and(|h| h == hash))
}

// Use the complete recording before filtering a selection. Some older Logs
// have archive headers without the corresponding actor_source/art_source rows.
// A preview or analysis guess cannot establish a match in Auto mode.
fn expected(info: &Info, indexes: &[Index]) -> Option<Movies> {
    let sources = info.references.recorded_sources();
    if sources.len() > 1024 { return None; }
    let mut recorded = BTreeMap::new();
    for (name, hashes) in sources {
        if hashes.len() != 1 { return None; }
        recorded.insert(name.as_str(), hashes.first()?.as_str());
    }
    for (movie, doc) in &info.recorded_scripts.scripts {
        let hash = doc.pak_sha256.as_str();
        if recorded.insert(stem(movie, doc), hash).is_some_and(|other| other != hash) {
            return None;
        }
    }
    // An unknown digest may be a local edit. Every known digest must be
    // explained by the same installation. A majority vote could hide a
    // conflicting mod, and shared Vanilla files alone cannot distinguish one.
    let known: Vec<_> = recorded.iter().filter_map(|(&name, &hash)|
        indexed(indexes, name, hash).then_some((name, hash))).collect();
    if known.is_empty() || known.len() == recorded.len() { return None; }
    let mut chosen = None;
    for (_, _, base) in indexes.iter().filter(|(_, vanilla, _)| *vanilla) {
        let mods = indexes.iter().filter(|(_, vanilla, _)| !*vanilla)
            .map(|(_, _, index)| Some(&index.movies));
        for overlay in std::iter::once(None).chain(mods) {
            if known.iter().any(|&(name, hash)| {
                overlay.and_then(|m| m.get(name)).or_else(|| base.movies.get(name))
                    .map(String::as_str) != Some(hash)
            }) { continue; }
            let mut movies = base.movies.clone();
            if let Some(overrides) = overlay { movies.extend(overrides.clone()); }
            if chosen.as_ref().is_some_and(|other| other != &movies) { return None; }
            chosen = Some(movies);
        }
    }
    chosen.filter(|movies| recorded.keys().all(|&name| movies.contains_key(name)))
}

pub(crate) struct Linker {
    bases: Bases,
    indexes: Vec<Index>,
    expected: Option<Movies>,
}

impl Linker {
    pub(crate) fn for_choice(info: &Info, choice: Select) -> Self {
        match choice {
            Select::Auto => Self::for_recording(info),
            Select::Recorded | Select::Embedded => Self {
                bases: Bases::default(), indexes: Vec::new(), expected: None,
            },
            Select::Installed(id) => {
                let mut pages = Pages::installed();
                let expected = info.references.installed_sources(id).map(|sources| {
                    let mut movies = pages.selected_movies(id).unwrap_or_default();
                    // The original regular Troll profile lists the old map.
                    // Keep the corrected dictionary only for an exact match
                    // in both the recording and the selected companion.
                    let corrected_map = id == Edition::Troll512v0614
                        && recorded_map(info) == Some(TROLL_MAP)
                        && movies.get("map").is_some_and(|m| m == TROLL_MAP);
                    // Older profiles can identify a PAK by its exact hash even
                    // without a versioned companion. An ambiguous profile entry
                    // must not silently inherit a different Vanilla movie.
                    for (name, hashes) in sources {
                        if name == "map" && corrected_map { continue; }
                        movies.remove(name);
                        if hashes.len() == 1 && let Some(hash) = hashes.first() {
                            movies.insert(name.clone(), hash.clone());
                        }
                    }
                    movies
                });
                // No other index is eligible, even if another mod would give
                // a shorter patch or an exact match for this recording.
                Self { bases: Bases { pages: Some(pages), ..Default::default() }, indexes: Vec::new(), expected }
            }
        }
    }

    pub(crate) fn for_recording(info: &Info) -> Self {
        let mut pages = Pages::installed();
        let indexes = pages.indexes_for_map(recorded_map(info));
        let expected = expected(info, &indexes);
        Self { bases: Bases { pages: Some(pages), ..Default::default() }, indexes, expected }
    }

    // Failure to find a safe, strictly smaller encoding leaves the caller's
    // original self-contained archive unchanged.
    pub(crate) fn pack(&mut self, movie: &str, doc: &Archive) -> Option<String> {
        if doc.tags != 1 || doc.bytes > BLOCK || doc.packed.len() <= 2 * HEADER { return None; }
        let stem = stem(movie, doc);
        // A direct match is independent of any inference, even when the
        // recording contains several revisions of the same movie.
        let digest = if indexed(&self.indexes, stem, &doc.pak_sha256) {
            pack_info::digest(&doc.pak_sha256)?
        } else {
            pack_info::digest(self.expected.as_ref()?.get(stem)?)?
        };
        let main = stem == "main";
        let target = doc.decode().ok()?;
        let tag = gameplay::select(&target, main).ok()??;
        if 25 + tag.bytes.len() != target.len() { return None; }
        let base = self.bases.get(digest, main).ok()?;
        let mut bytes = MAGIC.to_vec();
        bytes.extend((target.len() as u32).to_le_bytes());
        bytes.extend(digest);
        bytes.extend(base.hash);
        if target != base.actions {
            let mut encoder = zstd::bulk::Compressor::with_dictionary(9, &base.actions).ok()?;
            encoder.set_parameter(CParameter::WindowLog(WINDOW_LOG)).ok()?;
            encoder.set_parameter(CParameter::ChecksumFlag(true)).ok()?;
            bytes.extend(encoder.compress(&target).ok()?);
        }
        if bytes.len() * 2 >= doc.packed.len() || Patch::parse(&bytes).ok()?.apply(base).ok()? != target {
            return None;
        }
        // A reader materialises normal level-5 archives. Even a source
        // compressed with a different encoder must still fit its old slot,
        // including when the original Log was at the aggregate size limit.
        if zstd::bulk::compress(&target, 5).ok()?.len() * 2 > doc.packed.len() {
            return None;
        }
        Some(hex(&bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{Collector, rows, unhex};

    fn archive(data: &[u8], pak: &str, swf: &[u8]) -> Result<Archive> {
        Ok(Archive {
            scope: Some("Gameplay DoAction".into()), tags: 1, bytes: data.len(),
            evidence: "recorded in Log".into(), pak_sha256: pak.to_owned(),
            swf_sha256: hex(&Sha256::digest(swf)), action_sha256: hex(&Sha256::digest(data)),
            packed: hex(&zstd::bulk::compress(data, 5)?),
        })
    }

    fn index(vanilla: bool, entries: &[(&str, u8)]) -> Index {
        // Identical labels are deliberate. Only the indexed movies matter.
        let movies = entries.iter().map(|&(k, v)| (k.to_owned(), hex(&[v; 32]))).collect();
        ("Pack".into(), vanilla, MovieIndex { movies, ..Default::default() })
    }

    fn recorded(entries: &[(&str, u8)]) -> Info {
        let mut info = Info::default();
        for &(name, v) in entries {
            let hash = hex(&[v; 32]);
            let doc = archive(b"script", &hash, b"movie").unwrap();
            std::sync::Arc::make_mut(&mut info.recorded_scripts).scripts
                .insert(format!("{name}@{hash}"), doc);
        }
        info
    }

    #[test]
    fn captured_script_paks_map_revision_requires_consistent_evidence() -> Result<()> {
        let mut info = Info::default();
        assert_eq!(recorded_map(&info), None);
        let old = crate::playback_pages::OLD_TROLL_MAP;
        std::sync::Arc::make_mut(&mut info.recorded_scripts).scripts
            .insert(format!("map@{old}"), archive(b"script", old, b"movie")?);
        assert_eq!(recorded_map(&info), Some(old));
        info.metadata.push(serde_json::json!({"event":"art_source","scene":"map","sha256":TROLL_MAP}));
        info.references = crate::reference::Choices::for_linking(&info, Select::Auto);
        assert_eq!(recorded_map(&info), None);
        std::sync::Arc::make_mut(&mut info.recorded_scripts).scripts.clear();
        assert_eq!(recorded_map(&info), Some(TROLL_MAP));
        Ok(())
    }

    #[test]
    fn captured_script_paks_require_one_consistent_baseline_for_edits() {
        let mut indexes = vec![
            index(true, &[("main", 1), ("level14", 2), ("map", 3), ("lobby", 4)]),
            index(false, &[("main", 5), ("level14", 6)]),
            index(false, &[("main", 7), ("level14", 8), ("map", 9)]),
        ];
        let edits = |rows: &[(&str, u8)]| expected(&recorded(rows), &indexes);
        let first = edits(&[("main", 11), ("level14", 6), ("map", 3)]).unwrap();
        assert_eq!(first["main"], hex(&[5; 32]));
        assert_eq!(first["map"], hex(&[3; 32]));
        let second = edits(&[("main", 7), ("level14", 11)]).unwrap();
        assert_eq!(second["level14"], hex(&[8; 32]));
        let inherited = edits(&[("main", 5), ("map", 11)]).unwrap();
        assert_eq!(inherited["map"], hex(&[3; 32]));
        let vanilla = edits(&[("main", 11), ("level14", 2)]).unwrap();
        assert_eq!(vanilla["main"], hex(&[1; 32]));
        // Shared files, incompatible overrides, missing stems and changing
        // revisions must not produce a guess, even with a majority of hits.
        assert!(edits(&[("main", 11)]).is_none());
        assert!(edits(&[("main", 11), ("lobby", 4)]).is_none());
        assert!(edits(&[("main", 11), ("level14", 6), ("map", 9), ("lobby", 4)]).is_none());
        assert!(edits(&[("main", 11), ("level14", 6), ("missing", 12)]).is_none());
        assert!(edits(&[("main", 11), ("level14", 6), ("level14", 8)]).is_none());
        let info = recorded(&[("main", 11), ("level14", 6)]);
        indexes.push(index(false, &[("main", 12), ("level14", 6)]));
        assert!(expected(&info, &indexes).is_none());
        indexes.remove(0);
        assert!(expected(&info, &indexes).is_none());
    }

    fn fixture() -> (Linker, Vec<u8>) {
        let digest = [0x53; 32];
        let mut actions = b"CTACT001\x06".to_vec();
        actions.extend(0u16.to_le_bytes());
        actions.extend(2u32.to_le_bytes());
        actions.extend(3u32.to_le_bytes());
        actions.extend(12u16.to_le_bytes());
        actions.extend(8192u32.to_le_bytes());
        for i in 0..256u32 { actions.extend_from_slice(&Sha256::digest(i.to_le_bytes())); }
        let mut bases = Bases::default();
        bases.cache.insert((digest, true), Some(Base::new(actions.clone())));
        let indexes = vec![
            index(true, &[("main", 1)]),
            index(false, &[("main", 0x53), ("level14", 2)]),
        ];
        let expected = expected(&recorded(&[("main", 0x74), ("level14", 2)]), &indexes);
        (Linker { bases, indexes, expected }, actions)
    }

    #[test]
    fn captured_script_paks_recorded_embedded_and_missing_choices_keep_full_scripts() -> Result<()> {
        let (_, actions) = fixture();
        let info = recorded(&[("main", 0x53)]);
        let doc = archive(&actions, &"53".repeat(32), b"movie")?;
        let missing = Select::Installed(crate::vanilla::Edition::Mod([0xff; 32]));
        for choice in [Select::Recorded, Select::Embedded, missing] {
            let mut linker = Linker::for_choice(&info, choice);
            linker.bases.cache.insert(([0x53; 32], true), Some(Base::new(actions.clone())));
            assert!(linker.pack("main", &doc).is_none());
        }
        Ok(())
    }

    #[test]
    fn captured_script_paks_link_exact_revisions_even_with_ambiguous_evidence() -> Result<()> {
        let (mut linker, actions) = fixture();
        let info = recorded(&[("main", 0x53), ("main", 0x74)]);
        linker.expected = expected(&info, &linker.indexes);
        assert!(linker.expected.is_none());
        let mut doc = archive(&actions, &"53".repeat(32), b"movie")?;
        let key = format!("main@{}", doc.pak_sha256);
        let wire = unhex(&linker.pack(&key, &doc).unwrap())?;
        assert_eq!(Patch::parse(&wire)?.pak, [0x53; 32]);
        assert_eq!(wire.len(), HEADER);
        assert!(!indexed(&linker.indexes, "level14", &doc.pak_sha256));
        doc.pak_sha256 = "74".repeat(32);
        assert!(linker.pack("main", &doc).is_none());
        linker.bases.cache.insert(([0x53; 32], true), None);
        doc.pak_sha256 = "53".repeat(32);
        assert!(linker.pack(&key, &doc).is_none());
        Ok(())
    }

    #[test]
    fn captured_script_paks_edited_level_uses_the_mod_selected_by_main() -> Result<()> {
        let (mut linker, mut actions) = fixture();
        // A root f_Main declaration on frame 1, with a local edit farther
        // into the payload. The MAIN fallback cannot identify this block.
        actions[11..15].copy_from_slice(&1u32.to_le_bytes());
        let entry = b"\x9b\x0b\0f_Main\0\0\0\0\0";
        actions[25..25 + entry.len()].copy_from_slice(entry);
        linker.indexes[0].2.movies.insert("level14".into(), hex(&[3; 32]));
        let info = recorded(&[("main", 0x53), ("level14", 0x74)]);
        linker.expected = expected(&info, &linker.indexes);
        linker.bases.cache.insert(([2; 32], false), Some(Base::new(actions.clone())));
        actions[2048] ^= 1;
        let doc = archive(&actions, &"74".repeat(32), b"movie")?;
        let wire = unhex(&linker.pack("level14", &doc).unwrap())?;
        assert_eq!(Patch::parse(&wire)?.pak, [2; 32]);
        assert!(wire.len() > HEADER && wire.len() * 2 < doc.packed.len());
        let mut budget = actions.len();
        assert_eq!(linker.bases.restore(&wire, false, &mut budget)?, actions);
        Ok(())
    }

    #[test]
    fn captured_script_paks_exact_reference_and_small_edit_require_the_matching_base() -> Result<()> {
        let (mut linker, mut actions) = fixture();
        for edited in [false, true] {
            if edited { actions[4096] ^= 4; }
            let doc = archive(&actions, &"74".repeat(32), b"movie")?;
            let packed = linker.pack(&format!("main@{}", doc.pak_sha256), &doc).unwrap();
            assert!(packed.starts_with("4354534401") && packed.len() < doc.packed.len());
            let mut bytes = unhex(&packed)?;
            assert_eq!(bytes.len() == HEADER, !edited);
            let mut budget = actions.len();
            assert_eq!(linker.bases.restore(&bytes, true, &mut budget)?, actions);
            assert_eq!(budget, 0);
            assert!(linker.bases.restore(&bytes, true, &mut budget).is_err());
            let mut budget = 10 * BLOCK;
            bytes[9..41].fill(0);
            linker.bases.cache.insert(([0; 32], true), None);
            assert!(linker.bases.restore(&bytes, true, &mut budget).is_err());
            bytes[9..41].fill(0x53);
            bytes[41] ^= 1;
            assert!(linker.bases.restore(&bytes, true, &mut budget).is_err());
            bytes[41] ^= 1;
            if edited {
                *bytes.last_mut().unwrap() ^= 1;
                assert!(linker.bases.restore(&bytes, true, &mut budget).is_err());
                bytes.push(0);
                assert!(Patch::parse(&bytes).is_err());
            }
        }
        Ok(())
    }

    #[test]
    fn malformed_links_fail_before_lookup_and_unsuitable_archives_stay_full() -> Result<()> {
        let (mut linker, actions) = fixture();
        let mut doc = archive(&actions, &"53".repeat(32), b"movie")?;
        let mut wire = unhex(&linker.pack("main", &doc).unwrap())?;
        for n in 0..HEADER { assert!(Patch::parse(&wire[..n]).is_err()); }
        wire[4] = 2;
        assert!(Patch::parse(&wire).is_err());
        wire[4] = 1;
        for n in [0, 25, BLOCK + 1] {
            wire[5..9].copy_from_slice(&(n as u32).to_le_bytes());
            assert!(Patch::parse(&wire).is_err());
        }
        // Small content size but an explicit 16 MiB window, followed by
        // one final empty raw block. Reject the header before consulting a pack.
        wire[5..9].copy_from_slice(&512u32.to_le_bytes());
        wire.extend([0x28, 0xb5, 0x2f, 0xfd, 0x40, 0x70, 0, 1, 1, 0, 0]);
        assert!(Patch::parse(&wire).is_err());
        assert!(linker.pack("level14", &doc).is_none());
        doc.action_sha256 = "00".repeat(32);
        assert!(linker.pack("main", &doc).is_none());
        doc.packed.clear();
        assert!(linker.pack("main", &doc).is_none());
        assert!(linker.bases.pages.is_none());
        Ok(())
    }

    #[test]
    #[ignore = "Set CT_PACK_DIR to the official resource_packs directory"]
    fn captured_script_paks_linked() -> Result<()> {
        let packs = std::path::PathBuf::from(std::env::var_os("CT_PACK_DIR").context("CT_PACK_DIR")?);
        let dir = packs.parent().context("Invalid pack folder")?;
        if let Err(err) = crate::mod_pack::use_helper_installation(dir.into())
            && crate::mod_pack::studio_dir()? != dir
        {
            return Err(err);
        }
        let mut pages = Pages::installed();
        let indexes = pages.indexes();
        let vanilla = indexes.iter().find(|(_, base, _)| *base)
            .and_then(|(_, _, index)| index.movies.get("main")).context("Missing Vanilla MAIN")?;
        let (modified, scene, clue) = indexes.iter().filter(|(_, base, _)| !base)
            .find_map(|(_, _, index)| {
                let main = index.movies.get("main").filter(|h| *h != vanilla)?;
                let (scene, clue) = index.movies.iter().find(|&(name, hash)| {
                    name.contains("level") && indexes.iter().filter(|(_, _, other)|
                        other.movies.get(name) == Some(hash)).count() == 1
                })?;
                Some((main, scene, clue))
            }).context("Missing a mod playback pack with distinct MAIN and level hashes")?;
        for (base, edited, manual) in [
            (vanilla, false, false), (modified, false, false),
            (modified, true, false), (modified, true, true),
        ] {
            let (_, source) = pages.find(base, pak::LIMIT)?;
            let mut swf = pak::decode(&source)?;
            let mut data = capture(&swf, true)?.context("Missing MAIN gameplay block")?;
            let hash = if edited {
                // Simulate a one-byte local edit to the captured DoAction.
                let at = memchr::memmem::find(&swf, &data[25..]).context("Missing action payload")?;
                swf[at + data.len() - 26] ^= 1;
                *data.last_mut().unwrap() ^= 1;
                hex(&Sha256::digest(&swf))
            } else { base.clone() };
            let mut doc = archive(&data, &hash, &swf)?;
            // Exercise the actual export path and an independent second open.
            // The normal selection mode must materialise the full block again.
            let temp = tempfile::tempdir()?;
            let input = temp.path().join("source.cctlog");
            let output = temp.path().join("linked.cctlog");
            let plain = temp.path().join("plain.cctlog");
            let mut writer = crate::container::Writer::new(std::fs::File::create(&input)?)?;
            use serde_json::json;
            let mut events = vec![
                json!({"event":"session","schema":1,"qpc_frequency":1000,"script_capture":true}),
                json!({"event":"tick_end","context":2,"tick":7,"qpc":100}),
                json!({"event":"actor_source","pak":"main","sha256":hash}),
            ];
            if edited && !manual {
                // The distinguishing source is outside the exported scene.
                events.push(json!({"event":"art_source","scene":scene,"sha256":clue}));
            }
            for row in events.into_iter().chain(rows("main", &doc)).chain([json!({"event":"stopped"})]) {
                let mut line = serde_json::to_vec(&row)?;
                line.push(b'\n');
                writer.frame(1, &line)?;
            }
            drop(writer.finish()?);
            let mut session = crate::session::Session::open(&input, |_| {})?;
            if !edited && base == modified {
                // A direct hit in a different mod must never override the
                // selected edition. A larger patch may be declined entirely.
                let pick = Select::Installed(crate::vanilla::Edition::Vanilla0614);
                let mut selected = Linker::for_choice(&session.info, pick);
                if let Some(packed) = selected.pack("main", &doc) {
                    let bytes = unhex(&packed)?;
                    assert_eq!(hex(&Patch::parse(&bytes)?.pak), *vanilla);
                }
            }
            let choice = if manual {
                // An edited MAIN alone cannot identify a mod. Select the real
                // regular pack whose own verified profile supplied that MAIN.
                assert!(Linker::for_recording(&session.info).pack("main", &doc).is_none());
                let refs = &session.info.references;
                let selected = refs.packs.iter().find(|p| {
                    refs.installed_sources(p.id).and_then(|s| s.get("main"))
                        .is_some_and(|hashes| hashes.len() == 1 && hashes.contains(base))
                }).context("Missing regular mod profile for MAIN")?;
                Select::Installed(selected.id)
            } else { Select::Auto };
            let packed = Linker::for_choice(&session.info, choice).pack("main", &doc)
                .context("Expected a smaller verified MAIN link")?;
            let bytes = unhex(&packed)?;
            assert_eq!(hex(&Patch::parse(&bytes)?.pak), *base);
            assert_eq!(bytes.len() > HEADER, edited);
            eprintln!("MAIN {hash} via {base}: {} → {} hex bytes", doc.packed.len(), packed.len());
            // Exercise both whole-Log paths. Reopening the file must restore
            // the captured actions, including the local edit, not the base.
            let whole = temp.path().join("whole.cctlog");
            let report = if manual {
                crate::compression::copy_with_code_choice(&input, &whole, edited, choice, |_| {})?
            } else {
                crate::compression::copy_with_linked_code(&input, &whole, edited, |_| {})?
            };
            assert_eq!(report.linked_code, Some(1));
            assert!(report.after < report.before);
            let saved = crate::session::Session::open(&whole, |_| {})?;
            assert_eq!(saved.info.recorded_scripts.scripts["main"].decode()?, data);
            assert_eq!(saved.info.recorded_scripts.scripts["main"].pak_sha256, hash);
            let (linked_len, count) = session.export_linked_selection_report(2, 7, 7, &output, choice, |_| {})?;
            assert_eq!(count, 1);
            let mut cut = crate::session::Session::open(&output, |_| {})?;
            assert_eq!(cut.info.recorded_scripts.scripts["main"].decode()?, data);
            assert_eq!(cut.info.recorded_scripts.scripts["main"].pak_sha256, hash);
            let full_len = cut.export_selection(2, 7, 7, &plain, |_| {})?;
            assert!(linked_len < full_len);
            let restored = crate::session::Session::open(&plain, |_| {})?;
            assert_eq!(restored.info.recorded_scripts.scripts["main"].decode()?, data);
            doc.packed = packed;
            let mut collector = Collector::default();
            for row in rows("main", &doc) { collector.push(&row); }
            let recorded = collector.finish();
            assert!(recorded.gaps.is_empty(), "{:?}", recorded.gaps);
            assert_eq!(recorded.scripts["main"].decode()?, data);
        }
        Ok(())
    }
}
