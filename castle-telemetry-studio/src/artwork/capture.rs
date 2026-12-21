//! Recorder helper protocol. Read one already-open PAK, never look up a
//! replacement movie, and send only the script archive back to the writer.
use super::{pak, scripts};
use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};

const MAX_RESPONSE: usize = 16 * 1024 * 1024;

pub fn capture_scripts(input: impl Read, mut output: impl Write) -> Result<()> {
    let mut bytes = Vec::new();
    input.take(pak::LIMIT as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= pak::LIMIT, "PAK exceeds the capture limit");
    let swf = pak::decode(&bytes)?;
    let reply = response(&bytes, &swf)?;
    output.write_all(&reply)?;
    output.flush()?;
    Ok(())
}

fn response(source: &[u8], swf: &[u8]) -> Result<Vec<u8>> {
    // Preserve every DoAction and DoInitAction in timeline order. Frame 2
    // may contain several blocks and may belong to a nested sprite.
    let (_, actions) = scripts::extract(swf, false)?;
    let packed = zstd::bulk::compress(&actions, 5)?;
    let length = 2 * (3 * 32 + packed.len());
    ensure!(length <= MAX_RESPONSE, "Script capture exceeds the response limit");

    // All fields are contiguous lowercase hex. No newline or path is sent.
    const HEX: &[u8] = b"0123456789abcdef";
    let mut reply = Vec::with_capacity(length);
    let mut append = |data: &[u8]| {
        for &byte in data {
            reply.push(HEX[usize::from(byte >> 4)]);
            reply.push(HEX[usize::from(byte & 15)]);
        }
    };
    append(&Sha256::digest(source));
    append(&Sha256::digest(swf));
    append(&Sha256::digest(&actions));
    append(&packed);
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{artwork::bits::Reader, container::hex};
    use anyhow::Context;

    fn receive(name: &str, hash: &str, response: &[u8]) -> Result<Vec<u8>> {
        let mut collector = scripts::Collector::default();
        let parts = response.chunks(65_536);
        let count = parts.len();
        for (part, data) in parts.enumerate() {
            collector.push(&serde_json::json!({
                "event": "script_archive", "movie": name, "sha256": hash,
                "part": part, "parts": count, "data": std::str::from_utf8(data)?,
            }));
        }
        decoded(collector, name, hash)
    }

    fn decoded(collector: scripts::Collector, name: &str, hash: &str) -> Result<Vec<u8>> {
        let recorded = collector.finish();
        assert!(recorded.gaps.is_empty());
        let archive = recorded.scripts.get(name).context("Missing captured archive")?;
        assert_eq!(archive.pak_sha256, hash);
        archive.decode()
    }

    fn level_name(name: &str) -> bool {
        name.strip_prefix("level").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    }

    fn verify_bridge(bridge: &std::ffi::OsStr, name: &str, source: &[u8], hash: &str, expected: &[u8]) -> Result<()> {
        use std::{fs, path::PathBuf, process::Command};
        let plugins = PathBuf::from(std::env::var_os("CT_SCRIPT_PLUGINS").context("CT_SCRIPT_PLUGINS")?);
        let helper = concat!("castle-telemetry-art-v", env!("CARGO_PKG_VERSION"), ".exe");
        let game = tempfile::tempdir()?;
        fs::create_dir(game.path().join("plugins"))?;
        fs::create_dir_all(game.path().join("data/levels"))?;
        let target = if name == "main" {
            fs::write(game.path().join("data/main.pak"), source)?;
            game.path().join("plugins").join(helper)
        } else {
            ensure!(level_name(name), "Expected a numeric level name");
            fs::write(game.path().join(format!("data/levels/{name}.pak")), source)?;
            fs::create_dir(game.path().join("CastleTelemetry"))?;
            game.path().join("CastleTelemetry/castle-telemetry-art.exe")
        };
        fs::copy(plugins.join(helper), target)?;
        let output = Command::new(std::path::absolute(bridge)?)
            .current_dir(game.path())
            .args(["--verify-movie", name, hash])
            .output()?;
        ensure!(output.status.success(), "{name} bridge failed ({})", output.status);
        ensure!(output.stdout.ends_with(b"\n") && !output.stdout.contains(&b'\r'), "Expected LF JSONL");
        let mut collector = scripts::Collector::default();
        for line in std::str::from_utf8(&output.stdout)?.lines() {
            let row: serde_json::Value = serde_json::from_str(line)
                .map_err(|_| anyhow::anyhow!("Invalid script archive row"))?;
            ensure!(row["event"] == "script_archive", "Unexpected bridge record");
            collector.push(&row);
        }
        let actual = decoded(collector, name, hash)?;
        ensure!(actual == expected, "{name} bridge changed the action archive");
        eprintln!("{name} bridge {hash} · {} JSONL bytes", output.stdout.len());
        Ok(())
    }

    fn blocks(archive: &[u8]) -> Result<Vec<(u16, u32, u16, &[u8])>> {
        let mut data = Reader::new(&archive[9..]);
        let mut blocks = Vec::new();
        while data.remaining() != 0 {
            let sprite = data.word()?;
            let frame = u32::from_le_bytes(data.take(4)?.try_into()?);
            data.take(4)?; // ordinal
            let kind = data.word()?;
            let size = u32::from_le_bytes(data.take(4)?.try_into()?) as usize;
            blocks.push((sprite, frame, kind, data.take(size)?));
        }
        Ok(blocks)
    }

    #[test]
    fn preserves_root_and_nested_frame_two_including_modified_payloads() -> Result<()> {
        fn tag(kind: u16, data: &[u8]) -> Vec<u8> {
            let mut tag = ((kind << 6) | data.len() as u16).to_le_bytes().to_vec();
            tag.extend_from_slice(data);
            tag
        }
        for marker in [7, 42] {
            let mut movie = b"FWS\x06\x00\x00\x00\x00\x08\x00\x00\x1e\x02\x00".to_vec();
            let mut child = vec![9, 0, 2, 0];
            child.extend(tag(1, &[]));
            child.extend(tag(12, &[marker, 0]));
            child.extend(tag(1, &[]));
            child.extend(tag(0, &[]));
            movie.extend(tag(39, &child));
            movie.extend(tag(59, &[9, 0, 0]));
            movie.extend(tag(1, &[]));
            movie.extend(tag(12, &[0x17, 0]));
            movie.extend(tag(12, &[0x17, marker, 0]));
            movie.extend(tag(1, &[]));
            movie.extend(tag(0, &[]));
            let source = [1, 2, marker];
            let reply = response(&source, &movie)?;
            let data = receive("main", &hex(&Sha256::digest(source)), &reply)?;
            assert_eq!(blocks(&data)?, vec![
                (9, 2, 12, &[marker, 0][..]),
                (0, 1, 59, &[9, 0, 0][..]),
                (0, 2, 12, &[0x17, 0][..]),
                (0, 2, 12, &[0x17, marker, 0][..]),
            ]);
        }
        Ok(())
    }

    #[test]
    fn invalid_input_never_sends_a_partial_response() {
        let mut output = Vec::new();
        assert!(capture_scripts(&b"invalid"[..], &mut output).is_err());
        assert!(capture_scripts(std::io::repeat(0), &mut output).is_err());
        assert!(output.is_empty());
    }

    #[test]
    #[ignore = "Set CT_PACK_DIR to resource_packs containing the vanilla playback pack"]
    fn captured_script_paks() -> Result<()> {
        let packs = std::path::PathBuf::from(std::env::var_os("CT_PACK_DIR").context("CT_PACK_DIR")?);
        crate::mod_pack::use_helper_installation(packs.parent().context("Invalid folder")?.into())?;
        let mut pages = crate::playback_pages::Pages::installed();
        let indexes = pages.indexes();
        let (_, _, index) = indexes.iter()
            .find(|(_, vanilla, _)| *vanilla).context("Missing Vanilla pack")?;
        let main = index.movies.get("main").context("Missing MAIN")?;
        let level = index.movies.get("level20").context("Missing level20")?;
        let modified = indexes.iter()
            .filter(|(_, vanilla, _)| !*vanilla)
            .filter_map(|(_, _, index)| index.movies.get("main"))
            .find(|hash| *hash != main);
        // Some mod packs replace the scripts in a level as well as MAIN.
        // Prefer the level from the reported preview when it is present.
        let modified_level = indexes.iter()
            .filter(|(_, vanilla, _)| !*vanilla)
            .flat_map(|(_, _, other)| other.movies.iter())
            .filter(|(name, hash)| level_name(name) && index.movies.get(name.as_str()).is_some_and(|v| v != *hash))
            .min_by_key(|(name, _)| name.as_str() != "level14")
            .map(|(name, hash)| (name.as_str(), hash));
        let bridge = std::env::var_os("CT_SCRIPT_BRIDGE");
        for (name, hash) in [("main", main), ("level20", level)]
            .into_iter().chain(modified.map(|hash| ("main", hash))).chain(modified_level)
        {
            let (_, source) = pages.find(hash, pak::LIMIT)?;
            let mut reply = Vec::new();
            capture_scripts(&source[..], &mut reply)?;
            let data = receive(name, hash, &reply)?;
            let swf = pak::decode(&source)?;
            assert!(&reply[64..128] == hex(&Sha256::digest(&swf)).as_bytes());
            assert!(data == scripts::extract(&swf, false)?.1);
            let second = blocks(&data)?.iter()
                .filter(|(_, frame, tag, bytes)| *frame == 2 && *tag == 12 && !bytes.is_empty())
                .count();
            if name == "main" || hash == level {
                assert!(second > 0, "Expected frame 2 actions in {name}");
            }
            eprintln!("{name} {hash} · {second} frame 2 actions · {} wire bytes", reply.len());
            if let Some(path) = &bridge {
                verify_bridge(path, name, &source, hash, &data)?;
            }
        }
        Ok(())
    }
}
