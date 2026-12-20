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

fn transform(src: &[u8], inverse: bool) -> Result<Vec<u8>> {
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
    let mut last = [[0u32; WORDS]; KINDS];
    let mut state = State { words: vec![0; 624], index: 0 };
    let mut draw = 0;
    for i in 0..count {
        let k = kind_at(i);
        let at = |j: usize| {
            if j == KIND { i * 4 }
            else { next[k] + (j - usize::from(j > KIND)) * stride[k] }
        };
        let mut row = [0u32; WORDS];
        let mut predicted = last[k];
        // Sequence and QPC are shared across all kinds. Use slot zero
        // for that history since kind zero has no records.
        predicted[..4].copy_from_slice(&last[0][..4]);
        predicted[KIND] = 0;
        for (j, word) in row.iter_mut().enumerate() {
            let pos = if inverse { at(j) } else { i * RECORD + j * 4 };
            *word = u32le(body, pos);
        }
        // These ordinary fields control the special predictions below.
        // They must be read as original values on both paths.
        let value = |j: usize| {
            if inverse { row[j].wrapping_add(predicted[j]) } else { row[j] }
        };
        let start = value(12) as usize;
        match k {
            1 => state.index = if start <= 625 { start } else { 0 },
            2 if start < 624 => {
                let n = (624 - start).min(19);
                predicted[13..13 + n].copy_from_slice(&state.words[start..start + n]);
            }
            3 => predicted[12] = state.next_word(),
            4 => state = State::seeded(start as u32),
            5 => predicted[18] = (draw & value(26)).checked_rem(value(20)).unwrap_or(0),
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
            state.words[start..start + n].copy_from_slice(&row[13..13 + n]);
        } else if k == 3 {
            draw = row[12];
        }
        last[0][..4].copy_from_slice(&row[..4]);
        last[k] = row;
        next[k] += 4;
    }
    Ok(out)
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
