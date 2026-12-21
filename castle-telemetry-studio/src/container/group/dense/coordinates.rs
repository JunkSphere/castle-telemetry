//! Predict logged decimal properties from snapshot values, motion and
//! related components in the same row. A compact variant omits columns 36
//! and 40 only when every sign and precision can be reconstructed exactly.
//! The original decimal and attribute histories are
//! independent, and all of them restart at every entity chunk.
use crate::container::{delta::{get, put}, group::{LIMIT, take}};
use anyhow::{Context, Result, ensure};

mod motion;
use motion::{Motion, Property};

const MAX_VALUES: usize = 1 << 20;
const FRACTION: u32 = 56;

fn chunk<'a>(src: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = usize::try_from(get(src)?)?;
    take(src, n)
}

fn unzig(code: u32) -> u32 {
    (code >> 1) ^ 0u32.wrapping_sub(code & 1)
}

fn zig(value: u32) -> u32 {
    (value << 1) ^ 0u32.wrapping_sub(value >> 31)
}

fn rounded(value: u128, shift: u32) -> u128 {
    let floor = value >> shift;
    let remainder = value - (floor << shift);
    let half = 1u128 << (shift - 1);
    floor + u128::from(remainder > half || (remainder == half && floor & 1 != 0))
}

// Decimal inputs have u32 magnitudes and at most nine fractional digits.
// Every nonzero binary32 approximation in that range can be represented
// exactly in signed units of 2^-56. The decoder never needs a float cast.
fn fixed(bits: u32) -> Result<i128> {
    if bits & 0x7fff_ffff == 0 { return Ok(0); }
    let exponent = (bits >> 23) & 255;
    ensure!((97..=159).contains(&exponent), "Coordinate out of range");
    let value = i128::from(0x800000 | (bits & 0x7fffff)) << (exponent - 94);
    Ok(if bits >> 31 == 0 { value } else { -value })
}

fn predict(value: i128) -> u32 {
    if value == 0 { return 0; }
    let n = value.unsigned_abs();
    let width = u128::BITS - n.leading_zeros();
    let mantissa = if width > 24 { rounded(n, width - 24) } else { n << (24 - width) };
    let sign = u32::from(value < 0) << 31;
    sign | (((width + 69) << 23) + mantissa as u32)
}

// The recorder normally prints up to nine significant decimal digits
// with trailing fractional zeroes removed. Infer the point from the
// binary32 magnitude, using the same ties-to-even rule as the decoder.
// The sign comes from the original bits so negative zero survives too.
fn format_flag(bits: u32, value: i128) -> u8 {
    let n = value.unsigned_abs();
    let mut places = 9u8;
    let mut boundary = 1u128 << FRACTION;
    while places != 0 && n >= boundary {
        places -= 1;
        boundary *= 10;
    }
    let mut digits = rounded(n * 10u128.pow(u32::from(places)), FRACTION);
    while places != 0 && digits % 10 == 0 {
        digits /= 10;
        places -= 1;
    }
    places | ((bits >> 24) as u8 & 128)
}

#[derive(Clone, Copy, Default)]
struct Sample {
    bits: u32,
    magnitude: u32,
    movement: i128,
}

struct Lane<'a> {
    flags: &'a [u8],
    values: &'a [u8],
    history: [Sample; 256],
    output: Vec<u8>,
    compact: bool,
    restored_flags: Vec<u8>,
}

impl<'a> Lane<'a> {
    fn new(flags: &'a [u8], values: &'a [u8]) -> Result<Self> {
        ensure!(flags.len() <= MAX_VALUES, "Too many decimal properties");
        Ok(Self {
            flags, values, history: [Sample::default(); 256], output: Vec::new(),
            compact: false, restored_flags: Vec::new(),
        })
    }

