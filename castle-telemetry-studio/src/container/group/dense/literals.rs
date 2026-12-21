//! Member field headers occasionally interrupt a line in the middle of a
//! number. Separate them from the literal text before fitting row templates.
//! The rank-independent row dictionary also benefits from short local IDs.
use super::{LIMIT, MEMBERS, get, number, put, take, text};
use crate::container::{COMPRESSED_BLOCK, timing};
use anyhow::{Context, Result, bail, ensure};

const HISTORY: usize = 64;
const HEADERS: usize = 10;

fn field<'a>(src: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = number(src)?;
    take(src, n)
}

fn append(dst: &mut Vec<u8>, data: &[u8]) {
    put(dst, data.len() as u64);
    dst.extend_from_slice(data);
}

fn signed(n: u64) -> u64 {
    (n << 1) ^ 0u64.wrapping_sub(n >> 63)
}

fn unsigned(n: u64) -> u64 {
    (n >> 1) ^ 0u64.wrapping_sub(n & 1)
}

// Zero is a singleton. A one consumes a dictionary entry, either the next
// unseen row or a delta from the last miss. Hits move to the front.
fn encode_refs(src: &[u8], extra: bool, attrs: bool) -> Result<Vec<u8>> {
    let packed = if extra { text::encode_lines(src, true, true, attrs)? } else { text::encode(42, src)? };
    let mut input = packed.as_slice();
    let layout = field(&mut input)?;
    let mut ids = field(&mut input)?;
    let (mut high, mut last) = (0u64, 0u64);
    let mut recent = Vec::with_capacity(HISTORY);
    let (mut hits, mut misses) = (Vec::new(), Vec::new());
    while !ids.is_empty() {
        let id = get(&mut ids)?;
        if id == 0 {
            hits.push(0);
            continue;
        }
        if let Some(index) = recent.iter().position(|&x| x == id) {
            hits.push(index as u8 + 2);
            recent.remove(index);
        } else {
            hits.push(1);
            if id > high {
                ensure!(id == high + 1, "Out-of-order text row");
                misses.push(0);
                high = id;
            } else {
                put(&mut misses, signed(id.wrapping_sub(last)) + 1);
            }
            last = id;
            if recent.len() == HISTORY { recent.pop(); }
        }
        recent.insert(0, id);
    }
    let mut out = Vec::new();
    for part in [layout, &hits, &misses] { append(&mut out, part); }
    out.extend_from_slice(input);
    Ok(out)
}

fn decode_refs(mut input: &[u8], expected: usize, extra: bool, attrs: bool) -> Result<Vec<u8>> {
    let layout = field(&mut input)?;
    let hits = field(&mut input)?;
    let mut misses = field(&mut input)?;
    ensure!(hits.len() <= expected.min(1 << 21), "Too many text references");
    let (mut high, mut last) = (0u64, 0u64);
    let mut recent = Vec::with_capacity(HISTORY);
    let mut ids = Vec::with_capacity(hits.len());
    for &code in hits {
        if code == 0 {
            ids.push(0);
            continue;
        }
        let id = if code == 1 {
            let delta = get(&mut misses)?;
            if delta == 0 {
                high += 1;
                last = high;
            } else {
                last = last.wrapping_add(unsigned(delta - 1));
                ensure!((1..=high).contains(&last) && !recent.contains(&last),
                    "Invalid text dictionary miss");
            }
            if recent.len() == HISTORY { recent.pop(); }
            last
        } else {
            let index = usize::from(code - 2);
            ensure!(index < recent.len(), "Invalid text dictionary hit");
            recent.remove(index)
        };
        recent.insert(0, id);
        put(&mut ids, id);
    }
    ensure!(misses.is_empty(), "Trailing text references");
    let mut restored = Vec::new();
    append(&mut restored, layout);
    append(&mut restored, &ids);
    restored.extend_from_slice(input);
    if extra { text::decode_lines(&restored, expected, true, true, attrs) }
    else { text::decode(42, &restored, expected) }
}

