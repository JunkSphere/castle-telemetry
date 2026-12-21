//! Group equal neighbours with a Burrows-Wheeler transform, then predict
//! run lengths and the next-use order of the run symbols. The initial
//! alphabet is sorted by first use. After each run the writer moves the
//! head to its rank at the next run. This makes the upcoming two symbols
//! available to both models without looking into unrecorded data.
use super::{bwt, mix::{LOG, squash}, number, put, take};
use crate::container::range::{Decoder, Encoder};
use anyhow::{Result, ensure};

const MAX_BYTES: usize = 64 << 20;
const MAX_RUNS: usize = 4 << 20;
const K: usize = 10;
const SLOTS: usize = 1 << 21;
const ROWS: usize = 769;

pub(super) fn eligible(field: usize, len: usize) -> bool {
    matches!(field, 3 | 9 | 38) && (16384..=MAX_BYTES).contains(&len)
}

struct Model {
    counts: Vec<[u8; 2]>,
    weights: Vec<[i32; K]>,
}

fn class(n: u32) -> u32 { (n + 1).ilog2().min(15) }

impl Model {
    fn new() -> Self {
        Self { counts: vec![[0; 2]; SLOTS], weights: vec![[0; K]; ROWS] }
    }

    fn integer(&mut self, value: u32, max: u32, contexts: [u32; K], rows: [usize; 4],
        mut code: impl FnMut(u32, u32) -> Result<u32>) -> Result<u32> {
        let mut keys = [0u32; K];
        for (j, key) in keys.iter_mut().enumerate() {
            *key = contexts[j].wrapping_mul(0x839c71e9)
                .wrapping_add((j as u32).wrapping_mul(0xaf293551));
        }
        let mut bit = |node: u32, y: u32| -> Result<u32> {
            let mut ids = [0; K];
            let mut logits = [0i32; K];
            for j in 0..K {
                let key = keys[j].wrapping_add(node.wrapping_mul(0x8155cd));
                let id = ((key ^ (key >> 15)).wrapping_mul(0x917a4237) >> 11) as usize;
                ids[j] = id;
                let [a, b] = self.counts[id];
                logits[j] = i32::from(LOG[b as usize]) - i32::from(LOG[a as usize]);
            }
            let mut score = 0;
            for row in rows {
                for j in 0..K { score += self.weights[row][j] * logits[j]; }
            }
            let p = squash(score >> 15);
            let actual = code(p, y)?;
            let error = actual as i32 * 65536 - p as i32;
            for j in 0..K {
                let c = &mut self.counts[ids[j]];
                let i = actual as usize;
                c[i] = c[i].saturating_add(1);
                if c[i^1] > 10 { c[i^1] = c[i^1] / 2 + 2; }
                let delta = (error * logits[j] + (1 << 18)) >> 19;
                for row in rows {
                    let w = &mut self.weights[row][j];
                    *w = (*w + delta).clamp(-16384, 16384);
                }
            }
            Ok(actual)
        };
        let width = value.max(1).ilog2();
        let mut d = 0;
        while bit(d, u32::from(d < width))? != 0 {
            d += 1;
            ensure!(d <= max.ilog2(), "Oversized sorted integer");
        }
        let mut n = 1;
        for j in (0..d).rev() {
            let node = 32 + d * 256 + n.min(255);
            n = 2 * n + bit(node, (value >> j) & 1)?;
        }
        ensure!(n <= max, "Sorted integer outside block");
        Ok(n)
    }
}

fn alphabet() -> [u8; 256] { std::array::from_fn(|i| i as u8) }

fn front(list: &mut [u8; 256], x: u8) -> usize {
    // Both alphabets are validated permutations.
    let n = list.iter().position(|&b| b == x).unwrap_or(255);
    list[..=n].rotate_right(1);
    n
}

