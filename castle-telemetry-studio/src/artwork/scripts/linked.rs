//! Optional CTSD v1 payload inside a script_archive envelope. The surrounding
//! hashes always describe the recorded movie. Only the dictionary comes from
//! the shared Vanilla playback pack. No filename or executable code is read
//! from a recording to locate it.
use super::{Archive, capture, gameplay, hex, pak};
use crate::{pack_info, playback_pages::Pages};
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
            let pages = self.pages.get_or_insert_with(Pages::vanilla_sources);
            let (_, bytes) = pages.lookup(&hex(&digest), pak::LIMIT.min(WORK - self.work))
                .context("Install the matching Vanilla playback pack to restore this script")?;
            // Pack::read has checked the page SHA-256. Bound cumulative input
            // and inflated movies separately from the target archive budget.
            self.work += bytes.len();
            let swf = pak::decode(&bytes)?;
            ensure!(swf.len() <= WORK - self.work, "Script base work limit exceeded");
            self.work += swf.len();
            let actions = capture(&swf, main)?.context("Missing Vanilla gameplay block")?;
            ensure!(actions.len() <= BLOCK.min(CACHE - self.cached), "Oversized script base");
            self.cached += actions.len();
            *place = Some(Base::new(actions));
        }
        self.cache[&key].as_ref().context("Vanilla script base unavailable")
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
        ensure!(self.action == base.hash, "Vanilla action digest mismatch");
        if self.frame.is_empty() {
            ensure!(base.actions.len() == self.size, "Wrong Vanilla action size");
            return Ok(base.actions.clone());
        }
        let mut decoder = zstd::bulk::Decompressor::with_dictionary(&base.actions)?;
        decoder.set_parameter(DParameter::WindowLogMax(WINDOW_LOG))?;
        let data = decoder.decompress(self.frame, self.size)?;
        ensure!(data.len() == self.size, "Wrong linked script length");
        Ok(data)
    }
}

pub(crate) struct Linker {
    bases: Bases,
    movies: BTreeMap<String, String>,
}

impl Linker {
    pub(crate) fn new() -> Self {
        let mut pages = Pages::vanilla_sources();
        let mut indexes = pages.indexes().into_iter().filter(|(_, vanilla, _)| *vanilla);
        let movies = match (indexes.next(), indexes.next()) {
            (Some((_, _, index)), None) => index.movies,
            _ => BTreeMap::new(),
        };
        Self { bases: Bases { pages: Some(pages), ..Default::default() }, movies }
    }

    // Failure to find a safe, strictly smaller encoding leaves the caller's
    // original self-contained archive unchanged.
    pub(crate) fn pack(&mut self, movie: &str, doc: &Archive) -> Option<String> {
        if doc.tags != 1 || doc.bytes > BLOCK || doc.packed.len() <= 2 * HEADER { return None; }
        let stem = movie.strip_suffix(&format!("@{}", doc.pak_sha256)).unwrap_or(movie);
        let digest = pack_info::digest(self.movies.get(stem)?)?;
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
        (Linker { bases, movies: BTreeMap::from([("main".into(), hex(&digest))]) }, actions)
    }

    #[test]
    fn exact_reference_and_small_edit_restore_only_with_the_matching_base() -> Result<()> {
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
        let mut linker = Linker::new();
        let vanilla = linker.movies.get("main").context("Missing Vanilla MAIN")?.clone();
        let mut pages = Pages::installed();
        let indexes = pages.indexes();
        let modified = indexes.iter().filter(|(_, base, _)| !base)
            .filter_map(|(_, _, index)| index.movies.get("main"))
            .filter(|hash| **hash != vanilla);
        for hash in std::iter::once(&vanilla).chain(modified) {
            let (_, source) = pages.find(hash, pak::LIMIT)?;
            let swf = pak::decode(&source)?;
            let data = capture(&swf, true)?.context("Missing MAIN gameplay block")?;
            let mut doc = archive(&data, hash, &swf)?;
            let Some(packed) = linker.pack("main", &doc) else {
                ensure!(*hash != vanilla, "Vanilla MAIN should link exactly");
                continue;
            };
            eprintln!("MAIN {hash}: {} → {} hex bytes", doc.packed.len(), packed.len());
            if *hash == vanilla { assert_eq!(packed.len(), HEADER * 2); }
            // Exercise the actual export path and an independent second open.
            // The normal selection mode must materialise the full block again.
            let temp = tempfile::tempdir()?;
            let input = temp.path().join("source.cctlog");
            let output = temp.path().join("linked.cctlog");
            let plain = temp.path().join("plain.cctlog");
            let mut writer = crate::container::Writer::new(std::fs::File::create(&input)?)?;
            use serde_json::json;
            let events = [
                json!({"event":"session","schema":1,"qpc_frequency":1000,"script_capture":true}),
                json!({"event":"tick_end","context":2,"tick":7,"qpc":100}),
                json!({"event":"actor_source","pak":"main","sha256":hash}),
            ];
            for row in events.into_iter().chain(rows("main", &doc)).chain([json!({"event":"stopped"})]) {
                let mut line = serde_json::to_vec(&row)?;
                line.push(b'\n');
                writer.frame(1, &line)?;
            }
            drop(writer.finish()?);
            let mut session = crate::session::Session::open(&input, |_| {})?;
            let linked_len = session.export_linked_selection(2, 7, 7, &output, |_| {})?;
            let mut cut = crate::session::Session::open(&output, |_| {})?;
            assert_eq!(cut.info.recorded_scripts.scripts["main"].decode()?, data);
            let full_len = cut.export_selection(2, 7, 7, &plain, |_| {})?;
            if *hash == vanilla { assert!(linked_len < full_len); }
            let restored = crate::session::Session::open(&plain, |_| {})?;
            assert_eq!(restored.info.recorded_scripts.scripts["main"].decode()?, data);
            doc.packed = packed;
            let mut collector = Collector::default();
            for row in rows("main", &doc) { collector.push(&row); }
            let recorded = collector.finish();
            assert!(recorded.gaps.is_empty(), "{:?}", recorded.gaps);
            assert_eq!(recorded.scripts["main"].decode()?, data);
            if *hash != vanilla { break; }
        }
        Ok(())
    }
}
