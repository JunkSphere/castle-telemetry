//! Optional lossless coding of the first byte of each forward clock step.
//! A group shares one range model. The surrounding tags used as context
//! always belong to the current member. This restores timing.rs's original
//! four columns per member before any independent clock decoding.
use super::{COMPRESSED_BLOCK, MAX_FRAME, delta::{get, put}, range::{Decoder, Encoder}};
use anyhow::{Context, Result, ensure};

const CLOCK: u8 = 1;
const FORWARD: u8 = 16;
const BUCKETS: [u8; 9] = [4, 10, 14, 17, 21, 28, 39, 62, 128];
const TREES: usize = 1 + 25 + 256 + 256 * 10;

#[derive(Clone, Copy, Default)]
struct Count {
    n: u16,
    ones: u16,
}

impl Count {
    fn probability(self, prior: u32, weight: u32) -> u32 {
        ((u32::from(self.ones) << 16) + weight * prior) / (u32::from(self.n) + weight)
    }

    fn record(&mut self, bit: u32) {
        self.ones += bit as u16;
        self.n += 1;
        if self.n == 4096 {
            self.ones /= 2;
            self.n /= 2;
        }
    }
}

struct Model {
    counts: Vec<[Count; 256]>,
    previous: u8,
}

impl Model {
    fn new() -> Self {
        Self { counts: vec![[Count::default(); 256]; TREES], previous: 0 }
    }

    fn symbol(&mut self, tags: &[u8], i: usize, mut code: impl FnMut(u32, u32) -> Result<u32>) -> Result<u8> {
        let category = |pos: usize| match tags.get(pos) {
            Some(16) => 0usize,
            Some(0) => 1,
            Some(1) => 2,
            Some(17) => 3,
            _ => 4,
        };
        // From a general byte distribution down to a specific local pattern:
        // immediate neighbours, four pairs of forward-step flags, then the
        // previous first byte. Missing neighbours are never forward steps.
        let nearest = 5 * category(i.wrapping_sub(1)) + category(i + 1);
        let mut mask = 0;
        for j in 1..=4 {
            mask = (mask << 2)
                | (usize::from(tags.get(i.wrapping_sub(j)) != Some(&FORWARD)) << 1)
                | usize::from(tags.get(i + j) != Some(&FORWARD));
        }
        let bucket = BUCKETS.partition_point(|&edge| edge <= self.previous);
        let trees = [0, 1 + nearest, 26 + mask, 282 + mask * 10 + bucket];
        let mut node = 1usize;
        for shift in (0..8u32).rev() {
            let mut p = 32768;
            for (tree, weight) in trees.into_iter().zip([1, 4, 4, 8]) {
                p = self.counts[tree][node].probability(p, weight);
            }
            let bit = code(p.max(1), shift)?;
            for tree in trees { self.counts[tree][node].record(bit); }
            node = 2 * node + bit as usize;
        }
        self.previous = node as u8;
        Ok(self.previous)
    }
}

fn total_size(rows: &[(u8, usize)]) -> Result<usize> {
    ensure!((2..=64).contains(&rows.len()), "Invalid clock group count");
    let mut total = 0;
    for &(flags, n) in rows {
        ensure!(flags & CLOCK != 0 && (4..=COMPRESSED_BLOCK).contains(&n),
            "Invalid clock member");
        total += n;
    }
    ensure!(total <= 192 * MAX_FRAME, "Oversized clock group");
    Ok(total)
}

fn column<'a>(src: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = usize::try_from(get(src)?)?;
    let (data, tail) = src.split_at_checked(n).context("Short clock column")?;
    *src = tail;
    Ok(data)
}

fn append(out: &mut Vec<u8>, col: &[u8]) {
    put(out, col.len() as u64);
    out.extend_from_slice(col);
}

