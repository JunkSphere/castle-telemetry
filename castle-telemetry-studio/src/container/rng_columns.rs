//! Offline codec 7 for one independent RNG frame. Keep any leading fragment
//! (including the normal 64-byte header), then transpose 128-byte records.
//! Every prediction carries a wrapping residual, even for inconsistent
//! checkpoints, missing draws, unexpected flags and incomplete captures.
use super::{MAX_FRAME, u32le};
use crate::rng::State;
use anyhow::{Result, ensure};

const RECORD: usize = 128;
const KIND: usize = 8;
const KINDS: usize = 10;
const WORDS: usize = RECORD / 4;

struct History {
    last: [[u32; WORDS]; KINDS],
    state: State,
    draw: u32,
    pending_draw: bool,
    // Most recent MT position, native call count and draw ordinal.
    index: u32,
    calls: u32,
    ordinal: u32,
}

impl History {
    fn new() -> Self {
        Self {
            last: [[0; WORDS]; KINDS], state: State { words: vec![0; 624], index: 0 },
            draw: 0, pending_draw: false, index: 0, calls: 0, ordinal: 0,
        }
    }

    // Window-only predictions. A draw records its counters before the
    // surrounding RandomN operation increments the native call count.
    fn predict(&self, kind: usize, row: &[u32; WORDS], p: &mut [u32; WORDS], inverse: bool) {
        p[0] = p[0].wrapping_add(1);
        p[4] = match kind {
            6 => self.last[6][4].wrapping_add(1),
            7 => self.last[6][4],
            _ => self.last[0][4],
        };
        match kind {
            1 | 6 | 7 => {
                p[12] = self.index;
                p[13] = self.calls;
                if kind != 1 { p[16] = self.ordinal; }
            }
            3 => {
                p[6] = self.last[5][6].wrapping_add(1);
                p[13] = self.index;
                p[14] = if self.index >= 624 { 1 } else { self.index + 1 };
                p[18] = self.calls;
                p[19] = self.calls;
                p[20] = self.ordinal.wrapping_add(1);
            }
            5 => {
                p[6] = p[6].wrapping_add(1);
                if self.pending_draw {
                    let draw = &self.last[3];
                    p[22..24].copy_from_slice(&draw[13..15]);
                    p[24] = draw[18];
                    p[25] = draw[19].wrapping_add(1);
                    p[28..30].copy_from_slice(&draw[23..25]);
                } else {
                    p[22..24].fill(self.index);
                    p[24..26].fill(self.calls);
                }
                // Integer arguments normally equal the converted bound.
                // Reconstruct the corrected bound before predicting the result.
                let value = |i: usize, prediction: u32| {
                    if inverse { row[i].wrapping_add(prediction) } else { row[i] }
                };
                if value(14, p[14]) == 4 { p[19] = value(15, p[15]); }
                if value(9, p[9]) & 32 != 0 { p[20] = value(19, p[19]).max(1); }
            }
            _ => {}
        }
    }

    fn observe(&mut self, kind: usize, row: &[u32; WORDS]) {
        self.last[0][4] = row[4];
        match kind {
            1 | 6 | 7 => {
                self.index = row[12];
                self.calls = row[13];
                if kind != 1 { self.ordinal = row[16]; }
            }
            3 => {
                self.pending_draw = true;
                self.index = row[14];
                self.calls = row[19];
                self.ordinal = row[20];
            }
            4 => { self.index = row[14]; self.calls = row[16]; }
            5 => { self.pending_draw = false; self.index = row[23]; self.calls = row[25]; }
            _ => {}
        }
    }
}

fn transform(src: &[u8], inverse: bool) -> Result<Vec<u8>> {
    transform_with(src, inverse, &mut History::new(), false)
}

