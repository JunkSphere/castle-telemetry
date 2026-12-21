//! Demo conversion never consults the game folder. A verified recipe is
//! checked again on the finished recording to catch any input removed by
//! the gameplay filter that was required to regenerate artwork.
use crate::{
    artwork::Playback,
    assets,
    container::{Container, MAX_FRAME, Writer},
};
use anyhow::{Result, ensure};
use std::io::Write;

pub(super) fn copy(
    c: &mut Container,
    w: &mut Writer<impl Write>,
    progress: &mut impl FnMut(&str),
) -> Result<bool> {
    if c.lengths[2] == 0 {
        return Ok(false);
    }
    c.load.check()?;
    progress("Comparing artwork with installed resource packs…");
    if let Ok((manifest, remaining)) = Playback::compact_demo(c, &mut *progress) {
        write_recipe(c, w, &manifest, remaining)?;
        return Ok(true);
    }

    // This can also be a recording that is already fully linked. Its recipe
    // still needs verification after filtering. Preserve any custom or
    // unavailable resources verbatim instead of substituting another pack.
    c.load.check()?;
    progress("Keeping original artwork and resource references…");
    let linked = assets::catalog(c)
        .ok()
        .flatten()
        .is_some_and(|art| !art.linked.packs.is_empty());
    // Artwork frames are independent. Check each one and reuse its stored
    // bytes, even when gameplay and RNG frames were interleaved with them.
    for i in 0..c.stream_frames(2).len() {
        let id = c.stream_frames(2)[i];
        w.preserve(3, c.packet(id)?)?;
    }
    Ok(linked)
}

