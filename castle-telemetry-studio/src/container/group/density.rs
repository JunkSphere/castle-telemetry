//! Optional storage transforms for a verified codec 6 group. Each item
//! still has its own prediction history. Only the byte order seen by
//! Zstandard changes when we collect the same column across items.
use super::{COLUMNS, LIMIT, MEMBERS, take};
use crate::container::{COMPRESSED_BLOCK, delta::{get, put}, entity, writes};
use anyhow::{Result, ensure};

const CHUNK: usize = 8;
const PLAIN: usize = 21;
const LOGGED: usize = 32;

fn column<'a>(src: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = usize::try_from(get(src)?)?;
    take(src, n)
}
fn append(out: &mut Vec<u8>, part: &[u8]) {
    put(out, part.len() as u64);
    out.extend_from_slice(part);
}

pub(super) fn layout(dir: &[u8], count: usize) -> Result<(Vec<(u8, usize)>, Vec<usize>, usize)> {
    ensure!((2..=MEMBERS).contains(&count) && dir.len() > count, "Invalid group size");
    let mut sizes = &dir[1 + count..];
    let mut rows = Vec::with_capacity(count);
    let mut refs = Vec::with_capacity(count);
    let mut text_limit = 0;
    for &flag in &dir[1..=count] {
        let mut total = 0;
        for j in 0..COLUMNS {
            let mut len = usize::try_from(get(&mut sizes)?)?;
            if j == COLUMNS - 1 { len >>= 1; }
            ensure!(len <= COMPRESSED_BLOCK - total, "Invalid member size");
            total += len;
            if j == 0 { rows.push((flag, len)); }
            if j == 6 { refs.push(len); }
            if j == COLUMNS - 1 { text_limit += len; }
        }
    }
    ensure!(text_limit <= LIMIT && sizes.is_empty(), "Wrong group directory");
    Ok((rows, refs, text_limit))
}

// Range coding is optional per writes item. Preserve an old item verbatim
// when no new encoding is available or the new item is larger.
fn reorder_writes(body: &[u8], out: &mut Vec<u8>) -> Result<bool> {
    let Some(mut item) = body.strip_prefix(&[0, 0]) else { return Ok(false) };
    let size = usize::try_from(get(&mut item)?)?;
    for _ in 0..3 { column(&mut item)?; }
    let prefix = body.len() - item.len();
    let rest = column(&mut item)?;
    if rest.first() == Some(&0) { return Ok(false); }
    let Some(new) = writes::repack(rest)? else { return Ok(false) };
    if new.len() >= rest.len() { return Ok(false); }
    ensure!(writes::decode(rest, size)? == writes::decode(&new, size)?,
        "Attribute writes did not round-trip");
    let len = prefix + ((usize::BITS - new.len().leading_zeros()).max(1).div_ceil(7) as usize) + new.len() + item.len();
    put(out, len as u64 * 2 + 1);
    out.extend_from_slice(&body[..prefix]);
    append(out, &new);
    out.extend_from_slice(item);
    Ok(true)
}

fn rotate(bytes: &[u8], chunks: usize) -> Option<Vec<u8>> {
    let mut input = bytes;
    let logged = {
        let mut first = input;
        get(&mut first).ok()?;
        first.starts_with(&[0, 0])
    };
    let count = if logged { LOGGED } else { PLAIN };
    let mut rows = Vec::new();
    let mut out = Vec::with_capacity(bytes.len());
    put(&mut out, bytes.len() as u64);
    out.push(u8::from(logged));
    for _ in 0..chunks {
        let tag = usize::try_from(get(&mut input).ok()?).ok()?;
        if tag & 1 == 0 { return None; }
        let mut body = take(&mut input, tag >> 1).ok()?;
        let mut row = Vec::with_capacity(count);
        if get(&mut body).ok()? != 0 { return None; }
        if logged && get(&mut body).ok()? != 0 { return None; }
        let size = get(&mut body).ok()?;
        if size == 0 { return None; }
        put(&mut out, size);
        for _ in 0..3 { row.push(column(&mut body).ok()?); }
        if logged {
            let mut rest = column(&mut body).ok()?;
            if get(&mut rest).ok()? != 0 { return None; }
            put(&mut out, get(&mut rest).ok()?);
            for _ in 0..9 { row.push(column(&mut rest).ok()?); }
            row.push(rest);
        } else {
            row.push(column(&mut body).ok()?);
        }
        while row.len() < count - 1 { row.push(column(&mut body).ok()?); }
        row.push(body);
        rows.push(row);
    }
    if !input.is_empty() { return None; }
    for i in 0..count {
        for row in &rows { append(&mut out, row[i]); }
    }
    Some(out)
}