fn transform_with(src: &[u8], inverse: bool, history: &mut History, shared: bool) -> Result<Vec<u8>> {
    ensure!((RECORD..=MAX_FRAME).contains(&src.len()), "Invalid RNG column frame size");
    let prefix = src.len() % RECORD;
    let body = &src[prefix..];
    let count = body.len() / RECORD;
    let kind_at = |i: usize| {
        let pos = if inverse { i * 4 } else { i * RECORD + KIND * 4 };
        u32le(body, pos) as usize
    };

    // Kind words appear first, in original order. Each kind then has 31
    // columns containing exactly as many u32s as there are rows of that kind.
    let mut stride = [0usize; KINDS];
    for i in 0..count {
        let kind = kind_at(i);
        ensure!((1..KINDS).contains(&kind), "Unknown RNG column kind");
        stride[kind] += 4;
    }
    let mut next = [0usize; KINDS];
    let mut offset = count * 4;
    for k in 1..KINDS {
        next[k] = offset;
        offset += stride[k] * (WORDS - 1);
    }

    let mut out = src.to_vec();
    let dest = &mut out[prefix..];
    for i in 0..count {
        let k = kind_at(i);
        let at = |j: usize| {
            if j == KIND { i * 4 }
            else { next[k] + (j - usize::from(j > KIND)) * stride[k] }
        };
        let mut row = [0u32; WORDS];
        let mut predicted = history.last[k];
        // Sequence and QPC are shared across all kinds. Use slot zero
        // for that history since kind zero has no records.
        predicted[..4].copy_from_slice(&history.last[0][..4]);
        predicted[KIND] = 0;
        for (j, word) in row.iter_mut().enumerate() {
            let pos = if inverse { at(j) } else { i * RECORD + j * 4 };
            *word = u32le(body, pos);
        }
        if shared { history.predict(k, &row, &mut predicted, inverse); }
        // These ordinary fields control the special predictions below.
        // They must be read as original values on both paths.
        let value = |j: usize| {
            if inverse { row[j].wrapping_add(predicted[j]) } else { row[j] }
        };
        let start = value(12) as usize;
        match k {
            1 => history.state.index = if start <= 625 { start } else { 0 },
            2 if start < 624 => {
                let n = (624 - start).min(19);
                predicted[13..13 + n].copy_from_slice(&history.state.words[start..start + n]);
            }
            3 => predicted[12] = history.state.next_word(),
            4 => history.state = State::seeded(start as u32),
            5 => predicted[18] = (history.draw & value(26)).checked_rem(value(20)).unwrap_or(0),
            _ => {}
        }
        for (j, word) in row.iter_mut().enumerate() {
            let (pos, stored) = if inverse {
                *word = word.wrapping_add(predicted[j]);
                (i * RECORD + j * 4, *word)
            } else {
                (at(j), word.wrapping_sub(predicted[j]))
            };
            dest[pos..pos + 4].copy_from_slice(&stored.to_le_bytes());
        }
        if k == 2 && start < 624 {
            let n = (624 - start).min(19);
            history.state.words[start..start + n].copy_from_slice(&row[13..13 + n]);
        } else if k == 3 {
            history.draw = row[12];
        }
        if shared { history.observe(k, &row); }
        history.last[0][..4].copy_from_slice(&row[..4]);
        history.last[k] = row;
        next[k] += 4;
    }
    Ok(out)
}

/// Convert independent codec 7 columns to or from one codec 9 prediction
/// window. Validate the entire layout before replacing any packet.
pub(crate) fn continuous(packets: &mut [Vec<u8>], inverse: bool) -> Result<()> {
    ensure!((1..=128).contains(&packets.len()), "Invalid RNG prediction window size");
    for packet in packets.iter() {
        ensure!((RECORD..=MAX_FRAME).contains(&packet.len()), "Invalid RNG column frame size");
        let prefix = packet.len() % RECORD;
        for i in 0..packet.len() / RECORD {
            ensure!((1..KINDS).contains(&(u32le(packet, prefix + i * 4) as usize)),
                "Unknown RNG column kind");
        }
    }
    let mut shared = History::new();
    for packet in packets {
        *packet = if inverse {
            let raw = transform_with(packet, true, &mut shared, true)?;
            transform(&raw, false)?
        } else {
            let raw = transform(packet, true)?;
            transform_with(&raw, false, &mut shared, true)?
        };
    }
    Ok(())
}

pub(super) fn encode(raw: &[u8]) -> Option<Vec<u8>> {
    transform(raw, false).ok()
}

