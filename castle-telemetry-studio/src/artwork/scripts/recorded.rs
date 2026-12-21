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

#[derive(Default, Clone, Debug)]
pub struct Recorded {
    pub scripts: BTreeMap<String, Archive>,
    pub gaps: Vec<String>,
    counts: BTreeMap<String, usize>,
    stems: BTreeSet<String>,
}

impl Recorded {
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

    /// Count DoAction blocks on frame 2, including nested sprite timelines.
    /// None means the movie came from a legacy artwork archive.
    pub fn frame2_count(&self, key: &str) -> Option<usize> {
        self.counts.get(key).copied()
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

    fn read(self, expected: &str, budget: &mut usize) -> Result<(Archive, usize)> {
        use zstd::zstd_safe::{find_frame_compressed_size, get_frame_content_size};
        ensure!(self.next == self.parts && self.data.len() > HEADER, "Incomplete script archive");
        // append() checked that the entire envelope is lowercase hexadecimal.
        ensure!(&self.data[..64] == expected, "Recorded PAK digest mismatch");
        let packed = &self.data[HEADER..];
        let compressed = super::unhex(packed)?;
        ensure!(compressed.starts_with(&[0x28, 0xb5, 0x2f, 0xfd])
            && find_frame_compressed_size(&compressed) == Ok(compressed.len()),
            "Invalid script compression frame");
        let size = get_frame_content_size(&compressed).ok().flatten()
            .context("Missing script size")?;
        ensure!((9..=MAX_BYTES.min(*budget) as u64).contains(&size), "Oversized script archive");
        *budget -= size as usize;
        let data = zstd::bulk::decompress(&compressed, size as usize)?;
        ensure!(data.len() as u64 == size && hex(&Sha256::digest(&data)) == self.data[128..HEADER],
            "Recorded action digest mismatch");
        let mut frame2 = 0;
        let tags = visit_tags(&data, |t| {
            ensure!(matches!(t.kind, 12 | 59), "Unexpected recorded script tag");
            if t.kind == 12 && t.frame == 2 { frame2 += 1; }
            Ok(())
        })?;
        let archive = Archive {
            scope: Some("DoAction + DoInitAction".into()),
            pak_sha256: expected.to_owned(),
            swf_sha256: self.data[64..128].to_owned(),
            action_sha256: self.data[128..HEADER].to_owned(),
            evidence: "recorded in Log".into(),
            tags,
            bytes: data.len(),
            packed: packed.to_owned(),
        };
        Ok((archive, frame2))
    }
}

#[derive(Default)]
pub struct Collector {
    chunks: BTreeMap<(String, String), Chunks>,
    sources: BTreeMap<String, BTreeSet<String>>,
    source_count: usize,
    total: usize,
    gaps: Vec<String>,
}

impl Collector {
    fn gap(&mut self, text: String) {
        if self.gaps.len() < MAX_VERSIONS {
            self.gaps.push(text);
        } else if self.gaps.len() == MAX_VERSIONS {
            self.gaps.push("Additional script gaps omitted".into());
        }
    }

    pub fn push(&mut self, v: &Value) {
        let kind = v["event"].as_str().unwrap_or_default();
        let name = match kind {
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
        let Some(name) = name else {
            self.gap("Invalid recorded movie name".into());
            return;
        };
        if kind == "script_gap" {
            let reason: String = v["reason"].as_str().unwrap_or("Script capture failed")
                .chars().take(240).filter(|c| !c.is_control()).collect();
            self.gap(format!("{name}   {reason}"));
            return;
        }
        let Some(hash) = hash else {
            self.gap(format!("{name}   Invalid recorded PAK digest"));
            return;
        };
        let version = (name.clone(), hash.to_owned());
        if self.chunks.len() >= MAX_VERSIONS && !self.chunks.contains_key(&version) {
            self.gap(format!("{name}   Too many recorded movies"));
            return;
        }
        let chunk = self.chunks.entry(version).or_default();
        if !chunk.invalid && let Err(e) = chunk.append(v, &mut self.total) {
            chunk.invalid = true;
            chunk.data.clear();
            self.gap(format!("{name}   {e}"));
        }
    }

    /// A malformed optional archive is a gap, never a reason to lose gameplay.
    pub fn finish(mut self) -> Recorded {
        let mut recorded = Recorded::default();
        let mut budget = 512 << 20;
        let mut versions = BTreeMap::<String, usize>::new();
        for (stem, _) in self.chunks.keys() {
            *versions.entry(stem.clone()).or_default() += 1;
        }
        for ((stem, hash), chunk) in std::mem::take(&mut self.chunks) {
            if chunk.invalid { continue; }
            if self.sources.get(&stem).is_some_and(|hashes| !hashes.contains(&hash)) {
                self.gap(format!("{stem}   Script archive differs from the recorded PAK"));
                continue;
            }
            let name = if versions[&stem] > 1 {
                format!("{stem}@{hash}")
            } else {
                stem.clone()
            };
            match chunk.read(&hash, &mut budget) {
                Ok((doc, count)) => {
                    recorded.stems.insert(stem);
                    recorded.counts.insert(name.clone(), count);
                    recorded.scripts.insert(name, doc);
                }
                Err(e) => self.gap(format!("{name}   {e}")),
            }
        }
        recorded.gaps = self.gaps;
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

    fn actions() -> Vec<u8> {
        let mut data = b"CTACT001\x07".to_vec();
        block(&mut data, 0, 1, 1, 12, b"larger block on another frame");
        block(&mut data, 0, 2, 3, 12, b"first");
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
            assert_eq!(recorded.frame2_count(key), Some(3));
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
        }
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
    fn raw_log_exports_root_and_nested_frame_two_after_compress_and_split() -> Result<()> {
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
        assert_eq!(fs::read(out.join("0000-largest-DoAction.bin"))?, payload);
        let files = entry["frame2_doactions"].as_array().unwrap();
        assert_eq!(files.len(), 3);
        for (file, expected) in files.iter().zip(["first", "second", "nested"]) {
            assert_eq!(fs::read(out.join(file.as_str().unwrap()))?, expected.as_bytes());
        }
        assert_eq!(entry["blocks"][4]["sprite"], 4);
        assert_eq!(entry["blocks"][4]["file"], files[2]);
        assert!(entry["blocks"][3].get("file").is_none());
        Ok(())
    }
}
