//! Optional, unscoped gameplay records. These are independent of the art
//! catalog so a pack preview cannot remove a mod's recorded action blocks.
use super::{Archive, MAX_BYTES, assets, hex, visit_tags};
use crate::artwork::locate::key;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

const CHUNK: usize = 65_536;
const MAX_MOVIE: usize = 16 << 20;
const MAX_TOTAL: usize = 64 << 20;
const MAX_VERSIONS: usize = 512;
const HEADER: usize = 3 * 64;
const LINK_HEX: &str = "43545344"; // CTSD

// Keep the validated movie and revision separate from the display text.
// A selection can then retain the relevant failures without copying raw rows.
#[derive(Clone, Debug, Default)]
struct Gap {
    movie: String,
    hash: String,
    reason: String,
}

#[derive(Default, Clone, Debug)]
pub struct Recorded {
    pub scripts: BTreeMap<String, Archive>,
    pub gaps: Vec<String>,
    movie_gaps: Vec<Gap>,
    frames: BTreeMap<String, u32>,
    stems: BTreeSet<String>,
    unresolved: BTreeSet<String>,
    unidentified_link: bool,
}

impl Recorded {
    /// A Log selection must not silently drop a recorded script link.
    pub(crate) fn missing_selection_code(&self, scenes: &BTreeSet<String>) -> bool {
        self.unidentified_link || self.unresolved.contains("main") || !self.unresolved.is_disjoint(scenes)
    }

    pub(crate) fn gap_rows<'a>(&'a self, scenes: &'a BTreeSet<String>) -> impl Iterator<Item = Value> + 'a {
        self.movie_gaps.iter()
            .filter(|gap| gap.movie == "main" || scenes.contains(&gap.movie))
            .map(|gap| json!({"event":"script_gap","movie":gap.movie,
                "sha256":gap.hash,"reason":gap.reason}))
    }

    /// An ambiguous movie has only qualified keys. Never let a bare
    /// substitute from another pack masquerade as the recorded version.
    pub fn combined<'a>(&'a self, manifest: Option<&'a assets::Manifest>) -> BTreeMap<&'a str, &'a Archive> {
        let mut scripts = BTreeMap::new();
        if let Some(m) = manifest {
            for (name, archive) in &m.scripts {
                if !self.stems.contains(&name.to_ascii_lowercase()) {
                    scripts.insert(name.as_str(), archive);
                }
            }
        }
        scripts.extend(self.scripts.iter().map(|(k, v)| (k.as_str(), v)));
        scripts
    }

    pub fn issues<'a>(&'a self, manifest: Option<&'a assets::Manifest>) -> Vec<&'a str> {
        let mut gaps: Vec<_> = self.gaps.iter().map(String::as_str).collect();
        if let Some(m) = manifest {
            for gap in &m.script_gaps {
                let movie = gap.strip_prefix("The recorded ")
                    .and_then(|s| s.strip_suffix(".pak differs. Its scripts are unavailable in this preview."))
                    .or_else(|| gap.strip_prefix("Script archive   ")?.split_once("   ").map(|v| v.0));
                if !movie.is_some_and(|s| self.stems.contains(&s.to_ascii_lowercase())) {
                    gaps.push(gap);
                }
            }
        }
        gaps
    }

    /// Original timeline frame of the gameplay block, including modded movies.
    pub fn gameplay_frame(&self, key: &str) -> Option<u32> {
        self.frames.get(key).copied()
    }
}

/// Preserve the original compressed payload across a range export.
pub fn rows<'a>(movie: &'a str, doc: &'a Archive) -> impl Iterator<Item = Value> + 'a {
    let text = format!("{}{}{}{}", doc.pak_sha256, doc.swf_sha256, doc.action_sha256, doc.packed);
    let movie = movie.strip_suffix(&format!("@{}", doc.pak_sha256)).unwrap_or(movie);
    let parts = text.len().div_ceil(CHUNK);
    (0..parts).map(move |part| {
        let data = &text[part * CHUNK..text.len().min((part + 1) * CHUNK)];
        json!({"event":"script_archive","movie":movie,"sha256":doc.pak_sha256,
            "part":part,"parts":parts,"data":data})
    })
}

#[derive(Default)]
struct Chunks {
    next: u64,
    parts: u64,
    data: String,
    invalid: bool,
}

