//! Share exact matrix IDs across the groups of one seekable window. A
//! frequently drawn shape gets the same small number in every group. A
//! matrix used just once consumes the next literal with code zero. Restore
//! each group's first-use ordering before handing it back to graphics.
mod split;
pub(super) use split::{pack, unpack};

use super::{GROUPS, LIMIT, WINDOW, number, put, take};
use anyhow::{Context, Result, ensure};
use std::{cmp::Reverse, collections::HashMap};

const WIDTH: usize = 38;
const MAX_ENTRIES: usize = 1 << 20;
const MAX_LOCAL: usize = 1 << 18;
const MAX_KEYS: usize = 1 << 20;

fn size(index: usize, lengths: &[usize]) -> Result<usize> {
    ensure!(index == 5 && (1..=GROUPS).contains(&lengths.len()), "Invalid matrix window");
    let mut total = 0;
    for &len in lengths {
        ensure!((3..=LIMIT).contains(&len) && len <= WINDOW - total, "Oversized matrix window");
        total += len;
    }
    Ok(total)
}

fn section<'a>(src: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = number(src)?;
    take(src, n)
}

struct Entry<'a> {
    data: &'a [u8],
    uses: usize,
    group: usize,
    code: usize,
}

// A zero introduces the next group-local matrix. Other tags may only
// refer to entries that have already appeared in this group.
fn visit(mut keys: &[u8], ids: &[usize], mut emit: impl FnMut(usize)) -> Result<()> {
    let mut next = 0;
    let mut count = 0;
    while !keys.is_empty() {
        count += 1;
        ensure!(count <= MAX_KEYS, "Too many matrix references");
        let tag = number(&mut keys)?;
        ensure!(tag <= next, "Forward matrix reference");
        let slot = if tag == 0 { next += 1; next - 1 } else { tag - 1 };
        emit(*ids.get(slot).context("Missing matrix literal")?);
    }
    ensure!(next == ids.len(), "Unused matrix literals");
    Ok(())
}

struct Parts<'a> {
    header: Vec<u8>,
    entries: Vec<Entry<'a>>,
    groups: Vec<(&'a [u8], Vec<usize>, &'a [u8])>,
}

fn collect<'a>(index: usize, mut data: &'a [u8], lengths: &[usize]) -> Result<Parts<'a>> {
    let total = size(index, lengths)?;
    ensure!(total == data.len(), "Wrong matrix window size");
    let mut entries: Vec<Entry<'_>> = Vec::new();
    let mut known = HashMap::new();
    let mut groups = Vec::new();
    let mut out = Vec::new();
    for (group, &len) in lengths.iter().enumerate() {
        let mut src = take(&mut data, len)?;
        let original = number(&mut src)?;
        let table = section(&mut src)?;
        let keys = section(&mut src)?;
        ensure!(original <= LIMIT && table.len() % WIDTH == 0 && table.len() / WIDTH <= MAX_LOCAL,
            "Invalid local matrix table");
        put(&mut out, original as u64);
        put(&mut out, table.len() as u64);
        put(&mut out, keys.len() as u64);
        let mut ids = Vec::with_capacity(table.len() / WIDTH);
        for record in table.chunks_exact(WIDTH) {
            let id = *known.entry(record).or_insert(entries.len());
            if id == entries.len() {
                ensure!(id < MAX_ENTRIES, "Too many distinct matrices");
                entries.push(Entry { data: record, uses: 0, group, code: 0 });
            } else {
                ensure!(entries[id].group != group, "Duplicate local matrix");
                entries[id].group = group;
            }
            ids.push(id);
        }
        visit(keys, &ids, |id| entries[id].uses += 1)?;
        groups.push((keys, ids, src));
    }
    Ok(Parts { header: out, entries, groups })
}

pub(super) fn encode(index: usize, data: &[u8], lengths: &[usize]) -> Result<Vec<u8>> {
    let Parts { header: mut out, mut entries, groups } = collect(index, data, lengths)?;
    let mut order: Vec<_> = (0..entries.len()).collect();
    order.sort_unstable_by_key(|&id| (Reverse(entries[id].uses), id));
    let common = order.partition_point(|&id| entries[id].uses > 1);
    put(&mut out, common as u64);
    put(&mut out, entries.len() as u64);
    for (i, id) in order.into_iter().enumerate() {
        if i < common { entries[id].code = i + 1; }
        out.extend_from_slice(entries[id].data);
    }
    for (keys, ids, _) in &groups {
        ensure!(keys.len() <= (WINDOW - out.len()) / 3, "Oversized matrix codes");
        visit(keys, ids, |id| put(&mut out, entries[id].code as u64))?;
    }
    for (_, _, tail) in groups {
        ensure!(tail.len() <= WINDOW - out.len(), "Oversized matrix tail");
        out.extend_from_slice(tail);
    }
    Ok(out)
}

struct Header<'a> {
    layouts: Vec<(usize, usize, usize, usize)>,
    common: usize,
    table: &'a [u8],
    codes: &'a [u8],
    tails: &'a [u8],
}