fn process(out: &mut [u8], mut order: [u8; 256], ranks: Option<&[u8]>,
    mut code: impl FnMut(u32, u32) -> Result<u32>) -> Result<()> {
    let (mut lengths, mut positions) = (Model::new(), Model::new());
    let mut past = alphabet();
    let mut last = [0u32; 256];
    let mut hist = [0u32; 256];
    let mut avg_len = [0u32; 256];
    let mut avg_rank = [0u32; 256];
    let (mut pos, mut run, mut prev, mut lp, mut recent) = (0usize, 0usize, 0u32, 0u32, 0u32);
    while pos < out.len() {
        ensure!(run < MAX_RUNS, "Excess sorted runs");
        let byte = order[0];
        let i = byte as usize;
        let x = u32::from(byte);
        let age = class(run as u32 - last[i]);
        let rank = class(front(&mut past, byte) as u32);
        let h = hist[i];
        let lc = class(avg_len[i] >> 2);
        let rc = class(avg_rank[i] >> 2);
        let mut number = |model: &mut Model, value, max, m: u32, q: u32, pair| {
            let contexts = [0, x, m, x*256 + m, h, (h&255)*256 + m, recent&65535,
                (recent&255)*256 + m, lc*4096 + rc*256 + m, pair];
            model.integer(value, max, contexts, [0, 1+m as usize, 257+q as usize, 513+i], &mut code)
        };
        let actual = if ranks.is_some() {
            out[pos..].iter().take_while(|&&v| v == byte).count() as u32
        } else { 0 };
        let n = number(&mut lengths, actual, (out.len()-pos) as u32,
            age*16+rank, lc*16+lp, prev*256+x)?;
        let end = pos + n as usize;
        if ranks.is_none() { out[pos..end].fill(byte); }
        if end == out.len() {
            ensure!(order[1..].windows(2).all(|w| w[0] < w[1]), "Invalid final alphabet");
            return Ok(());
        }
        let l = class(n-1);
        let d = number(&mut positions, ranks.map_or(0, |r| u32::from(r[run])),
            255, l*16+rank, rc*16+age, x*256+u32::from(order[1]))?;
        order[..=d as usize].rotate_left(1);
        last[i] = run as u32;
        prev = x;
        lp = l;
        let dp = class(d);
        hist[i] = (h*64 + l.min(7)*8 + dp.min(7)) & 65535;
        recent = (recent << 4) | (l.min(3)*4 + dp.min(3));
        avg_len[i] = avg_len[i] - (avg_len[i]+2)/4 + n;
        avg_rank[i] = avg_rank[i] - (avg_rank[i]+2)/4 + d;
        pos = end;
        run += 1;
    }
    anyhow::bail!("Empty sorted field")
}

pub(super) fn encode(input: &[u8]) -> Result<Vec<u8>> {
    ensure!((1..=MAX_BYTES).contains(&input.len()), "Invalid sorted field");
    let (primary, mut data) = bwt::encode(input)?;
    let mut order = alphabet();
    let mut ranks = Vec::new();
    let mut previous = None;
    for &byte in data.iter().rev() {
        if previous != Some(byte) {
            ensure!(ranks.len() < MAX_RUNS, "Excess sorted runs");
            ranks.push(front(&mut order, byte) as u8);
            previous = Some(byte);
        }
    }
    ranks.reverse();
    let mut output = Vec::new();
    put(&mut output, primary as u64);
    output.extend_from_slice(&order);
    let mut encoder = Encoder::default();
    process(&mut data, order, Some(&ranks), |p, y| { encoder.bit(p, y); Ok(y) })?;
    output.extend_from_slice(&encoder.finish());
    Ok(output)
}

pub(super) fn decode(mut src: &[u8], size: usize) -> Result<Vec<u8>> {
    ensure!((1..=MAX_BYTES).contains(&size), "Invalid sorted size");
    let primary = number(&mut src)?;
    ensure!((1..=size).contains(&primary), "Invalid sorted index");
    let order: [u8; 256] = take(&mut src, 256)?.try_into()?;
    let mut seen = [false; 256];
    for x in order {
        ensure!(!seen[x as usize], "Duplicate sorted symbol");
        seen[x as usize] = true;
    }
    let mut data = vec![0; size];
    let mut decoder = Decoder::new(src)?;
    process(&mut data, order, None, |p, _| decoder.bit(p))?;
    decoder.finish()?;
    bwt::decode(&data, primary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorted_runs_and_alphabet_are_exact() -> Result<()> {
        for input in [vec![0; 17], alphabet().repeat(9), b"abbacacacacaaa".repeat(4096)] {
            let mut data = encode(&input)?;
            assert_eq!(decode(&data, input.len())?, input);
            assert!(decode(&data[..data.len()-1], input.len()).is_err());
            data.push(0);
            assert!(decode(&data, input.len()).is_err());
            let mut src = data.as_slice();
            number(&mut src)?;
            let offset = data.len() - src.len();
            data[offset] = data[offset+1];
            assert!(decode(&data, input.len()).is_err());
        }
        Ok(())
    }
}