struct DecodeBudget {
    ordinary: usize,
    linked: usize,
    bases: Option<super::linked::Bases>,
    // Space remaining after accounting for every original wire envelope.
    packed_left: usize,
}

fn lower_hex(s: &str) -> bool {
    s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn digest(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| s.len() == 64 && lower_hex(s))
}

impl Chunks {
    fn append(&mut self, v: &Value, total: &mut usize) -> Result<()> {
        let part = v["part"].as_u64().context("Missing part number")?;
        let parts = v["parts"].as_u64().context("Missing part count")?;
        let data = v["data"].as_str().context("Missing script data")?;
        ensure!(parts <= (MAX_MOVIE / CHUNK) as u64 && part < parts && part == self.next
            && (part == 0 || self.parts == parts), "Missing, duplicate or out-of-order script part");
        ensure!(!data.is_empty() && data.len() <= CHUNK && data.len().is_multiple_of(2)
            && (part + 1 == parts || data.len() == CHUNK) && lower_hex(data),
            "Invalid script chunk");
        ensure!(*total + data.len() <= MAX_TOTAL, "Script recording exceeds the size limit");
        *total += data.len();
        self.parts = parts;
        self.next += 1;
        self.data.push_str(data);
        Ok(())
    }

    fn read(self, expected: &str, budget: &mut DecodeBudget, main: bool) -> Result<(Archive, Option<u32>)> {
        use zstd::zstd_safe::{find_frame_compressed_size, get_frame_content_size};
        ensure!(self.next == self.parts && self.data.len() > HEADER, "Incomplete script archive");
        // append() checked that the entire envelope is lowercase hexadecimal.
        ensure!(&self.data[..64] == expected, "Recorded PAK digest mismatch");
        let packed = &self.data[HEADER..];
        let compressed = super::unhex(packed)?;
        let linked = compressed.starts_with(b"CTSD");
        let data = if linked {
            let bases = budget.bases.get_or_insert_with(Default::default);
            let data = bases.restore(&compressed, main, &mut budget.linked)?;
            ensure!((9..=MAX_BYTES).contains(&data.len()), "Oversized script archive");
            data
        } else {
            ensure!(compressed.starts_with(&[0x28, 0xb5, 0x2f, 0xfd])
                && find_frame_compressed_size(&compressed) == Ok(compressed.len()),
                "Invalid script compression frame");
            let size = get_frame_content_size(&compressed).ok().flatten()
                .context("Missing script size")?;
            ensure!((9..=MAX_BYTES.min(budget.ordinary) as u64).contains(&size), "Oversized script archive");
            budget.ordinary -= size as usize;
            let data = zstd::bulk::decompress(&compressed, size as usize)?;
            ensure!(data.len() as u64 == size, "Recorded action digest mismatch");
            data
        };
        ensure!(hex(&Sha256::digest(&data)) == self.data[128..HEADER], "Recorded action digest mismatch");
        let tags = visit_tags(&data, |t| {
            ensure!(matches!(t.kind, 12 | 59), "Unexpected recorded script tag");
            Ok(())
        })?;
        let frame = super::gameplay::select(&data, main)?.map(|t| t.frame);
        let scope = if tags == 1 && frame.is_some() { "Gameplay DoAction" } else { "DoAction + DoInitAction" };
        // Only materialise a self-contained archive after the restored bytes
        // passed the same digest and action-tag checks as an ordinary record.
        let packed = if linked {
            ensure!(data.len() <= budget.ordinary, "Restored scripts exceed the decoded recording limit");
            let full = zstd::bulk::compress(&data, 5)?;
            let length = HEADER + 2 * full.len();
            ensure!(length <= MAX_MOVIE, "Restored script archive exceeds the movie size limit");
            budget.packed_left = (budget.packed_left + self.data.len()).checked_sub(length)
                .context("Restored scripts exceed the recording size limit")?;
            budget.ordinary -= data.len();
            hex(&full)
        } else {
            packed.to_owned()
        };
        let archive = Archive {
            scope: Some(scope.into()),
            pak_sha256: expected.to_owned(),
            swf_sha256: self.data[64..128].to_owned(),
            action_sha256: self.data[128..HEADER].to_owned(),
            evidence: "recorded in Log".into(),
            tags,
            bytes: data.len(),
            packed,
        };
        Ok((archive, frame))
    }
}

