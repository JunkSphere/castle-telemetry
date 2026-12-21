//! Lossless QPC coding for a group. A compact run stream records the exact
//! sequence of timestamp tags. Code the other three lanes in event order so
//! a long forward step's continuation can use its position and first byte.
//! The predictor only needs the tags and previously restored bytes.
use super::{mix::{LOG, squash}, number, put, take, LIMIT, MEMBERS};
use crate::container::{COMPRESSED_BLOCK, range::{Decoder, Encoder}};
use anyhow::{Context, Result, ensure};

const FORWARD: u8 = 16;
const BACKWARD: u8 = 17;
const END: u8 = 255;
const SLOTS: usize = 1024;

fn total_size(rows: &[(u8, usize)]) -> Result<usize> {
    ensure!((2..=MEMBERS).contains(&rows.len()), "Invalid clock group size");
    let mut total = 0;
    for &(flags, n) in rows {
        ensure!(flags & 1 != 0 && (4..=COMPRESSED_BLOCK).contains(&n), "Invalid clock row");
        total += n;
    }
    ensure!(total <= LIMIT, "Oversized clock group");
    Ok(total)
}

fn field<'a>(src: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = number(src)?;
    take(src, n)
}

fn append(out: &mut Vec<u8>, data: &[u8]) {
    put(out, data.len() as u64);
    out.extend_from_slice(data);
}

// Tokens 0..191 store 1..64 copies of 0, (16, 1), or 16 respectively.
// Other tags are literal. End markers keep runs within member boundaries.
fn compact(mut tags: &[u8], out: &mut Vec<u8>) -> Result<()> {
    while let Some(&tag) = tags.first() {
        let (kind, count, width) = match tag {
            0 => (0, tags.iter().take_while(|&&v| v == 0).count(), 1),
            FORWARD if tags.get(1) == Some(&1) => {
                (1, tags.chunks_exact(2).take_while(|p| *p == [FORWARD, 1]).count(), 2)
            }
            FORWARD => (2, tags.iter().take_while(|&&v| v == FORWARD).count(), 1),
            _ => {
                ensure!(tag <= BACKWARD, "Unknown clock tag");
                out.push(224 + tag);
                tags = &tags[1..];
                continue;
            }
        };
        tags = &tags[count * width..];
        let mut left = count;
        while left > 0 {
            let n = left.min(64);
            out.push((n as u8 - 1) * 3 + kind);
            left -= n;
        }
    }
    out.push(END);
    Ok(())
}

fn expand(tokens: &mut &[u8], limit: usize) -> Result<Vec<u8>> {
    let mut tags = Vec::new();
    loop {
        let code = take(tokens, 1)?[0];
        match code {
            END => return Ok(tags),
            225..=239 | 241 => {
                ensure!(tags.len() < limit, "Excess clock literal");
                tags.push(code - 224);
            }
            0..=191 => {
                let n = usize::from(code / 3) + 1;
                let pair = code % 3 == 1;
                ensure!(tags.len() + n * (1 + usize::from(pair)) <= limit, "Excess clock run");
                if pair {
                    for _ in 0..n { tags.extend([FORWARD, 1]); }
                } else {
                    tags.resize(tags.len() + n, if code % 3 == 0 { 0 } else { FORWARD });
                }
            }
            _ => anyhow::bail!("Invalid clock token"),
        }
    }
}

// A backward step usually separates two ticks. The same short sequence
// repeats at the beginning of each tick, but its run lengths change. Split
// immediately after the backward token. A final sentinel also terminates
// the last row. The number of surviving rows determines each lane's size.
const CUT: u8 = 224 + BACKWARD;

fn transpose(mut tokens: Vec<u8>) -> Vec<u8> {
    tokens.push(CUT);
    let mut out = Vec::with_capacity(tokens.len());
    for i in 0..=4 {
        for row in tokens.split_inclusive(|&t| t == CUT) {
            if let Some(rest) = row.get(i..) {
                if i == 4 {
                    out.extend_from_slice(rest);
                } else if let Some(&t) = rest.first() {
                    out.push(t);
                }
            }
        }
    }
    out
}

