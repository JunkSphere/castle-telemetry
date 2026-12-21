//! Place equivalent streams from adjacent text groups together before XZ.
//! The inverse needs only the byte lengths. All row templates and IDs are
//! reconstructed in their original order before the group filters run.
use super::{GROUPS, WINDOW, get, literals::ATTR_PREFIX, number, put, take};
use anyhow::{Context, Result, ensure};

const PARTS: usize = 14;
pub(super) const OVERHEAD: usize = 1 + GROUPS * PARTS * 5;

fn field<'a>(src: &mut &'a [u8]) -> Result<&'a [u8]> {
    let len = number(src)?;
    take(src, len)
}

fn split<'a>(src: &mut &'a [u8], index: usize) -> Result<[&'a [u8]; PARTS]> {
    let mut parts = [&[][..]; PARTS];
    let mut start = *src;
    if index == 23 {
        // Size before restoring write separators and the ten member fields.
        number(src)?;
        parts[0] = &start[..start.len() - src.len()];
        for part in &mut parts[1..11] {
            start = *src;
            field(src)?;
            *part = &start[..start.len() - src.len()];
        }
        start = *src;
        number(src)?;
        field(src)?;
        ensure!(field(src)?.is_empty(), "Unexpected shared literal dictionary");
    } else {
        // Item sizes, dictionary hits/misses, weapon ticks, objects, counts.
        for part in &mut parts[..6] {
            start = *src;
            field(src)?;
            *part = &start[..start.len() - src.len()];
        }
        start = *src;
        if get(&mut &start[..])? == ATTR_PREFIX {
            get(src)?;
            field(src)?;
            parts[6] = &start[..start.len() - src.len()];
            start = *src;
        }
    }
    let count = number(src)?;
    ensure!(count <= 65536 && count <= src.len() / 2, "Invalid template count");
    let mut remaining = 65536;
    for _ in 0..count {
        let n = number(src)?;
        ensure!(n <= remaining && n <= 3000, "Too many template fields");
        remaining -= n;
        for _ in 0..=n { field(src)?; }
        for _ in 0..n {
            take(src, 1)?;
            field(src)?;
        }
    }
    parts[11] = &start[..start.len() - src.len()];
    start = *src;
    let mut tags = field(src)?;
    parts[12] = &start[..start.len() - src.len()];
    let mut lines = 0usize;
    while !tags.is_empty() {
        let tag = number(&mut tags)?;
        ensure!(tag <= count, "Invalid template ID");
        lines += usize::from(tag == 0);
    }
    if lines != 0 {
        let end = memchr::memchr_iter(b'\n', src).nth(lines - 1).context("Missing text literal")?;
        parts[13] = take(src, end + 1)?;
    }
    Ok(parts)
}

pub(super) fn encode(mut data: &[u8], index: usize) -> Result<Vec<u8>> {
    ensure!(matches!(index, 23 | 42) && data.len() <= WINDOW, "Invalid text block");
    let len = data.len();
    let mut rows = Vec::new();
    while !data.is_empty() {
        ensure!(rows.len() < GROUPS, "Too many text groups");
        rows.push(split(&mut data, index)?);
    }
    ensure!(rows.len() >= 2, "No adjacent text groups");
    let mut out = Vec::with_capacity(len + OVERHEAD);
    put(&mut out, rows.len() as u64);
    for row in &rows {
        for part in row { put(&mut out, part.len() as u64); }
    }
    for i in 0..PARTS {
        for row in &rows { out.extend_from_slice(row[i]); }
    }
    ensure!(out.len() <= len + OVERHEAD, "Oversized text header");
    Ok(out)
}

pub(super) fn decode(mut data: &[u8], index: usize, expected: usize) -> Result<Vec<u8>> {
    ensure!(matches!(index, 23 | 42) && expected <= WINDOW
        && data.len() <= expected + OVERHEAD, "Invalid text block size");
    let count = number(&mut data)?;
    ensure!((2..=GROUPS).contains(&count), "Invalid text group count");
    let mut ranges = Vec::with_capacity(count * PARTS);
    let mut pos = 0;
    for _ in 0..count * PARTS {
        let len = number(&mut data)?;
        ensure!(len <= expected - pos, "Text column exceeds block");
        ranges.push(pos..pos + len);
        pos += len;
    }
    ensure!(pos == expected && data.len() == expected, "Wrong text block length");
    let mut out = vec![0; expected];
    for i in 0..PARTS {
        for row in ranges.chunks_exact(PARTS) {
            out[row[i].clone()].copy_from_slice(take(&mut data, row[i].len())?);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transpose_literal_and_dictionary_streams() -> Result<()> {
        for index in [23, 42] {
            let mut raw = Vec::new();
            for n in 1..=4u8 {
                if index == 23 {
                    raw.push(21);
                    raw.extend([0; 10]);
                    raw.extend([15, 1, 8, 0]);
                } else {
                    raw.extend([1, 8, 1, 0, 0, 0, 0, 0]);
                    if n % 2 == 0 {
                        put(&mut raw, ATTR_PREFIX);
                        raw.extend([1, n]);
                    }
                }
                // One constant template, then one literal and one match.
                raw.extend([1, 0, 1, b'Z', 2, 0, 1, n, b'\n']);
            }
            let packed = encode(&raw, index)?;
            assert_eq!(decode(&packed, index, raw.len())?, raw);
            assert!(decode(&packed, index, raw.len() - 1).is_err());
            assert!(decode(&packed[1..], index, raw.len()).is_err());
            assert!(encode(&raw[..raw.len() - 1], index).is_err());
        }
        assert!(decode(&[255; 20], 23, 10).is_err());
        Ok(())
    }
}