pub(crate) fn encode(mut input: &[u8], rows: &[(u8, usize)]) -> Option<Vec<u8>> {
    let total = total_size(rows).ok()?;
    if input.len() != total { return None; }
    let mut out = Vec::new();
    let mut model = Model::new();
    let mut encoder = Encoder::default();
    for &(_, n) in rows {
        let (mut row, tail) = input.split_at_checked(n)?;
        input = tail;
        let tags = column(&mut row).ok()?;
        let mut low = column(&mut row).ok()?.iter();
        let high = column(&mut row).ok()?;
        let back = column(&mut row).ok()?;
        if !row.is_empty() { return None; }
        for col in [tags, high, back] { append(&mut out, col); }
        for (i, &tag) in tags.iter().enumerate() {
            if tag > 17 { return None; }
            if tag == FORWARD {
                let byte = u32::from(*low.next()?);
                model.symbol(tags, i, |p, shift| {
                    let bit = (byte >> shift) & 1;
                    encoder.bit(p, bit);
                    Ok(bit)
                }).ok()?;
            }
        }
        if low.next().is_some() { return None; }
    }
    let coded = encoder.finish();
    if out.len() + coded.len() >= total { return None; }
    out.extend_from_slice(&coded);
    Some(out)
}

pub(crate) fn decode(mut input: &[u8], rows: &[(u8, usize)]) -> Result<Vec<u8>> {
    let total = total_size(rows)?;
    ensure!(input.len() < total, "Oversized clock columns");
    let mut parts = Vec::with_capacity(rows.len());
    for &(_, n) in rows {
        let start = input.len();
        let tags = column(&mut input)?;
        let high = column(&mut input)?;
        let back = column(&mut input)?;
        ensure!(tags.iter().all(|&t| t <= 17), "Unknown clock tag");
        let count = tags.iter().filter(|&&t| t == FORWARD).count();
        // Check the exact reconstructed length before decoding any bits.
        let prefix = (usize::BITS - count.leading_zeros()).max(1).div_ceil(7) as usize;
        ensure!(start - input.len() + prefix + count == n, "Wrong clock member size");
        parts.push((tags, high, back, count));
    }
    let mut decoder = Decoder::new(input)?;
    let mut model = Model::new();
    let mut out = Vec::with_capacity(total);
    for (tags, high, back, count) in parts {
        append(&mut out, tags);
        put(&mut out, count as u64);
        for (i, &tag) in tags.iter().enumerate() {
            if tag == FORWARD {
                out.push(model.symbol(tags, i, |p, _| decoder.bit(p))?);
            }
        }
        append(&mut out, high);
        append(&mut out, back);
    }
    decoder.finish()?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_range_code_and_member_boundaries() -> Result<()> {
        let mut original = Vec::new();
        let mut expected = Vec::new();
        for (tags, low) in [
            (vec![16; 24], [15, 16, 17].repeat(8)),
            ([16, 0, 16, 1].repeat(4), [5, 8].repeat(4)),
        ] {
            append(&mut original, &tags);
            append(&mut original, &low);
            original.extend([0, 0]);
            append(&mut expected, &tags);
            expected.extend([0, 0]);
        }
        let rows = [(1, 52), (63, 28)];
        expected.extend([240, 174, 71, 157, 139, 64, 71, 69, 58, 121, 121, 11, 108, 224, 247]);
        assert_eq!(encode(&original, &rows).unwrap(), expected);
        assert_eq!(decode(&expected, &rows)?, original);
        assert!(decode(&expected, &[(1, 51), (1, 29)]).is_err());
        assert!(decode(&expected, &[(0, 52), (1, 28)]).is_err());
        assert!(decode(&expected, &[(1, usize::MAX), (1, 28)]).is_err());
        assert!(decode(&expected[..expected.len() - 1], &rows).is_err());
        let mut bad = expected.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(decode(&bad, &rows).is_err());
        bad = expected;
        bad.push(0);
        assert!(decode(&bad, &rows).is_err());
        bad[1] = 18;
        assert!(decode(&bad, &rows).is_err());
        Ok(())
    }

    #[test]
    fn rescale_and_restart_without_losing_continuations() -> Result<()> {
        let mut data = Vec::new();
        append(&mut data, &[16, 0, 17, 16, 1].repeat(5000));
        append(&mut data, &[16, 171].repeat(5000));
        append(&mut data, &[1; 5000]);
        append(&mut data, &[3; 5000]);
        let rows = [(1, data.len()); 2];
        let original = data.repeat(2);
        let encoded = encode(&original, &rows).unwrap();
        assert_eq!(decode(&encoded, &rows)?, original);
        assert_eq!(encode(&original, &rows).unwrap(), encoded);
        assert!(encode(&original[1..], &rows).is_none());
        assert!(encode(&[0; 8], &[(1, 4); 2]).is_none());
        Ok(())
    }
}