#[derive(Default)]
pub struct Collector {
    capture: bool,
    chunks: BTreeMap<(String, String), Chunks>,
    sources: BTreeMap<String, BTreeSet<String>>,
    source_count: usize,
    total: usize,
    gaps: Vec<Gap>,
    pending_links: BTreeSet<(String, String)>,
    unidentified_link: bool,
}

impl Collector {
    fn gap(&mut self, movie: &str, hash: Option<&str>, reason: impl Into<String>) {
        if self.gaps.len() < MAX_VERSIONS {
            self.gaps.push(Gap {
                movie: movie.into(), hash: hash.unwrap_or_default().into(), reason: reason.into(),
            });
        } else if self.gaps.len() == MAX_VERSIONS {
            self.gaps.push(Gap { reason: "Additional script gaps omitted".into(), ..Gap::default() });
        }
    }

    pub fn push(&mut self, v: &Value) {
        let kind = v["event"].as_str().unwrap_or_default();
        let name = match kind {
            "session" => {
                self.capture = v["script_capture"] == true && v["demo"] != true;
                return;
            }
            "actor_source" => v["pak"].as_str().filter(|n| n.eq_ignore_ascii_case("main")),
            "art_source" => v["scene"].as_str(),
            "script_archive" | "script_gap" => v["movie"].as_str(),
            _ => return,
        };
        let name = name.filter(|s| key(s)).map(str::to_ascii_lowercase);
        let hash = digest(&v["sha256"]);
        if matches!(kind, "art_source" | "actor_source") {
            if let (Some(name), Some(hash)) = (name, hash)
                && self.source_count < MAX_VERSIONS
                && self.sources.entry(name).or_default().insert(hash.into())
            {
                self.source_count += 1;
            }
            return;
        }
        // Remember links before checking their headers or assembling parts.
        // A corrupt or incomplete link still overrides any local preview.
        if kind == "script_archive" && v["part"].as_u64().is_none_or(|part| part == 0)
            && v["data"].as_str().and_then(|s| s.get(HEADER..HEADER + LINK_HEX.len())) == Some(LINK_HEX)
        {
            if let Some(stem) = &name && self.pending_links.len() < MAX_VERSIONS {
                self.pending_links.insert((stem.clone(), hash.unwrap_or_default().to_owned()));
            } else {
                self.unidentified_link = true;
            }
        }
        let Some(name) = name else {
            self.gap("", None, "Invalid recorded movie name");
            return;
        };
        if kind == "script_gap" {
            let reason: String = v["reason"].as_str().unwrap_or("Script capture failed")
                .chars().take(240).filter(|c| !c.is_control()).collect();
            self.gap(&name, hash, reason);
            return;
        }
        let Some(hash) = hash else {
            self.gap(&name, None, "Invalid recorded PAK digest");
            return;
        };
        let version = (name.clone(), hash.to_owned());
        if self.chunks.len() >= MAX_VERSIONS && !self.chunks.contains_key(&version) {
            self.gap(&name, Some(hash), "Too many recorded movies");
            return;
        }
        let chunk = self.chunks.entry(version).or_default();
        if !chunk.invalid && let Err(e) = chunk.append(v, &mut self.total) {
            chunk.invalid = true;
            chunk.data.clear();
            self.gap(&name, Some(hash), e.to_string());
        }
    }