fn restore(mut src: &[u8]) -> Result<Vec<u8>> {
    let rows = src.iter().filter(|&&t| t == CUT).count();
    ensure!(rows != 0, "Missing clock sentinel");
    let mut out = Vec::with_capacity(src.len());
    let mut lanes = [&[][..]; 4];
    let mut active = rows;
    for lane in &mut lanes {
        *lane = take(&mut src, active)?;
        active -= lane.iter().filter(|&&t| t == CUT).count();
    }
    'row: for _ in 0..rows {
        for lane in &mut lanes {
            let token = take(lane, 1)?[0];
            out.push(token);
            if token == CUT { continue 'row; }
        }
        let end = memchr::memchr(CUT, src).context("Truncated clock row")?;
        out.extend_from_slice(take(&mut src, end + 1)?);
    }
    ensure!(lanes.iter().all(|lane| lane.is_empty()) && src.is_empty()
        && out.pop() == Some(CUT), "Trailing clock rows");
    Ok(out)
}

fn bucket(v: u8) -> usize {
    [4, 10, 14, 17, 21, 28, 39, 62, 128].partition_point(|&edge| edge <= v)
}

fn step(v: u8) -> usize {
    [12, 15, 17, 19, 22, 28, 35, 50, 90, 128].partition_point(|&edge| edge <= v)
}

#[derive(Default, Clone, Copy)]
struct Count {
    total: u8,
    ones: u8,
}

struct Model<const PREFIX: bool> {
    trees: Vec<[Count; 256]>,
    weights: Vec<[i32; 14]>,
    start: [[u8; 3]; SLOTS],
    end: [[u8; 3]; SLOTS],
    prev: [u8; 3],
    high: [u8; 256],
    mask: usize,
    near: usize,
}

impl<const PREFIX: bool> Model<PREFIX> {
    fn new() -> Self {
        Self {
            trees: vec![[Count::default(); 256]; 20366],
            weights: vec![[0; 14]; if PREFIX { 5 * 256 } else { 5 * 8 }],
            start: [[0; 3]; SLOTS], end: [[0; 3]; SLOTS],
            prev: [0; 3], high: [0; 256], mask: 0, near: 0,
        }
    }

    // Version 4 mixes by bit position. Version 5 keeps separate weights
    // for every previously decoded prefix of this byte. The counts, log
    // odds and integer probability tables stay the same in both models.
    #[inline]
    fn symbol<const N: usize>(
        &mut self, kind: usize, trees: [usize; N],
        mut bit: impl FnMut(u32, u32) -> Result<u32>,
    ) -> Result<u8> {
        let mut node = 1;
        for shift in (0..8).rev() {
            let key = if PREFIX { kind * 256 + node } else { kind * 8 + shift };
            let weights = &mut self.weights[key];
            let mut odds = [0; N];
            let mut score = 0;
            for j in 0..N {
                let Count { total, ones } = self.trees[trees[j]][node];
                odds[j] = i32::from(LOG[ones as usize] - LOG[(total - ones) as usize]);
                score += odds[j] * weights[j];
            }
            let p = squash((score + 1024) >> 11);
            let value = bit(p, shift as u32)?;
            let error = (value as i32 * 65536) - p as i32;
            for j in 0..N {
                let rate = if PREFIX { 19 } else { 20 };
                let delta = (odds[j] * error + (1 << (rate - 1))) >> rate;
                weights[j] = (weights[j] + delta).clamp(-4096, 4096);
                let c = &mut self.trees[trees[j]][node];
                c.ones += value as u8;
                c.total += 1;
                if c.total == 192 {
                    c.total /= 2;
                    c.ones /= 2;
                }
            }
            node = 2 * node + value as usize;
        }
        Ok(node as u8)
    }

