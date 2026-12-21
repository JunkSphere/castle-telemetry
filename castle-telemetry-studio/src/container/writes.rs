//! Lossless preprocessing of ordered attribute writes in an entity chunk's
//! literal bytes. Each matching tuple contributes one gap and one entry in
//! every value column. Everything between tuples, including partial records
//! and arbitrary binary data, stays verbatim.
use super::{COMPRESSED_BLOCK, range, delta::{get, put}};
use anyhow::{Context, Result, ensure};
use std::{collections::HashMap, io::Write};

const LIMIT: usize = 8 * (COMPRESSED_BLOCK + 4);
const MAX_NAME: usize = 128;
const SLOTS: usize = 4096;
const COLUMNS: usize = 9;

struct Change<'a> {
    counters: [u64; 3],
    name: &'a [u8],
    before: (u32, u32),
    after: (u32, u32),
}

// Only unsigned base-ten integers whose exact spelling we can reproduce.
fn decimal(src: &mut &[u8], delimiter: u8) -> Option<u64> {
    let mut value = 0u64;
    for (i, &b) in src.iter().take(21).enumerate() {
        if b == delimiter && i > 0 {
            *src = &src[i + 1..];
            return Some(value);
        }
        if !b.is_ascii_digit() || (i > 0 && src[0] == b'0') { return None; }
        value = value.checked_mul(10)?.checked_add(u64::from(b - b'0'))?;
    }
    None
}

fn pair(src: &mut &[u8]) -> Option<(u32, u32)> {
    *src = src.strip_prefix(b",[")?;
    let kind = u32::try_from(decimal(src, b',')?).ok()?;
    let bits = u32::try_from(decimal(src, b']')?).ok()?;
    Some((kind, bits))
}

fn parse(mut src: &[u8]) -> Option<(Change<'_>, &[u8])> {
    let mut counters = [0; 3];
    for n in &mut counters { *n = decimal(&mut src, b',')?; }
    src = src.strip_prefix(b"\"")?;
    let end = memchr::memchr(b'"', &src[..src.len().min(MAX_NAME + 1)])?;
    if end == 0 { return None; }
    let name = &src[..end];
    src = &src[end + 1..];
    let before = pair(&mut src)?;
    let after = pair(&mut src)?;
    Some((Change { counters, name, before, after }, src.strip_prefix(b"]")?))
}

// Collisions only affect the size of the next correction. Both sides
// replace the same slot with the fully reconstructed new value.
fn slot(actor: u64, name: usize) -> usize {
    (actor.wrapping_mul(0x9e37_79b1).wrapping_add(name as u64) as usize) & (SLOTS - 1)
}

fn difference(dst: &mut Vec<u8>, value: u32, base: u32) {
    let d = value.wrapping_sub(base);
    put(dst, u64::from((d << 1) ^ 0u32.wrapping_sub(d >> 31)));
}

pub(super) fn encode(rest: &[u8]) -> Option<Vec<u8>> {
    if rest.is_empty() || rest.len() > LIMIT || memchr::memchr(b'[', rest).is_none() {
        return None;
    }
    let mut columns: [Vec<u8>; COLUMNS] = Default::default();
    let mut names = HashMap::new();
    let mut previous = [0u64; 3];
    let mut values = vec![0u32; SLOTS];
    let mut literals = Vec::new();
    let mut start = 0;
    for at in memchr::memchr_iter(b'[', rest) {
        if at < start { continue; }
        let Some((item, tail)) = parse(&rest[at + 1..]) else { continue };
        let count = names.len();
        let id = *names.entry(item.name).or_insert(count);
        if id == count {
            if count == SLOTS { return None; }
            put(&mut columns[4], item.name.len() as u64);
            columns[4].extend_from_slice(item.name);
        }
        put(&mut columns[0], (at - start) as u64);
        literals.extend_from_slice(&rest[start..at]);
        start = rest.len() - tail.len();
        for (i, value) in item.counters.into_iter().enumerate() {
            let d = value.wrapping_sub(previous[i]);
            put(&mut columns[i + 1], (d << 1) ^ 0u64.wrapping_sub(d >> 63));
            previous[i] = value;
        }
        put(&mut columns[5], id as u64);
        put(&mut columns[6], u64::from(item.before.0));
        put(&mut columns[6], u64::from(item.after.0));
        let index = slot(item.counters[2], id);
        difference(&mut columns[7], item.before.1, values[index]);
        difference(&mut columns[8], item.after.1, item.before.1);
        values[index] = item.after.1;
    }
    if start == 0 { return None; }
    let size = literals.len() + rest.len() - start + columns.iter().map(Vec::len).sum::<usize>();
    if size >= rest.len() { return None; }
    let mut packed = Vec::with_capacity(size + 4 * (COLUMNS + 1));
    put(&mut packed, rest.len() as u64);
    for column in columns {
        put(&mut packed, column.len() as u64);
        packed.extend_from_slice(&column);
    }
    packed.extend_from_slice(&literals);
    packed.extend_from_slice(&rest[start..]);
    (packed.len() < rest.len()).then_some(packed)
}