    /// A malformed optional archive is a gap, never a reason to lose gameplay.
    pub fn finish(mut self) -> Recorded {
        let mut recorded = Recorded::default();
        let mut budget = DecodeBudget {
            ordinary: 512 << 20,
            linked: 512 << 20,
            bases: None,
            packed_left: MAX_TOTAL - self.total,
        };
        // A source can reach disk before the helper returns even its first
        // chunk. Count that revision too: another MAIN must not supply its rules.
        let mut versions = BTreeMap::<String, BTreeSet<String>>::new();
        for (stem, hash) in self.chunks.keys() {
            versions.entry(stem.clone()).or_default().insert(hash.clone());
        }
        for gap in &self.gaps {
            if !gap.hash.is_empty() {
                versions.entry(gap.movie.clone()).or_default().insert(gap.hash.clone());
            }
        }
        let sources = std::mem::take(&mut self.sources);
        for (stem, hashes) in &sources {
            let known = versions.entry(stem.clone()).or_default();
            for hash in hashes {
                if known.insert(hash.clone()) && self.capture {
                    self.gap(stem, Some(hash), "No script archive recorded");
                }
            }
        }
        let revision = |stem: &str, hash: &str| {
            if !hash.is_empty() && versions.get(stem).is_some_and(|v| v.len() > 1) {
                format!("{stem}@{hash}")
            } else {
                stem.to_owned()
            }
        };
        // Restore links last. They have their own work budget, and successful
        // restorations must still fit alongside all ordinary scripts when the
        // self-contained selection is opened again.
        let mut chunks = std::mem::take(&mut self.chunks);
        let links: Vec<_> = self.pending_links.iter()
            .filter_map(|key| chunks.remove_entry(key)).collect();
        for (version, chunk) in chunks.into_iter().chain(links) {
            if chunk.invalid { continue; }
            let (stem, hash) = &version;
            if sources.get(stem).is_some_and(|hashes| !hashes.contains(hash)) {
                self.gap(stem, Some(hash), "Script archive differs from the recorded PAK");
                continue;
            }
            match chunk.read(hash, &mut budget, stem == "main") {
                Ok((doc, frame)) => {
                    let name = revision(stem, hash);
                    self.pending_links.remove(&version);
                    recorded.stems.insert(version.0);
                    if let Some(frame) = frame { recorded.frames.insert(name.clone(), frame); }
                    recorded.scripts.insert(name, doc);
                }
                Err(e) => {
                    let detail = if self.pending_links.contains(&version) { format!("{e:#}") } else { e.to_string() };
                    self.gap(stem, Some(hash), detail);
                }
            }
        }
        recorded.unidentified_link = self.unidentified_link;
        recorded.unresolved.extend(self.pending_links.into_iter().map(|(stem, _)| stem));
        recorded.stems.extend(recorded.unresolved.iter().cloned());
        for gap in self.gaps {
            if gap.movie.is_empty() {
                recorded.gaps.push(gap.reason);
            } else {
                let name = revision(&gap.movie, &gap.hash);
                recorded.gaps.push(format!("{name}   {}", gap.reason));
                recorded.movie_gaps.push(gap);
            }
        }
        recorded
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{artwork::scripts, container::Writer};
    use std::fs;

    fn block(out: &mut Vec<u8>, sprite: u16, frame: u32, ordinal: u32, tag: u16, bytes: &[u8]) {
        out.extend(sprite.to_le_bytes());
        out.extend(frame.to_le_bytes());
        out.extend(ordinal.to_le_bytes());
        out.extend(tag.to_le_bytes());
        out.extend((bytes.len() as u32).to_le_bytes());
        out.extend(bytes);
    }

    fn doc(pak: u8, data: &[u8]) -> Archive {
        Archive {
            scope: Some("DoAction + DoInitAction".into()),
            pak_sha256: hex(&[pak; 32]),
            swf_sha256: hex(&[7; 32]),
            action_sha256: hex(&Sha256::digest(data)),
            evidence: "test".into(),
            bytes: data.len(),
            tags: 0,
            packed: hex(&zstd::bulk::compress(data, 1).unwrap()),
        }
    }

    const MAIN: &[u8] = b"\x9b\x10\x00f_SetMainfp\0\0\0\x01\x00\0\0";
    const LEVEL: &[u8] = b"\x9b\x0b\x00f_Main\0\0\0\x01\x00\0\0";

    fn actions() -> Vec<u8> {
        let mut data = b"CTACT001\x07".to_vec();
        block(&mut data, 0, 1, 1, 12, LEVEL);
        block(&mut data, 0, 2, 3, 12, MAIN);
        block(&mut data, 0, 2, 4, 12, b"second");
        block(&mut data, 0, 2, 5, 59, b"init");
        block(&mut data, 4, 2, 3, 12, b"nested");
        data
    }

    #[test]
    fn distinct_versions_supersede_preview_without_erasing_real_gaps() {
        let mut collector = Collector::default();
        let mut manifest = assets::Manifest::default();
        for version in [1, 2] {
            let doc = doc(version, &actions());
            for row in rows("main", &doc) { collector.push(&row); }
            collector.push(&json!({"event":"actor_source","pak":"main","sha256":doc.pak_sha256}));
        }
        collector.push(&json!({"event":"script_gap","movie":"level7","reason":"busy"}));
        manifest.scripts.insert("main".into(), doc(9, &actions()));
        manifest.scripts.insert("map".into(), doc(2, &actions()));
        manifest.script_gaps.push("The recorded main.pak differs. Its scripts are unavailable in this preview.".into());
        manifest.script_gaps.push("Other gap".into());
        let recorded = collector.finish();
        let merged = recorded.combined(Some(&manifest));
        assert_eq!(merged.len(), 3);
        assert!(!merged.contains_key("main") && merged.contains_key("map"));
        for (key, doc) in &recorded.scripts {
            assert!(key.starts_with("main@"));
            assert_eq!(recorded.gameplay_frame(key), Some(2));
            assert_eq!(rows(key, doc).next().unwrap()["movie"], "main");
        }
        assert_eq!(recorded.issues(Some(&manifest)), ["level7   busy", "Other gap"]);
    }

    #[test]
    fn session_export_matches_the_open_recording_and_preview() -> Result<()> {
        let mut collector = Collector::default();
        let mut manifest = assets::Manifest::default();
        let original = doc(1, &actions());
        for row in rows("main", &original) { collector.push(&row); }
        manifest.scripts.insert("main".into(), doc(2, &actions()));
        manifest.scripts.insert("map".into(), doc(3, &actions()));
        manifest.script_gaps.push("The recorded main.pak differs. Its scripts are unavailable in this preview.".into());
        let recorded = collector.finish();
        let root = tempfile::tempdir()?;
        let path = root.path().join("SWF-code");
        assert_eq!(scripts::export_archives(&recorded, Some(&manifest), &path)?, 2);
        assert!(scripts::export_archives(&recorded, Some(&manifest), &path).is_err());
        let index: Value = serde_json::from_slice(&fs::read(path.join("index.json"))?)?;
        assert_eq!(index["movies"][0]["movie"], "main");
        assert_eq!(index["movies"][0]["pak_sha256"], original.pak_sha256);
        assert_eq!(index["movies"][1]["movie"], "map");
        for (movie, bytes) in index["movies"].as_array().unwrap().iter().zip([MAIN, LEVEL]) {
            let file = movie["gameplay_doaction"].as_str().unwrap();
            assert_eq!(fs::read(path.join(file))?, bytes);
        }
        assert_eq!(recorded.gameplay_frame("main"), Some(2));
        assert_eq!(index["gaps"], json!([]));
        Ok(())
    }

    #[test]
    fn malformed_optional_archives_are_isolated() {
        let valid = doc(1, &actions());
        let row = rows("main", &valid).next().unwrap();
        let mut malformed = Vec::new();
        for (key, bad) in [
            ("part", json!(1)), ("parts", json!(257)), ("parts", json!(2)),
            ("data", json!("é")), ("data", json!("a")), ("data", json!("00")),
            ("data", json!(format!("{}00", row["data"].as_str().unwrap()))),
            ("sha256", json!("ff".repeat(32))), ("movie", json!("../main")),
        ] {
            let mut broken = row.clone();
            broken[key] = bad;
            malformed.push(vec![broken]);
        }
        let mut corrupt = valid.clone();
        corrupt.action_sha256 = "0".repeat(64);
        malformed.push(rows("main", &corrupt).collect());
        let mut truncated = actions();
        truncated.pop();
        malformed.push(rows("main", &doc(1, &truncated)).collect());
        let mut extra = actions();
        block(&mut extra, 0, 2, 12, 7, b"unexpected");
        malformed.push(rows("main", &doc(1, &extra)).collect());
        malformed.push(vec![row.clone(), row.clone()]);
        malformed.push(vec![row, json!({"event":"actor_source","pak":"main","sha256":"11".repeat(32)})]);
        for bad in malformed {
            let mut collector = Collector::default();
            for v in bad { collector.push(&v); }
            for good in rows("level14", &valid) { collector.push(&good); }
            let result = collector.finish();
            assert_eq!(result.scripts.len(), 1);
            assert!(result.scripts.contains_key("level14"));
            assert!(!result.gaps.is_empty());
            assert!(!result.missing_selection_code(&BTreeSet::new()));
        }
    }

    #[test]
    fn unreadable_links_keep_their_gap_and_block_preview_substitution() {
        let ordinary = doc(1, &actions());
        let mut preview = assets::Manifest::default();
        preview.scripts.insert("MAIN".into(), doc(2, &actions()));
        preview.scripts.insert("map".into(), doc(3, &actions()));
        let mut missing = b"CTSD\x01".to_vec();
        missing.extend((ordinary.bytes as u32).to_le_bytes());
        missing.extend([0; 64]); // No installed pack contains this dictionary.
        let mut unknown = missing.clone();
        unknown[4] = 255;
        for bytes in [b"CTSD".as_slice(), b"CTSD\x01", &unknown, &missing] {
            let mut linked = ordinary.clone();
            linked.packed = hex(bytes);
            let mut collector = Collector::default();
            for row in rows("main", &linked).chain(rows("level14", &ordinary)) {
                collector.push(&row);
            }
            let recorded = collector.finish();
            assert!(recorded.missing_selection_code(&BTreeSet::new()));
            let merged = recorded.combined(Some(&preview));
            assert_eq!(merged.keys().copied().collect::<Vec<_>>(), ["level14", "map"]);
            assert_eq!(recorded.gaps.len(), 1);
            let gap = recorded.gap_rows(&BTreeSet::new()).next().unwrap();
            assert_eq!(gap["movie"], "main");
            assert_eq!(gap["sha256"], ordinary.pak_sha256);
            assert!(!gap["reason"].as_str().unwrap().is_empty());
        }
    }

    #[test]
    fn missing_level_code_blocks_only_a_selection_using_that_level() -> Result<()> {
        use crate::session::Session;
        let dir = tempfile::tempdir()?;
        let input = dir.path().join("source.cctlog");
        let mut writer = Writer::new(fs::File::create(&input)?)?;
        let mut linked = doc(1, &actions());
        linked.packed = hex(b"CTSD\x01");
        let mut records = vec![
            json!({"event":"session","schema":1,"qpc_frequency":1000,"script_capture":true}),
            json!({"event":"tick_end","context":2,"tick":7,"qpc":123,"scene":"level14"}),
            json!({"event":"tick_end","context":2,"tick":8,"qpc":143,"scene":"level20"}),
        ];
        records.extend(rows("level14", &linked));
        records.extend(rows("level20", &doc(2, &actions())));
        records.push(json!({"event":"stopped"}));
        for row in records {
            let mut line = serde_json::to_vec(&row)?;
            line.push(b'\n');
            writer.frame(1, &line)?;
        }
        drop(writer.finish()?);
        let mut session = Session::open(&input, |_| {})?;
        let output = dir.path().join("selection.cctlog");
        assert!(session.export_selection(2, 7, 8, &output, |_| {}).is_err());
        assert!(!output.exists());
        session.export_selection(2, 8, 8, &output, |_| {})?;
        let clip = Session::open(&output, |_| {})?;
        assert_eq!(clip.info.recorded_scripts.scripts["level20"].decode()?, actions());
        assert!(clip.info.recorded_scripts.gaps.is_empty());
        Ok(())
    }

    #[test]
    fn linked_headers_are_reserved_even_when_chunk_assembly_fails() {
        let mut linked = doc(1, &actions());
        linked.packed = hex(b"CTSD\x01");
        let row = rows("main", &linked).next().unwrap();
        let mut preview = assets::Manifest::default();
        preview.scripts.insert("main".into(), doc(2, &actions()));
        for (key, bad) in [("parts", json!(2)), ("sha256", json!("invalid")),
            ("sha256", json!("ab".repeat(32)))] {
            let mut collector = Collector::default();
            let mut input = row.clone();
            input[key] = bad;
            collector.push(&input);
            let recorded = collector.finish();
            assert!(recorded.missing_selection_code(&BTreeSet::new()));
            assert!(recorded.combined(Some(&preview)).is_empty());
            assert_eq!(recorded.gaps.len(), 1);
        }
    }

    #[test]
    fn a_missing_revision_does_not_make_the_other_main_universal() {
        let first = doc(1, &actions());
        let second = doc(2, &actions());
        for explicit in [true, false] {
            let mut collector = Collector::default();
            collector.push(&json!({"event":"session","script_capture":true}));
            for movie in [&first, &second, &first] {
                collector.push(&json!({"event":"actor_source","pak":"main","sha256":movie.pak_sha256}));
            }
            for row in rows("main", &first) { collector.push(&row); }
            if explicit {
                collector.push(&json!({"event":"script_gap","movie":"main",
                    "sha256":second.pak_sha256,"reason":"timeout"}));
            }
            let recorded = collector.finish();
            let mut preview = assets::Manifest::default();
            preview.scripts.insert("main".into(), second.clone());
            let merged = recorded.combined(Some(&preview));
            assert_eq!(merged.len(), 1);
            assert!(!merged.contains_key("main"));
            assert_eq!(recorded.gameplay_frame(&format!("main@{}", first.pak_sha256)), Some(2));
            assert_eq!(recorded.gaps.len(), 1);
            assert!(recorded.gaps[0].contains(&second.pak_sha256));
            let gap = recorded.gap_rows(&BTreeSet::new()).next().unwrap();
            assert_eq!(gap["sha256"], second.pak_sha256);
            assert_eq!(gap["reason"], if explicit { "timeout" } else { "No script archive recorded" });
        }
    }

    #[test]
    fn fingerprints_alone_are_normal_for_older_logs_and_demos() {
        for header in [
            json!({"event":"session"}),
            json!({"event":"session","script_capture":false}),
            json!({"event":"session","demo":true,"script_capture":true}),
        ] {
            let mut collector = Collector::default();
            collector.push(&header);
            collector.push(&json!({"event":"actor_source","pak":"main","sha256":"11".repeat(32)}));
            collector.push(&json!({"event":"art_source","scene":"map","sha256":"22".repeat(32)}));
            assert!(collector.finish().gaps.is_empty());
        }
    }

    #[test]
    fn interrupted_capture_reports_missing_main_and_keeps_selected_gaps() -> Result<()> {
        use crate::session::Session;
        let dir = tempfile::tempdir()?;
        let input = dir.path().join("interrupted.cctlog");
        let selection = dir.path().join("selection.cctlog");
        let mut writer = Writer::new(fs::File::create(&input)?)?;
        let map = doc(4, &actions());
        // Capture ended before MAIN produced either its archive or a gap.
        let records = [
            json!({"event":"session","schema":1,"qpc_frequency":1000,"script_capture":true}),
            json!({"event":"actor_source","pak":"main","sha256":"11".repeat(32)}),
            json!({"event":"art_source","scene":"level14","sha256":"22".repeat(32)}),
            json!({"event":"tick_end","context":2,"tick":7,"qpc":123,"scene":"level14"}),
            json!({"event":"script_gap","movie":"level14","sha256":"22".repeat(32),"reason":"timeout"}),
            json!({"event":"art_source","scene":"map","sha256":map.pak_sha256}),
            json!({"event":"tick_end","context":2,"tick":8,"qpc":143,"scene":"map"}),
            json!({"event":"tick_end","context":2,"tick":9,"qpc":163,"scene":"level20"}),
            json!({"event":"script_gap","movie":"level20","sha256":"","reason":"missing"}),
        ];
        for event in records.into_iter().chain(rows("map", &map)) {
            let mut line = serde_json::to_vec(&event)?;
            line.push(b'\n');
            writer.frame(1, &line)?;
        }
        drop(writer.finish()?);
        for (path, full) in [(&input, true), (&selection, false)] {
            let mut session = Session::open(path, |_| {})?;
            let out = path.with_extension("code");
            assert_eq!(scripts::export(path, &out)?, 1);
            let index: Value = serde_json::from_slice(&fs::read(out.join("index.json"))?)?;
            assert_eq!(index["movies"][0]["movie"], "map");
            let exported: Vec<_> = index["gaps"].as_array().unwrap().iter()
                .map(|v| v.as_str().unwrap()).collect();
            for gaps in [session.info.recorded_scripts.issues(None), exported] {
                assert_eq!(gaps.len(), if full { 3 } else { 2 });
                assert!(gaps.iter().any(|s| s.contains("main") && s.contains("No script archive recorded")));
                assert!(gaps.iter().any(|s| s.contains("level14") && s.contains("timeout")));
                assert_eq!(gaps.iter().any(|s| s.contains("level20")), full);
            }
            if full { session.export_selection(2, 7, 8, &selection, |_| {})?; }
        }
        Ok(())
    }

    #[test]
    fn selection_keeps_main_and_selected_scene_but_demos_omit_recorded_scripts() -> Result<()> {
        use crate::{demo, session::Session};
        let dir = tempfile::tempdir()?;
        let input = dir.path().join("run.cctlog");
        let mut writer = Writer::new(fs::File::create(&input)?)?;
        let mut records = vec![
            json!({"event":"session","schema":1,"qpc_frequency":1000,"script_capture":true}),
            json!({"event":"tick_end","context":2,"tick":7,"qpc":123,"scene":"level14"}),
            json!({"event":"tick_end","context":2,"tick":8,"qpc":143,"scene":"map"}),
        ];
        for (i, movie) in ["main", "level14", "map"].into_iter().enumerate() {
            records.extend(rows(movie, &doc(i as u8, &actions())));
        }
        records.push(json!({"event":"stopped"}));
        for event in records {
            let mut line = serde_json::to_vec(&event)?;
            line.push(b'\n');
            writer.frame(1, &line)?;
        }
        drop(writer.finish()?);
        let mut session = Session::open(&input, |_| {})?;
        assert_eq!(session.info.recorded_scripts.scripts.len(), 3);
        let output = dir.path().join("selection.cctlog");
        session.export_selection(2, 7, 7, &output, |_| {})?;
        let cut = Session::open(&output, |_| {})?;
        let captured = &cut.info.recorded_scripts;
        assert!(captured.gaps.is_empty());
        assert_eq!(captured.scripts.len(), 2);
        for key in ["main", "level14"] {
            assert_eq!(captured.scripts[key].decode()?, actions());
        }
        for compact_timing in [false, true] {
            let output = dir.path().join(format!("playback-{compact_timing}.cctdemo"));
            let opts = demo::Options { compact_timing, ..Default::default() };
            demo::copy_with_options(&input, &output, &[], opts, |_| {})?;
            let playback = Session::open(&output, |_| {})?;
            assert!(playback.info.recorded_scripts.scripts.is_empty());
            assert!(playback.info.metadata.iter().all(|v| v.get("script_capture").is_none()));
            assert_eq!(playback.info.ticks.len(), 2);
        }
        Ok(())
    }

    #[test]
    fn legacy_log_exports_only_gameplay_while_preserving_the_archive_after_compress_and_split() -> Result<()> {
        let mut data = actions();
        // Force a multi-part envelope with a reproducible incompressible sample.
        let mut state = 1234567u32;
        let payload: Vec<u8> = (0..45_000).map(|_| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state >> 24) as u8
        }).collect();
        block(&mut data, 0, 3, 7, 12, &payload);
        let main = doc(1, &data);
        let parts: Vec<_> = rows("main", &main).collect();
        assert!(parts.len() > 1);
        let mut incomplete = Collector::default();
        incomplete.push(&parts[0]);
        assert!(!incomplete.finish().gaps.is_empty());
        let dir = tempfile::tempdir()?;
        let input = dir.path().join("run.cctlog");
        let mut log = Writer::new(fs::File::create(&input)?)?;
        log.frame(1, b"{\"event\":\"session\",\"schema\":1,\"qpc_frequency\":1000}\n")?;
        let mut records = Vec::new();
        for row in parts {
            serde_json::to_writer(&mut records, &row)?;
            records.push(b'\n');
        }
        records.extend_from_slice(b"{\"event\":\"stopped\"}\n");
        for slice in records.chunks(16_384) { log.frame(1, slice)?; }
        drop(log.finish()?);
        let compressed = dir.path().join("compressed.cctlog");
        crate::container::compression::copy(&input, &compressed, |_| {})?;
        let split = crate::parts::split(&compressed, &dir.path().join("split"), 20_000)?;
        assert!(split.len() > 1);
        let out = dir.path().join("code");
        assert_eq!(scripts::export(&split[1], &out)?, 1);
        let index: Value = serde_json::from_slice(&fs::read(out.join("index.json"))?)?;
        let entry = &index["movies"][0];
        assert_eq!(entry["movie"], "main");
        assert_eq!(entry["tags"], 6);
        assert_eq!(fs::read(out.join("0000.ctactions"))?, data);
        let file = entry["gameplay_doaction"].as_str().unwrap();
        assert_eq!(fs::read(out.join(file))?, MAIN);
        assert_eq!(entry["blocks"][1]["file"], file);
        assert_eq!(entry["blocks"][4]["sprite"], 4);
        assert!(entry["blocks"][4].get("file").is_none());
        assert_eq!(fs::read_dir(&out)?.count(), 3); // index, archive, one gameplay payload
        Ok(())
    }
}