    fn row(
        &mut self, count: usize, sorted: bool, attrs: &[u32; 512], inverse: bool,
        mut motion: Option<&mut Motion<'_>>,
    ) -> Result<()> {
        let restore_flags = self.compact && inverse;
        ensure!(count <= self.history.len(), "Invalid property count");
        ensure!(self.restored_flags.len() + count <= MAX_VALUES, "Too many coordinate flags");
        let mut first = [0i128; 2];
        for j in 0..count {
            let mut flag = if restore_flags { 0 } else { take(&mut self.flags, 1)?[0] };
            ensure!(flag & 127 <= 9, "Invalid coordinate precision");
            let code = match motion.as_deref_mut() {
                Some(m) if inverse => m.tag()?,
                _ => get(&mut self.values)?,
            };
            let sample = &mut self.history[j];
            let prior = fixed(sample.bits)?;
            // Native properties usually start with x and y. In the sorted
            // layout they are usually the last two. A miss is always safe.
            let id = if !sorted { j + 1 } else { match count - j {
                2 => 1,
                1 => 2,
                _ => 0,
            }};
            let candidates = [
                prior + sample.movement,
                prior - first[0],
                prior - first[1],
                prior + first[1],
            ];
            let property = Property { index: j, count, old: sample.bits, projected: candidates[0] };
            // 0 repeats the previous value, 1 copies an attribute, 2..33
            // select a predictor and a small bit correction. The remaining
            // codes are original bit differences biased past these markers.
            let bits = if inverse {
                match code {
                    0 => sample.bits,
                    1 => attrs[id],
                    2..=33 => {
                        let k = (code - 2) as usize;
                        predict(candidates[k / 8]).wrapping_add(unzig((k % 8) as u32))
                    }
                    _ => match motion.as_deref_mut() {
                        Some(m) => m.decode(property, code)?,
                        None => sample.bits.wrapping_add(unzig(u32::try_from(code - 33)?)),
                    },
                }
            } else {
                let mag = sample.magnitude.wrapping_add(unzig(u32::try_from(code)?));
                let scale = 10u32.pow(u32::from(flag & 127));
                let sign = u32::from(flag >> 7) << 31;
                ((f64::from(mag) / f64::from(scale)) as f32).to_bits() | sign
            };
            let value = fixed(bits)?;
            if self.compact {
                let inferred = format_flag(bits, value);
                if inverse {
                    flag = inferred;
                    self.restored_flags.push(flag);
                } else {
                    ensure!(flag == inferred, "Noncanonical coordinate precision");
                }
            }
            let scale = 10u32.pow(u32::from(flag & 127));
            let sign = u32::from(flag >> 7) << 31;
            let raw = rounded(value.unsigned_abs() * u128::from(scale), FRACTION);
            let magnitude = u32::try_from(raw)?;
            let original = zig(magnitude.wrapping_sub(sample.magnitude));
            ensure!(bits & 0x80000000 == sign, "Inconsistent coordinate sign");
            let encoded = if inverse {
                u64::from(original)
            } else {
                // A decimal that loses even one digit uses the regular codec.
                ensure!(u64::from(original) == code, "Inexact coordinate conversion");
                if bits == sample.bits { 0 } else if bits == attrs[id] { 1 } else {
                    let mut result = u64::from(zig(bits.wrapping_sub(sample.bits))) + 33;
                    for (i, candidate) in candidates.into_iter().enumerate() {
                        let delta = zig(bits.wrapping_sub(predict(candidate)));
                        if delta < 8 {
                            result = 2 + i as u64 * 8 + u64::from(delta);
                            break;
                        }
                    }
                    result
                }
            };
            if let Some(m) = motion.as_deref_mut() {
                if !inverse { m.encode(property, bits, value, encoded)?; }
                m.record(property, bits, inverse)?;
            }
            if inverse || motion.is_none() { put(&mut self.output, encoded); }
            let movement = value - prior;
            if j < first.len() { first[j] = movement; }
            *sample = Sample { bits, magnitude, movement };
        }
        Ok(())
    }