pub(super) fn unrotate(mut input: &[u8], members: usize, limit: usize) -> Result<Vec<u8>> {
    let size = usize::try_from(get(&mut input)?)?;
    ensure!((2..=MEMBERS).contains(&members) && size > 0 && size <= limit.min(LIMIT),
        "Oversized transposed text");
    let variant = take(&mut input, 1)?[0];
    ensure!(variant <= 1, "Invalid transposed text mode");
    let logged = variant == 1;
    let cols = if logged { LOGGED } else { PLAIN };
    let mut rows = Vec::with_capacity(members.div_ceil(CHUNK));
    for _ in 0..members.div_ceil(CHUNK) {
        let len = get(&mut input)?;
        ensure!(len > 0 && len <= (CHUNK * (COMPRESSED_BLOCK + 4)) as u64, "Invalid text length");
        let rest = if logged { get(&mut input)? } else { 0 };
        ensure!(!logged || (rest > 0 && rest <= len), "Invalid writes length");
        rows.push((len, rest, Vec::with_capacity(cols)));
    }
    for _ in 0..cols {
        for (_, _, row) in &mut rows { row.push(column(&mut input)?); }
    }
    ensure!(input.is_empty(), "Trailing transposed columns");
    let mut out = Vec::with_capacity(size);
    for (len, rest, row) in rows {
        let mut item = vec![0; 1 + usize::from(logged)];
        put(&mut item, len);
        for part in &row[..3] { append(&mut item, part); }
        if logged {
            let mut writes = vec![0];
            put(&mut writes, rest);
            for part in &row[3..12] { append(&mut writes, part); }
            writes.extend_from_slice(row[12]);
            append(&mut item, &writes);
        }
        for part in &row[if logged { 13 } else { 3 }..cols - 1] { append(&mut item, part); }
        item.extend_from_slice(row[cols - 1]);
        ensure!(item.len() <= size - out.len(), "Invalid text item length");
        put(&mut out, item.len() as u64 * 2 + 1);
        out.extend_from_slice(&item);
        ensure!(out.len() <= size, "Invalid transposed output");
    }
    ensure!(out.len() == size, "Short transposed output");
    Ok(out)
}

fn append_item(out: &mut Vec<u8>, body: &[u8], encoded: bool) -> Result<bool> {
    if encoded && reorder_writes(body, out)? { return Ok(true); }
    put(out, body.len() as u64 * 2 + u64::from(encoded));
    out.extend_from_slice(body);
    Ok(false)
}

fn transpose(bytes: &[u8], count: usize, limit: usize) -> Result<Option<Vec<u8>>> {
    let rotated = rotate(bytes, count.div_ceil(CHUNK)).filter(|data| data.len() <= limit);
    if let Some(data) = &rotated {
        ensure!(unrotate(data, count, limit)? == bytes, "Text order did not round-trip");
    }
    Ok(rotated)
}

pub(super) fn text(bytes: &[u8], count: usize, limit: usize) -> Result<Option<(Vec<u8>,u8)>> {
    let chunks = count.div_ceil(CHUNK);
    let mut input = bytes;
    let mut new = Vec::new();
    let mut changed = false;
    for _ in 0..chunks {
        let tag = usize::try_from(get(&mut input)?)?;
        let body = take(&mut input, tag >> 1)?;
        changed |= append_item(&mut new, body, tag & 1 != 0)?;
    }
    ensure!(input.is_empty(), "Extra high compression text chunks");
    if let Some(rotated) = transpose(&new, count, limit)? {
        return Ok(Some((rotated, 4)));
    }
    Ok(changed.then_some((new, 0)))
}

// The fourth column holds lines outside the lanes, including the literal
// tail of packed writes. Already regrouped rows occur only in lane codes.
fn literals(mut body: &[u8]) -> Result<&[u8]> {
    // The plain size may be preceded by one or two mode zeroes.
    if get(&mut body)? == 0 && get(&mut body)? == 0 { get(&mut body)?; }
    for _ in 0..3 { column(&mut body)?; }
    column(&mut body)
}

