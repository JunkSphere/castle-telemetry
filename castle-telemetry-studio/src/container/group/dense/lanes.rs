//! A rank is stable within one text chunk. Number lanes by first use so
//! sequences with different frequencies still agree across chunks. The
//! original ordering is a series of runs sorted by fresh occurrences and
//! encounter order. A small run number per lane recovers arbitrary ties.
use super::{blocks, sorted, number, put, take};
use anyhow::{Context, Result, ensure};
use std::cmp::Reverse;

const MAX: usize = 48 << 20;
const CHUNKS: usize = 8;

fn section<'a>(src: &mut &'a [u8]) -> Result<&'a [u8]> {
    let len = number(src)?;
    take(src, len)
}

fn ids(data: &[u8]) -> impl Iterator<Item=usize> + '_ {
    data.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]]) as usize)
}

fn rank(out: &mut Vec<u8>, value: usize) {
    out.extend_from_slice(&(value as u16).to_le_bytes());
}

pub(super) fn pack(mut data: &[u8], lengths: &[usize]) -> Result<Vec<u8>> {
    ensure!((16384..=MAX).contains(&data.len()), "Unsupported lane window");
    let mut meta = Vec::new();
    let mut flags = Vec::new();
    let mut order = Vec::new();
    for &size in lengths {
        if size == 0 { continue; }
        let mut group = take(&mut data, size)?;
        let mut items = section(&mut group)?;
        let mut chunks = 0;
        while !items.is_empty() {
            chunks += 1;
            ensure!(chunks <= CHUNKS, "Excess lane chunks");
            let bits = section(&mut items)?;
            let n = bits.len();
            put(&mut meta, n as u64);
            let mut counts = vec![0; n.min(65536)];
            let mut keys = vec![0; counts.len()];
            let mut unique = Vec::new();
            for r in ids(take(&mut group, 2*n)?) {
                let count = counts.get_mut(r).context("Lane rank too large")?;
                if *count == 0 {
                    keys[r] = unique.len();
                    unique.push(r);
                }
                *count += 1;
                rank(&mut order, keys[r]);
            }
            let mut offsets = Vec::with_capacity(unique.len());
            let mut runs = Vec::with_capacity(unique.len());
            let mut offset = 0;
            let mut prev = None;
            let mut run = 0u64;
            for r in 0..unique.len() {
                let end = offset + counts[r];
                let lane = &bits[offset..end];
                ensure!(lane.first() == Some(&0), "Sparse or reused initial lane");
                let key = (Reverse(lane.iter().filter(|&&b| b == 0).count()), keys[r]);
                if prev.is_some_and(|old| old > key) { run += 1; }
                prev = Some(key);
                offsets.push(offset+1..end);
                runs.push(run);
                offset = end;
            }
            for r in unique {
                put(&mut meta, runs[r]);
                flags.extend_from_slice(&bits[offsets[r].clone()]);
            }
        }
        ensure!(group.is_empty(), "Excess lane ranks");
    }
    ensure!(data.is_empty() && !flags.is_empty(), "Missing lane flags");
    let mut out = Vec::new();
    for field in [&meta, &order] {
        put(&mut out, field.len() as u64);
        out.extend(blocks::pack(field, 12)?);
    }
    put(&mut out, flags.len() as u64);
    out.extend(sorted::encode(&flags)?);
    Ok(out)
}

pub(super) fn unpack(mut src: &[u8], size: usize, lengths: &[usize]) -> Result<Vec<u8>> {
    ensure!((16384..=MAX).contains(&size), "Unsupported lane window");
    let nm = number(&mut src)?;
    ensure!(nm <= size, "Excess lane metadata");
    let metadata = blocks::unpack(&mut src, nm, None)?;
    let no = number(&mut src)?;
    ensure!(no <= size && no % 2 == 0, "Invalid lane sequence size");
    let sequence = blocks::unpack(&mut src, no, None)?;
    let nf = number(&mut src)?;
    ensure!(nf > 0 && nf <= no / 2, "Invalid reuse bit count");
    let reuse = sorted::decode(src, nf)?;
    ensure!(reuse.iter().all(|&b| b <= 1), "Invalid reuse bit");
    let mut meta = metadata.as_slice();
    let mut order = sequence.as_slice();
    let mut bits = reuse.as_slice();
    let mut out = Vec::with_capacity(size);
    for &len in lengths {
        if len == 0 { continue; }
        let mut items = Vec::new();
        let mut ranks = Vec::new();
        let remaining = |a: usize, b: usize| a + b + (64 - (a as u64 | 1).leading_zeros()).div_ceil(7) as usize;
        for _ in 0..CHUNKS {
            if remaining(items.len(), ranks.len()) >= len { break; }
            let n = number(&mut meta)?;
            ensure!(n <= len/3, "Excess lane count");
            let chunk = take(&mut order, 2*n)?;
            let mut counts = Vec::new();
            for id in ids(chunk) {
                if id == counts.len() { counts.push(0usize); }
                *counts.get_mut(id).context("Forward lane ID")? += 1;
            }
            let mut rows = Vec::with_capacity(counts.len());
            for (id, count) in counts.into_iter().enumerate() {
                let run = number(&mut meta)?;
                ensure!(run < 65536, "Invalid lane run");
                let tail = take(&mut bits, count-1)?;
                rows.push(((run, Reverse(tail.iter().filter(|&&b| b == 0).count()), id), tail));
            }
            rows.sort_unstable_by_key(|&(key, _)| key);
            let mut lookup = vec![0usize; rows.len()];
            put(&mut items, n as u64);
            for (i, ((_, _, id), tail)) in rows.into_iter().enumerate() {
                lookup[id] = i;
                items.push(0);
                items.extend_from_slice(tail);
            }
            for id in ids(chunk) { rank(&mut ranks, lookup[id]); }
        }
        ensure!(remaining(items.len(), ranks.len()) == len && out.len()+len <= size,
            "Wrong lane group length");
        put(&mut out, items.len() as u64);
        out.extend(items);
        out.extend(ranks);
    }
    ensure!(meta.is_empty() && order.is_empty() && bits.is_empty() && out.len() == size,
        "Trailing or missing lane data");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restores_nonmonotonic_ranks_and_empty_chunks() -> Result<()> {
        let mut bits = vec![0];
        let mut order = Vec::new();
        put(&mut bits, 9000);
        for (id, n) in [(2, 3000), (0, 2000), (1, 4000)] {
            for _ in 0..n { rank(&mut order, id); }
        }
        for n in [2000, 4000, 3000] {
            bits.extend((0..n).map(|i| (i%2) as u8));
        }
        let mut data = Vec::new();
        put(&mut data, bits.len() as u64);
        data.extend(bits);
        data.extend(order);
        let sizes = [0, data.len(), 0];
        let packed = pack(&data, &sizes)?;
        assert_eq!(unpack(&packed, data.len(), &sizes)?, data);
        assert!(unpack(&packed[..packed.len()-1], data.len(), &sizes).is_err());
        assert!(unpack(&packed, data.len(), &[12, data.len()-12]).is_err());
        Ok(())
    }
}
