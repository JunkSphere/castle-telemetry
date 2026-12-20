//! Group recurring lines across at most eight length-prefixed fields
//! blocks. The grouping keys are encoder hints only. Reconstruction
//! uses the exact original gaps, line order, and verbatim non-entity bytes.
use super::{COMPRESSED_BLOCK, delta::{get, put}};
use anyhow::{Context, Result, ensure};
use std::{collections::HashMap, io::Write};

const LIMIT: usize = 8 * (COMPRESSED_BLOCK + 4);
const MAX_LANES: usize = 65536;
const TAGS: [u8; 11] = [6, 7, 8, 11, 12, 25, 26, 27, 28, 29, 30];
const KEYS: [&[u8]; 11] = [
    b",\"frame\":", b",\"inner_frame\":", b",\"body_frame\":", b",\"child_frame\":",
    b",\"display_depth\":", b",\"slot\":", b",\"uid\":", b",\"allocation_cookie\":",
    b",\"body_offset_x\":", b",\"body_offset_y\":", &[21],
];

fn take<'a>(src: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (part, tail) = src.split_at_checked(n).context("Short entity data")?;
    *src = tail;
    Ok(part)
}

fn column<'a>(src: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = usize::try_from(get(src)?)?;
    take(src, n)
}

fn append(dst: &mut Vec<u8>, bytes: &[u8]) {
    put(dst, bytes.len() as u64);
    dst.extend_from_slice(bytes);
}

// Scene lengths and attribute pairs may contain newlines and tag bytes.
fn skip(b: u8, src: &mut &[u8]) -> Result<()> {
    if matches!(b, 4 | 5 | 23 | 24) { get(src)?; }
    if matches!(b, 23 | 24) { get(src)?; }
    Ok(())
}

fn line_size(mut src: &[u8]) -> Result<Option<usize>> {
    let len = src.len();
    while let Some((&b, tail)) = src.split_first() {
        src = tail;
        if b == b'\n' { return Ok(Some(len - src.len())); }
        skip(b, &mut src)?;
    }
    Ok(None)
}

fn digits(src: &[u8]) -> Option<(u32, usize)> {
    let n = src.iter().take(11).take_while(|b| b.is_ascii_digit()).count();
    if n == 0 || n > 10 { return None; }
    Some((std::str::from_utf8(&src[..n]).ok()?.parse().ok()?, n))
}

// Preserve sign and decimal places independently, even for -0.000.
// Larger, noncanonical and exponential values simply remain in the text.
fn number(src: &[u8], id: usize, dst: &mut Vec<u8>) -> Option<usize> {
    let signed = id >= 8 && src.first() == Some(&b'-');
    let value = &src[usize::from(signed)..];
    let (mut magnitude, mut n) = digits(value)?;
    if n > 1 && value[0] == b'0' { return None; }
    let mut scale = 0;
    if id >= 8 && value.get(n) == Some(&b'.') {
        let (fraction, width) = digits(&value[n + 1..])?;
        if width > 9 { return None; }
        scale = width as u8;
        magnitude = magnitude.checked_mul(10u32.pow(width as u32))?.checked_add(fraction)?;
        n += width + 1;
    }
    if !matches!(value.get(n).copied(), Some(b',' | b'}' | 1..=5 | 14..=20)) {
        return None;
    }
    if id < 8 {
        put(dst, magnitude.into());
    } else {
        dst.push(scale | if signed { 128 } else { 0 });
        dst.extend_from_slice(&magnitude.to_le_bytes());
    }
    Some(n + usize::from(signed))
}

#[derive(Default)]
struct Values {
    columns: [Vec<u8>; TAGS.len()],
    codes: Vec<u8>,
}

impl Values {
    fn add(&mut self, row: &[u8]) -> Option<()> {
        let mut src = row;
        let mut start = 0;
        while let Some((&b, tail)) = src.split_first() {
            let at = row.len() - src.len();
            let field = src;
            src = tail;
            match b {
                4 | 5 | 23 | 24 => { skip(b, &mut src).ok()?; continue; }
                6..=8 | 11 | 12 | 25..=30 => return None,
                b',' | 21 => {}
                _ => continue,
            }
            let Some(id) = KEYS.iter().position(|key| field.starts_with(key)) else { continue };
            let data = &field[KEYS[id].len()..];
            let Some(width) = number(data, id, &mut self.columns[id]) else { continue };
            self.codes.extend_from_slice(&row[start..at]);
            self.codes.push(TAGS[id]);
            src = &data[width..];
            start = row.len() - src.len();
        }
        self.codes.extend_from_slice(&row[start..]);
        Some(())
    }
}

