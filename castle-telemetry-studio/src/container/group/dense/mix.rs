//! Bitwise context mixing for fields with short, interleaved runs.
//! Each nibble selects a small tree of counts for each history. Logistic
//! weights combine the predictions. Integer tables keep the file format
//! independent of platform math libraries and floating-point settings.
use crate::container::range::{Decoder, Encoder};
use anyhow::{Result, ensure};

pub(super) const K: usize = 10;
const SLOTS: usize = 1 << 20;

// round(128 * ln(n + 0.2)), then round(65536 / (1 + exp(-n/8))).
// The second table covers nonnegative arguments and saturates at 65535.
pub(super) const LOG: [i16; 256] = [
    -206, 23, 101, 149, 184, 211, 234, 253, 269, 284, 297, 309,
    320, 330, 340, 348, 356, 364, 371, 378, 385, 391, 397, 402,
    408, 413, 418, 423, 427, 432, 436, 440, 444, 448, 452, 456,
    459, 463, 466, 470, 473, 476, 479, 482, 485, 488, 491, 493,
    496, 499, 501, 504, 506, 509, 511, 513, 516, 518, 520, 522,
    525, 527, 529, 531, 533, 535, 537, 539, 540, 542, 544, 546,
    548, 550, 551, 553, 555, 556, 558, 560, 561, 563, 564, 566,
    567, 569, 570, 572, 573, 575, 576, 578, 579, 580, 582, 583,
    585, 586, 587, 588, 590, 591, 592, 593, 595, 596, 597, 598,
    600, 601, 602, 603, 604, 605, 606, 608, 609, 610, 611, 612,
    613, 614, 615, 616, 617, 618, 619, 620, 621, 622, 623, 624,
    625, 626, 627, 628, 629, 630, 631, 632, 633, 634, 635, 635,
    636, 637, 638, 639, 640, 641, 642, 642, 643, 644, 645, 646,
    647, 647, 648, 649, 650, 651, 651, 652, 653, 654, 654, 655,
    656, 657, 658, 658, 659, 660, 661, 661, 662, 663, 663, 664,
    665, 666, 666, 667, 668, 668, 669, 670, 670, 671, 672, 672,
    673, 674, 674, 675, 676, 676, 677, 678, 678, 679, 680, 680,
    681, 681, 682, 683, 683, 684, 685, 685, 686, 686, 687, 688,
    688, 689, 689, 690, 691, 691, 692, 692, 693, 693, 694, 695,
    695, 696, 696, 697, 697, 698, 698, 699, 699, 700, 701, 701,
    702, 702, 703, 703, 704, 704, 705, 705, 706, 706, 707, 707,
    708, 708, 709, 709,
];
pub(super) const PROB: [u16; 129] = [
    32768, 34813, 36843, 38841, 40793, 42687, 44511, 46254, 47911, 49474, 50941, 52310,
    53581, 54754, 55834, 56822, 57724, 58544, 59287, 59959, 60565, 61109, 61598, 62036,
    62428, 62778, 63090, 63368, 63615, 63835, 64030, 64203, 64357, 64494, 64614, 64721,
    64816, 64900, 64974, 65039, 65097, 65149, 65194, 65234, 65269, 65300, 65328, 65352,
    65374, 65393, 65410, 65425, 65438, 65449, 65459, 65468, 65476, 65483, 65489, 65495,
    65500, 65504, 65508, 65511, 65514, 65517, 65519, 65521, 65523, 65524, 65526, 65527,
    65528, 65529, 65530, 65530, 65531, 65532, 65532, 65533, 65533, 65533, 65534, 65534,
    65534, 65534, 65535, 65535, 65535, 65535, 65535, 65535, 65535, 65535, 65535, 65535,
    65535, 65535, 65535, 65535, 65535, 65535, 65535, 65535, 65535, 65535, 65535, 65535,
    65535, 65535, 65535, 65535, 65535, 65535, 65535, 65535, 65535, 65535, 65535, 65535,
    65535, 65535, 65535, 65535, 65535, 65535, 65535, 65535, 65535,
];

pub(super) fn squash(score: i32) -> u32 {
    let x = score.unsigned_abs().min(2047) as usize;
    let n = x >> 4;
    let r = (x & 15) as u32;
    let p = (u32::from(PROB[n]) * (16-r) + u32::from(PROB[n+1]) * r + 8) >> 4;
    if score >= 0 { p } else { 65536 - p }
}

// Every row uses the same ten logits. Sum the weights first to do one
// multiplication per context. The integer score is exact in either order:
// at most five rows, weights bounded by 16384 and logit differences by 915.
#[inline]
pub(super) fn predict<const N: usize>(weights: &[[i32; K]], rows: [usize; N], logits: &[i32; K]) -> u32 {
    let mut score = 0;
    for j in 0..K {
        let mut weight = 0;
        for row in rows { weight += weights[row][j]; }
        score += weight * logits[j];
    }
    squash(score >> 15)
}

#[derive(Clone, Copy, Default)]
struct Tree {
    tag: u16,
    nodes: [[u8; 2]; 15],
}

