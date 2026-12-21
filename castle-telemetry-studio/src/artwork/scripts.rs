//! Default DoAction archive and opt-in full action-tag archive. No bytecode dispatch, source recovery or path
//! evaluation. Preserve full action-bearing tag payloads including bindings.
use super::{
    auto::Report,
    bits::Reader,
    locate::{Library, Target},
    pak,
};
use crate::{
    assets,
    container::{Container, hex},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, io::Write, path::Path};

mod recorded;
pub use recorded::{Collector, Recorded, rows};

const MAX_BYTES: usize = 4 * pak::LIMIT;
const MAX_TAGS: u32 = 262_144;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Archive {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    pub pak_sha256: String,
    pub swf_sha256: String,
    pub action_sha256: String,
    pub evidence: String,
    pub tags: u32,
    pub bytes: usize,
    pub packed: String,
}
pub(super) fn actions(swf: &[u8]) -> Result<(u32, Vec<u8>)> {
    extract(swf, true)
}
pub(super) fn extract(swf: &[u8], full: bool) -> Result<(u32, Vec<u8>)> {
    ensure!(
        swf.starts_with(b"FWS") && swf.len() >= 8,
        "Expected an uncompressed SWF"
    );
    let mut root = Reader::new(&swf[8..]);
    root.rect()?;
    root.word()?;
    root.word()?;
    let mut stack = vec![(root, 0u16, 1u32, 0u32)];
    let mut out = b"CTACT001".to_vec();
    out.push(swf[3]);
    let mut count = 0u32;
    while let Some((r, id, frame, ordinal)) = stack.last_mut() {
        let (tag, bytes) = r.tag()?;
        *ordinal += 1;
        match tag {
            0 => {
                stack.pop();
            }
            1 => *frame += 1,
            39 => {
                let mut sprite = Reader::new(bytes);
                let child = sprite.word()?;
                sprite.word()?;
                ensure!(stack.len() < 1024, "Excessive sprite nesting");
                stack.push((sprite, child, 1, 0));
            }
            7 | 12 | 34 | 59 | 72 | 82 | 26 | 70 | 94 => {
                if !full && !matches!(tag, 12 | 59) {
                    continue;
                }
                if matches!(tag, 26 | 70 | 94) && bytes.first().is_none_or(|flags| flags & 128 == 0)
                {
                    continue;
                }
                ensure!(count < MAX_TAGS && out.len() + 16 + bytes.len() <= MAX_BYTES,
                    "Oversized script archive");
                out.extend_from_slice(&id.to_le_bytes());
                out.extend_from_slice(&frame.to_le_bytes());
                out.extend_from_slice(&ordinal.to_le_bytes());
                out.extend_from_slice(&tag.to_le_bytes());
                out.extend_from_slice(&u32::try_from(bytes.len())?.to_le_bytes());
                out.extend_from_slice(bytes);
                count += 1;
            }
            _ => (),
        }
    }
    Ok((count, out))
}
pub(super) fn collect(
    full: bool,
    lib: &Library,
    names: &BTreeMap<String, Target>,
    matched: &BTreeMap<String, String>,
    differing: &[String],
    report: &mut Report,
    manifest: &mut assets::Manifest,
) {
    for (stem, evidence) in matched {
        // Even the extra movie candidates from a paranoid recording must not
        // reintroduce scripts belonging to a substitute visual.
        if differing.contains(stem) {
            manifest.script_gaps.push(format!(
                "The recorded {stem}.pak differs. Its scripts are unavailable in this preview."
            ));
            continue;
        }
        let empty = Target::default();
        let target = names.get(stem).unwrap_or(&empty);
        let read = || -> Result<Archive> {
            ensure!(
                (full && report.pack_preview.is_none()) || target.hashes.len() == 1,
                "No single recorded PAK hash. Skipped script attachment"
            );
            let (pak, hash) = lib.read(stem, target, true)?;
            let swf = pak::decode(&pak)?;
            let (tags, out) = extract(&swf, full)?;
            let proof = if target.hashes.contains(&hash) {
                "capture SHA-256".to_owned()
            } else {
                format!("{evidence}, unverified local PAK (no recorded fingerprint)")
            };
            Ok(Archive {
                scope: Some(
                    if full {
                        "all action tags"
                    } else {
                        "DoAction + DoInitAction"
                    }
                    .into(),
                ),
                pak_sha256: hash,
                swf_sha256: hex(&Sha256::digest(&swf)),
                action_sha256: hex(&Sha256::digest(&out)),
                evidence: proof,
                tags,
                bytes: out.len(),
                packed: hex(&zstd::bulk::compress(&out, 5)?),
            })
        };
        match read() {
            Ok(doc) => {
                report.details.push(format!(
                    "Script archive   {stem}   {} tags   {}",
                    doc.tags, doc.evidence
                ));
                if full || !manifest.scripts.contains_key(stem) {
                    manifest.scripts.insert(stem.to_owned(), doc);
                }
            }
            Err(e) => {
                let message = format!("Script archive   {stem}   {e}");
                report.skipped.push(message.clone());
                manifest.script_gaps.push(message);
            }
        }
    }
}
fn unhex(text: &str) -> Result<Vec<u8>> {
    ensure!(text.is_ascii() && text.len().is_multiple_of(2), "Invalid script hex");
    text.as_bytes().as_chunks::<2>().0.iter()
        .map(|v| Ok(u8::from_str_radix(std::str::from_utf8(v)?, 16)?))
        .collect()
}