// Older exports can leave key-sorted entity rows in the literal bytes.
// Retry their lane assignments one chunk at a time, keeping all member
// boundaries and the existing writes format. The caller compares Zstd sizes.
pub(super) fn regroup(
    input: &[u8], count: usize, limit: usize, rotated: bool,
) -> Result<Option<Vec<u8>>> {
    ensure!((2..=MEMBERS).contains(&count) && input.len() <= limit && limit <= LIMIT,
        "Invalid text group bounds");
    let marker = memchr::memmem::Finder::new(br#"{"allocation_cookie":"#);
    if marker.find(input).is_none() { return Ok(None); }
    let original = rotated.then(|| unrotate(input, count, limit)).transpose()?;
    let mut src = original.as_deref().unwrap_or(input);
    let mut new = Vec::with_capacity(src.len());
    let mut changed = false;
    for first in (0..count).step_by(CHUNK) {
        let tag = usize::try_from(get(&mut src)?)?;
        if tag & 1 == 0 { return Ok(None); } // Plain items cannot be transposed.
        let old = take(&mut src, tag >> 1)?;
        if marker.find(literals(old)?).is_some() {
            let members = CHUNK.min(count - first);
            let bound = limit.min(members * COMPRESSED_BLOCK) + 4 * members;
            let decoded = entity::decode(old, bound)?;
            if let Some(candidate) = entity::regroup(&decoded)
                && candidate != old
                && candidate.starts_with(&[0, 0]) == old.starts_with(&[0, 0])
            {
                let start = new.len();
                append_item(&mut new, &candidate, true)?;
                let mut check = &new[start..];
                let tag = get(&mut check)?;
                ensure!(tag == check.len() as u64 * 2 + 1 && entity::decode(check, bound)? == decoded,
                    "Regrouped entity data did not round-trip");
                changed |= check != old;
                continue;
            }
        }
        append_item(&mut new, old, true)?;
    }
    ensure!(src.is_empty(), "Extra original entity chunks");
    drop(original);
    if !changed || new.len() > limit { return Ok(None); }
    transpose(&new, count, limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regroup_preserves_members_and_writes_before_and_after_rotation() -> Result<()> {
        for logged in [false, true] {
            let mut raw = b"{\"event\":\"entity\",\"call_id\":1,\"uid\":8,\"frame\":2}\n".repeat(32);
            raw.extend(b"{\"allocation_cookie\":9,\"event\":\"entity\",\"frame\":4,\"uid\":7}\n".repeat(32));
            if logged {
                raw.extend(b"{\"event\":\"attribute_writes\",\"changes\":[[1,900,8,\"hp\",[4,9],[4,8]]]}\n".repeat(128));
            }
            let fields = crate::container::fields::encode(&raw).unwrap();
            let limit = fields.len() * 2;
            let mut members = Vec::new();
            append(&mut members, &fields);
            append(&mut members, &fields);
            let old = entity::encode(&members).unwrap();
            assert_eq!(old.starts_with(&[0, 0]), logged);
            let mut input = Vec::new();
            put(&mut input, old.len() as u64 * 2 + 1);
            input.extend_from_slice(&old);
            let (rotated, mode) = text(&input, 2, limit)?.unwrap();
            assert_eq!(mode, 4);
            let result = regroup(&input, 2, limit, false)?.unwrap();
            assert_eq!(regroup(&rotated, 2, limit, true)?.unwrap(), result);
            assert!(regroup(&result, 2, limit, true)?.is_none());
            let unpacked = unrotate(&result, 2, limit)?;
            let mut chunk = unpacked.as_slice();
            let tag = get(&mut chunk)?;
            assert_eq!(tag, chunk.len() as u64 * 2 + 1);
            assert_eq!(entity::decode(chunk, members.len())?, members);
        }
        Ok(())
    }

    #[test]
    fn transposed_items_keep_all_boundaries() -> Result<()> {
        for logged in [false, true] {
            let mut original = Vec::new();
            for i in 1..=3 {
                let mut body = vec![0; 1 + usize::from(logged)];
                put(&mut body, 1400 + i);
                for n in 0..3 { append(&mut body, &vec![n; i as usize]); }
                if logged {
                    let mut rest = vec![0];
                    put(&mut rest, 900);
                    for n in 0..9 { append(&mut rest, &[n, i as u8]); }
                    rest.extend_from_slice(b"tail");
                    append(&mut body, &rest);
                } else {
                    append(&mut body, b"stored");
                }
                for j in 0..if logged { 18 } else { 16 } { append(&mut body, &[j]); }
                body.extend_from_slice(&[i as u8; 130]);
                put(&mut original, body.len() as u64 * 2 + 1);
                original.extend_from_slice(&body);
            }
            let mut data = rotate(&original, 3).unwrap();
            assert_eq!(unrotate(&data, 17, original.len())?, original);
            assert!(unrotate(&data, 17, original.len() - 1).is_err());
            assert!(unrotate(&data[..data.len() - 1], 17, original.len()).is_err());
            data.push(0);
            assert!(unrotate(&data, 17, original.len()).is_err());
        }
        Ok(())
    }
}