fn take<'a>(src: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (part, tail) = src.split_at_checked(n).context("Short attribute write data")?;
    *src = tail;
    Ok(part)
}

fn value(src: &mut &[u8], base: u32) -> Result<u32> {
    let z = u32::try_from(get(src)?)?;
    Ok(base.wrapping_add((z >> 1) ^ 0u32.wrapping_sub(z & 1)))
}

// In maximum compression mode a zero precedes the original length.
// The QPC column then codes unsigned wrapping steps, and the final value
// column is grouped by name ID. Neither change affects tuple order.
const GLOBAL: usize = 2240;

#[derive(Clone, Copy, Default)]
struct Counts([u8; 2]);

impl Counts {
    fn observe(&mut self, bit: u32) {
        self.0[bit as usize] += 1;
        if self.0[0] + self.0[1] > 240 {
            self.0[0] >>= 1;
            self.0[1] >>= 1;
        }
    }
}

pub(super) struct Clock {
    history: Vec<Counts>,
    previous: u32,
}

impl Clock {
    pub(super) fn new() -> Self {
        Self { history: vec![Counts::default(); GLOBAL + 65536], previous: 0 }
    }

    // A write's position within a tick and the pair of adjacent attributes
    // predict its elapsed time. Sparse contexts borrow four observations
    // from the corresponding global model.
    pub(super) fn step(&mut self, order: u64, name: usize, value: u64,
        mut apply: impl FnMut(u32, u32) -> Result<u32>) -> Result<u64>
    {
        let name = name as u32;
        let context = if order == 1 { 100000 + name } else { name * 256 + self.previous };
        self.previous = name;
        let mut bit = |id: u32, expected: u32| -> Result<u32> {
            let hash = context.wrapping_mul(0x9e37_79b1).wrapping_add(id.wrapping_mul(0x0ab1_2329));
            let local = GLOBAL + (hash >> 16) as usize;
            let [g0, g1] = self.history[id as usize].0.map(u32::from);
            let [m0, m1] = self.history[local].0.map(u32::from);
            let prior = (2 * g1 + 1) * 32768 / (g0 + g1 + 1);
            let probability = (m1 * 65536 + 4 * prior) / (m0 + m1 + 4);
            let b = apply(probability, expected)?;
            self.history[id as usize].observe(b);
            self.history[local].observe(b);
            Ok(b)
        };
        // Unary bit width followed by the low bits, most significant first.
        let expected_width = 64 - value.leading_zeros();
        let mut width = 0u32;
        while bit(width, u32::from(width < expected_width))? != 0 {
            ensure!(width < 64, "Invalid write clock width");
            width += 1;
        }
        if width == 0 { return Ok(0); }
        let mut prefix = 1u64;
        for i in (0..width - 1).rev() {
            let id = 128 + width.min(32) * 64 + if prefix < 32 { prefix as u32 } else { i };
            let b = bit(id, ((value >> i) & 1) as u32)?;
            prefix = (prefix << 1) | u64::from(b);
        }
        Ok(prefix)
    }
}

pub(super) fn step(src: &mut &[u8]) -> Result<u64> {
    let z = get(src)?;
    Ok((z >> 1) ^ 0u64.wrapping_sub(z & 1))
}

fn columns<'a>(input: &mut &'a [u8]) -> Result<[&'a [u8]; COLUMNS]> {
    let mut columns: [&[u8]; COLUMNS] = [&[]; COLUMNS];
    for col in &mut columns {
        let n = usize::try_from(get(input)?)?;
        *col = take(input, n)?;
    }
    Ok(columns)
}

pub(super) fn dictionary<'a>(src: &mut &'a [u8]) -> Result<Vec<&'a [u8]>> {
    let mut names = Vec::new();
    while !src.is_empty() {
        let n = usize::try_from(get(src)?)?;
        ensure!((1..=MAX_NAME).contains(&n) && names.len() < SLOTS, "Invalid attribute name size");
        names.push(take(src, n)?);
    }
    ensure!(!names.is_empty(), "Missing attribute names");
    Ok(names)
}