#[derive(Clone, Copy)]
struct Member<'a> {
    length: usize,
    clock: &'a [u8],
}

fn members(cols: &[Vec<u8>], count: usize) -> Result<Vec<Member<'_>>> {
    ensure!((2..=MEMBERS).contains(&count), "Invalid member count");
    let mut dir = cols[0].as_slice();
    let flags = take(&mut dir, count + 1)?;
    let mut clocks = cols[1].as_slice();
    let mut members = Vec::with_capacity(count);
    for &flag in &flags[1..] {
        ensure!(flag & 1 != 0, "Missing member clock");
        let n = number(&mut dir)?;
        for _ in 0..8 { number(&mut dir)?; }
        let length = number(&mut dir)? >> 1;
        ensure!(n <= COMPRESSED_BLOCK && (1..=COMPRESSED_BLOCK).contains(&length),
            "Invalid text member lengths");
        members.push(Member { length, clock: take(&mut clocks, n)? });
    }
    ensure!(dir.is_empty() && clocks.is_empty(), "Trailing member clock or directory");
    if flags[0] & 4 == 0 && !cols[11].is_empty() {
        // In a mixed group only logged chunks contribute to column 23.
        // Their clocks still occupy the original member positions.
        let mut head = cols[10].as_slice();
        number(&mut head)?;
        ensure!(number(&mut head)? == 0, "Missing mixed header");
        let mut selected = Vec::new();
        for chunk in members.chunks(8) {
            let tag = number(&mut head)?;
            if tag == 0 {
                number(&mut head)?;
                number(&mut head)?;
                selected.extend_from_slice(chunk);
            } else {
                take(&mut head, tag >> 1)?;
            }
        }
        ensure!(head.is_empty() && !selected.is_empty(), "Invalid mixed header");
        return Ok(selected);
    }
    Ok(members)
}

impl Member<'_> {
    fn stamps(&self) -> Result<Vec<u64>> {
        let bytes = timing::decode(self.clock, &[], COMPRESSED_BLOCK)?;
        let mut input = bytes.as_slice();
        let mut previous = 0u64;
        let mut stamps = Vec::new();
        while !input.is_empty() {
            ensure!(stamps.len() < 1 << 20, "Too many clock entries");
            previous = previous.wrapping_add(unsigned(get(&mut input)?));
            stamps.push(previous);
        }
        if stamps.is_empty() { stamps.push(0); }
        stamps.sort_unstable();
        stamps.dedup();
        Ok(stamps)
    }
}

// Fields 3 and 5 hold signed differences of duration_qpc and begin_qpc.
// Short durations are cheaper as unsigned values. A begin clock usually
// appears verbatim in the member's ordered set of event timestamps.
fn encode_header(member: &Member<'_>, src: &mut &[u8], cols: &mut [Vec<u8>; HEADERS]) -> Result<()> {
    ensure!(number(src)? == member.length, "Missing member header");
    let raw = number(src)?;
    ensure!((member.length..=COMPRESSED_BLOCK).contains(&raw), "Invalid field length");
    put(&mut cols[0], raw as u64);
    for i in 1..=7 {
        let mut data = field(src)?;
        if !matches!(i, 3 | 5) {
            append(&mut cols[i], data);
            continue;
        }
        let stamps = if i == 5 { member.stamps()? } else { Vec::new() };
        let mut value = 0u64;
        let mut last = 0u64;
        let mut encoded = Vec::new();
        while !data.is_empty() {
            value = value.wrapping_add(unsigned(get(&mut data)?));
            if i == 3 {
                put(&mut encoded, value);
            } else {
                let index = stamps.partition_point(|&x| x < value).min(stamps.len() - 1);
                put(&mut encoded, signed((index as u64).wrapping_sub(last)));
                put(&mut cols[8], signed(value.wrapping_sub(stamps[index])));
                last = index as u64;
            }
            ensure!(encoded.len() <= COMPRESSED_BLOCK && cols[8].len() <= LIMIT,
                "Oversized header column");
        }
        append(&mut cols[i], &encoded);
    }
    Ok(())
}