struct Tag<'a> {
    sprite: u16,
    frame: u32,
    ordinal: u32,
    kind: u16,
    offset: usize,
    bytes: &'a [u8],
}

// Decode the archive envelope only. Action payloads remain opaque.
fn visit_tags(data: &[u8], mut visit: impl FnMut(Tag<'_>) -> Result<()>) -> Result<u32> {
    let mut reader = Reader::new(data);
    ensure!(reader.take(8)? == b"CTACT001", "Invalid script header");
    reader.byte()?;
    let mut count = 0;
    while reader.remaining() > 0 {
        let sprite = reader.word()?;
        let frame = u32::from_le_bytes(reader.take(4)?.try_into()?);
        let ordinal = u32::from_le_bytes(reader.take(4)?.try_into()?);
        let kind = reader.word()?;
        let len = u32::from_le_bytes(reader.take(4)?.try_into()?) as usize;
        let offset = data.len() - reader.remaining();
        ensure!(count < MAX_TAGS && frame != 0 && ordinal != 0, "Invalid script tag");
        visit(Tag { sprite, frame, ordinal, kind, offset, bytes: reader.take(len)? })?;
        count += 1;
    }
    Ok(count)
}

impl Archive {
    pub(super) fn decode(&self) -> Result<Vec<u8>> {
        ensure!(self.bytes <= MAX_BYTES, "Invalid script envelope");
        let bytes = unhex(&self.packed)?;
        let data = zstd::bulk::decompress(&bytes, self.bytes)?;
        ensure!(
            data.starts_with(b"CTACT001")
                && data.len() == self.bytes
                && hex(&Sha256::digest(&data)) == self.action_sha256,
            "Script digest mismatch"
        );
        Ok(data)
    }
}
/// Output names are numeric. A recording cannot control the destination path.
pub fn export(input: &Path, dir: &Path) -> Result<usize> {
    ensure!(!dir.exists(), "Choose a new output folder");
    let mut c = Container::open(input)?;
    let mut capture = Collector::default();
    c.visit_lines(|_, line| {
        // The recorder puts event first. Skip large unrelated rows without
        // allocating Values, but accept arbitrary key order in converted files.
        if let Some(tail) = line.strip_prefix(b"{\"event\":\"")
            && let Some(end) = memchr::memchr(b'"', tail)
            && !tail[..end].contains(&b'\\')
            && !matches!(&tail[..end], b"session" | b"art_source" | b"actor_source" | b"script_archive" | b"script_gap")
        {
            return Ok(());
        }
        capture.push(&serde_json::from_slice(line)?);
        Ok(())
    })?;
    let mut recorded = capture.finish();
    let cat = match assets::catalog(&mut c) {
        Ok(cat) => cat,
        Err(e) if !recorded.scripts.is_empty() => {
            recorded.gaps.push(format!("Could not read additional artwork scripts. {e}"));
            None
        }
        Err(e) => return Err(e),
    };
    export_archives(&recorded, cat.as_ref().map(|cat| &cat.manifest), dir)
}

/// Studio may be showing a linked or cached preview that is absent from
/// the file. Use the same set of movies and gaps as the Session inspector.
pub fn export_archives(recorded: &Recorded, manifest: Option<&assets::Manifest>, dir: &Path) -> Result<usize> {
    ensure!(!dir.try_exists()?, "Choose a new output folder");
    let scripts = recorded.combined(manifest);
    ensure!(!scripts.is_empty(), "No SWF code archive in this recording. Try Auto artwork with the original game files.");
    let parent = dir
        .parent()
        .filter(|x| !x.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let temp = tempfile::tempdir_in(parent)?;
    let mut index = Vec::new();
    let mut files = 0usize;
    for (i, (name, archive)) in scripts.into_iter().enumerate() {
        let file = format!("{i:04}.ctactions");
        let data = archive.decode()?;
        let mut f = std::fs::File::create(temp.path().join(&file))?;
        f.write_all(&data)?;
        f.sync_all()?;
        let mut blocks = Vec::new();
        let mut frame2 = Vec::new();
        visit_tags(&data, |Tag { sprite, frame, ordinal, kind, offset, bytes }| {
            if matches!(kind, 12 | 59) {
                let mut block = serde_json::json!({"sprite":sprite,"frame":frame,"ordinal":ordinal,
                    "tag":kind,"offset":offset,"bytes":bytes.len(),"sha256":hex(&Sha256::digest(bytes))});
                if kind == 12 && frame == 2 {
                    // Ordinals are local to a timeline. Include a sequential
                    // index too, so even repeated sprite IDs cannot overwrite.
                    ensure!(files < 16_384, "Too many frame 2 files");
                    files += 1;
                    let file = format!("{i:04}-frame2-{sprite}-{ordinal}-{files}.bin");
                    std::fs::write(temp.path().join(&file), bytes)?;
                    block["file"] = file.clone().into();
                    frame2.push(file);
                }
                blocks.push(block);
            }
            Ok(())
        })?;
        let largest = blocks
            .iter()
            .filter(|v| v["tag"] == 12)
            .max_by_key(|v| v["bytes"].as_u64())
            .map(|v| {
                let start = v["offset"].as_u64().unwrap() as usize;
                let len = v["bytes"].as_u64().unwrap() as usize;
                let path = format!("{i:04}-largest-DoAction.bin");
                std::fs::write(temp.path().join(&path), &data[start..start + len])?;
                Ok::<_, std::io::Error>(path)
            })
            .transpose()?;
        index.push(serde_json::json!({"movie":name,"blocks":blocks,"frame2_doactions":frame2,"largest_doaction":largest,"scope":archive.scope,"file":file,"pak_sha256":archive.pak_sha256,"movie_sha256":archive.swf_sha256,
            "actions_sha256":archive.action_sha256,"tags":archive.tags,"bytes":data.len(),"evidence":archive.evidence}));
    }
    std::fs::write(
        temp.path().join("index.json"),
        serde_json::to_vec_pretty(
            &serde_json::json!({"format":"CTACT001","movies":index,"gaps":recorded.issues(manifest)}),
        )?,
    )?;
    std::fs::rename(temp.path(), dir)?;
    Ok(index.len())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_omits_all_substitutions_and_unverified_action_archives() {
        let sources = BTreeMap::from(["main", "map", "player", "sky"].map(|s| (s.to_owned(), "scene".to_owned())));
        let differing = ["main", "map", "player"].map(str::to_owned);
        let mut report = Report { pack_preview: Some("Preview".into()), ..Default::default() };
        let mut manifest = assets::Manifest::default();
        collect(true, &Library::from_pack(BTreeMap::new()), &BTreeMap::new(),
            &sources, &differing, &mut report, &mut manifest);
        assert!(manifest.scripts.is_empty());
        assert_eq!(manifest.script_gaps.len(), 4);
        for stem in differing {
            assert!(manifest.script_gaps.iter().any(|s| s.contains(&format!("{stem}.pak differs"))));
        }
        assert_eq!(report.skipped.len(), 1);
        assert!(report.skipped[0].contains("sky") && report.skipped[0].contains("No single recorded"));
    }
    #[test]
    fn retains_unknown_actions_clip_events_and_button_payloads() {
        fn tag(code: u16, body: &[u8]) -> Vec<u8> {
            let mut t = ((code << 6) | body.len() as u16).to_le_bytes().to_vec();
            t.extend_from_slice(body);
            t
        }
        let mut swf = b"FWS\x06\x00\x00\x00\x00\x08\x00\x00\x1e\x02\x00".to_vec();
        let mut nested = vec![77, 0, 1, 0];
        nested.extend(tag(12, &[249, 67, 0]));
        nested.extend(tag(0, &[]));
        swf.extend(tag(39, &nested));
        swf.extend(tag(1, &[]));
        swf.extend(tag(26, &[0, 1]));
        swf.extend(tag(26, &[128, 0, 0, 9]));
        swf.extend(tag(34, &[4, 9, 11]));
        swf.extend(tag(0, &[]));
        let (ordinary, payload) = extract(&swf, false).unwrap();
        assert_eq!(ordinary, 1);
        assert_eq!(&payload[25..], &[249, 67, 0]);
        let (n, blob) = actions(&swf).unwrap();
        assert_eq!(n, 3);
        assert_eq!(&blob[9..11], &77u16.to_le_bytes());
        assert_eq!(&blob[25..28], &[249, 67, 0]);
        assert_eq!(&blob[30..34], &2u32.to_le_bytes());
        assert!(blob.ends_with(&[4, 9, 11]));
        swf.truncate(swf.len() - 4);
        assert!(actions(&swf).is_err());
    }
}