// Recode just the affected columns of an ordinary writes payload.
pub(super) fn repack(mut input: &[u8]) -> Result<Option<Vec<u8>>> {
    let packed = input.len();
    let len = usize::try_from(get(&mut input)?)?;
    if len == 0 { return Ok(None); }
    ensure!(packed < len && len <= LIMIT, "Invalid attribute write size");
    let cols = columns(&mut input)?;
    let mut names = cols[4];
    let mut buckets = vec![Vec::new(); dictionary(&mut names)?.len()];
    let (mut orders, mut clocks, mut ids, mut values) = (cols[1], cols[2], cols[5], cols[8]);
    let mut clock = Clock::new();
    let mut coder = range::Encoder::default();
    let mut order = 0u64;
    let mut count = 0;
    while !ids.is_empty() {
        count += 1;
        ensure!(count <= len / 23, "Too many attribute writes");
        let id = usize::try_from(get(&mut ids)?)?;
        let bucket = buckets.get_mut(id).context("Invalid attribute name index")?;
        order = order.wrapping_add(step(&mut orders)?);
        clock.step(order, id, step(&mut clocks)?, |p, b| { coder.bit(p, b); Ok(b) })?;
        put(bucket, u64::from(u32::try_from(get(&mut values)?)?));
    }
    ensure!(count > 0 && orders.is_empty() && clocks.is_empty() && values.is_empty(),
        "Wrong attribute write column length");
    let timing = coder.finish();
    if timing.len() >= cols[2].len() { return Ok(None); }
    let mut out = Vec::with_capacity(packed);
    put(&mut out, 0);
    put(&mut out, len as u64);
    for (i, col) in cols.into_iter().enumerate() {
        let bytes = if i == 2 { timing.as_slice() } else { col };
        put(&mut out, bytes.len() as u64);
        if i == 8 {
            for bucket in &buckets { out.extend_from_slice(bucket); }
        } else {
            out.extend_from_slice(bytes);
        }
    }
    out.extend_from_slice(input);
    Ok((out.len() < packed).then_some(out))
}

// The existing name indices determine each lane's exact number of values.
fn split_values<'a>(mut ids: &[u8], src: &mut &'a [u8], names: usize, len: usize)
    -> Result<Vec<&'a [u8]>>
{
    let mut sizes = vec![0usize; names];
    let mut count = 0;
    while !ids.is_empty() {
        count += 1;
        ensure!(count <= len / 23, "Too many attribute writes");
        let id = usize::try_from(get(&mut ids)?)?;
        *sizes.get_mut(id).context("Invalid attribute name index")? += 1;
    }
    let mut lanes = Vec::with_capacity(names);
    for size in sizes {
        let start = *src;
        for _ in 0..size { u32::try_from(get(src)?)?; }
        lanes.push(&start[..start.len() - src.len()]);
    }
    Ok(lanes)
}