pub(super) fn eligible(index: usize, size: usize) -> bool {
    matches!(index, 4 | 6 | 7 | 19 | 22 | 23 | 28 | 31 | 39)
        && (16384..=8 * 1024 * 1024).contains(&size)
}

fn process(data: &mut [u8], index: usize, mut next: impl FnMut(u32, u32) -> Result<u32>) -> Result<()> {
    let mut table = vec![Tree::default(); SLOTS];
    let mut weights = vec![[0i32; K]; 524 + 256];
    let (mut word, mut classes) = (0u32, 0u32);
    let mut history = [0u8; 8];
    for byte in data {
        let prev = word as u8 as usize;
        let mut ctx = [0u32; K];
        let mut hash = 0u32;
        for j in 1..=6 {
            hash = hash.wrapping_mul(317).wrapping_add(u32::from(history[j-1]) + 1);
            ctx[j] = hash;
        }
        if index == 7 { ctx[6] = (word >> 8) & 255; }
        if index == 4 { ctx[5] = word >> 16; }
        ctx[7] = word & 0xff00ff;
        ctx[8] = classes;
        ctx[9] = classes & 32767;
        for (j, h) in ctx.iter_mut().enumerate() {
            *h = h.wrapping_add((j as u32).wrapping_mul(0x8da6b343));
        }
        let mut prefix = 1usize;
        for shift in [4, 0] {
            let mut slots = [0; K];
            for j in 0..K {
                let key = ctx[j].wrapping_add((prefix as u32).wrapping_mul(0xcfc633e9));
                let id = (key ^ (key >> 15)).wrapping_mul(0x7c76439b);
                let at = (id >> 12) as usize;
                slots[j] = at;
                if table[at].tag != id as u16 {
                    table[at] = Tree { tag: id as u16, ..Tree::default() };
                }
            }
            let mut node = 1;
            for bit_no in (shift..shift+4).rev() {
                let mut logits = [0i32; K];
                let mut order = 0;
                for j in 0..K {
                    let [a, b] = table[slots[j]].nodes[node-1];
                    logits[j] = i32::from(LOG[b as usize]) - i32::from(LOG[a as usize]);
                    if a != b { order = j; }
                }
                let rows = [0, 1 + prev, 257 + (classes as usize & 31)*8 + bit_no,
                    513 + order, 524 + prefix];
                let p = predict(&weights, rows, &logits);
                let bit = next(p, u32::from((*byte >> bit_no) & 1))? as usize;
                let error = (bit as i32 * 65536) - p as i32;
                let update = logits.map(|v| (v * error + (1 << 18)) >> 19);
                for row in rows {
                    let w = &mut weights[row];
                    for j in 0..K { w[j] = (w[j] + update[j]).clamp(-16384, 16384); }
                }
                for slot in slots {
                    let c = &mut table[slot].nodes[node-1];
                    c[bit] = c[bit].saturating_add(1);
                    if c[bit^1] > 8 { c[bit^1] = 2 + (c[bit^1] >> 2); }
                }
                prefix = prefix * 2 + bit;
                node = node * 2 + bit;
            }
        }
        *byte = prefix as u8;
        history.rotate_right(1);
        history[0] = *byte;
        word = (word << 8) | u32::from(*byte);
        classes = (classes << 3) | match *byte {
            0..=3 => u32::from(*byte), 4..=15 => 4, 16..=127 => 5, 128..=239 => 6, _ => 7,
        };
    }
    Ok(())
}

pub(super) fn encode(data: &[u8], index: usize) -> Result<Vec<u8>> {
    ensure!(eligible(index, data.len()), "Unsupported context column");
    let mut encoder = Encoder::default();
    process(&mut data.to_vec(), index, |p, bit| {
        encoder.bit(p, bit);
        Ok(bit)
    })?;
    Ok(encoder.finish())
}

pub(super) fn decode(src: &[u8], n: usize, index: usize) -> Result<Vec<u8>> {
    ensure!(eligible(index, n) && src.len() < n, "Invalid context column");
    let mut decoder = Decoder::new(src)?;
    let mut data = vec![0; n];
    process(&mut data, index, |p, _| decoder.bit(p))?;
    decoder.finish()?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_context_models_match_the_original_streams() -> Result<()> {
        // Checksums from Studio 1.1.5, independent of today's decoder.
        let plain: Vec<u8> = (0..16384u32).map(|i| ((i * 7 >> (i % 8)) % 53) as u8).collect();
        assert_eq!(crc32fast::hash(&encode(&plain, 7)?), 0xc4706e5c);
        assert_eq!(crc32fast::hash(&super::super::sorted::encode(&plain)?), 0x94e9470f);
        Ok(())
    }

    #[test]
    fn context_stream_checks_length_and_terminator() -> Result<()> {
        let mut plain: Vec<u8> = (0..16384u32).map(|i| (i * 7 >> (i % 8)) as u8).collect();
        plain[0] = 255;
        let bytes = encode(&plain, 7)?;
        assert_eq!(decode(&bytes, plain.len(), 7)?, plain);
        assert!(decode(&bytes[..bytes.len()-1], plain.len(), 7).is_err());
        assert!(decode(&bytes, usize::MAX, 7).is_err());
        assert!(decode(&bytes, plain.len(), 16).is_err());
        Ok(())
    }
}
