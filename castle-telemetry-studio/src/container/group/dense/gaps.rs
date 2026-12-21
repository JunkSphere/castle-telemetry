//! Gaps between successive lane commands refer to literal rows in the
//! original writes payload. Store whole-row counts where possible, with
//! byte lengths for all other gaps. Group by rank to expose runs of zeroes.
//! The existing write decoder supplies exact boundaries, including binary
//! bytes inside headers. Never scan for a line beyond the current chunk.
use crate::container::{COMPRESSED_BLOCK, delta::{get, put}, group::{LIMIT, take}, writes};
use anyhow::{Context, Result, ensure};

const MAX_COMMANDS: usize = 1 << 18;
const MAX_LANES: usize = 1 << 16;
const LITERAL: u32 = 1 << 31;

fn column<'a>(src: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = usize::try_from(get(src)?)?;
    take(src, n)
}

fn append(dst: &mut Vec<u8>, data: &[u8]) {
    put(dst, data.len() as u64);
    dst.extend_from_slice(data);
}

// Stable counting sort. The mapping goes from chronological command index
// to position in the grouped stream, ignoring the low row-reuse flag.
fn positions(mut commands: &[u8]) -> Result<Vec<usize>> {
    let mut counts = vec![0usize; commands.len().min(MAX_LANES)];
    let mut order = Vec::with_capacity(commands.len().min(MAX_COMMANDS));
    while !commands.is_empty() {
        ensure!(order.len() < MAX_COMMANDS, "Too many lane gaps");
        let rank = usize::try_from(get(&mut commands)? >> 1)?;
        *counts.get_mut(rank).context("Invalid gap rank")? += 1;
        order.push(rank);
    }
    let mut next = 0;
    for size in &mut counts {
        let n = *size;
        *size = next;
        next += n;
    }
    for rank in &mut order {
        let cursor = &mut counts[*rank];
        *rank = *cursor;
        *cursor += 1;
    }
    Ok(order)
}

fn compact(mut gaps: &[u8], order: &[usize], mut text: &[u8]) -> Result<Vec<u8>> {
    let mut tokens = vec![0u32; order.len()];
    for &index in order {
        let n = usize::try_from(get(&mut gaps)?)?;
        if n == 0 { continue; }
        let bytes = take(&mut text, n)?;
        tokens[index] = if bytes.last() == Some(&b'\n') {
            memchr::memchr_iter(b'\n', bytes).count() as u32 + 1
        } else {
            LITERAL | n as u32
        };
    }
    ensure!(gaps.is_empty(), "Extra lane gaps");
    let mut out = Vec::new();
    let mut zeros = 0;
    for token in tokens {
        if token == 0 {
            zeros += 1;
            continue;
        }
        if zeros != 0 {
            out.push(0);
            put(&mut out, zeros);
            zeros = 0;
        }
        if token & LITERAL != 0 {
            out.push(1);
            put(&mut out, u64::from(token ^ LITERAL));
        } else {
            put(&mut out, u64::from(token));
        }
    }
    if zeros != 0 {
        out.push(0);
        put(&mut out, zeros);
    }
    Ok(out)
}

fn tokens(mut data: &[u8], count: usize, limit: usize) -> Result<Vec<u32>> {
    let mut tokens = vec![0u32; count];
    let mut i = 0;
    while i < tokens.len() {
        match get(&mut data)? {
            0 => {
                let run = usize::try_from(get(&mut data)?)?;
                ensure!((1..=tokens.len() - i).contains(&run), "Invalid gap run");
                i += run;
                continue;
            }
            1 => {
                let n = usize::try_from(get(&mut data)?)?;
                ensure!((1..=limit).contains(&n), "Invalid literal gap");
                tokens[i] = LITERAL | n as u32;
            }
            n => {
                ensure!(n <= limit as u64 + 1, "Invalid gap line count");
                tokens[i] = n as u32;
            }
        }
        i += 1;
    }
    ensure!(data.is_empty(), "Trailing gap data");
    Ok(tokens)
}

// Estimate skipped event counts directly from the compact gap tokens.
// Timing prediction cannot inspect the gap text until headers are restored.
pub(super) fn row_counts(data: &[u8], commands: &[u8]) -> Result<Vec<u32>> {
    let order = positions(commands)?;
    let tokens = tokens(data, order.len(), COMPRESSED_BLOCK)?;
    Ok(order.into_iter().map(|i| {
        let token = tokens[i];
        if token & LITERAL == 0 { token.saturating_sub(1) } else { 0 }
    }).collect())
}

fn expand(data: &[u8], order: &[usize], mut text: &[u8]) -> Result<Vec<u8>> {
    let tokens = tokens(data, order.len(), text.len())?;
    let mut out = Vec::with_capacity(order.len());
    for &index in order {
        let token = tokens[index];
        let n = if token == 0 { 0 } else if token & LITERAL != 0 {
            (token ^ LITERAL) as usize
        } else {
            memchr::memchr_iter(b'\n', text).nth(token as usize - 2)
                .context("Missing gap boundary")? + 1
        };
        take(&mut text, n)?;
        put(&mut out, n as u64);
    }
    Ok(out)
}

