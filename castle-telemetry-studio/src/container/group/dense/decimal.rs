//! Group decimal differences by sign and precision. The adjacent flags
//! column already identifies every value, including the chunk boundaries.
//! Keep the original ZigZag codes as little-endian u32s in stable flag order.
use super::super::{LIMIT, MEMBERS, take};
use crate::container::delta::{get, put};
use anyhow::{Result, ensure};

const CHUNKS: usize = MEMBERS.div_ceil(8);

fn chunk<'a>(src: &mut &'a [u8]) -> Result<&'a [u8]> {
    let len = usize::try_from(get(src)?)?;
    take(src, len)
}

struct Layout<'a> {
    chunks: Vec<&'a [u8]>,
    // Word positions in the sorted column. A separate cursor for each
    // byte avoids sorting or allocating a permutation for every sample.
    starts: [usize; 256],
    words: usize,
}

fn layout(mut ids: &[u8]) -> Result<Layout<'_>> {
    ensure!(!ids.is_empty() && ids.len() <= LIMIT, "Invalid decimal flags column");
    let mut chunks = Vec::with_capacity(CHUNKS);
    let mut starts = [0usize; 256];
    let mut words = 0;
    while !ids.is_empty() {
        ensure!(chunks.len() < CHUNKS, "Too many decimal chunks");
        let flags = chunk(&mut ids)?;
        words += flags.len();
        ensure!(words <= LIMIT / 4, "Oversized decimal column");
        for &flag in flags {
            ensure!(flag & 127 <= 9, "Invalid decimal precision");
            starts[flag as usize] += 1;
        }
        chunks.push(flags);
    }
    let mut start = 0;
    for count in &mut starts {
        let n = *count;
        *count = start;
        start += n;
    }
    Ok(Layout { chunks, starts, words })
}

pub(super) fn encode(ids: &[u8], mut data: &[u8]) -> Result<Vec<u8>> {
    let Layout { chunks, mut starts, words } = layout(ids)?;
    ensure!((ids.len()..=LIMIT).contains(&data.len()), "Invalid decimal differences length");
    let mut out = vec![0; words * 4];
    let (values, _) = out.as_chunks_mut::<4>();
    for flags in chunks {
        let mut bytes = chunk(&mut data)?;
        for &flag in flags {
            let value = u32::try_from(get(&mut bytes)?)?;
            let index = &mut starts[flag as usize];
            values[*index] = value.to_le_bytes();
            *index += 1;
        }
        ensure!(bytes.is_empty(), "Extra decimal differences");
    }
    ensure!(data.is_empty(), "Extra decimal chunks");
    Ok(out)
}

fn width(value: u32) -> usize {
    (u32::BITS - value.leading_zeros()).max(1).div_ceil(7) as usize
}

pub(super) fn decode(ids: &[u8], data: &[u8], expected: usize) -> Result<Vec<u8>> {
    ensure!((ids.len()..=LIMIT).contains(&expected), "Invalid decimal output size");
    let Layout { chunks, starts, words } = layout(ids)?;
    ensure!(data.len() == words * 4, "Wrong number of decimal differences");
    let (values, _) = data.as_chunks::<4>();
    // Recover each canonical ULEB128 length before allocating. Each pass
    // visits exactly the histogram used to partition the words above.
    let mut positions = starts;
    let mut lengths = [0usize; CHUNKS];
    let mut total = 0;
    for (&flags, len) in chunks.iter().zip(&mut lengths) {
        for &flag in flags {
            let index = &mut positions[flag as usize];
            *len += width(u32::from_le_bytes(values[*index]));
            *index += 1;
        }
        total += width(*len as u32) + *len;
    }
    ensure!(total == expected, "Wrong decimal output length");
    let mut out = Vec::with_capacity(total);
    let mut positions = starts;
    for (flags, len) in chunks.into_iter().zip(lengths) {
        put(&mut out, len as u64);
        for &flag in flags {
            let index = &mut positions[flag as usize];
            put(&mut out, u64::from(u32::from_le_bytes(values[*index])));
            *index += 1;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_across_chunks_including_empty_chunks() -> Result<()> {
        let ids = [4, 134, 0, 134, 6, 0, 3, 9, 0, 137];
        let raw = [7, 0, 128, 1, 128, 128, 1, 127, 0, 7, 255, 255, 255, 255, 15, 1, 2];
        let sorted: Vec<u8> = [128, 1, 127, u32::MAX, 0, 16384, 2]
            .into_iter().flat_map(u32::to_le_bytes).collect();
        assert_eq!(encode(&ids, &raw)?, sorted);
        assert_eq!(decode(&ids, &sorted, raw.len())?, raw);
        assert!(encode(&[0], &[0])?.is_empty());
        assert_eq!(decode(&[0], &[], 1)?, [0]);
        Ok(())
    }

    #[test]
    fn recover_multibyte_lengths_for_a_full_group() -> Result<()> {
        let mut ids = Vec::new();
        let mut raw = Vec::new();
        for i in 0..CHUNKS {
            let n = if i == 0 { 127 } else { 4200 };
            put(&mut ids, n);
            put(&mut raw, n * 5);
            for j in 0..n {
                ids.push((j % 10) as u8);
                put(&mut raw, u64::from(u32::MAX) - j);
            }
        }
        let packed = encode(&ids, &raw)?;
        assert_eq!(decode(&ids, &packed, raw.len())?, raw);
        Ok(())
    }

    #[test]
    fn reject_bad_chunks_flags_words_and_bounds() {
        for ids in [&[][..], &[1], &[1, 10], &[1, 138], &[128, 0], &[0; CHUNKS + 1]] {
            assert!(encode(ids, &[1, 0]).is_err());
            assert!(decode(ids, &[0; 4], ids.len()).is_err());
        }
        let ids = [1, 128];
        for raw in [&[0, 1, 1][..], &[2, 0, 1], &[1, 1, 0], &[2, 128, 0], &[5, 128, 128, 128, 128, 16]] {
            assert!(encode(&ids, raw).is_err());
        }
        for n in [0, 3, 5, 8] {
            assert!(decode(&ids, &vec![0; n], 2).is_err());
        }
        for expected in [0, 1, 3, LIMIT, usize::MAX] {
            assert!(decode(&ids, &[0; 4], expected).is_err());
        }
    }
}