pub(super) fn decode(mut input: &[u8], limit: usize) -> Result<Vec<u8>> {
    let packed = input.len();
    let first = get(&mut input)?;
    let len = usize::try_from(if first == 0 { get(&mut input)? } else { first })?;
    ensure!(packed < len && len <= limit.min(LIMIT), "Invalid attribute write size");
    let mut columns = columns(&mut input)?;
    let names = dictionary(&mut columns[4])?;
    ensure!(!columns[0].is_empty(), "Missing attribute writes");
    let mut coded = if first == 0 {
        let lanes = split_values(columns[5], &mut columns[8], names.len(), len)?;
        let decoder = range::Decoder::new(std::mem::take(&mut columns[2]))?;
        Some((Clock::new(), decoder, lanes))
    } else { None };
    let mut used = 0;
    let mut previous = [0u64; 3];
    let mut values = vec![0u32; SLOTS];
    let mut output = vec![0; len];
    let mut dst = output.as_mut_slice();
    while !columns[0].is_empty() {
        let gap = usize::try_from(get(&mut columns[0])?)?;
        dst.write_all(take(&mut input, gap)?)?;
        let id = usize::try_from(get(&mut columns[5])?)?;
        ensure!(id <= used && id < names.len(), "Invalid attribute name index");
        if id == used { used += 1; }
        previous[0] = previous[0].wrapping_add(step(&mut columns[1])?);
        previous[2] = previous[2].wrapping_add(step(&mut columns[3])?);
        let delta = if let Some((clock, decoder, _)) = &mut coded {
            clock.step(previous[0], id, 0, |p, _| decoder.bit(p))?
        } else {
            step(&mut columns[2])?
        };
        previous[1] = previous[1].wrapping_add(delta);
        let [order, qpc, actor] = previous;
        let from = u32::try_from(get(&mut columns[6])?)?;
        let to = u32::try_from(get(&mut columns[6])?)?;
        let index = slot(actor, id);
        let old = value(&mut columns[7], values[index])?;
        let new = if let Some((_, _, lanes)) = &mut coded {
            value(&mut lanes[id], old)?
        } else {
            value(&mut columns[8], old)?
        };
        values[index] = new;
        write!(dst, "[{order},{qpc},{actor},\"")?;
        dst.write_all(names[id])?;
        write!(dst, "\",[{from},{old}],[{to},{new}]]")?;
    }
    if let Some((_, decoder, lanes)) = coded {
        decoder.finish()?;
        ensure!(lanes.iter().all(|v| v.is_empty()), "Unused attribute values");
    }
    dst.write_all(input)?;
    ensure!(dst.is_empty() && used == names.len() && columns.iter().all(|c| c.is_empty()),
        "Wrong attribute write length or unused column data");
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Vec<u8> {
        let mut data = b"\x04\x0a[01,2,3,\"bad\",[1,2],[3,4]]\xff".to_vec();
        for i in 0..20u64 {
            // Actor IDs 1 and 4097 deliberately share a history slot.
            let actor = 1 + 4096 * (i % 2);
            let order = i % 4;
            let qpc = u64::MAX.wrapping_sub(i).wrapping_add(8);
            let bits = (i as u32).wrapping_mul(0x8000_0001);
            write!(&mut data,
                "[{order},{qpc},{actor},\"mode_timer\",[16,{bits}],[4,4294967295]],").unwrap();
            data.extend_from_slice(b"[0,0,0,\"x\",[4294967295,0],[16,2147483648]]\n");
        }
        data.extend_from_slice(b"partial[77,11,2,\"mode_");
        data
    }

    #[test]
    fn retains_opaque_bytes_and_wrapping_values() {
        let data = example();
        let packed = encode(&data).unwrap();
        assert!(packed.len() < data.len());
        assert_eq!(decode(&packed, data.len()).unwrap(), data);
        for cut in 0..=80 {
            if let Some(block) = encode(&data[cut..]) {
                assert_eq!(decode(&block, data.len()).unwrap(), &data[cut..]);
            }
        }
        for unsupported in [
            b"[00,1,2,\"key\",[1,0],[1,1]]".as_slice(),
            b"[1,2,3,\"key\",[1,4294967296],[1,1]]",
            b"[1,2,3,\"key\",[1024,0,1],[1024,0,2]]",
            b"[1,2,3,\"key\",[4,0],[16,",
        ] {
            assert!(encode(&unsupported.repeat(100)).is_none());
        }
    }

    #[test]
    fn repacks_clock_steps_and_regroups_values() {
        let mut data = Vec::new();
        for i in 0..1000u64 {
            let qpc = if i == 50 { u64::MAX } else { 6 * i };
            let name = ["xp", "hp", "timer", "hp"][i as usize % 4];
            let order = i % 16 + 1;
            write!(data, "[{order},{qpc},12,\"{name}\",[16,{i}],[16,0]],").unwrap();
        }
        let old = encode(&data).unwrap();
        let new = repack(&old).unwrap().unwrap();
        assert!(new.len() < old.len() && new[0] == 0);
        assert!(repack(&new).unwrap().is_none());
        assert_eq!(decode(&new, data.len()).unwrap(), data);
        assert!(decode(&new, data.len() - 1).is_err());
        assert!(decode(&new[..new.len()-1], data.len()).is_err());
        let mut input = &new[1..];
        get(&mut input).unwrap();
        let cols = columns(&mut input).unwrap();
        for (col, mask) in [(2, 1), (5, 127), (8, 128)] {
            let mut bad = new.clone();
            let last = cols[col].as_ptr() as usize + cols[col].len() - new.as_ptr() as usize - 1;
            bad[last] ^= mask;
            assert!(decode(&bad, data.len()).is_err());
        }
        let mut clock = Clock::new();
        assert!(clock.step(1, 0, 0, |_, _| Ok(1)).is_err());
    }

    #[test]
    fn rejects_corrupt_columns_and_lengths() {
        let data = example();
        let packed = encode(&data).unwrap();
        assert!(decode(&packed, data.len() - 1).is_err());
        for cut in 0..packed.len() {
            assert!(decode(&packed[..cut], data.len()).is_err());
        }
        let mut input = packed.as_slice();
        get(&mut input).unwrap();
        for i in 0..COLUMNS {
            let n = usize::try_from(get(&mut input).unwrap()).unwrap();
            let pos = packed.len() - input.len();
            let mut bad = packed.clone();
            if i == 5 {
                bad[pos] = 1; // Cannot start at the second name.
            } else {
                bad[pos..pos + 2].copy_from_slice(&[128, 0]);
            }
            assert!(decode(&bad, data.len()).is_err());
            take(&mut input, n).unwrap();
        }
        let mut extra = packed;
        extra.push(0);
        assert!(decode(&extra, data.len()).is_err());
    }
}