// Columns 14..22 carry the writes fields, followed by the literal remainder
// in 23. Rebuild one original writes payload at a time, as in unrotate().
fn literals(parts: &mut [&[u8]; 10], size: usize) -> Result<Vec<u8>> {
    ensure!((1..=COMPRESSED_BLOCK).contains(&size), "Oversized gap text");
    let mut data = vec![0];
    put(&mut data, size as u64);
    for (i, src) in parts.iter_mut().enumerate() {
        let bytes = column(src)?;
        ensure!(data.len() + bytes.len() < size, "Oversized gap payload");
        if i == 9 { data.extend_from_slice(bytes); } else { append(&mut data, bytes); }
    }
    writes::decode(&data, size)
}

fn transform(cols: &[Vec<u8>], expected: Option<usize>) -> Result<Vec<u8>> {
    ensure!(cols.len() == 43, "Invalid gap layout");
    let mut space = LIMIT;
    for col in cols {
        space = space.checked_sub(col.len()).context("Oversized gap group")?;
    }
    space += cols[11].len();
    let limit = expected.unwrap_or(space);
    ensure!(limit <= space, "Oversized gap output");
    let (mut head, mut gaps, mut ranks) = (cols[10].as_slice(), cols[11].as_slice(), cols[12].as_slice());
    let mut parts: [&[u8]; 10] = std::array::from_fn(|i| cols[14 + i].as_slice());
    let size = usize::try_from(get(&mut head)?)?;
    ensure!((1..=LIMIT).contains(&size) && take(&mut head, 1)? == [1], "Expected Log text");
    let mut count = 0;
    let mut out = Vec::new();
    while !head.is_empty() {
        count += 1;
        ensure!(count <= 8, "Too many gap chunks");
        let total = usize::try_from(get(&mut head)?)?;
        let raw = usize::try_from(get(&mut head)?)?;
        ensure!(raw <= total && total <= 8 * (COMPRESSED_BLOCK + 4), "Invalid gap lengths");
        let input = column(&mut gaps)?;
        let order = positions(column(&mut ranks)?)?;
        let text = literals(&mut parts, raw)?;
        let data = if expected.is_some() {
            expand(input, &order, &text)?
        } else {
            compact(input, &order, &text)?
        };
        append(&mut out, &data);
        ensure!(out.len() <= limit, "Oversized gap column");
    }
    ensure!(count > 0 && gaps.is_empty() && ranks.is_empty() && parts.iter().all(|b| b.is_empty()),
        "Mismatched gap chunks");
    ensure!(expected.is_none_or(|n| n == out.len()), "Wrong gap column length");
    Ok(out)
}

pub(super) fn encode(cols: &[Vec<u8>]) -> Result<Vec<u8>> {
    transform(cols, None)
}

pub(super) fn decode(cols: &[Vec<u8>], original: usize) -> Result<Vec<u8>> {
    transform(cols, Some(original))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_lines_partial_bytes_and_zero_runs() -> Result<()> {
        let text = b"one\ntwo\nabc\ntail";
        let order = positions(&[4, 0, 2, 1, 5, 3])?;
        let raw = [8, 0, 2, 0, 2, 0];
        let encoded = compact(&raw, &order, text)?;
        assert_eq!(encoded, [0, 2, 1, 2, 0, 1, 3, 2]);
        assert_eq!(expand(&encoded, &order, text)?, raw);
        assert_eq!(row_counts(&encoded, &[4, 0, 2, 1, 5, 3])?, [2, 0, 0, 0, 1, 0]);
        assert!(row_counts(&[0, 3], &[0, 1]).is_err());
        assert!(expand(&[0, 0], &order, text).is_err());
        assert!(expand(&[0, 7], &order, text).is_err());
        assert!(expand(&[5, 0, 5], &order, text).is_err());
        assert!(expand(&[1, 17, 0, 5], &order, text).is_err());
        assert!(expand(&[0, 6, 0], &order, text).is_err());
        assert!(compact(&[19], &order, text).is_err());
        assert!(positions(&[2]).is_err());
        Ok(())
    }

    #[test]
    fn restores_transposed_writes_with_chunk_boundaries() -> Result<()> {
        use std::io::Write;
        let mut rest = b"header\n".to_vec();
        for i in 0..1000u64 {
            let order = i % 16 + 1;
            let qpc = if i == 50 { u64::MAX } else { 6 * i };
            let name = ["xp", "hp", "timer", "hp"][i as usize % 4];
            writeln!(rest, "[{order},{qpc},12,\"{name}\",[16,{i}],[16,0]],")?;
        }
        let packed = writes::repack(&writes::encode(&rest).unwrap())?.unwrap();
        let mut cols = vec![Vec::new(); 43];
        put(&mut cols[10], rest.len() as u64 * 2);
        cols[10].push(1);
        for _ in 0..2 {
            put(&mut cols[10], rest.len() as u64 + 100);
            put(&mut cols[10], rest.len() as u64);
            let mut gaps = vec![0, 7, 0];
            put(&mut gaps, (rest.len() - 7) as u64);
            append(&mut cols[11], &gaps);
            append(&mut cols[12], &[0, 2, 1, 3]);
            let mut payload = packed.as_slice();
            assert_eq!(get(&mut payload)?, 0);
            assert_eq!(get(&mut payload)?, rest.len() as u64);
            for col in &mut cols[14..23] { append(col, column(&mut payload)?); }
            append(&mut cols[23], payload);
        }
        let original = cols[11].clone();
        cols[11] = encode(&cols)?;
        assert_eq!(decode(&cols, original.len())?, original);
        assert!(decode(&cols, original.len() - 1).is_err());
        cols[22].truncate(1);
        assert!(decode(&cols, original.len()).is_err());
        Ok(())
    }
}