fn decode_header(member: &Member<'_>, cols: &mut [&[u8]; HEADERS], item: &mut Vec<u8>,
                 limit: usize) -> Result<()> {
    let raw = number(&mut cols[0])?;
    ensure!((member.length..=COMPRESSED_BLOCK).contains(&raw), "Invalid field length");
    put(item, member.length as u64);
    put(item, raw as u64);
    for i in 1..=7 {
        let mut data = field(&mut cols[i])?;
        if !matches!(i, 3 | 5) {
            ensure!(item.len() + data.len() < limit, "Oversized literal header");
            append(item, data);
            continue;
        }
        let stamps = if i == 5 { member.stamps()? } else { Vec::new() };
        let mut previous = 0u64;
        let mut index = 0u64;
        let mut decoded = Vec::new();
        while !data.is_empty() {
            let code = get(&mut data)?;
            let value = if i == 3 {
                code
            } else {
                index = index.wrapping_add(unsigned(code));
                let stamp = stamps.get(usize::try_from(index)?).context("Invalid clock reference")?;
                stamp.wrapping_add(unsigned(get(&mut cols[8])?))
            };
            put(&mut decoded, signed(value.wrapping_sub(previous)));
            previous = value;
            ensure!(decoded.len() <= COMPRESSED_BLOCK && item.len() + decoded.len() < limit,
                "Oversized reconstructed field");
        }
        append(item, &decoded);
    }
    ensure!(item.len() <= limit, "Oversized member header");
    Ok(())
}

// A chunk contains up to eight members. The directory supplies the next
// member's canonical length prefix. A failed split leaves the ordinary
// filter available. Every accepted split carries all intervening bytes.
fn encode_literals(columns: &[Vec<u8>], count: usize, mut src: &[u8]) -> Result<Vec<u8>> {
    let members = members(columns, count)?;
    let mut cols: [Vec<u8>; HEADERS] = std::array::from_fn(|_| Vec::new());
    let mut body = Vec::new();
    for chunk in members.chunks(8) {
        let mut item = field(&mut src)?;
        for (i, member) in chunk.iter().enumerate() {
            encode_header(member, &mut item, &mut cols)?;
            let length = if let Some(next) = chunk.get(i + 1) {
                let mut prefix = Vec::new();
                put(&mut prefix, next.length as u64);
                memchr::memmem::find(item, &prefix).context("Missing next text member")?
            } else {
                item.len()
            };
            put(&mut cols[9], length as u64);
            body.extend_from_slice(take(&mut item, length)?);
        }
    }
    ensure!(src.is_empty(), "Trailing text chunks");
    let mut literal = Vec::new();
    append(&mut literal, &body);
    let mut out = Vec::new();
    for col in cols { append(&mut out, &col); }
    put(&mut out, literal.len() as u64);
    out.extend_from_slice(&text::encode(23, &literal)?);
    Ok(out)
}

fn decode_literals(columns: &[Vec<u8>], count: usize, expected: usize, mut src: &[u8]) -> Result<Vec<u8>> {
    let members = members(columns, count)?;
    let mut cols = [&[][..]; HEADERS];
    for col in &mut cols { *col = field(&mut src)?; }
    let n = number(&mut src)?;
    ensure!(n <= expected, "Invalid literal length");
    let literal = text::decode(23, src, n)?;
    let mut input = literal.as_slice();
    let mut body = field(&mut input)?;
    ensure!(input.is_empty(), "Extra literal body");
    let mut out = Vec::new();
    for chunk in members.chunks(8) {
        let mut item = Vec::new();
        for member in chunk {
            decode_header(member, &mut cols, &mut item, expected - out.len())?;
            let len = number(&mut cols[9])?;
            ensure!(len <= expected - out.len() - item.len(), "Invalid text segment size");
            item.extend_from_slice(take(&mut body, len)?);
        }
        append(&mut out, &item);
        ensure!(out.len() <= expected, "Oversized literal column");
    }
    ensure!(body.is_empty() && out.len() == expected && cols.iter().all(|b| b.is_empty()),
        "Wrong literal column length");
    Ok(out)
}