fn parse<'a>(mut data: &'a [u8], lengths: &[usize], total: usize) -> Result<Header<'a>> {
    ensure!(data.len() <= WINDOW, "Oversized matrix input");
    let mut layouts = Vec::with_capacity(lengths.len());
    let mut tail = 0;
    for &len in lengths {
        let start = data.len();
        let original = number(&mut data)?;
        let n = number(&mut data)?;
        let k = number(&mut data)?;
        let header = start - data.len();
        ensure!(original <= LIMIT && n % WIDTH == 0 && n / WIDTH <= MAX_LOCAL
            && k <= 3 * MAX_KEYS && header + n + k <= len, "Invalid local matrix lengths");
        let rest = len - header - n - k;
        tail += rest;
        layouts.push((original, n, k, rest));
    }
    let common = number(&mut data)?;
    let count = number(&mut data)?;
    ensure!(common <= count && count <= MAX_ENTRIES && count * WIDTH <= total, "Invalid matrix count");
    let table = take(&mut data, count * WIDTH)?;
    ensure!(tail <= data.len(), "Truncated matrix tails");
    let (codes, tails) = data.split_at(data.len() - tail);
    Ok(Header { layouts, common, table, codes, tails })
}

pub(super) fn decode(index: usize, data: &[u8], lengths: &[usize]) -> Result<Vec<u8>> {
    let total = size(index, lengths)?;
    let Header { layouts, common, table, mut codes, tails } = parse(data, lengths, total)?;
    let mut literal = common;
    let out = restore(total, layouts, table, tails, || {
        let tag = number(&mut codes)?;
        ensure!(tag <= common, "Invalid window matrix reference");
        if tag != 0 { return Ok(tag - 1); }
        literal += 1;
        Ok(literal - 1)
    })?;
    ensure!(codes.is_empty() && literal == table.len() / WIDTH, "Extra window matrix data");
    Ok(out)
}

fn restore(total: usize, layouts: Vec<(usize, usize, usize, usize)>, table: &[u8],
    mut tails: &[u8], mut next_id: impl FnMut() -> Result<usize>) -> Result<Vec<u8>> {
    let count = table.len() / WIDTH;
    let mut out = Vec::with_capacity(total);
    let mut local = vec![0u32; count];
    for (original, n, k, rest) in layouts {
        local.fill(0);
        put(&mut out, original as u64);
        put(&mut out, n as u64);
        let mut pos = out.len();
        let end = pos + n;
        out.resize(end, 0);
        put(&mut out, k as u64);
        let stop = out.len() + k;
        let mut next = 0u32;
        let mut references = 0;
        while out.len() < stop {
            references += 1;
            ensure!(references <= MAX_KEYS, "Too many matrix references");
            let id = next_id()?;
            ensure!(id < count, "Missing window matrix");
            let key = local[id];
            if key == 0 {
                ensure!(pos < end, "Too many local matrices");
                out[pos..pos + WIDTH].copy_from_slice(&table[id * WIDTH..(id + 1) * WIDTH]);
                pos += WIDTH;
                next += 1;
                local[id] = next;
            }
            let width = 1 + usize::from(key >= 128) + usize::from(key >= 16384);
            ensure!(width <= stop - out.len(), "Invalid local matrix key length");
            put(&mut out, u64::from(key));
        }
        ensure!(pos == end, "Missing local matrices");
        out.extend_from_slice(take(&mut tails, rest)?);
    }
    ensure!(tails.is_empty() && out.len() == total,
        "Extra window matrix data");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(values: &[u8], keys: &[u8], tail: &[u8]) -> Vec<u8> {
        let mut raw = Vec::new();
        put(&mut raw, 12345);
        put(&mut raw, (values.len() * WIDTH) as u64);
        for &n in values { raw.extend([n; WIDTH]); }
        put(&mut raw, keys.len() as u64);
        raw.extend_from_slice(keys);
        raw.extend_from_slice(tail);
        raw
    }

    #[test]
    fn common_matrices_get_consistent_ids_across_local_orders() -> Result<()> {
        let a = group(&[9, 5, 2], &[0, 0, 1, 0, 2], &[1, 2, 3]);
        let b = group(&[5, 7, 9], &[0, 0, 0, 1, 1], &[5, 6]);
        let lengths = [a.len(), b.len()];
        let raw = [a, b].concat();
        let coded = encode(5, &raw, &lengths)?;
        assert!(coded.len() < raw.len());
        assert_eq!(decode(5, &coded, &lengths)?, raw);
        for i in 0..coded.len() {
            assert!(decode(5, &coded[..i], &lengths).is_err());
        }
        let mut extra = coded;
        extra.push(5);
        assert!(decode(5, &extra, &lengths).is_err());
        Ok(())
    }

    #[test]
    fn shared_local_ids_cross_the_varint_boundary() -> Result<()> {
        let mut keys = vec![0; 200];
        for i in 1..=200 { put(&mut keys, i); }
        let row = group(&(0..200).collect::<Vec<_>>(), &keys, &[]);
        let lengths = [row.len(); 2];
        let raw = row.repeat(2);
        let coded = encode(5, &raw, &lengths)?;
        assert_eq!(decode(5, &coded, &lengths)?, raw);
        Ok(())
    }

    #[test]
    fn invalid_tables_and_lengths_fall_back() {
        for raw in [group(&[1, 1], &[0, 0], &[]), group(&[2], &[1], &[]), group(&[7], &[], &[])] {
            assert!(encode(5, &raw, &[raw.len()]).is_err());
        }
        assert!(decode(5, &[0; 5], &[usize::MAX]).is_err());
        assert!(decode(5, &[0, 0, 1, 0, 0, 1], &[4]).is_err());
        let mut bad = vec![0];
        put(&mut bad, u64::MAX);
        assert!(decode(5, &bad, &[7]).is_err());
    }
}