fn write_recipe(
    c: &Container,
    w: &mut Writer<impl Write>,
    manifest: &assets::Manifest,
    remaining: Vec<Vec<u8>>,
) -> Result<()> {
    // The ordinary short manifest prefix needs no seek or second writer.
    // Compact recipes have a 1 MiB ceiling, even for large worlds.
    let mut frame = vec![0u8; 4];
    serde_json::to_writer(&mut frame, manifest)?;
    ensure!(frame.len() <= MAX_FRAME, "Playback resource list too large");
    let size = u32::try_from(frame.len() - 4)?;
    frame[..4].copy_from_slice(&size.to_le_bytes());
    c.load.check()?;
    w.frame(3, &frame)?;
    for page in remaining {
        c.load.check()?;
        w.stream(3, page.as_slice())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container::{CHUNK, hex, u32le};
    use sha2::{Digest, Sha256};
    use std::io::Cursor;

    fn source(bytes: Vec<u8>) -> Result<Container> {
        Container::from_source(Box::new(Cursor::new(bytes)))
    }

    #[test]
    fn no_artwork_does_not_write_an_asset_stream() -> Result<()> {
        let mut raw = Writer::new(Vec::new())?;
        raw.frame(1, b"{\"event\":\"session\"}\n")?;
        let mut input = source(raw.finish()?)?;
        let mut w = Writer::new(Vec::new())?;
        w.frame(1, b"{\"event\":\"session\",\"demo\":true}\n")?;
        assert!(!copy(&mut input, &mut w, &mut |_| {})?);
        assert_eq!(source(w.finish()?)?.lengths[2], 0);
        Ok(())
    }

    #[test]
    fn custom_art_larger_than_a_frame_survives_conversion_in_order() -> Result<()> {
        let mut image = b"\x89PNG\r\n\x1a\n".to_vec();
        image.resize(MAX_FRAME + 91, 3);
        image[CHUNK] = 19;
        image[MAX_FRAME] = 22;
        let digest = hex(&Sha256::digest(&image));
        let manifest = assets::Manifest {
            version: 1,
            images: vec![assets::Image {
                id: "custom".into(),
                length: image.len() as u64,
                sha256: digest.clone(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut raw = Writer::with_assets(Cursor::new(Vec::new()))?;
        raw.frame(1, b"{\"event\":\"session\"}\n")?;
        raw.manifest(&manifest)?;
        raw.frame_at_level(3, &image[..MAX_FRAME], 6)?;
        raw.frame(2, b"interleaved RNG")?;
        raw.frame(3, &image[MAX_FRAME..])?;
        let original = raw.finish()?.into_inner();
        let mut input = source(original.clone())?;
        let mut w = Writer::with_assets(Vec::new())?;
        w.frame(1, b"{\"event\":\"session\",\"demo\":true}\n")?;
        assert!(!copy(&mut input, &mut w, &mut |_| {})?);
        let converted = w.finish()?;
        let mut out = source(converted.clone())?;
        // Preserve boundaries, codecs, CRCs and exact payloads. Only the
        // sequence field changes when the interleaved RNG frame disappears.
        assert_eq!(out.lengths[1], 0);
        assert_eq!(out.stream_frames(2).len(), input.stream_frames(2).len());
        for (&a, &b) in input.stream_frames(2).iter().zip(out.stream_frames(2)) {
            let src = input.frames[a].offset as usize - 32;
            let dst = out.frames[b].offset as usize - 32;
            let len = 32 + u32le(&original, src + 12) as usize;
            assert_eq!(&original[src..src + 16], &converted[dst..dst + 16]);
            assert_eq!(&original[src + 24..src + len], &converted[dst + 24..dst + len]);
        }
        assert_eq!(out.lengths[2], input.lengths[2]);
        let n = out.lengths[2] as usize;
        assert_eq!(assets::read_asset(&mut out, 0, n)?, assets::read_asset(&mut input, 0, n)?);
        let catalog = assets::catalog(&mut out)?.unwrap();
        assert_eq!(catalog.load(&mut out, &digest)?, image);
        Ok(())
    }

    #[test]
    fn fallback_rejects_bad_checksums_in_raw_and_compressed_artwork() -> Result<()> {
        let mut raw = Writer::with_assets(Cursor::new(Vec::new()))?;
        raw.frame(1, b"{\"event\":\"session\"}\n")?;
        raw.manifest(&assets::Manifest { version: 1, ..Default::default() })?;
        raw.frame(3, &[42; 4096])?;
        let original = raw.finish()?.into_inner();
        let input = source(original.clone())?;
        let frames = input.stream_frames(2);
        for (&id, codec) in [(frames.first().unwrap(), 0), (frames.last().unwrap(), 1)] {
            let header = input.frames[id].offset as usize - 32;
            assert_eq!(u32le(&original, header + 4), codec);
            let mut corrupt = original.clone();
            corrupt[header + 24] ^= 1;
            let mut broken = source(corrupt)?;
            let mut w = Writer::with_assets(Vec::new())?;
            let err = copy(&mut broken, &mut w, &mut |_| {}).unwrap_err();
            assert!(err.to_string().contains("checksum"));
        }
        Ok(())
    }

    #[test]
    fn non_seekable_writer_keeps_custom_supplements_after_the_manifest() -> Result<()> {
        let custom = vec![42; CHUNK + 57];
        let digest = hex(&Sha256::digest(&custom));
        let recipe: assets::Manifest = serde_json::from_value(serde_json::json!({
            "version": 1,
            "playback": {
                "revision": 2, "automatic": true,
                "movies": { "main": "ab".repeat(32), "custom": digest.clone() },
                "attached": { (digest.clone()): custom.len() },
                "result": "cd".repeat(32),
            }
        }))?;
        let mut raw = Writer::new(Vec::new())?;
        raw.frame(1, b"{\"event\":\"session\"}\n")?;
        let input = source(raw.finish()?)?;
        let mut w = Writer::with_assets(Vec::new())?;
        w.frame(1, b"{\"event\":\"session\",\"demo\":true}\n")?;
        write_recipe(&input, &mut w, &recipe, vec![custom.clone()])?;
        let mut out = source(w.finish()?)?;
        let (actual, start) = assets::read_manifest(&mut out)?;
        assert_eq!(serde_json::to_vec(&actual)?, serde_json::to_vec(&recipe)?);
        assert_eq!(assets::read_asset(&mut out, start, custom.len())?, custom);
        assert_eq!(out.lengths[2], start + custom.len() as u64);
        Ok(())
    }

}