    fn forward(&mut self, tags: &[u8], i: usize, left: usize, right: usize,
               bit: impl FnMut(u32, u32) -> Result<u32>) -> Result<u8> {
        let category = |pos: usize| match tags.get(pos) {
            Some(16) => 0usize,
            Some(0) => 1,
            Some(1) => 2,
            Some(17) => 3,
            _ => 4,
        };
        self.near = category(i.wrapping_sub(1)) * 5 + category(i + 1);
        self.mask = 0;
        for j in 1..=4 {
            self.mask = (self.mask << 2)
                | (usize::from(tags.get(i.wrapping_sub(j)) != Some(&FORWARD)) << 1)
                | usize::from(tags.get(i + j) != Some(&FORWARD));
        }
        let [p, q, r] = self.prev.map(step);
        let recent = bucket(self.prev[0]);
        let byte = if self.near == 12 {
            // Alternating forward and repeated timestamps in visual updates.
            // Align from both ends so inserted actors only disturb one side.
            let a = left % SLOTS;
            let b = right % SLOTS;
            let [x, x1, x2] = self.start[a].map(step);
            let [y, y1, y2] = self.end[b].map(step);
            let next = step(self.start[(a + 1) % SLOTS][0]);
            let prior = step(self.end[(b + SLOTS - 1) % SLOTS][0]);
            let byte = self.symbol(0, [
                0, 1 + x, 12 + y, 23 + x * 11 + y, 144 + (y * 11 + x) * 10 + recent,
                1354 + (x * 11 + x1) * 11 + x2, 2685 + (y * 11 + y1) * 11 + y2,
                4016 + p, 4027 + q * 11 + p, 4148 + (r * 11 + q) * 11 + p,
                5479 + a, 6503 + b, 7527 + next * 11 + x, 7648 + prior * 11 + y,
            ], bit)?;
            self.start[a] = [byte, self.start[a][0], self.start[a][1]];
            self.end[b] = [byte, self.end[b][0], self.end[b][1]];
            byte
        } else {
            let mut context = self.near;
            for j in 2..=3 {
                context = (context * 5 + category(i.wrapping_sub(j))) * 5 + category(i + j);
            }
            self.symbol(1, [
                8192, 8193 + self.near, 8218 + self.mask, 8474 + self.mask * 10 + recent,
                11034 + context % 2048, 13082 + context / 25, 13707 + usize::from(self.prev[0]),
                13963 + q * 11 + p, 14084 + self.near * 10 + recent, 14334 + self.mask * 11 + q,
            ], bit)?
        };
        self.prev = [byte, self.prev[0], self.prev[1]];
        Ok(byte)
    }

    fn continuation(&mut self, lane: usize, bit: impl FnMut(u32, u32) -> Result<u32>) -> Result<u8> {
        let byte = self.symbol(2 + lane.min(2), [
            17150 + lane, 17154 + lane * 25 + self.near, 17254 + lane * 256 + self.mask,
            18278 + lane * 256 + usize::from(self.high[self.mask]),
            19302 + lane * 256 + usize::from(self.prev[0]), 20326 + lane * 10 + bucket(self.prev[1]),
        ], bit)?;
        if lane == 0 { self.high[self.mask] = byte; }
        Ok(byte)
    }

    // The first pass over an alternating run counts its steps once. Only
    // previous steps and the tag sequence are visible to the model.
    fn walk(&mut self, tags: &[u8], mut visit: impl FnMut(&mut Self, usize, usize, usize, usize)
        -> Result<u8>) -> Result<()> {
        let (mut left, mut right) = (0, 0);
        for (i, &tag) in tags.iter().enumerate() {
            if tag == FORWARD {
                if right != 0 {
                    left += 1;
                    right -= 1;
                } else {
                    left = 0;
                    right = tags[i + 1..].chunks_exact(2)
                        .take_while(|p| *p == [1, FORWARD]).count();
                }
                let mut byte = visit(self, i, left, right, 0)?;
                for phase in 1..=9 {
                    if byte < 128 { break; }
                    byte = visit(self, i, left, right, phase.min(4))?;
                }
                ensure!(byte < 128, "Oversized forward clock step");
            } else if tag == BACKWARD {
                let mut byte = 128;
                for _ in 0..10 {
                    byte = visit(self, i, 0, 0, 5)?;
                    if byte < 128 { break; }
                }
                ensure!(byte < 128, "Oversized backward clock step");
            }
        }
        Ok(())
    }

