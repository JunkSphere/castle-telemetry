//! Recorder helper protocol. Read one already-open PAK, never look up a
//! replacement movie, and send only the script archive back to the writer.
use super::{pak, scripts};
use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};

const MAX_RESPONSE: usize = 16 * 1024 * 1024;

/// Return false without writing a response if there is no unique gameplay block.
pub fn capture_scripts(input: impl Read, mut output: impl Write, main: bool) -> Result<bool> {
    let mut bytes = Vec::new();
    input.take(pak::LIMIT as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= pak::LIMIT, "PAK exceeds the capture limit");
    let swf = pak::decode(&bytes)?;
    let Some(reply) = response(&bytes, &swf, main)? else { return Ok(false) };
    output.write_all(&reply)?;
    output.flush()?;
    Ok(true)
}

fn response(source: &[u8], swf: &[u8], main: bool) -> Result<Option<Vec<u8>>> {
    let Some(actions) = scripts::capture(swf, main)? else { return Ok(None) };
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
    Ok(Some(reply))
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

    fn tag(kind: u16, data: &[u8]) -> Vec<u8> {
        let mut out = ((kind << 6) | 63).to_le_bytes().to_vec();
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(data);
        out
    }

    fn declaration(name: &str, body: &[u8], v2: bool) -> Vec<u8> {
        let mut bytes = name.as_bytes().to_vec();
        bytes.extend([0, 0, 0]); // NUL and zero parameters
        if v2 { bytes.extend([0, 0, 0]); }
        bytes.extend((body.len() as u16).to_le_bytes());
        let mut out = vec![if v2 { 0x8e } else { 0x9b }];
        out.extend((bytes.len() as u16).to_le_bytes());
        out.extend(bytes);
        out.extend(body);
        out.push(0);
        out
    }

    const MOVIE: &[u8] = b"FWS\x06\x00\x00\x00\x00\x08\x00\x00\x1e\x02\x00";

    #[test]
    fn captures_only_the_entry_block_even_when_a_mod_moves_or_shrinks_it() -> Result<()> {
        for (name, function, frame, v2) in [
            ("main", "f_SetMainfp", 2, true),
            ("level14", "f_Main", 1, false),
            ("custom", "f_mAiN", 2, true),
            ("lobby", "f_LobbyMain", 1, true),
        ] {
            let main = name == "main";
            let expected = declaration(function, &[0x17, 0], v2);
            let mut movie = MOVIE.to_vec();
            let mut child = vec![9, 0, 2, 0];
            child.extend(tag(1, &[]));
            child.extend(tag(12, &declaration(function, &[0x17; 250], true)));
            child.extend(tag(0, &[]));
            movie.extend(tag(39, &child));
            movie.extend(tag(59, &[&[9, 0][..], &expected].concat()));
            movie.extend(tag(12, &declaration("f_Init", &[0x17; 350], false)));
            if frame == 2 { movie.extend(tag(1, &[])); }
            movie.extend(tag(12, &expected));
            movie.extend(tag(12, &declaration("f_MainMenu", &[0x17; 500], true)));
            movie.extend(tag(1, &[]));
            movie.extend(tag(0, &[]));
            let source = [1, 2, frame as u8];
            let reply = response(&source, &movie, main)?.context("No entry block")?;
            let data = receive(name, &hex(&Sha256::digest(source)), &reply)?;
            assert_eq!(blocks(&data)?, vec![(0, frame, 12, expected.as_slice())]);
            assert_eq!(u32::from_le_bytes(data[15..19].try_into()?), if frame == 2 { 5 } else { 4 });
        }
        Ok(())
    }

    #[test]
    fn unrelated_and_ambiguous_declarations_leave_a_gap() -> Result<()> {
        let mut movie = MOVIE.to_vec();
        let entry = declaration("f_Main", &[0], false);
        movie.extend(tag(12, &declaration("another", &entry, false)));
        movie.extend(tag(12, b"\x88\x09\x00\x01\x00f_Main\0\0")); // constant pool
        movie.extend(tag(12, b"\x9b\x0b\x00f_Main\0\0\0\xff\xff")); // truncated body
        for count in 0..=2 {
            let mut swf = movie.clone();
            swf.extend(tag(0, &[]));
            assert_eq!(response(b"test", &swf, false)?.is_some(), count == 1);
            movie.extend(tag(12, &entry));
        }
        Ok(())
    }

    #[test]
    fn omitted_end_requires_the_exact_final_frame_and_length() -> Result<()> {
        let mut swf = MOVIE.to_vec();
        swf.extend(tag(12, &declaration("f_Main", &[0], true)));
        swf.extend(tag(1, &[]));
        swf.extend(tag(1, &[]));
        assert!(scripts::capture(&swf, false).is_err());
        let size = swf.len() as u32;
        swf[4..8].copy_from_slice(&size.to_le_bytes());
        assert!(scripts::capture(&swf, false)?.is_some());
        swf[12] = 3;
        assert!(scripts::capture(&swf, false).is_err());
        swf[12] = 2;
        swf.pop();
        assert!(scripts::capture(&swf, false).is_err());
        Ok(())
    }

    #[test]
    fn invalid_input_never_sends_a_partial_response() {
        let mut output = Vec::new();
        assert!(capture_scripts(&b"invalid"[..], &mut output, true).is_err());
        assert!(capture_scripts(std::io::repeat(0), &mut output, false).is_err());
        assert!(output.is_empty());
    }

    #[test]
    #[ignore = "Set CT_PACK_DIR to resource_packs containing the vanilla playback pack"]
    fn captured_script_paks() -> Result<()> {
        let packs = std::path::PathBuf::from(std::env::var_os("CT_PACK_DIR").context("CT_PACK_DIR")?);
        let dir = packs.parent().context("Invalid folder")?;
        if crate::mod_pack::studio_dir()? != dir {
            crate::mod_pack::use_helper_installation(dir.into())?;
        }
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
        // Refracted puts f_Init and f_Main on separate frames in this level.
        let moved = indexes.iter().find(|(edition, _, _)| edition.starts_with("Refracted "))
            .and_then(|(_, _, index)| index.movies.get("level70"));
        let bridge = std::env::var_os("CT_SCRIPT_BRIDGE");
        for (name, hash) in [("main", main), ("level20", level)]
            .into_iter().chain(modified.map(|hash| ("main", hash))).chain(modified_level)
            .chain(moved.map(|hash| ("level70", hash)))
        {
            let (_, source) = pages.find(hash, pak::LIMIT)?;
            let mut reply = Vec::new();
            assert!(capture_scripts(&source[..], &mut reply, name == "main")?, "{name} {hash}");
            let data = receive(name, hash, &reply)?;
            let swf = pak::decode(&source)?;
            assert!(&reply[64..128] == hex(&Sha256::digest(&swf)).as_bytes());
            let captured = blocks(&data)?;
            ensure!(captured.len() == 1, "Expected one gameplay block for {name}");
            let (sprite, frame, kind, bytes) = captured[0];
            ensure!(sprite == 0 && kind == 12 && !bytes.is_empty(), "Expected root DoAction");
            if hash == main || Some(hash) == moved { assert_eq!(frame, 2); }
            if hash == level { assert_eq!(frame, 1); }
            assert!(scripts::primary_entry(&data, name == "main"), "{name} {hash}");
            // Check against the original tag at the recorded ordinal without
            // depending on whether unrelated sprite timelines can be parsed.
            let ordinal = u32::from_le_bytes(data[15..19].try_into()?);
            let mut root = Reader::new(&swf[8..]);
            root.rect()?;
            root.take(4)?;
            let mut actual_frame = 1;
            for _ in 1..ordinal {
                if root.tag()?.0 == 1 { actual_frame += 1; }
            }
            ensure!(frame == actual_frame && root.tag()? == (12, bytes), "{name} changed the gameplay block");
            eprintln!("{name} {hash} · root frame {frame} · {} script bytes · {} wire bytes",
                bytes.len(), reply.len());
            if let Some(path) = &bridge {
                verify_bridge(path, name, &source, hash, &data)?;
            }
        }
        Ok(())
    }
}
