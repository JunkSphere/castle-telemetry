// Audio files come only from a fixed local resource pack. A log can request a
// digest, never a filesystem path or a decoder input of its own choosing.
use crate::vanilla::{Edition, Pack};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
pub struct Bank(Vec<Pack>);
impl Bank {
    pub fn installed() -> Result<Self> {
        let mut all = vec![Edition::Vanilla0614, Edition::Troll512v0614];
        all.extend(crate::mod_pack::available().into_iter().map(|(id, _)| id));
        let packs: Vec<_> = all
            .into_iter()
            .filter_map(|id| Pack::installed(id).ok())
            .collect();
        ensure!(
            !packs.is_empty(),
            "No valid resource packs installed beside Studio"
        );
        Ok(Self(packs))
    }
    pub fn load(&self, id: &str) -> Result<Clip> {
        for p in &self.0 {
            if let Some(size) = p.size(id) {
                return Clip::parse(&p.read(id, size)?);
            }
        }
        anyhow::bail!("No audio with this recorded digest in your installed packs")
    }
}
pub struct Clip {
    pub format: [u8; 18],
    pub packets: Vec<u32>,
    pub samples: Vec<u8>,
}
impl Clip {
    pub(crate) fn parse(b: &[u8]) -> Result<Self> {
        ensure!(
            b.len() >= 12 && &b[..4] == b"RIFF" && matches!(&b[8..12], b"XWMA" | b"WAVE"),
            "Expected XWMA or PCM WAV"
        );
        let pcm = &b[8..12] == b"WAVE";
        if pcm {
            let len = u32::from_le_bytes(b[4..8].try_into()?) as usize;
            ensure!(len == b.len() - 8, "Inconsistent WAV size");
        }
        let mut p = 12usize;
        let (mut fmt, mut dpds, mut data) = (&[][..], &[][..], &[][..]);
        while p + 8 <= b.len() {
            let n = u32::from_le_bytes(b[p + 4..p + 8].try_into()?) as usize;
            let end = (p + 8).checked_add(n).context("Invalid audio chunk")?;
            let body = b.get(p + 8..end).context("Truncated audio chunk")?;
            match &b[p..p + 4] {
                b"fmt " => fmt = body,
                b"dpds" => dpds = body,
                b"data" => data = body,
                _ => {}
            }
            p = end + (n % 2)
        }
        if pcm {
            // A few mods keep the game's extension on ordinary PCM RIFF
            // clips. Store the original file intact, normalising only the
            // WAVEFORMATEX structure passed to the device.
            ensure!(
                p == b.len()
                    && dpds.is_empty()
                    && (fmt.len() == 16 || (fmt.len() == 18 && fmt[16..] == [0, 0])),
                "Invalid WAV chunks"
            );
            let word = |offset: usize| u16::from_le_bytes([fmt[offset], fmt[offset + 1]]);
            let channels = word(2);
            let rate = u32::from_le_bytes(fmt[4..8].try_into()?);
            let bytes_per_second = u32::from_le_bytes(fmt[8..12].try_into()?);
            ensure!(
                word(0) == 1
                    && matches!(channels, 1 | 2)
                    && word(14) == 16
                    && (1_000..=200_000).contains(&rate)
                    && word(12) == channels * 2
                    && bytes_per_second == rate * u32::from(channels) * 2,
                "Unsupported PCM format"
            );
            ensure!(
                !data.is_empty() && data.len().is_multiple_of(usize::from(word(12))),
                "Incomplete PCM frames"
            );
            let mut format = [0; 18];
            format[..16].copy_from_slice(&fmt[..16]);
            return Ok(Self {
                format,
                packets: Vec::new(),
                samples: data.to_vec(),
            });
        }
        // Some mod encoders wrap WMAudioV2 in WAVEFORMATEXTENSIBLE.
        // Keep the packed file untouched. Normalise only the XAudio2 descriptor.
        let mut xwma = [0u8; 18];
        if fmt.len() == 40 && fmt[..2] == [0xfe, 0xff] {
            const WMA2: [u8; 16] = [
                0x61, 1, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71,
            ];
            let block = usize::from(u16::from_le_bytes(fmt[12..14].try_into()?));
            let mask = u32::from_le_bytes(fmt[20..24].try_into()?);
            ensure!(
                fmt[14..20] == [16, 0, 22, 0, 16, 0]
                    && fmt[24..] == WMA2
                    && matches!((fmt[2], mask), (1, 4) | (2, 3))
                    && block > 0
                    && block.checked_mul(dpds.len() / 4) == Some(data.len()),
                "Unsupported extended XWMA format"
            );
            xwma[..2].copy_from_slice(&WMA2[..2]);
            xwma[2..16].copy_from_slice(&fmt[2..16]);
            fmt = &xwma;
        }
        ensure!(
            fmt.len() == 18
                && fmt[..2] == [0x61, 1]
                && matches!(fmt[2], 1 | 2)
                && fmt[3] == 0
                && fmt[16..] == [0, 0],
            "Unsupported stream format"
        );
        ensure!(
            !dpds.is_empty()
                && dpds.len().is_multiple_of(4)
                && !data.is_empty()
                && data.len().is_multiple_of(dpds.len() / 4),
            "Invalid audio packet table"
        );
        let packets: Vec<u32> = dpds
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(u32::from_le_bytes)
            .collect();
        ensure!(
            packets.windows(2).all(|p| p[0] <= p[1]),
            "Invalid packet order"
        );
        Ok(Self {
            format: fmt.try_into()?,
            packets,
            samples: data.to_vec(),
        })
    }
}
#[derive(Debug, Clone)]
pub struct Cue {
    pub action: String,
    pub asset: String,
    pub id: String,
    pub object: String,
    pub volume: f32,
    pub pan: f32,
    pub repeat: bool,
    pub linked: bool,
    pub track: Option<i64>,
    pub arg: Option<f64>,
    pub seq: u64,
}
impl Cue {
    pub fn parse(v: &Value) -> Self {
        let action = v["action"].as_str().unwrap_or("");
        let music = action.starts_with("music_");
        let arg = |i: usize| &v["args"][i]["value"];
        let repeat = if !matches!(action, "music_start" | "start") {
            // Control arguments (including the optional fade flag) never start loops.
            false
        } else if music {
            arg(1).as_bool().unwrap_or_else(|| {
                arg(1)
                    .as_f64()
                    .map_or(v["args"].as_array().is_some_and(|a| a.len() == 1), |f| {
                        f != 0.
                    })
            })
        } else {
            arg(1)
                .as_f64()
                .is_some_and(|x| (x.trunc() as i32 as u32) > 1)
        };
        Self {
            action: action.into(),
            asset: v["asset"].as_str().unwrap_or("").into(),
            id: v["sha256"].as_str().unwrap_or("").into(),
            object: if music {
                "music".into()
            } else {
                v["sound_object"].as_str().unwrap_or("").into()
            },
            volume: v["volume"]["value"].as_f64().unwrap_or(1.).clamp(0., 1.) as f32,
            pan: v["pan"]["value"]
                .as_f64()
                .unwrap_or_default()
                .clamp(-1., 1.) as f32,
            repeat,
            linked: music || v["attached"] == true,
            track: v["track"].as_i64(),
            arg: arg(0).as_f64(),
            seq: v["seq"].as_u64().unwrap_or(0),
        }
    }
    pub fn start(&self) -> bool {
        matches!(self.action.as_str(), "start" | "music_start")
    }
    pub fn music(&self) -> bool {
        self.action.starts_with("music_")
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pcm_with_padded_metadata_and_missing_frames() {
        let mut b=b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0\x44\xac\0\0\x10\xb1\x02\0\x04\0\x10\0JUNK\x01\0\0\0X\0data\x04\0\0\0abcd".to_vec();
        let len = (b.len() - 8) as u32;
        b[4..8].copy_from_slice(&len.to_le_bytes());
        let clip = Clip::parse(&b).unwrap();
        assert_eq!(&clip.samples, b"abcd");
        assert!(clip.packets.is_empty());
        assert_eq!(&clip.format[16..], &[0, 0]);
        for offset in [4, 20, 22, 24, 28, 32, 34, 50] {
            let mut bad = b.clone();
            bad[offset] ^= 1;
            assert!(Clip::parse(&bad).is_err());
        }
        for end in 0..b.len() {
            assert!(Clip::parse(&b[..end]).is_err())
        }
    }
    #[test]
    fn xwma_extensible_checks_codec_and_packet_layout() {
        let mut b = b"RIFF\0\0\0\0XWMAfmt \x28\0\0\0\xfe\xff\x02\0\x80\xbb\0\0\xc0\x5d\0\0\x04\0\x10\0\x16\0\x10\0\x03\0\0\0\x61\x01\0\0\0\0\x10\0\x80\0\0\xaa\0\x38\x9b\x71dpds\x04\0\0\0\x08\0\0\0data\x04\0\0\0abcd".to_vec();
        let n = (b.len() - 8) as u32;
        b[4..8].copy_from_slice(&n.to_le_bytes());
        let clip = Clip::parse(&b).unwrap();
        assert_eq!(&clip.format[..2], &[0x61, 1]);
        assert_eq!(&clip.format[2..16], &b[22..36]);
        assert_eq!(&clip.format[16..], &[0, 0]);
        assert_eq!(clip.packets, [8]);
        assert_eq!(&clip.samples, b"abcd");
        for i in [22, 32, 36, 40, 44, 59] {
            let mut bad = b.clone();
            bad[i] ^= 1;
            assert!(Clip::parse(&bad).is_err());
        }
        b[22] = 1;
        b[40] = 4;
        assert!(Clip::parse(&b).is_ok());
    }
    #[test]
    fn fade_request_keeps_the_argument_separate_from_track_and_loop() {
        for args in [
            serde_json::json!([{"value":75}]),
            serde_json::json!([{"value":75},{"value":true}]),
        ] {
            let c = Cue::parse(&serde_json::json!({"action":"music_fade_out","args":args}));
            assert!(c.music() && !c.repeat && !c.start());
            assert_eq!(c.arg, Some(75.));
            assert_eq!(c.track, None);
            assert!(c.id.is_empty() && c.asset.is_empty());
        }
    }
    #[test]
    fn control_arguments_do_not_request_loops() {
        for action in ["music_unregister", "music_stop", "music_clear", "music_register", "volume"] {
            let c = Cue::parse(&serde_json::json!({"action":action,"args":[{"value":10}]}));
            assert!(!c.repeat);
        }
        let start = Cue::parse(&serde_json::json!({"action":"music_start","args":[{"value":10}]}));
        assert!(start.repeat);
    }
    #[test]
    fn require_usable_evidence() {
        let v = serde_json::json!({"action":"start","args":[{"value":0},{"value":500}],"volume":{"value":2},"pan":{"value":-2}});
        let c = Cue::parse(&v);
        assert!(c.repeat && !c.linked && c.start());
        assert_eq!((c.volume, c.pan), (1., -1.));
        assert!(Clip::parse(b"RIFF0000XWMA").is_err());
        assert!(
            !Cue::parse(
                &serde_json::json!({"action":"music_start","args":[{"value":2},{"value":false}]})
            )
            .repeat
        );
    }
    #[test]
    #[ignore = "Install the audio bank beside the test binary"]
    fn entire_audio_pack() {
        let bank = Bank::installed().unwrap();
        let mut n = 0;
        let base = Pack::installed(Edition::Vanilla0614).unwrap();
        for id in base.ids() {
            if !base
                .read(id, base.size(id).unwrap())
                .unwrap()
                .starts_with(b"RIFF")
            {
                continue;
            }
            let clip = bank.load(id).unwrap();
            assert!(!clip.samples.is_empty());
            n += 1;
        }
        assert_eq!(n, 465);
        assert!(bank.load("not found").is_err());
    }
}