pub(super) fn encode(index: usize, columns: &[Vec<u8>], count: usize) -> Result<Vec<u8>> {
    let data = columns.get(index).context("Missing literal column")?;
    ensure!((1..=LIMIT).contains(&data.len()), "Invalid literal input size");
    let encoded = match index {
        23 => encode_literals(columns, count, data)?,
        42 => encode_refs(data, false, false)?,
        _ => bail!("Unsupported literal column"),
    };
    ensure!(encoded.len() <= LIMIT, "Oversized literal output");
    Ok(encoded)
}

pub(super) fn decode(index: usize, columns: &[Vec<u8>], count: usize, expected: usize)
    -> Result<Vec<u8>>
{
    let data = columns.get(index).context("Missing literal column")?;
    ensure!((1..=LIMIT).contains(&data.len()) && (1..=LIMIT).contains(&expected),
        "Invalid literal column size");
    match index {
        23 => decode_literals(columns, count, expected, data),
        42 => decode_refs(data, expected, false, false),
        _ => bail!("Unsupported literal column"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(index: usize, mut cols: Vec<Vec<u8>>, count: usize) -> Result<()> {
        let packed = encode(index, &cols, count)?;
        let raw = std::mem::replace(&mut cols[index], packed);
        assert_eq!(decode(index, &cols, count, raw.len())?, raw);
        assert!(decode(index, &cols, count, raw.len() - 1).is_err());
        assert!(decode(index, &cols, count, raw.len() + 1).is_err());
        cols[index].pop();
        assert!(decode(index, &cols, count, raw.len()).is_err());
        Ok(())
    }

    #[test]
    fn repeated_lines_include_evictions_and_singletons() -> Result<()> {
        let mut cols = vec![Vec::new(); 43];
        let mut rows = String::new();
        for i in 0..100 { rows.push_str(&format!("{i}\n{i}\n")); }
        rows.push_str("singleton\n");
        for i in 0..100 { rows.push_str(&format!("{i}\n")); }
        append(&mut cols[42], rows.as_bytes());
        round_trip(42, cols, 2)?;
        assert!(decode_refs(&[1, 0, 1, 2, 0], 1, false, false).is_err());
        assert!(decode_refs(&[1, 0, 1, 1, 0], 1, false, false).is_err());
        Ok(())
    }

    #[test]
    fn split_headers_across_chunks_and_predict_inexact_clocks() -> Result<()> {
        let mut cols = vec![Vec::new(); 43];
        let count = 9;
        cols[0].push(5);
        cols[0].extend([1; 9]);
        let mut item = Vec::new();
        for i in 0..count {
            let clock = timing::encode(&[20, 10, 9, 2], &[]).unwrap();
            put(&mut cols[0], clock.len() as u64);
            cols[0].extend([0; 8]);
            cols[1].extend_from_slice(&clock);
            let n = 10000 + i as u64;
            put(&mut cols[0], n * 2 + 1);
            put(&mut item, n);
            put(&mut item, n + 20);
            for j in 1..=7 {
                match j {
                    3 => append(&mut item, &[12, 3, 1]),
                    5 => append(&mut item, &[20, 10, 9, 2, 20, 41]),
                    _ => append(&mut item, b""),
                }
            }
            item.extend_from_slice(b"decimal 12.\n\x00tail");
            if i == 7 || i + 1 == count {
                append(&mut cols[23], &item);
                item.clear();
            }
        }
        round_trip(23, cols.clone(), count)?;
        cols[1].clear();
        assert!(encode(23, &cols, count).is_err());
        Ok(())
    }
}

// Additional filters run once per dictionary row. Attribute cells repeat
// their signed decimal value as raw hexadecimal bits. Object addresses,
// weapon clocks and attribute counts change slowly in dictionary order.
const ESC: u8 = 127;
const RAW: &[u8] = b"\"raw_bits\":\"0x";
const VALUE: &[u8] = b"\",\"value\":";
const KEYS: [&[u8]; 3] = [b"\"weapon_draw_tick\":", b"\"object\":\"0x", b"\"count\":"];

fn decimal(data: &[u8]) -> Option<(u64, usize)> {
    let n = data.iter().take(21).take_while(|b| b.is_ascii_digit()).count();
    if n == 0 || n > 20 || (n > 1 && data[0] == b'0') { return None; }
    Some((std::str::from_utf8(&data[..n]).ok()?.parse().ok()?, n))
}

fn bits(data: &[u8]) -> Option<u32> {
    let neg = data.first() == Some(&b'-');
    let (value, _) = decimal(&data[usize::from(neg)..])?;
    let word = u32::try_from(value).ok()?;
    Some(if neg { word.wrapping_neg() } else { word })
}

fn hex(data: &[u8]) -> Option<u32> {
    let bytes = data.get(..8)?;
    if !bytes.iter().all(|&c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)) { return None; }
    u32::from_str_radix(std::str::from_utf8(bytes).ok()?, 16).ok()
}

// Template counts never exceed 65536, so the block transposer can
// distinguish this variant without looking at the group directory.
pub(super) const ATTR_PREFIX: u64 = 65537;
const ATTR_KEY: &[u8] = b",\"attrs\":{";

pub(super) fn compact_rows(lines: &[&[u8]], dst: &mut Vec<u8>, attrs: bool) -> Result<Vec<Vec<u8>>> {
    let mut tails = Vec::new();
    let attr_key = memchr::memmem::Finder::new(ATTR_KEY);
    let mut cols = [Vec::new(), Vec::new(), Vec::new()];
    let mut last = [0u64; 3];
    let mut rows = Vec::new();
    for &line in lines {
        ensure!(!line.contains(&ESC), "Reserved text marker");
        let mut row = Vec::new();
        let mut pos = 0;
        let mut used = [false; 3];
        for at in memchr::memchr_iter(b'"', line) {
            if at < pos { continue; }
            let tail = &line[at..];
            if let Some(raw) = tail.strip_prefix(RAW)
                && let Some(word) = hex(raw)
                && let Some(value) = raw[8..].strip_prefix(VALUE)
                && bits(value) == Some(word)
            {
                row.extend_from_slice(&line[pos..at]);
                row.extend([ESC, b'A']);
                pos = line.len() - value.len();
                continue;
            }
            for (i, key) in KEYS.iter().enumerate() {
                if used[i] { continue; }
                let Some(data) = tail.strip_prefix(*key) else { continue };
                let (v, n) = if i == 1 {
                    let Some(v) = hex(data) else { continue };
                    (u64::from(v), 8)
                } else {
                    let Some((v, n)) = decimal(data) else { continue };
                    if i == 2 && !data[n..].starts_with(b",\"changes\":") { continue; }
                    (v, n)
                };
                put(&mut cols[i], signed(v.wrapping_sub(last[i])));
                last[i] = v;
                used[i] = true;
                row.extend_from_slice(&line[pos..at]);
                row.extend([ESC, b'C' + i as u8]);
                pos = at + key.len() + n;
                break;
            }
        }
        row.extend_from_slice(&line[pos..]);
        // Varying lists of attributes otherwise split identical entity
        // shapes into thousands of unrelated row templates.
        if attrs && let Some(at) = attr_key.find(&row) {
            append(&mut tails, &row[at + ATTR_KEY.len()..]);
            row.truncate(at);
            row.extend([ESC, b'F']);
        }
        rows.push(row);
    }
    for col in cols { append(dst, &col); }
    if attrs {
        ensure!(!tails.is_empty(), "No entity attribute tails");
        put(dst, ATTR_PREFIX);
        append(dst, &tails);
    }
    Ok(rows)
}

pub(super) fn restore_row(mut data: &[u8], mut dst: &mut [u8], cols: &mut [&[u8]; 3],
                          last: &mut [u64; 3]) -> Result<usize> {
    use std::io::Write;
    let len = dst.len();
    while let Some(at) = memchr::memchr(ESC, data) {
        dst.write_all(&data[..at])?;
        data = &data[at + 1..];
        let tag = take(&mut data, 1)?[0];
        if tag == b'A' {
            let word = bits(data).context("Missing integer value")?;
            dst.write_all(RAW)?;
            write!(dst, "{word:08x}")?;
            dst.write_all(VALUE)?;
        } else {
            ensure!((b'C'..=b'E').contains(&tag), "Invalid literal marker");
            let i = usize::from(tag - b'C');
            last[i] = last[i].wrapping_add(unsigned(get(&mut cols[i])?));
            dst.write_all(KEYS[i])?;
            if i == 1 {
                write!(dst, "{:08x}", u32::try_from(last[i])?)?;
            } else {
                write!(dst, "{}", last[i])?;
            }
        }
    }
    dst.write_all(data)?;
    Ok(len - dst.len())
}

// Each one-byte write gap represents a single comma. Verify this invariant
// before removing it, then restore the separator using the same gap stream.
fn commas(mut src: &[u8], mut gaps: &[u8], inverse: bool, limit: usize) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    while !src.is_empty() {
        let mut item = field(&mut src)?;
        let mut steps = field(&mut gaps)?;
        let mut buf = Vec::new();
        while !steps.is_empty() {
            let n = number(&mut steps)?;
            if n == 1 {
                if inverse { buf.push(b','); }
                else { ensure!(take(&mut item, 1)? == b",", "Non-comma write gap"); }
            } else {
                buf.extend_from_slice(take(&mut item, n)?);
            }
            ensure!(out.len() + buf.len() <= limit, "Excess write separators");
        }
        ensure!(out.len() + buf.len() + item.len() <= limit, "Oversized write body");
        buf.extend_from_slice(item);
        append(&mut out, &buf);
        ensure!(out.len() <= limit, "Oversized write column");
    }
    ensure!(gaps.is_empty(), "Extra write gaps");
    Ok(out)
}

