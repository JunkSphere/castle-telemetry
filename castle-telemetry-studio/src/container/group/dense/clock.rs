//! Dense clock columns keep the four original timing streams losslessly.
//! Long runs of alternating forward steps and repeated timestamps recur at
//! similar positions in each tick. Align from both ends because the number
//! of records in the middle can change. History never crosses a group.
use crate::container::{
    COMPRESSED_BLOCK, MAX_FRAME,
    delta::{get, put},
    range::{Decoder, Encoder},
};
use anyhow::{Context, Result, ensure};

const CLOCK: u8 = 1;
const FORWARD: u8 = 16;
const BUCKETS: [u8; 9] = [4, 10, 14, 17, 21, 28, 39, 62, 128];
const STEPS: [u8; 10] = [12, 15, 17, 19, 22, 28, 35, 50, 90, 128];
const LEFT: usize = 1 + 25 + 256 + 256 * 10;
const BOTH: usize = LEFT + 11 * 10;
const HISTORY: usize = BOTH + 11 * 11 * 10;
const TREES: usize = HISTORY + 11 * 11 * 11 * 11;
const SLOTS: usize = 1024;

#[derive(Clone, Copy, Default)]
struct Count {
    n: u8,
    ones: u8,
}

impl Count {
    fn probability(self, prior: u32, weight: u32) -> u32 {
        ((u32::from(self.ones) << 16) + weight * prior) / (u32::from(self.n) + weight)
    }

    fn record(&mut self, bit: u32) {
        self.ones += bit as u8;
        self.n += 1;
        if self.n == 96 {
            self.ones /= 2;
            self.n /= 2;
        }
    }
}

struct Model {
    counts: Vec<[Count; 256]>,
    previous: u8,
    left: usize,
    right: usize,
    from_start: [[u8; 2]; SLOTS],
    from_end: [[u8; 2]; SLOTS],
}

impl Model {
    fn new() -> Self {
        Self {
            counts: vec![[Count::default(); 256]; TREES],
            previous: 0,
            left: 0,
            right: 0,
            from_start: [[0; 2]; SLOTS],
            from_end: [[0; 2]; SLOTS],
        }
    }

    fn symbol(
        &mut self, tags: &[u8], i: usize,
        mut code: impl FnMut(u32, u32) -> Result<u32>,
    ) -> Result<u8> {
        // The lookahead runs only at the start of a chain. Each pair is
        // examined at most once, even in a member made entirely of pairs.
        if self.right != 0 && i >= 2 && tags[i - 2..i] == [FORWARD, 1] {
            self.left += 1;
            self.right -= 1;
        } else {
            self.left = 0;
            self.right = tags[i + 1..].chunks_exact(2)
                .take_while(|pair| *pair == [1, FORWARD]).count();
        }
        let category = |pos: usize| match tags.get(pos) {
            Some(16) => 0usize,
            Some(0) => 1,
            Some(1) => 2,
            Some(17) => 3,
            _ => 4,
        };
        let before = category(i.wrapping_sub(1));
        let after = category(i + 1);
        let mut mask = 0;
        for j in 1..=4 {
            mask = (mask << 2)
                | (usize::from(tags.get(i.wrapping_sub(j)) != Some(&FORWARD)) << 1)
                | usize::from(tags.get(i + j) != Some(&FORWARD));
        }
        let bucket = BUCKETS.partition_point(|&edge| edge <= self.previous);
        let mut trees = [
            0, 1 + 5 * before + after, 26 + mask, 282 + mask * 10 + bucket, 0, 0, 0,
        ];
        let aligned = before == 2 && after == 2;
        let start = &mut self.from_start[self.left % SLOTS];
        let end = &mut self.from_end[self.right % SLOTS];
        if aligned {
            let pair = usize::from(end[0]) * 11 + usize::from(start[0]);
            trees[4] = LEFT + usize::from(start[0]) * 10 + bucket;
            trees[5] = BOTH + pair * 10 + bucket;
            trees[6] = HISTORY + pair * 121 + usize::from(start[1]) * 11 + usize::from(end[1]);
        }
        let trees = &trees[..if aligned { 7 } else { 4 }];
        let mut node = 1usize;
        for shift in (0..8u32).rev() {
            let mut p = 32768;
            for (&tree, weight) in trees.iter().zip([1, 4, 4, 8, 12, 20, 24]) {
                p = self.counts[tree][node].probability(p, weight);
            }
            let bit = code(p.max(1), shift)?;
            for &tree in trees { self.counts[tree][node].record(bit); }
            node = 2 * node + bit as usize;
        }
        self.previous = node as u8;
        if aligned {
            let step = STEPS.partition_point(|&edge| edge <= self.previous) as u8;
            *start = [step, start[0]];
            *end = [step, end[0]];
        }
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

pub(super) fn encode(mut input: &[u8], rows: &[(u8, usize)]) -> Option<Vec<u8>> {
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
        if low.next().is_some() || out.len() >= total { return None; }
    }
    let coded = encoder.finish();
    if out.len() + coded.len() >= total { return None; }
    out.extend_from_slice(&coded);
    Some(out)
}

pub(super) fn decode(mut input: &[u8], rows: &[(u8, usize)]) -> Result<Vec<u8>> {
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
        for (tags, low, high) in [
            (vec![16; 24], [15, 16, 17].repeat(8), vec![]),
            ([16, 1].repeat(24), [16, 17, 16, 15, 16, 128].repeat(4), vec![1; 4]),
        ] {
            append(&mut original, &tags);
            append(&mut original, &low);
            append(&mut original, &high);
            original.push(0);
            append(&mut expected, &tags);
            append(&mut expected, &high);
            expected.push(0);
        }
        let rows = [(1, 52), (63, 80)];
        expected.extend([240, 174, 71, 157, 139, 64, 71, 50, 201, 192, 89, 166, 213, 193, 248, 138, 163, 140]);
        assert_eq!(encode(&original, &rows).unwrap(), expected);
        assert_eq!(decode(&expected, &rows)?, original);
        assert!(decode(&expected, &[(1, 51), (1, 81)]).is_err());
        assert!(decode(&expected, &[(0, 52), (1, 80)]).is_err());
        assert!(decode(&expected, &[(1, usize::MAX), (1, 80)]).is_err());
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
    fn align_variable_runs_and_wrap_positions_without_losing_continuations() -> Result<()> {
        let mut data = Vec::new();
        let mut rows = Vec::new();
        for n in [SLOTS + 11, 99, 301, SLOTS * 3] {
            let at = data.len();
            append(&mut data, &[16, 1, 16, 1, 16, 1, 16, 0, 17].repeat(n));
            append(&mut data, &[15, 14, 171, 18].repeat(n));
            append(&mut data, &vec![1; n]);
            append(&mut data, &vec![3; n]);
            rows.push((1, data.len() - at));
        }
        let at = data.len();
        append(&mut data, &[16, 1].repeat(SLOTS * 3));
        append(&mut data, &[15, 16, 17].repeat(SLOTS));
        data.extend([0, 0]);
        rows.push((1, data.len() - at));
        let encoded = encode(&data, &rows).unwrap();
        assert_eq!(decode(&encoded, &rows)?, data);
        assert_eq!(encode(&data, &rows).unwrap(), encoded);
        assert!(encode(&data[1..], &rows).is_none());
        assert!(encode(&[0; 8], &[(1, 4); 2]).is_none());
        Ok(())
    }
}