    fn byte(&mut self, tags: &[u8], i: usize, left: usize, right: usize, phase: usize,
            bit: impl FnMut(u32, u32) -> Result<u32>) -> Result<u8> {
        if phase == 0 {
            self.forward(tags, i, left, right, bit)
        } else {
            self.continuation((phase - 1).min(3), bit)
        }
    }
}

fn lane(phase: usize) -> usize {
    match phase { 0 => 0, 5 => 2, _ => 1 }
}

pub(super) fn encode(input: &[u8], rows: &[(u8, usize)]) -> Option<Vec<u8>> {
    encode_with::<false>(input, rows)
}

pub(super) fn encode_v5(input: &[u8], rows: &[(u8, usize)]) -> Option<Vec<u8>> {
    encode_with::<true>(input, rows)
}

fn encode_with<const PREFIX: bool>(mut input: &[u8], rows: &[(u8, usize)]) -> Option<Vec<u8>> {
    let total = total_size(rows).ok()?;
    if input.len() != total { return None; }
    let mut tokens = Vec::new();
    let mut model = Model::<PREFIX>::new();
    let mut coder = Encoder::default();
    for &(_, n) in rows {
        let mut row = take(&mut input, n).ok()?;
        let tags = field(&mut row).ok()?;
        let mut lanes = [field(&mut row).ok()?, field(&mut row).ok()?, field(&mut row).ok()?];
        if !row.is_empty() { return None; }
        compact(tags, &mut tokens).ok()?;
        model.walk(tags, |model, i, left, right, phase| {
            let value = u32::from(take(&mut lanes[lane(phase)], 1)?[0]);
            model.byte(tags, i, left, right, phase, |p, shift| {
                let bit = (value >> shift) & 1;
                coder.bit(p, bit);
                Ok(bit)
            })
        }).ok()?;
        if lanes.iter().any(|s| !s.is_empty()) { return None; }
    }
    let coded = coder.finish();
    if coded.len() >= total { return None; }
    if PREFIX { tokens = transpose(tokens); }
    let compressed = zstd::bulk::compress(&tokens, if PREFIX { 19 } else { 15 }).ok()?;
    let mut out = Vec::new();
    put(&mut out, tokens.len() as u64);
    append(&mut out, &compressed);
    if out.len() + coded.len() >= total { return None; }
    out.extend_from_slice(&coded);
    Some(out)
}

pub(super) fn decode(input: &[u8], rows: &[(u8, usize)]) -> Result<Vec<u8>> {
    decode_with::<false>(input, rows)
}

pub(super) fn decode_v5(input: &[u8], rows: &[(u8, usize)]) -> Result<Vec<u8>> {
    decode_with::<true>(input, rows)
}

