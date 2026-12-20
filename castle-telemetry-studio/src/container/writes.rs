//! Lossless preprocessing of ordered attribute writes in an entity chunk's
//! literal bytes. Each matching tuple contributes one gap and one entry in
//! every value column. Everything between tuples, including partial records
//! and arbitrary binary data, stays verbatim.
use super::{COMPRESSED_BLOCK, delta::{get, put}};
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

pub(super) fn decode(mut input: &[u8], limit: usize) -> Result<Vec<u8>> {
    let packed = input.len();
    let len = usize::try_from(get(&mut input)?)?;
    ensure!(packed < len && len <= limit.min(LIMIT), "Invalid attribute write size");
    let mut columns: [&[u8]; COLUMNS] = [&[]; COLUMNS];
    for col in &mut columns {
        let n = usize::try_from(get(&mut input)?)?;
        *col = take(&mut input, n)?;
    }
    let mut names = Vec::new();
    while !columns[4].is_empty() {
        let n = usize::try_from(get(&mut columns[4])?)?;
        ensure!((1..=MAX_NAME).contains(&n) && names.len() < SLOTS, "Invalid attribute name size");
        names.push(take(&mut columns[4], n)?);
    }
    ensure!(!names.is_empty() && !columns[0].is_empty(), "Missing attribute writes");
    let mut used = 0;
    let mut previous = [0u64; 3];
    let mut values = vec![0u32; SLOTS];
    let mut output = vec![0; len];
    let mut dst = output.as_mut_slice();
    while !columns[0].is_empty() {
        let gap = usize::try_from(get(&mut columns[0])?)?;
        dst.write_all(take(&mut input, gap)?)?;
        for (i, n) in previous.iter_mut().enumerate() {
            let z = get(&mut columns[i + 1])?;
            *n = n.wrapping_add((z >> 1) ^ 0u64.wrapping_sub(z & 1));
        }
        let [order, qpc, actor] = previous;
        let id = usize::try_from(get(&mut columns[5])?)?;
        ensure!(id <= used && id < names.len(), "Invalid attribute name index");
        if id == used { used += 1; }
        let from = u32::try_from(get(&mut columns[6])?)?;
        let to = u32::try_from(get(&mut columns[6])?)?;
        let index = slot(actor, id);
        let old = value(&mut columns[7], values[index])?;
        let new = value(&mut columns[8], old)?;
        values[index] = new;
        write!(dst, "[{order},{qpc},{actor},\"")?;
        dst.write_all(names[id])?;
        write!(dst, "\",[{from},{old}],[{to},{new}]]")?;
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
