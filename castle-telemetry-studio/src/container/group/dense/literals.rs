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
fn encode_refs(src: &[u8]) -> Result<Vec<u8>> {
    let packed = text::encode(42, src)?;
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

fn decode_refs(mut input: &[u8], expected: usize) -> Result<Vec<u8>> {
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
    text::decode(42, &restored, expected)
}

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
fn encode_literals(columns: &[Vec<u8>], count: usize) -> Result<Vec<u8>> {
    let members = members(columns, count)?;
    let mut src = columns[23].as_slice();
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

fn decode_literals(columns: &[Vec<u8>], count: usize, expected: usize) -> Result<Vec<u8>> {
    let members = members(columns, count)?;
    let mut src = columns[23].as_slice();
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
        23 => encode_literals(columns, count)?,
        42 => encode_refs(data)?,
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
        23 => decode_literals(columns, count, expected),
        42 => decode_refs(data, expected),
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
        assert!(decode_refs(&[1, 0, 1, 2, 0], 1).is_err());
        assert!(decode_refs(&[1, 0, 1, 1, 0], 1).is_err());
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