fn decode_with<const PREFIX: bool>(mut input: &[u8], rows: &[(u8, usize)]) -> Result<Vec<u8>> {
    let total = total_size(rows)?;
    ensure!(input.len() < total, "Oversized clock coding");
    let len = number(&mut input)?;
    ensure!((rows.len()..=total).contains(&len), "Invalid clock token count");
    let decoded = zstd::bulk::decompress(field(&mut input)?, len)?;
    ensure!(decoded.len() == len, "Wrong clock token count");
    let decoded = if PREFIX { restore(&decoded)? } else { decoded };
    let mut tokens = decoded.as_slice();
    let mut coder = Decoder::new(input)?;
    let mut model = Model::<PREFIX>::new();
    let mut out = Vec::with_capacity(total);
    let mut lanes = [Vec::new(), Vec::new(), Vec::new()];
    for &(_, n) in rows {
        let start = out.len();
        let tags = expand(&mut tokens, n - 4)?;
        append(&mut out, &tags);
        let mut remaining = n.checked_sub(out.len() - start + 3).context("Oversized clock tags")?;
        model.walk(&tags, |model, i, left, right, phase| {
            remaining = remaining.checked_sub(1).context("Excess clock data")?;
            let byte = model.byte(&tags, i, left, right, phase, |p, _| coder.bit(p))?;
            lanes[lane(phase)].push(byte);
            Ok(byte)
        })?;
        for bytes in &mut lanes {
            append(&mut out, bytes);
            bytes.clear();
        }
        ensure!(out.len() - start == n, "Wrong clock member size");
    }
    ensure!(tokens.is_empty(), "Trailing clock tokens");
    coder.finish()?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_wrap_and_end_at_member_boundaries() -> Result<()> {
        let mut tags = (0..=17).collect::<Vec<u8>>();
        tags.extend([FORWARD, 1].repeat(129));
        tags.extend([0; 200]);
        tags.extend([FORWARD; 128]);
        let mut encoded = Vec::new();
        compact(&tags, &mut encoded)?;
        compact(&[], &mut encoded)?;
        let mut data = encoded.as_slice();
        assert_eq!(expand(&mut data, tags.len())?, tags);
        assert!(expand(&mut data, 0)?.is_empty() && data.is_empty());
        assert!(expand(&mut encoded.as_slice(), tags.len() - 1).is_err());
        assert!(expand(&mut &[190, 223, END][..], 1024).is_err());
        assert!(expand(&mut &[1, 1][..], 8).is_err());
        assert!(compact(&[18], &mut encoded).is_err());
        Ok(())
    }

    #[test]
    fn variable_clock_rows_include_short_empty_and_long_ticks() -> Result<()> {
        let tags = vec![CUT, 1, CUT, 2, 3, CUT, 4, 5, 6, CUT, 7, 8, 9, 10, CUT,
                        11, 12, 13, 14, 15, 16, 17, END];
        let data = transpose(tags.clone());
        assert_eq!(data, [CUT, 1, 2, 4, 7, 11, CUT, 3, 5, 8, 12, CUT, 6, 9, 13, CUT, 10,
                          14, CUT, 15, 16, 17, END, CUT]);
        assert_eq!(restore(&data)?, tags);
        assert!(restore(&[1, 2, 3]).is_err());
        assert!(restore(&[1, CUT, 4, 4]).is_err());
        Ok(())
    }

    #[test]
    fn exact_clock_bytes_across_runs_and_members() -> Result<()> {
        let mut original = Vec::new();
        let mut rows = Vec::new();
        for pairs in [SLOTS + 11, 100, 320, SLOTS * 3] {
            let at = original.len();
            let mut tags = [FORWARD, 1].repeat(pairs);
            tags.extend([FORWARD, 0, BACKWARD, 3, FORWARD].repeat(48));
            let mut low = vec![15; pairs];
            low.extend([128, 17].repeat(48));
            append(&mut original, &tags);
            append(&mut original, &low);
            append(&mut original, &[129, 128, 128, 130, 1].repeat(48));
            append(&mut original, &[199, 1].repeat(48));
            rows.push((1, original.len() - at));
        }
        let v5 = encode_v5(&original, &rows).context("Clock v5 compression failed")?;
        assert_eq!(decode_v5(&v5, &rows)?, original);
        assert!(decode_v5(&v5[..v5.len() - 1], &rows).is_err());
        let encoded = encode(&original, &rows).context("Clock compression failed")?;
        assert_eq!(decode(&encoded, &rows)?, original);
        assert!(decode(&encoded[..encoded.len() - 1], &rows).is_err());
        let mut bad = encoded.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(decode(&bad, &rows).is_err());
        bad = encoded.clone();
        bad.push(0);
        assert!(decode(&bad, &rows).is_err());
        assert!(encode(&original[1..], &rows).is_none());
        assert!(decode(&encoded, &[(1, 4), (1, usize::MAX)]).is_err());
        rows[0].1 -= 1;
        rows[1].1 += 1;
        assert!(decode(&encoded, &rows).is_err());
        rows[0].0 = 0;
        assert!(decode(&encoded, &rows).is_err());
        Ok(())
    }

    #[test]
    fn refuses_missing_continuations() {
        let row = [1, FORWARD, 1, 129, 0, 0];
        assert!(encode(&row.repeat(2), &[(1, row.len()); 2]).is_none());
    }
}