    fn finish(self, out: &mut Vec<u8>, limit: usize) -> Result<()> {
        ensure!(self.flags.is_empty() && self.values.is_empty(), "Extra decimal values");
        put(out, self.output.len() as u64);
        ensure!(out.len() + self.output.len() <= limit, "Oversized decimal output");
        out.extend_from_slice(&self.output);
        Ok(())
    }
}

fn transform(
    cols: &[Vec<u8>], expected: Option<[usize; 4]>, compact: bool, use_motion: bool,
) -> Result<[Vec<u8>; 4]> {
    ensure!(cols.len() == 43, "Wrong coordinate layout");
    let mut space = LIMIT;
    for col in cols {
        space = space.checked_sub(col.len()).context("Oversized coordinate group")?;
    }
    space += cols[37].len() + cols[41].len();
    let restore_flags = compact && expected.is_some();
    if restore_flags {
        ensure!(cols[36].is_empty() && cols[40].is_empty(), "Unexpected coordinate flags");
    }
    if let Some(sizes) = expected {
        let mut budget = space;
        for n in sizes {
            budget = budget.checked_sub(n).context("Oversized coordinate data")?;
        }
    }
    let limits = expected.unwrap_or([space; 4]);
    let mut streams = [36, 37, 38, 39, 40, 41, 42].map(|i| cols[i].as_slice());
    let mut out: [Vec<u8>; 4] = std::array::from_fn(|_| Vec::new());
    let inverse = expected.is_some();
    let mut motion = if use_motion {
        let src = if inverse { Some(std::mem::take(&mut streams[5])) } else { None };
        Some(Motion::new(src)?)
    } else { None };
    let mut chunks = 0;
    while !streams[6].is_empty() {
        chunks += 1;
        ensure!(chunks <= 8, "Too many coordinate chunks");
        if let Some(m) = &mut motion { m.reset(); }
        let mut parts = [&[] as &[u8]; 7];
        for (i, stream) in streams.iter_mut().enumerate() {
            if restore_flags && matches!(i, 0 | 4) { continue; }
            if inverse && use_motion && i == 5 { continue; }
            parts[i] = chunk(stream)?;
        }
        let [a, b, mut ids, mut changes, c, d, mut text] = parts;
        let mut lanes = [Lane::new(a, b)?, Lane::new(c, d)?];
        for lane in &mut lanes { lane.compact = compact; }
        let mut attrs = [0u32; 512];
        let mut counts = [0usize; 2];
        // Visit the same tags as entity::logged_properties. Scene operands
        // can contain arbitrary bytes, including tags and line terminators.
        while let Some((&tag, rest)) = text.split_first() {
            text = rest;
            match tag {
                4 | 5 => { get(&mut text)?; }
                23 | 24 => {
                    let id = u32::try_from(get(&mut ids)?)? as usize & 511;
                    attrs[id] = attrs[id].wrapping_add(unzig(u32::try_from(get(&mut changes)?)?));
                }
                30 | 31 => counts[(tag - 30) as usize] += 1,
                _ => {}
            }
            if tag == b'\n' || text.is_empty() {
                for i in 0..2 {
                    if counts[i] != 0 {
                        let native = if i == 1 { motion.as_mut() } else { None };
                        lanes[i].row(counts[i], i == 0, &attrs, inverse, native)?;
                        counts[i] = 0;
                    }
                }
            }
        }
        ensure!(ids.is_empty() && changes.is_empty(), "Extra coordinate attributes");
        for (i, lane) in lanes.into_iter().enumerate() {
            let k = i * 2;
            if restore_flags {
                put(&mut out[k], lane.restored_flags.len() as u64);
                ensure!(out[k].len() + lane.restored_flags.len() <= limits[k],
                    "Oversized coordinate flags");
                out[k].extend_from_slice(&lane.restored_flags);
            }
            if i == 1 && use_motion && !inverse {
                ensure!(lane.flags.is_empty() && lane.values.is_empty(), "Extra decimal values");
            } else {
                lane.finish(&mut out[k + 1], limits[k + 1])?;
            }
        }
        ensure!(out.iter().map(Vec::len).sum::<usize>() <= space, "Oversized coordinate columns");
    }
    if let Some(m) = motion {
        let limit = space - out[1].len();
        m.finish(&mut out[3], limit, inverse)?;
    }
    ensure!(chunks > 0 && streams.iter().all(|s| s.is_empty()), "Mismatched coordinate chunks");
    if let Some(sizes) = expected {
        ensure!(out.iter().map(Vec::len).eq(sizes), "Wrong coordinate output length");
    }
    Ok(out)
}