pub(super) fn encode_extra(index: usize, columns: &[Vec<u8>], count: usize) -> Result<Vec<u8>> {
    let src = columns.get(index).context("Missing text")?;
    ensure!((1..=LIMIT).contains(&src.len()), "Invalid text size");
    match index {
        42 => encode_refs(src, true, false),
        23 => {
            let reduced = commas(src, &columns[14], false, src.len())?;
            ensure!(reduced.len() < src.len(), "No write separators");
            let mut out = Vec::new();
            put(&mut out, reduced.len() as u64);
            out.extend_from_slice(&encode_literals(columns, count, &reduced)?);
            Ok(out)
        }
        _ => bail!("Unsupported text predictor"),
    }
}

pub(super) fn decode_extra(index: usize, columns: &[Vec<u8>], count: usize, expected: usize)
    -> Result<Vec<u8>>
{
    let mut src = columns.get(index).context("Missing text")?.as_slice();
    ensure!((1..=LIMIT).contains(&expected) && src.len() <= LIMIT, "Invalid text size");
    match index {
        42 => decode_refs(src, expected, true, false),
        23 => {
            let n = number(&mut src)?;
            ensure!(n < expected, "Bad reduced text size");
            let plain = decode_literals(columns, count, n, src)?;
            let out = commas(&plain, &columns[14], true, expected)?;
            ensure!(out.len() == expected, "Wrong restored write size");
            Ok(out)
        }
        _ => bail!("Unsupported text predictor"),
    }
}

