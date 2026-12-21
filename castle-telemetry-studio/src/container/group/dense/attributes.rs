//! Reorder gameplay writes by (name, actor) and snapshots by attribute.
//! Write values predict later snapshots, including several changes between
//! ticks. Only columns 22 and 39 change. All histories restart per chunk.
use crate::container::{delta::{get, put}, group::{LIMIT, take}};
use anyhow::{Context, Result, ensure};
use std::{cmp::Reverse, collections::HashMap};

const MAX_ROWS: usize = 65_536;
const MAX_STEPS: u64 = 10;
const RADII: usize = 16;
const CIRCLE_CODES: u64 = 1024 * 2 * RADII as u64;

fn column<'a>(src: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = usize::try_from(get(src)?)?;
    take(src, n)
}

fn append(out: &mut Vec<u8>, bytes: &[u8]) {
    put(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

fn unzig(code: u32) -> u32 {
    (code >> 1) ^ 0u32.wrapping_sub(code & 1)
}

fn zig(value: u32) -> u32 {
    (value << 1) ^ 0u32.wrapping_sub(value >> 31)
}

// Predict binary32 multiplication by 0.7f entirely in integer arithmetic.
// A hit stores a correction of 0 or +/- 1 in the raw bit pattern.
fn decay(bits: u32) -> u32 {
    let product = u64::from((bits & 0x7fffff) | 0x800000) * 11_744_051;
    let shift = if product >= 1 << 47 { 24 } else { 23 };
    let mantissa = ((product + (1 << (shift - 1))) >> shift) as u32;
    let bias = if shift == 24 { 1 << 23 } else { 2 << 23 };
    (bits & 0xff800000).wrapping_sub(bias).wrapping_add(mantissa)
}

// Absolute binary32 component in units of 2^-28, for magnitudes below 16.
fn fixed(bits: u32) -> Option<u64> {
    let exponent = (bits >> 23) & 255;
    let shift = 130u32.checked_sub(exponent)?;
    Some((u64::from((bits & 0x7fffff) | 0x800000) << 8) >> shift.min(63))
}

// The horizontal and vertical components often describe the same speed.
// Radii are stored in twentieths. The integer square root is deterministic.
fn vertical(x: u32, radius: u8) -> Option<u32> {
    let r = (u64::from(radius) << 28) / 20;
    let x = fixed(x)?;
    if x >= r { return None; }
    let y = (r * r - x * x).isqrt();
    let width = 64 - y.leading_zeros();
    let mantissa = if width >= 24 { y >> (width - 24) } else { y << (24 - width) };
    Some(((width + 97) << 23) + mantissa as u32)
}

#[derive(PartialEq, Eq)]
enum Field { Horizontal, Vertical, Other }

struct Write {
    actor: u64,
    name: usize,
    before: u32,
    code: u64,
}

impl Write {
    // The original writes codec deliberately shares 4096 history slots.
    fn prior(&self, history: &[u32; 4096]) -> (usize, u32) {
        let slot = ((self.actor as usize).wrapping_mul(0x9e37_79b1).wrapping_add(self.name)) & 4095;
        (slot, history[slot].wrapping_add(unzig(self.before)))
    }
}

// Learn common speeds from this chunk, independently of the game or mod.
// Only the encoder does this pass. The decoder reads a fixed 16-byte table.
fn learn(rows: &[Write], fields: &[Field]) -> Result<[u8; RADII]> {
    let mut counts = [0u32; 256];
    let mut history = [0u32; 4096];
    let mut horizontal = HashMap::new();
    for row in rows {
        let (slot, old) = row.prior(&history);
        let new = old.wrapping_add(unzig(u32::try_from(row.code)?));
        history[slot] = new;
        match fields[row.name] {
            Field::Horizontal => { horizontal.insert(row.actor, new); }
            Field::Vertical if zig(new.wrapping_sub(decay(old))) >= 3 => {
                let x = horizontal.get(&row.actor).copied().unwrap_or(0);
                if let (Some(x), Some(y)) = (fixed(x), fixed(new))
                    && let Some(sum) = (x * x).checked_add(y * y)
                {
                    let index = (sum.isqrt() * 20 + (1 << 27)) >> 28;
                    if (1..=255).contains(&index) { counts[index as usize] += 1; }
                }
            }
            _ => {}
        }
    }
    let mut indices: [u8; 256] = std::array::from_fn(|i| i as u8);
    indices.sort_unstable_by_key(|&i| (Reverse(counts[i as usize]), i));
    Ok(std::array::from_fn(|i| indices[i]))
}

// Codes 0..=2 denote the decay predictor. For vertical values the next
// range selects a radius, sign and correction. All other codes are literal
// original deltas biased past those ranges, including the full u32::MAX.
fn encode_speed(old: u32, new: u32, x: Option<u32>, radii: &[u8; RADII]) -> u64 {
    let correction = zig(new.wrapping_sub(decay(old)));
    if correction < 3 { return u64::from(correction); }
    let literal = 3 + u64::from(zig(new.wrapping_sub(old)));
    let Some(x) = x else { return literal; };
    for (i, &radius) in radii.iter().enumerate() {
        let Some(predicted) = vertical(x, radius) else { continue; };
        let diff = zig((new & 0x7fffffff).wrapping_sub(predicted));
        if diff < 1024 {
            return 3 + (u64::from(diff * 2 + (new >> 31)) * RADII as u64) + i as u64;
        }
    }
    literal + CIRCLE_CODES
}

fn decode_speed(old: u32, code: u64, x: Option<u32>, radii: &[u8; RADII]) -> Result<u32> {
    if code < 3 { return Ok(decay(old).wrapping_add(unzig(code as u32))); }
    let mut literal = code - 3;
    if let Some(x) = x {
        if literal < CIRCLE_CODES {
            let radius = radii[literal as usize % RADII];
            let packed = (literal / RADII as u64) as u32;
            let estimate = vertical(x, radius).context("Invalid speed prediction")?;
            let magnitude = estimate.wrapping_add(unzig(packed >> 1));
            ensure!(magnitude <= 0x7fffffff, "Invalid speed correction");
            return Ok(magnitude | ((packed & 1) << 31));
        }
        literal -= CIRCLE_CODES;
    }
    Ok(old.wrapping_add(unzig(u32::try_from(literal)?)))
}

fn writes(
    [mut actors, mut dictionary, mut names, mut before, mut values]: [&[u8]; 5],
    inverse: bool,
    steps: &mut HashMap<u32, u32>,
) -> Result<Vec<u8>> {
    let mut fields = Vec::new();
    while !dictionary.is_empty() {
        let name = column(&mut dictionary)?;
        ensure!((1..=128).contains(&name.len()) && fields.len() < 4096, "Invalid attribute name");
        fields.push(match name {
            b"temp_speed_x" => Field::Horizontal,
            b"temp_speed_y" => Field::Vertical,
            _ => Field::Other,
        });
    }
    let mut actor = 0u64;
    let mut rows = Vec::with_capacity(names.len().min(MAX_ROWS));
    while !names.is_empty() {
        let name = usize::try_from(get(&mut names)?)?;
        ensure!(name < fields.len() && rows.len() < MAX_ROWS, "Invalid attribute write");
        let d = get(&mut actors)?;
        actor = actor.wrapping_add((d >> 1) ^ 0u64.wrapping_sub(d & 1));
        rows.push(Write { actor, name, before: u32::try_from(get(&mut before)?)?, code: 0 });
    }
    ensure!(actors.is_empty() && before.is_empty(), "Extra attribute write data");

    let mut order: Vec<_> = (0..rows.len()).collect();
    let sort = |order: &mut [usize], rows: &[Write], by_actor: bool| {
        order.sort_unstable_by_key(|&i| (rows[i].name, if by_actor { rows[i].actor } else { 0 }, i));
    };
    let table = if inverse { Some(take(&mut values, RADII)?) } else { None };
    sort(&mut order, &rows, inverse);
    for &i in &order { rows[i].code = get(&mut values)?; }
    ensure!(values.is_empty(), "Extra attribute changes");
    let mut out = Vec::new();
    let radii = if let Some(bytes) = table {
        bytes.try_into()?
    } else {
        let learned = learn(&rows, &fields)?;
        out.extend_from_slice(&learned);
        learned
    };
    let mut history = [0u32; 4096];
    let mut horizontal = HashMap::new();
    for row in &mut rows {
        let (slot, old) = row.prior(&history);
        let speed = fields[row.name] != Field::Other;
        let x = (fields[row.name] == Field::Vertical)
            .then(|| horizontal.get(&row.actor).copied().unwrap_or(0));
        let new = if speed && inverse {
            let new = decode_speed(old, row.code, x, &radii)?;
            row.code = u64::from(zig(new.wrapping_sub(old)));
            new
        } else {
            let new = old.wrapping_add(unzig(u32::try_from(row.code)?));
            if speed { row.code = encode_speed(old, new, x, &radii); }
            new
        };
        if fields[row.name] == Field::Horizontal { horizontal.insert(row.actor, new); }
        if old != new { steps.insert(old, new); }
        history[slot] = new;
    }
    sort(&mut order, &rows, !inverse);
    for i in order { put(&mut out, rows[i].code); }
    Ok(out)
}

fn snapshots(
    mut ids: &[u8],
    mut values: &[u8],
    inverse: bool,
    steps: &HashMap<u32, u32>,
) -> Result<Vec<u8>> {
    let mut rows = Vec::with_capacity(ids.len().min(MAX_ROWS));
    while !ids.is_empty() {
        ensure!(rows.len() < MAX_ROWS, "Too many attribute snapshots");
        rows.push((u32::try_from(get(&mut ids)?)?, 0u64));
    }
    let mut order: Vec<_> = (0..rows.len()).collect();
    order.sort_unstable_by_key(|&i| (rows[i].0, i));
    for i in 0..rows.len() {
        rows[if inverse { order[i] } else { i }].1 = get(&mut values)?;
    }
    ensure!(values.is_empty(), "Extra snapshot values");
    let mut history = [0u32; 512];
    for (id, code) in &mut rows {
        let slot = &mut history[*id as usize & 511];
        let old = *slot;
        if inverse {
            ensure!(*code > 0, "Invalid snapshot code");
            if *code <= MAX_STEPS {
                for _ in 0..*code {
                    *slot = *steps.get(slot).context("Missing attribute transition")?;
                }
                *code = u64::from(zig(slot.wrapping_sub(old)));
            } else {
                *code -= MAX_STEPS + 1;
                *slot = old.wrapping_add(unzig(u32::try_from(*code)?));
            }
        } else {
            let delta = u32::try_from(*code)?;
            *slot = old.wrapping_add(unzig(delta));
            *code += MAX_STEPS + 1;
            if delta <= 63 { continue; }
            let mut value = old;
            for n in 1..=MAX_STEPS {
                let Some(&next) = steps.get(&value) else { break; };
                value = next;
                if value == *slot { *code = n; break; }
            }
        }
    }
    let mut out = Vec::new();
    for i in 0..rows.len() { put(&mut out, rows[if inverse { i } else { order[i] }].1); }
    Ok(out)
}

pub(super) fn transform(columns: &mut [Vec<u8>], inverse: bool) -> Result<()> {
    ensure!(columns.len() == 43, "Invalid attribute layout");
    let mut space = LIMIT;
    for col in columns.iter() {
        space = space.checked_sub(col.len()).context("Oversized attribute group")?;
    }
    space += columns[22].len() + columns[39].len();
    let mut src = [17, 18, 19, 21, 22, 38, 39].map(|i| columns[i].as_slice());
    let (mut changes, mut attrs) = (Vec::new(), Vec::new());
    let mut chunks = 0;
    while !src[0].is_empty() {
        chunks += 1;
        ensure!(chunks <= 8, "Too many attribute chunks");
        let mut parts = [&[] as &[u8]; 7];
        for (part, stream) in parts.iter_mut().zip(&mut src) { *part = column(stream)?; }
        let [actors, names, ids, before, values, attributes, raw] = parts;
        let mut steps = HashMap::new();
        let w = writes([actors, names, ids, before, values], inverse, &mut steps)?;
        let s = snapshots(attributes, raw, inverse, &steps)?;
        append(&mut changes, &w);
        append(&mut attrs, &s);
        ensure!(changes.len() + attrs.len() <= space, "Oversized restored attribute group");
    }
    ensure!(chunks > 0 && src.iter().all(|c| c.is_empty()), "Invalid attribute chunk counts");
    columns[22] = changes;
    columns[39] = attrs;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<Vec<u8>> {
        let mut cols = vec![Vec::new(); 43];
        let mut names = Vec::new();
        for key in ["temp_speed_x", "temp_speed_y", "test"] {
            append(&mut names, key.as_bytes());
        }
        // Two actors interleave horizontal writes. The 3, -4 velocity
        // teaches a radius of 5, and 5 -> 3.5 exercises ordinary decay.
        let mut changes = Vec::new();
        for delta in [
            3f32.to_bits(), 5f32.to_bits(), 3.5f32.to_bits().wrapping_sub(5f32.to_bits()),
            (-4f32).to_bits(), 0x80000000, 1,
        ] {
            put(&mut changes, u64::from(zig(delta)));
        }
        let mut values = Vec::new();
        for delta in [0x80000000, 0x80000001, 1, 0x80000000] {
            put(&mut values, u64::from(zig(delta)));
        }
        for _ in 0..2 {
            append(&mut cols[17], &[4, 1, 2, 1, 2, 0]);
            append(&mut cols[18], &names);
            append(&mut cols[19], &[0, 0, 1, 0, 2, 2]);
            append(&mut cols[21], &[0; 6]);
            append(&mut cols[22], &changes);
            append(&mut cols[38], &[2, 1, 2, 1]);
            append(&mut cols[39], &values);
        }
        cols[42] = b"unchanged".to_vec();
        cols
    }

    #[test]
    fn restores_actor_order_and_multi_step_snapshots() -> Result<()> {
        let original = sample();
        let mut cols = original.clone();
        transform(&mut cols, false)?;
        let mut first = cols[22].as_slice();
        let block = column(&mut first)?;
        assert_eq!(block[0], 100);
        assert_eq!(column(&mut first)?, block);
        let mut attrs = cols[39].as_slice();
        let mut snapshot = column(&mut attrs)?;
        assert_eq!(get(&mut snapshot)?, 2);
        assert_eq!(get(&mut snapshot)?, u64::from(u32::MAX) + 11);
        assert_eq!(get(&mut snapshot)?, 1);
        for (i, col) in cols.iter().enumerate() {
            if !matches!(i, 22 | 39) { assert_eq!(col, &original[i]); }
        }
        transform(&mut cols, true)?;
        assert_eq!(cols, original);
        Ok(())
    }

    #[test]
    fn velocity_bits_are_exact_including_literal_overflow() -> Result<()> {
        let radii = [100; RADII];
        let x = Some(3f32.to_bits());
        let code = encode_speed(0, (-4f32).to_bits(), x, &radii);
        assert!((3..3 + CIRCLE_CODES).contains(&code));
        assert_eq!(decode_speed(0, code, x, &radii)?, (-4f32).to_bits());
        assert_eq!(encode_speed(5f32.to_bits(), 3.5f32.to_bits(), None, &radii), 0);
        for old in [0, 0x80000000, 1, u32::MAX] {
            for new in [0, 0x80000000, 0x7fc00000, 1, u32::MAX] {
                for x in [None, Some(0), Some(u32::MAX)] {
                    let code = encode_speed(old, new, x, &radii);
                    assert_eq!(decode_speed(old, code, x, &radii)?, new);
                }
            }
        }
        assert!(decode_speed(0, 3, Some(u32::MAX), &radii).is_err());
        Ok(())
    }

    #[test]
    fn rejects_bad_columns_without_publishing_partial_results() -> Result<()> {
        let mut cols = sample();
        transform(&mut cols, false)?;
        for k in [17, 18, 19, 21, 22, 38, 39] {
            let mut truncated = cols.clone();
            truncated[k].pop();
            assert!(transform(&mut truncated, true).is_err());
            if k != 22 { assert_eq!(truncated[22], cols[22]); }
        }
        cols[39][1] = 0;
        assert!(transform(&mut cols, true).is_err());
        let mut too_many = vec![vec![0; 9]; 43];
        assert!(transform(&mut too_many, false).is_err());
        let mut too_many = sample();
        too_many[38].clear();
        append(&mut too_many[38], &vec![0; MAX_ROWS + 1]);
        assert!(transform(&mut too_many, false).is_err());
        Ok(())
    }
}