// Adjacent updates to one actor, drawing page, or function tend to have
// identical fields. Grouping unrelated lines merely costs extra bytes.
fn lane_key(row: &[u8]) -> Option<(u8, u32)> {
    let event = row.strip_prefix(b"{\"event\":\"")?;
    let (kind, key): (u8, &[u8]) = match event.split(|&b| b == b'"').next()? {
        b"entity" => (0, KEYS[6]),
        b"visual_tree" => (1, KEYS[6]),
        b"display_tree" => (2, b",\"first\":"),
        b"screen_tree" => (3, b",\"first\":"),
        b"camera_state" => return Some((4, 0)),
        b"call_enter" => (5, b",\"name_id\":"),
        _ => return None,
    };
    let pos = memchr::memmem::rfind(row, key)?;
    let (number, _) = digits(&row[pos + key.len()..])?;
    Some((kind, number))
}

pub(super) fn encode(text: &[u8]) -> Option<Vec<u8>> {
    if text.is_empty() || text.len() > LIMIT { return None; }
    let mut ids = HashMap::new();
    let mut lanes: Vec<Vec<&[u8]>> = Vec::new();
    let (mut gaps, mut order, mut rest) = (Vec::new(), Vec::new(), Vec::new());
    let mut input = text;
    let mut last = 0;
    let mut count = 0;
    while !input.is_empty() {
        count += 1;
        let mut body = column(&mut input).ok()?;
        if count > 8 || body.len() > COMPRESSED_BLOCK { return None; }
        get(&mut body).ok()?;
        for _ in 0..7 { column(&mut body).ok()?; }
        while let Some(n) = line_size(body).ok()? {
            let at = text.len() - input.len() - body.len();
            let row = take(&mut body, n).ok()?;
            let Some(key) = lane_key(row) else { continue };
            let id = *ids.entry(key).or_insert(lanes.len());
            if id == lanes.len() {
                if lanes.len() == MAX_LANES { return None; }
                lanes.push(Vec::new());
            }
            let lane = &mut lanes[id];
            let same = lane.last().copied() == Some(row);
            if !same { lane.push(row); }
            put(&mut gaps, (at - last) as u64);
            put(&mut order, 2 * id as u64 + u64::from(same));
            rest.extend_from_slice(&text[last..at]);
            last = at + n;
        }
    }
    if lanes.is_empty() { return None; }
    rest.extend_from_slice(&text[last..]);
    let mut values = Values::default();
    let mut lengths = Vec::new();
    for lane in lanes {
        let mut size = 0;
        for row in lane {
            values.add(row)?;
            size += row.len();
        }
        put(&mut lengths, size as u64);
    }
    let mut out = Vec::new();
    put(&mut out, text.len() as u64);
    for col in [gaps, order, lengths, rest].into_iter().chain(values.columns) {
        append(&mut out, &col);
    }
    out.extend_from_slice(&values.codes);
    (out.len() < text.len()).then_some(out)
}

fn restore_values(mut src: &[u8], size: usize) -> Result<Vec<u8>> {
    let mut columns: [&[u8]; TAGS.len()] = [&[]; TAGS.len()];
    for col in &mut columns { *col = column(&mut src)?; }
    let mut out = vec![0; size];
    let mut dst = out.as_mut_slice();
    let codes = src;
    let mut start = 0;
    while let Some((&b, tail)) = src.split_first() {
        let at = codes.len() - src.len();
        src = tail;
        if matches!(b, 4 | 5 | 23 | 24) {
            skip(b, &mut src)?;
            continue;
        }
        if !matches!(b, 6..=8 | 11 | 12 | 25..=30) { continue; }
        let id = TAGS.iter().position(|&tag| tag == b).context("Unknown entity tag")?;
        dst.write_all(&codes[start..at])?;
        dst.write_all(KEYS[id])?;
        let col = &mut columns[id];
        if id < 8 {
            let value = u32::try_from(get(col)?)?;
            write!(dst, "{value}")?;
        } else {
            let flags = take(col, 1)?[0];
            let scale = flags & 127;
            ensure!(scale <= 9, "Invalid entity precision");
            if flags & 128 != 0 { dst.write_all(b"-")?; }
            let value = u32::from_le_bytes(take(col, 4)?.try_into()?);
            if scale == 0 {
                write!(dst, "{value}")?;
            } else {
                let base = 10u32.pow(scale.into());
                write!(dst, "{}.{:0width$}", value / base, value % base, width = scale as usize)?;
            }
        }
        start = codes.len() - src.len();
    }
    dst.write_all(&codes[start..])?;
    ensure!(dst.is_empty() && columns.iter().all(|c| c.is_empty()), "Unused entity data");
    Ok(out)
}