#[cfg(test)]
mod extra_tests {
    use super::*;

    #[test]
    fn compact_dictionary_restores_signed_bits_and_reused_rows() -> Result<()> {
        let mut raw = Vec::new();
        for i in 0..20 {
            let row = format!("\"object\":\"0x{:08x}\",\"weapon_draw_tick\":{},\"count\":2,\"changes\":[],\"raw_bits\":\"0xffffffff\",\"value\":-1\n", i % 10, 80 - i % 10);
            append(&mut raw, row.as_bytes());
        }
        let mut cols = vec![Vec::new(); 43];
        cols[42] = raw.clone();
        cols[42] = encode_extra(42, &cols, 2)?;
        assert_eq!(decode_extra(42, &cols, 2, raw.len())?, raw);
        assert!(decode_extra(42, &cols, 2, raw.len() - 1).is_err());
        Ok(())
    }

    #[test]
    fn write_separator_gaps_restore_only_checked_commas() -> Result<()> {
        let raw = b"\x06ab,,cd";
        let gaps = &[3, 2, 1, 1];
        let packed = commas(raw, gaps, false, raw.len())?;
        assert_eq!(packed, b"\x04abcd");
        assert_eq!(commas(&packed, gaps, true, raw.len())?, raw);
        assert!(commas(raw, &[1, 1], false, raw.len()).is_err());
        assert!(commas(&packed, gaps, true, raw.len() - 1).is_err());
        Ok(())
    }
}