pub(super) fn encode(cols: &[Vec<u8>]) -> Result<(Vec<u8>, Vec<u8>)> {
    let [_, a, _, b] = transform(cols, None, false, false)?;
    Ok((a, b))
}

pub(super) fn decode(cols: &[Vec<u8>], sizes: [usize; 2]) -> Result<(Vec<u8>, Vec<u8>)> {
    let [_, a, _, b] = transform(cols, Some([0, sizes[0], 0, sizes[1]]), false, false)?;
    Ok((a, b))
}

pub(super) fn encode_compact(cols: &[Vec<u8>]) -> Result<(Vec<u8>, Vec<u8>)> {
    let [_, a, _, b] = transform(cols, None, true, false)?;
    Ok((a, b))
}

pub(super) fn decode_compact(cols: &[Vec<u8>], sizes: [usize; 4]) -> Result<[Vec<u8>; 4]> {
    transform(cols, Some(sizes), true, false)
}

pub(super) fn encode_motion(cols: &[Vec<u8>]) -> Result<(Vec<u8>, Vec<u8>)> {
    let [_, a, _, b] = transform(cols, None, true, true)?;
    Ok((a, b))
}

pub(super) fn decode_motion(cols: &[Vec<u8>], sizes: [usize; 4]) -> Result<[Vec<u8>; 4]> {
    transform(cols, Some(sizes), true, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(bytes: &mut Vec<u8>, part: &[u8]) {
        put(bytes, part.len() as u64);
        bytes.extend_from_slice(part);
    }

    fn sample() -> Vec<Vec<u8>> {
        let mut cols = vec![Vec::new(); 43];
        let mut attrs = Vec::new();
        for x in [3f32, 4f32] { put(&mut attrs, u64::from(zig(x.to_bits()))); }
        for _ in 0..2 {
            add(&mut cols[36], &[0, 0, 0]);
            add(&mut cols[37], &[30, 6, 8]);
            add(&mut cols[38], &[1, 2]);
            add(&mut cols[39], &attrs);
            add(&mut cols[40], &[0; 6]);
            add(&mut cols[41], &[6, 8, 2, 4, 2, 4]);
            // Coordinates can precede the attribute changes. The scene
            // operands must not be counted as properties or newlines.
            add(&mut cols[42], &[4, 31, 30, 5, 10, 30, 30, 23, 24, 10,
                31, 31, 10, 31, 31, 10, 31, 31]);
        }
        cols
    }

    #[test]
    fn restores_both_layouts_with_per_chunk_history() -> Result<()> {
        let mut cols = sample();
        let sizes = [cols[37].len(), cols[41].len()];
        let encoded = encode(&cols)?;
        let mut a = encoded.0.as_slice();
        let mut b = encoded.1.as_slice();
        for _ in 0..2 {
            assert!(chunk(&mut a)?.ends_with(&[1, 1]));
            let codes = chunk(&mut b)?;
            assert!(codes.starts_with(&[1, 1]));
            assert!(codes.ends_with(&[2, 2]));
        }
        let original = (cols[37].clone(), cols[41].clone());
        (cols[37], cols[41]) = encoded;
        assert_eq!(decode(&cols, sizes)?, original);
        assert!(decode(&cols, [sizes[0], sizes[1] + 1]).is_err());
        cols[39].truncate(1);
        assert!(decode(&cols, sizes).is_err());
        Ok(())
    }

    #[test]
    fn compact_precision_restores_all_four_columns() -> Result<()> {
        let mut cols = sample();
        let originals = [36, 37, 40, 41].map(|k| cols[k].clone());
        let sizes = originals.each_ref().map(Vec::len);
        let encoded = encode_compact(&cols)?;
        assert_eq!(encoded, encode(&cols)?);
        (cols[37], cols[41]) = encoded;
        cols[36].clear();
        cols[40].clear();
        assert_eq!(decode_compact(&cols, sizes)?, originals);
        let mut wrong = sizes;
        wrong[2] -= 1;
        assert!(decode_compact(&cols, wrong).is_err());
        cols[36].push(0);
        assert!(decode_compact(&cols, sizes).is_err());
        Ok(())
    }

    #[test]
    fn motion_restores_chunk_boundaries_and_rejects_malformed_streams() -> Result<()> {
        let mut cols = sample();
        let originals = [36, 37, 40, 41].map(|k| cols[k].clone());
        let sizes = originals.each_ref().map(Vec::len);
        let encoded = encode_motion(&cols)?;
        assert_eq!(encoded.0, encode_compact(&cols)?.0);
        (cols[37], cols[41]) = encoded;
        cols[36].clear();
        cols[40].clear();
        assert_eq!(decode_motion(&cols, sizes)?, originals);
        cols[41].push(0);
        assert!(decode_motion(&cols, sizes).is_err());
        cols[41].pop();
        cols[41][1] = 41;
        assert!(decode_motion(&cols, sizes).is_err());
        cols[41].truncate(3);
        assert!(decode_motion(&cols, sizes).is_err());
        Ok(())
    }

    #[test]
    fn only_omits_recoverable_precision() -> Result<()> {
        for (x, flag) in [(-0.0f32, 128), (-3.5, 129), (0.125, 3), (1000.5, 1)] {
            assert_eq!(format_flag(x.to_bits(), fixed(x.to_bits())?), flag);
        }
        // The trailing zero in 1.0 is significant to byte-for-byte export.
        let mut cols = vec![Vec::new(); 43];
        for k in 36..=39 { cols[k] = vec![0]; }
        cols[40] = vec![1, 1];
        cols[41] = vec![1, 20];
        cols[42] = vec![1, 31];
        assert!(encode_compact(&cols).is_err());
        assert!(encode(&cols).is_ok());
        Ok(())
    }

    #[test]
    fn rounds_ties_to_even_and_keeps_literal_sign() -> Result<()> {
        assert_eq!(rounded(5, 1), 2);
        assert_eq!(rounded(7, 1), 4);
        for x in [1e-9f32, -7.125, 3.0, u32::MAX as f32] {
            assert_eq!(predict(fixed(x.to_bits())?), x.to_bits());
        }
        let mut lane = Lane::new(&[128], &[0])?;
        lane.row(1, false, &[0; 512], false, None)?;
        let mut restore = Lane::new(&[128], &lane.output)?;
        restore.row(1, false, &[0; 512], true, None)?;
        assert_eq!(restore.output, [0]);
        Ok(())
    }

    #[test]
    fn rejects_precision_loss_and_bad_references() -> Result<()> {
        let mut data = Vec::new();
        put(&mut data, u64::from(zig(100_000_003)));
        let mut lane = Lane::new(&[8], &data)?;
        assert!(lane.row(1, false, &[0; 512], false, None).is_err());
        let mut lane = Lane::new(&[0], &[1])?;
        assert!(lane.row(1, false, &[u32::MAX; 512], true, None).is_err());
        let mut cols = sample();
        cols[42] = vec![1, 4];
        assert!(encode(&cols).is_err());
        Ok(())
    }
}
