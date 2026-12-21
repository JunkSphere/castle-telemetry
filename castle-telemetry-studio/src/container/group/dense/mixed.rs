//! Mixed groups contain some chunks with packed attribute writes and some
//! without. Keep the latter intact, and expose the former to the same
//! predictors as a homogeneous group. The directory stays unrotated.
use super::{FIELDS, LIMIT, MEMBERS, number, put, take};
use anyhow::{Result, ensure};

fn field<'a>(src: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = number(src)?;
    take(src, n)
}

fn append(dst: &mut Vec<u8>, data: &[u8]) {
    put(dst, data.len() as u64);
    dst.extend_from_slice(data);
}

fn eligible(cols: &[Vec<u8>], count: usize) -> Result<()> {
    ensure!((2..=MEMBERS).contains(&count) && cols.len() == FIELDS
        && cols[0].first().is_some_and(|mode| mode & 5 == 1)
        && cols.iter().map(Vec::len).sum::<usize>() <= LIMIT, "Expected unrotated text");
    Ok(())
}

pub(super) fn split(cols: &mut [Vec<u8>], count: usize) -> Result<()> {
    eligible(cols, count)?;
    ensure!(cols[11..].iter().all(Vec::is_empty), "Already split text");
    let mut input = cols[10].as_slice();
    let mut parts = vec![Vec::new(); FIELDS];
    put(&mut parts[10], input.len() as u64);
    parts[10].push(0);
    let mut logged = 0;
    for _ in 0..count.div_ceil(8) {
        let tag = number(&mut input)?;
        ensure!(tag != 0, "Empty mixed chunk");
        let mut body = take(&mut input, tag >> 1)?;
        if tag & 1 == 0 || !body.starts_with(&[0, 0]) {
            put(&mut parts[10], tag as u64);
            parts[10].extend_from_slice(body);
            continue;
        }
        logged += 1;
        body = &body[2..];
        // Zero replaces a nonzero chunk tag in our private header.
        parts[10].push(0);
        put(&mut parts[10], number(&mut body)? as u64);
        for col in &mut parts[11..14] { append(col, field(&mut body)?); }
        let mut writes = field(&mut body)?;
        ensure!(number(&mut writes)? == 0, "Unpacked attribute clock");
        put(&mut parts[10], number(&mut writes)? as u64);
        for col in &mut parts[14..23] { append(col, field(&mut writes)?); }
        append(&mut parts[23], writes);
        for col in &mut parts[24..42] { append(col, field(&mut body)?); }
        append(&mut parts[42], body);
    }
    ensure!(input.is_empty() && logged > 0, "Missing logged chunks");
    ensure!(cols[..10].iter().chain(&parts[10..]).map(Vec::len).sum::<usize>() <= LIMIT,
        "Oversized mixed group");
    cols[10..].swap_with_slice(&mut parts[10..]);
    Ok(())
}

pub(super) fn join(cols: &mut [Vec<u8>], count: usize) -> Result<()> {
    eligible(cols, count)?;
    let mut input: Vec<_> = cols.iter().map(Vec::as_slice).collect();
    let expected = number(&mut input[10])?;
    ensure!(number(&mut input[10])? == 0
        && expected <= LIMIT - cols[..10].iter().map(Vec::len).sum::<usize>(),
        "Invalid mixed text size");
    let mut result = Vec::new();
    let mut logged = 0;
    for _ in 0..count.div_ceil(8) {
        let tag = number(&mut input[10])?;
        if tag != 0 {
            let bytes = take(&mut input[10], tag >> 1)?;
            put(&mut result, tag as u64);
            result.extend_from_slice(bytes);
        } else {
            logged += 1;
            let mut body = vec![0, 0];
            put(&mut body, number(&mut input[10])? as u64);
            for col in &mut input[11..14] { append(&mut body, field(col)?); }
            let mut writes = vec![0];
            put(&mut writes, number(&mut input[10])? as u64);
            for col in &mut input[14..23] { append(&mut writes, field(col)?); }
            writes.extend_from_slice(field(&mut input[23])?);
            append(&mut body, &writes);
            for col in &mut input[24..42] { append(&mut body, field(col)?); }
            body.extend_from_slice(field(&mut input[42])?);
            put(&mut result, (body.len() as u64) * 2 + 1);
            result.extend_from_slice(&body);
        }
        ensure!(result.len() <= expected, "Oversized mixed chunk");
    }
    ensure!(logged > 0 && result.len() == expected && input[10..].iter().all(|v| v.is_empty()),
        "Incomplete or trailing mixed text");
    cols[10] = result;
    for col in &mut cols[11..] { col.clear(); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserve_chunk_order_and_check_all_extents() -> Result<()> {
        let mut cols = vec![Vec::new(); FIELDS];
        cols[0].push(1);
        let mut logged = vec![0, 0, 100, 0, 0, 0, 11, 0, 50];
        logged.extend([0; 27]);
        for i in 0..4 {
            if i % 2 == 0 {
                cols[10].extend([4, i, 9]);
            } else {
                put(&mut cols[10], logged.len() as u64 * 2 + 1);
                cols[10].extend_from_slice(&logged);
            }
        }
        let original = cols.clone();
        split(&mut cols, 32)?;
        assert!(!cols[11].is_empty());
        let mut bad = cols.clone();
        bad[42].pop();
        assert!(join(&mut bad, 32).is_err());
        join(&mut cols, 32)?;
        assert_eq!(cols, original);
        cols[10].pop();
        let shortened = cols.clone();
        assert!(split(&mut cols, 32).is_err());
        assert_eq!(cols, shortened);
        Ok(())
    }
}