pub(super) fn encode_attrs(columns: &[Vec<u8>]) -> Result<Vec<u8>> {
    let src = columns.get(42).context("Missing entity codes")?;
    ensure!((1..=LIMIT).contains(&src.len()), "Invalid entity codes");
    let encoded = encode_refs(src, true, true)?;
    ensure!(encoded.len() <= LIMIT, "Oversized entity codes");
    Ok(encoded)
}

pub(super) fn decode_attrs(columns: &[Vec<u8>], expected: usize) -> Result<Vec<u8>> {
    let src = columns.get(42).context("Missing entity codes")?;
    ensure!((1..=LIMIT).contains(&src.len()) && (1..=LIMIT).contains(&expected),
        "Invalid entity sizes");
    decode_refs(src, expected, true, true)
}

pub(super) fn restore_attrs(row: &mut Vec<u8>, tails: &mut &[u8], limit: usize) -> Result<()> {
    if row.ends_with(&[ESC, b'F']) {
        let tail = field(tails)?;
        row.truncate(row.len() - 2);
        ensure!(row.len() + ATTR_KEY.len() + tail.len() <= limit, "Attribute tail exceeds row");
        row.extend_from_slice(ATTR_KEY);
        row.extend_from_slice(tail);
    }
    Ok(())
}

#[test]
fn attribute_tails_keep_dictionary_and_numeric_markers() -> Result<()> {
    let mut raw = Vec::new();
    for i in 0..24 {
        let n = i % 12;
        let row = format!("{{\"object\":\"0x{n:08x}\",\"attrs\":{{\"count\":{n},\"changes\":[{n}]}}}}\n");
        append(&mut raw, row.as_bytes());
    }
    let mut cols = vec![Vec::new(); 43];
    cols[42] = raw.clone();
    cols[42] = encode_attrs(&cols)?;
    assert_eq!(decode_attrs(&cols, raw.len())?, raw);
    assert!(decode_extra(42, &cols, 2, raw.len()).is_err());
    cols[42].pop();
    assert!(decode_attrs(&cols, raw.len()).is_err());
    Ok(())
}