pub(super) fn decode(encoded: &[u8], raw_size: usize) -> Result<Vec<u8>> {
    ensure!(encoded.len() == raw_size, "Wrong RNG column frame length");
    transform(encoded, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(data: &mut Vec<u8>, fields: &[(usize, u32)]) {
        let mut r = [0u8; RECORD];
        for &(i, value) in fields {
            r[4 * i..4 * i + 4].copy_from_slice(&value.to_le_bytes());
        }
        data.extend_from_slice(&r);
    }

    #[test]
    fn window_keeps_random_state_and_tick_counters_across_packets() -> Result<()> {
        let mut model = State::seeded(12345);
        let raw = model.next_word();
        let mut start = vec![0xab; 64];
        row(&mut start, &[(8, 4), (12, 12345)]);
        row(&mut start, &[(8, 6), (4, 41), (12, 624), (13, u32::MAX), (16, 8)]);
        let mut draw = Vec::new();
        row(&mut draw, &[(8, 3), (4, 41), (12, raw), (13, 624), (14, 1), (18, u32::MAX),
            (19, u32::MAX), (20, 9), (23, 811)]);
        let mut call = Vec::new();
        row(&mut call, &[(8, 5), (4, 41), (9, 32), (14, 4), (15, 19), (18, raw % 19),
            (19, 19), (20, 19), (22, 624), (23, 1), (24, u32::MAX), (26, u32::MAX), (28, 811)]);
        let mut end = Vec::new();
        row(&mut end, &[(8, 7), (4, 41), (12, 1), (16, 9)]);
        let originals = [start, draw, call, end].map(|r| encode(&r).unwrap());
        let mut packets = originals.clone();
        continuous(&mut packets, false)?;
        assert_eq!(&packets[0][..64], &[0xab; 64]);
        // In a one-row frame, fields after kind retain their word offsets.
        for (i, fields) in [(1, &[12, 13, 14, 18, 19, 20][..]),
            (2, &[18, 19, 20, 22, 23, 24, 25, 28]), (3, &[12, 13, 16])]
        {
            for &j in fields { assert_eq!(u32le(&packets[i], 4 * j), 0); }
        }
        continuous(&mut packets, true)?;
        assert_eq!(packets, originals);
        Ok(())
    }

    #[test]
    fn window_preserves_unusual_residuals_and_rejects_invalid_packets() -> Result<()> {
        let mut packets = Vec::new();
        for i in 0..128 {
            let mut raw = vec![9; i % RECORD];
            for k in 1..=9 {
                row(&mut raw, &[(8, k), (0, u32::MAX), (9, 32), (12, 623), (14, 4),
                    (15, 3), (19, 0), (20, 0), (23, u32::MAX), (25, u32::MAX)]);
            }
            packets.push(encode(&raw).unwrap());
        }
        let original = packets.clone();
        continuous(&mut packets, false)?;
        continuous(&mut packets, true)?;
        assert_eq!(packets, original);
        packets.push(vec![0; RECORD]);
        assert!(continuous(&mut packets, false).is_err());
        assert!(continuous(&mut [], false).is_err());
        packets.pop();
        packets[127][127] = 0;
        let malformed = packets.clone();
        assert!(continuous(&mut packets, true).is_err());
        assert_eq!(packets, malformed);
        Ok(())
    }

    #[test]
    fn column_locations_and_global_wrap() -> Result<()> {
        let mut data = vec![35; 64];
        row(&mut data, &[(0, u32::MAX), (8, 7), (10, 4)]);
        row(&mut data, &[(0, 0), (8, 6), (10, 7)]);
        row(&mut data, &[(0, 1), (8, 7), (10, 2)]);
        let mut expected = data[..64].to_vec();
        let mut words = [0u32; 96];
        words[..3].copy_from_slice(&[7, 6, 7]);
        words[3] = 1;
        words[3 + 9] = 7;
        words[34..36].copy_from_slice(&[u32::MAX, 1]);
        words[52..54].copy_from_slice(&[4, u32::MAX - 1]);
        expected.extend(words.into_iter().flat_map(u32::to_le_bytes));
        assert_eq!(encode(&data).unwrap(), expected);
        assert_eq!(decode(&expected, data.len())?, data);
        Ok(())
    }

    #[test]
    fn checkpoint_draw_and_mismatch_residuals_are_exact() -> Result<()> {
        let mut data = vec![0; 37];
        row(&mut data, &[(8, 4), (12, 1234567)]);
        let mut model = State::seeded(1234567);
        let actual = model.next_word();
        row(&mut data, &[(8, 3), (12, actual)]);
        row(&mut data, &[(8, 5), (18, actual % 19), (20, 19), (26, u32::MAX)]);
        row(&mut data, &[(8, 1), (12, 1)]);
        row(&mut data, &[(8, 2), (12, 623), (13, model.words[623])]);
        row(&mut data, &[(8, 2), (12, 623), (13, model.words[623].wrapping_add(7))]);
        row(&mut data, &[(8, 2), (12, u32::MAX), (13, 8)]);
        row(&mut data, &[(8, 1), (12, u32::MAX)]);
        row(&mut data, &[(8, 3), (12, 0xdeadbeef)]);
        row(&mut data, &[(8, 5), (18, 27), (20, 0)]);
        let wire = encode(&data).unwrap();
        let word = |i: usize| u32le(&wire, 37 + 4 * i);
        assert_eq!(word(10 + 2 * 31 + 12 * 3), 0);
        assert_eq!(word(10 + 2 * 31 + 12 * 3 + 1), 7);
        assert_eq!(word(10 + 5 * 31 + 11 * 2), 0);
        assert_eq!(word(10 + 8 * 31 + 17 * 2), 0);
        assert_eq!(decode(&wire, data.len())?, data);
        Ok(())
    }

    #[test]
    fn frame_bounds_unknown_kinds_and_resets() -> Result<()> {
        assert!(encode(&[0; 127]).is_none());
        assert!(decode(&[0; 128], 128).is_err());
        assert!(decode(&[0; 128], 127).is_err());
        assert!(encode(&vec![0; MAX_FRAME + 1]).is_none());
        let mut data = Vec::new();
        for i in 0..MAX_FRAME / RECORD {
            row(&mut data, &[(8, (i % 9 + 1) as u32), (12, i as u32)]);
        }
        let mut wire = encode(&data).unwrap();
        assert_eq!(decode(&wire, data.len())?, data);
        assert_eq!(encode(&data).unwrap(), wire);
        wire[0] = 10;
        assert!(decode(&wire, data.len()).is_err());
        data[KIND * 4] = 0;
        assert!(encode(&data).is_none());
        Ok(())
    }
}