pub(super) fn decode(mut input: &[u8], limit: usize) -> Result<Vec<u8>> {
    let packed = input.len();
    let len = usize::try_from(get(&mut input)?)?;
    ensure!(packed < len && len <= limit.min(LIMIT), "Invalid entity block size");
    let mut gaps = column(&mut input)?;
    let mut order = column(&mut input)?;
    let mut lengths = column(&mut input)?;
    let mut rest = column(&mut input)?;
    let mut ranges = Vec::new();
    let mut size = 0;
    while !lengths.is_empty() {
        let n = usize::try_from(get(&mut lengths)?)?;
        ensure!(n > 0 && n <= len - rest.len() - size && ranges.len() < MAX_LANES,
            "Invalid entity lane size");
        ranges.push(size..size + n);
        size += n;
    }
    ensure!(size != 0, "Missing entity lanes");
    let data = restore_values(input, size)?;
    let mut lanes: Vec<_> = ranges.into_iter().map(|r| (&data[r], None)).collect();
    let mut output = vec![0; len];
    let mut dst = output.as_mut_slice();
    while !order.is_empty() {
        let gap = usize::try_from(get(&mut gaps)?)?;
        dst.write_all(take(&mut rest, gap)?)?;
        let command = get(&mut order)?;
        let id = usize::try_from(command >> 1)?;
        let (rows, previous) = lanes.get_mut(id).context("Invalid entity lane")?;
        if command & 1 == 0 {
            let n = line_size(rows)?.context("Incomplete entity line")?;
            *previous = Some(take(rows, n)?);
        }
        dst.write_all(previous.context("Missing previous entity line")?)?;
    }
    dst.write_all(rest)?;
    ensure!(dst.is_empty() && gaps.is_empty() && lanes.iter().all(|(rows, _)| rows.is_empty()),
        "Wrong entity block length or unused lines");
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(out: &mut Vec<u8>, body: &[u8]) {
        let mut fields = Vec::new();
        put(&mut fields, (body.len() + 256) as u64);
        for _ in 0..7 { append(&mut fields, &[10, 23, 6]); }
        fields.extend_from_slice(body);
        append(out, &fields);
    }

    fn example() -> Vec<u8> {
        let mut input = Vec::new();
        let first = concat!(
            r#"{"event":"entity","uid":45,"frame":2,"inner_frame":3,"body_frame":4,"child_frame":8"#,
            r#","display_depth":12345,"slot":55,"allocation_cookie":2345"#,
            r#","body_offset_x":-0.000,"body_offset_y":4.10000000,"x":{"#,
            "\x15-73.500},\"attrs\":[\x17\x0a\x19,\x18\x1a\x0a]}\n"
        ).as_bytes();
        let second = b"{\"event\":\"entity\",\"uid\":7,\"frame\":2,\"x\":{\x151e-07}}\n";
        let visual = b"{\"event\":\"visual_tree\"\x05\x0a\x04\xa0\x06,\"uid\":7}\n";
        let mut body = b"fragment\n{\"event\":\"tree\"\x05\x0a\x04\xa0\x06}\n".to_vec();
        body.extend_from_slice(first);
        body.extend_from_slice(second);
        body.extend_from_slice(visual);
        body.extend_from_slice(first);
        block(&mut input, &body);
        body.clear();
        body.extend_from_slice(visual);
        body.extend_from_slice(second);
        body.extend_from_slice(first);
        body.extend_from_slice(b"{\"event\":\"entity\",\"uid\":7,\"frame\":5}\npartial");
        block(&mut input, &body);
        input
    }

    #[test]
    fn exact_order_duplicates_and_opaque_lengths() {
        let data = example();
        let packed = encode(&data).unwrap();
        assert_eq!(decode(&packed, data.len()).unwrap(), data);
        assert!(decode(&packed, data.len() - 1).is_err());
        assert!(encode(b"").is_none());
        let mut unhelpful = Vec::new();
        block(&mut unhelpful, b"no entity\n");
        assert!(encode(&unhelpful).is_none());
        let mut incompatible = Vec::new();
        block(&mut incompatible, b"{\"event\":\"entity\",\"uid\":1,\x19}\n");
        assert!(encode(&incompatible).is_none());
    }

    #[test]
    fn corrupt_lanes_and_columns_are_rejected() {
        let data = example();
        let packed = encode(&data).unwrap();
        for n in 0..packed.len() {
            assert!(decode(&packed[..n], data.len()).is_err());
        }
        let mut src = packed.as_slice();
        get(&mut src).unwrap();
        for i in 0..15 {
            let part = column(&mut src).unwrap();
            if !matches!(i, 0 | 1 | 2 | 12 | 13 | 14) { continue; }
            assert!(!part.is_empty());
            let at = packed.len() - src.len() - part.len();
            let mut bad = packed.clone();
            if i == 0 {
                bad[at..at + 2].copy_from_slice(&[128, 0]);
            } else {
                bad[at] = match i { 1 => 1, 2 => 0, _ => 10 };
            }
            assert!(decode(&bad, data.len()).is_err());
        }
        let mut extra = packed;
        extra.push(4);
        assert!(decode(&extra, data.len()).is_err());
    }
}
