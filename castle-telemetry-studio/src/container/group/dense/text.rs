//! Reversible prefilters for length-prefixed text columns. Each item keeps
//! its original boundary, including empty items and trailing line breaks.
//! No text is parsed as JSON or converted through floating point.
use crate::container::delta::{get, put};
use anyhow::{Context, Result, bail, ensure};
use std::{collections::HashMap, io::Write, ops::Range};

const LIMIT: usize = 192 << 20;
const MAX_ROWS: usize = 1 << 21;
const MAX_TEMPLATES: usize = 1 << 16;
const MAX_FIELDS: usize = 1 << 16;
const MAX_LINE: usize = 3000;
const LITERAL: u8 = 254;
const HEX: u8 = 255;

pub(super) fn encode(index: usize, src: &[u8]) -> Result<Vec<u8>> {
    ensure!((1..=LIMIT).contains(&src.len()), "Invalid text column size");
    let output = match index {
        12 => encode_ranks(src)?,
        23 | 42 => encode_lines(src, index == 42, false, false)?,
        _ => bail!("Unsupported text column"),
    };
    ensure!(output.len() <= LIMIT, "Text filter output too large");
    Ok(output)
}

pub(super) fn decode(index: usize, src: &[u8], expected: usize) -> Result<Vec<u8>> {
    ensure!((1..=LIMIT).contains(&expected) && (1..=LIMIT).contains(&src.len()),
        "Invalid text column size");
    match index {
        12 => decode_ranks(src, expected),
        23 | 42 => decode_lines(src, expected, index == 42, false, false),
        _ => bail!("Unsupported text column"),
    }
}

fn number(input: &mut &[u8]) -> Result<usize> {
    Ok(usize::try_from(get(input)?)?)
}

fn take<'a>(input: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (data, tail) = input.split_at_checked(n).context("Truncated text column")?;
    *input = tail;
    Ok(data)
}

fn sized<'a>(input: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = number(input)?;
    take(input, n)
}

fn append(out: &mut Vec<u8>, data: &[u8]) {
    put(out, data.len() as u64);
    out.extend_from_slice(data);
}

// Entity ranks retain their original order. Grouping the low reuse bit by
// rank exposes long runs without changing the ordering within a lane.
fn encode_ranks(mut src: &[u8]) -> Result<Vec<u8>> {
    let mut flags = Vec::new();
    let mut ranks = Vec::new();
    while !src.is_empty() {
        let item = sized(&mut src)?;
        let mut offsets = vec![0usize; item.len().min(65536)];
        let mut commands = item;
        let start = ranks.len();
        while !commands.is_empty() {
            let rank = number(&mut commands)? >> 1;
            *offsets.get_mut(rank).context("Invalid entity rank")? += 1;
            ensure!(ranks.len() + flags.len() + 2 <= LIMIT, "Rank column too large");
            ranks.extend_from_slice(&(rank as u16).to_le_bytes());
        }
        let n = (ranks.len() - start) / 2;
        ensure!(offsets.iter().skip(n).all(|&c| c == 0), "Sparse entity ranks");
        put(&mut flags, n as u64);
        let mut pos = flags.len();
        ensure!(pos + n + ranks.len() <= LIMIT, "Rank flags too large");
        flags.resize(pos + n, 0);
        for count in &mut offsets {
            let end = pos + *count;
            *count = pos;
            pos = end;
        }
        commands = item;
        while !commands.is_empty() {
            let command = number(&mut commands)?;
            let cursor = &mut offsets[command >> 1];
            flags[*cursor] = (command & 1) as u8;
            *cursor += 1;
        }
    }
    let mut out = Vec::new();
    append(&mut out, &flags);
    out.extend_from_slice(&ranks);
    Ok(out)
}

fn decode_ranks(mut src: &[u8], expected: usize) -> Result<Vec<u8>> {
    let mut flags = sized(&mut src)?;
    ensure!(src.len() % 2 == 0 && src.len() / 2 <= expected, "Invalid rank count");
    let mut out = Vec::new();
    while !flags.is_empty() {
        let bits = sized(&mut flags)?;
        ensure!(bits.len() < expected - out.len() && bits.iter().all(|&b| b <= 1),
            "Invalid rank flags");
        let ranks = take(&mut src, 2 * bits.len())?;
        let mut offsets = vec![0usize; bits.len().min(65536)];
        let mut length = 0usize;
        let sequence = || ranks.chunks_exact(2)
            .map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])));
        for rank in sequence() {
            *offsets.get_mut(rank).context("Invalid rank index")? += 1;
            length += 1 + usize::from(rank >= 64) + usize::from(rank >= 8192);
        }
        let mut pos = 0;
        for count in &mut offsets {
            let end = pos + *count;
            *count = pos;
            pos = end;
        }
        put(&mut out, length as u64);
        ensure!(out.len() + length <= expected, "Oversized rank column");
        for rank in sequence() {
            let cursor = &mut offsets[rank];
            put(&mut out, 2 * rank as u64 + u64::from(bits[*cursor]));
            *cursor += 1;
        }
    }
    ensure!(src.is_empty() && out.len() == expected, "Invalid rank column length");
    Ok(out)
}

// Match ASCII digit runs and the recorder's eight-digit lowercase hex
// spelling. Everything else, including binary data, is a literal fragment.
fn tokens(line: &[u8]) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut pos = 0;
    std::iter::from_fn(move || {
        let start = pos + line[pos..].iter().position(u8::is_ascii_digit)?;
        let rest = &line[start..];
        let hex = rest.starts_with(b"0x") && rest.len() >= 10
            && rest[2..10].iter().all(|&b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        pos = start + if hex { 10 } else { rest.iter().take_while(|b| b.is_ascii_digit()).count() };
        Some(start..pos)
    })
}

fn shape(line: &[u8]) -> Vec<u8> {
    let mut key = Vec::with_capacity(line.len());
    let mut pos = 0;
    for span in tokens(line) {
        key.extend_from_slice(&line[pos..span.start]);
        key.push(0);
        pos = span.end;
    }
    key.extend_from_slice(&line[pos..]);
    key
}

// A field is either an unsigned delta column, optionally zero padded,
// a hex column, or a stream of exact tokens for mixed/long spellings.
fn field_width(values: &[&[u8]]) -> u8 {
    if values.iter().all(|v| v.starts_with(b"0x")) { return HEX; }
    if values.iter().any(|v| v.len() > 19 || v.starts_with(b"0x")) { return LITERAL; }
    if values.iter().all(|v| v.len() == 1 || v[0] != b'0') { return 0; }
    let width = values[0].len();
    if values.iter().all(|v| v.len() == width) { width as u8 } else { LITERAL }
}

fn encode_field(values: &[&[u8]], out: &mut Vec<u8>) -> Result<()> {
    let width = field_width(values);
    let mut data = Vec::new();
    let mut previous = 0u64;
    for &value in values {
        if width == LITERAL {
            append(&mut data, value);
            continue;
        }
        let (digits, base) = if width == HEX { (&value[2..], 16) } else { (value, 10) };
        let current = u64::from_str_radix(std::str::from_utf8(digits)?, base)?;
        let delta = current.wrapping_sub(previous);
        put(&mut data, (delta << 1) ^ 0u64.wrapping_sub(delta >> 63));
        previous = current;
    }
    out.push(width);
    append(out, &data);
    Ok(())
}

fn encode_template(lines: &[&[u8]], out: &mut Vec<u8>, budget: &mut usize) -> Result<bool> {
    if lines.len() < 5 { return Ok(false); }
    let first = lines[0];
    let spans: Vec<_> = tokens(first).collect();
    // Bound temporary references for unusually wide or frequent rows.
    if spans.len() > (1 << 21) / lines.len() { return Ok(false); }
    let mut columns = vec![Vec::new(); spans.len()];
    for &line in lines {
        for (column, span) in columns.iter_mut().zip(tokens(line)) {
            column.push(&line[span]);
        }
    }
    let changed: Vec<_> = spans.into_iter().zip(columns)
        .filter(|(_, values)| values.iter().any(|v| *v != values[0]))
        .collect();
    if changed.len() > *budget { return Ok(false); }
    *budget -= changed.len();
    put(out, changed.len() as u64);
    let mut pos = 0;
    for (span, _) in &changed {
        append(out, &first[pos..span.start]);
        pos = span.end;
    }
    append(out, &first[pos..]);
    for (_, values) in changed {
        encode_field(&values, out)?;
    }
    Ok(true)
}

// Assign dictionary numbers only to repeated rows, in first-seen order.
// A zero reference consumes a new row without retaining it for later use.
fn collect_lines<'a>(mut src: &'a [u8], shared: bool, out: &mut Vec<u8>) -> Result<Vec<&'a [u8]>> {
    let mut layout = Vec::new();
    let mut lines = Vec::new();
    let mut lookup = HashMap::new();
    let mut order = Vec::new();
    let mut repeated = Vec::new();
    while !src.is_empty() {
        let item = sized(&mut src)?;
        put(&mut layout, item.len() as u64);
        for line in item.split(|&b| b == b'\n') {
            ensure!(lines.len() < MAX_ROWS && order.len() < MAX_ROWS, "Too many text rows");
            if shared {
                let id = *lookup.entry(line).or_insert(lines.len());
                if id == lines.len() {
                    lines.push(line);
                    repeated.push(0);
                } else {
                    repeated[id] = 1;
                }
                order.push(id as u32);
            } else {
                lines.push(line);
            }
        }
    }
    append(out, &layout);
    let mut next = 0;
    for id in &mut repeated {
        if *id != 0 {
            next += 1;
            *id = next;
        }
    }
    let mut indices = Vec::new();
    for id in order {
        put(&mut indices, repeated[id as usize]);
    }
    append(out, &indices);
    Ok(lines)
}

pub(super) fn encode_lines(src: &[u8], shared: bool, extra: bool, attrs: bool) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let lines = collect_lines(src, shared, &mut out)?;
    let compact;
    let lines = if extra {
        compact = super::literals::compact_rows(&lines, &mut out, attrs)?;
        compact.iter().map(Vec::as_slice).collect()
    } else { lines };
    let mut keys = HashMap::new();
    let mut groups: Vec<Vec<&[u8]>> = vec![Vec::new()];
    let mut order = Vec::with_capacity(lines.len());
    let mut key_bytes = 0;
    for &line in &lines {
        let group = if line.len() > MAX_LINE || line.contains(&0) {
            0
        } else {
            let key = shape(line);
            if let Some(&id) = keys.get(&key) {
                id
            } else if keys.len() == MAX_TEMPLATES || key_bytes + key.len() > 16 << 20 {
                0
            } else {
                let id = groups.len();
                key_bytes += key.len();
                keys.insert(key, id);
                groups.push(Vec::new());
                id
            }
        };
        if group != 0 { groups[group].push(line); }
        order.push(group);
    }
    drop(keys);
    let mut budget = MAX_FIELDS;
    let mut count = 0;
    let mut templates = Vec::new();
    let mut tags = vec![0; groups.len()];
    for (id, group) in groups.into_iter().enumerate().skip(1) {
        if encode_template(&group, &mut templates, &mut budget)? {
            count += 1;
            tags[id] = count;
        }
        ensure!(templates.len() <= LIMIT, "Templates too large");
    }
    put(&mut out, count);
    out.extend_from_slice(&templates);
    let mut sequence = Vec::new();
    for &id in &order {
        put(&mut sequence, tags[id]);
    }
    append(&mut out, &sequence);
    for (line, id) in lines.into_iter().zip(order) {
        if tags[id] == 0 {
            ensure!(out.len() + line.len() < LIMIT, "Text literals too large");
            out.extend_from_slice(line);
            out.push(b'\n');
        }
    }
    Ok(out)
}

struct Field<'a> {
    width: u8,
    input: &'a [u8],
    previous: u64,
}

impl Field<'_> {
    fn emit(&mut self, dest: &mut &mut [u8]) -> Result<()> {
        if self.width == LITERAL {
            let token = sized(&mut self.input)?;
            ensure!(!token.is_empty(), "Empty text field");
            dest.write_all(token)?;
        } else {
            let delta = get(&mut self.input)?;
            self.previous = self.previous.wrapping_add((delta >> 1) ^ 0u64.wrapping_sub(delta & 1));
            if self.width == HEX {
                let value = u32::try_from(self.previous)?;
                write!(dest, "0x{value:08x}")?;
            } else {
                let width = self.width as usize;
                write!(dest, "{:0width$}", self.previous)?;
            }
        }
        Ok(())
    }
}

struct Template<'a> {
    pieces: Vec<&'a [u8]>,
    fields: Vec<Field<'a>>,
}

impl<'a> Template<'a> {
    fn read(src: &mut &'a [u8], budget: &mut usize) -> Result<Self> {
        let count = number(src)?;
        ensure!(count <= *budget && count <= MAX_LINE && count <= src.len() / 3,
            "Invalid text field count");
        *budget -= count;
        let mut pieces = Vec::new();
        let mut size = 0;
        for _ in 0..=count {
            let piece = sized(src)?;
            size += piece.len();
            ensure!(size <= MAX_LINE, "Oversized template");
            pieces.push(piece);
        }
        let mut fields = Vec::new();
        for _ in 0..count {
            let width = take(src, 1)?[0];
            ensure!(matches!(width, 0..=19 | HEX | LITERAL), "Invalid text field type");
            let input = sized(src)?;
            ensure!(!input.is_empty(), "Missing text field");
            fields.push(Field { width, input, previous: 0 });
        }
        Ok(Self { pieces, fields })
    }

    fn emit(&mut self, dest: &mut &mut [u8]) -> Result<()> {
        dest.write_all(self.pieces[0])?;
        for (field, piece) in self.fields.iter_mut().zip(&self.pieces[1..]) {
            field.emit(dest)?;
            dest.write_all(piece)?;
        }
        Ok(())
    }
}

pub(super) fn decode_lines(mut src: &[u8], expected: usize, shared: bool, extra: bool, attrs: bool) -> Result<Vec<u8>> {
    let mut layout = sized(&mut src)?;
    let mut indices = sized(&mut src)?;
    ensure!(layout.len() <= expected && indices.is_empty() != shared, "Invalid text layout");
    let mut total = layout.len();
    let mut lengths = layout;
    while !lengths.is_empty() {
        let n = number(&mut lengths)?;
        ensure!(n <= expected - total, "Text item exceeds column");
        total += n;
    }
    ensure!(total == expected, "Wrong text layout length");
    let mut side = [&[][..]; 3];
    let mut last = [0u64; 3];
    if extra { for column in &mut side { *column = sized(&mut src)?; } }
    let mut tails = if attrs {
        ensure!(get(&mut src)? == super::literals::ATTR_PREFIX, "Missing entity attributes");
        sized(&mut src)?
    } else { &[] };
    let count = number(&mut src)?;
    ensure!(count <= MAX_TEMPLATES && count <= src.len() / 2 && count <= expected,
        "Invalid text template count");
    let mut budget = MAX_FIELDS;
    let mut templates = Vec::new();
    for _ in 0..count {
        templates.push(Template::read(&mut src, &mut budget)?);
    }
    let mut tags = sized(&mut src)?;
    let mut out = vec![0; expected];
    let mut pos = 0;
    let mut rows = 0;
    let mut refs: Vec<Range<usize>> = Vec::new();
    while !layout.is_empty() {
        let before = layout;
        let length = number(&mut layout)?;
        let prefix = before.len() - layout.len();
        out[pos..pos + prefix].copy_from_slice(&before[..prefix]);
        pos += prefix;
        let end = pos + length;
        loop {
            rows += 1;
            ensure!(rows <= MAX_ROWS, "Too many text rows");
            let id = if shared { number(&mut indices)? } else { 0 };
            ensure!(id <= refs.len() + 1, "Invalid text row reference");
            if id > 0 && id <= refs.len() {
                let range = refs[id - 1].clone();
                ensure!(range.len() <= end - pos, "Text reference exceeds item");
                out.copy_within(range.clone(), pos);
                pos += range.len();
            } else {
                let start = pos;
                let tag = number(&mut tags)?;
                let mut dest = &mut out[pos..end];
                if tag == 0 {
                    let len = memchr::memchr(b'\n', src).context("Truncated literal row")?;
                    dest.write_all(&src[..len])?;
                    src = &src[len + 1..];
                } else {
                    let template = templates.get_mut(tag - 1).context("Invalid text template")?;
                    template.emit(&mut dest)?;
                }
                pos = end - dest.len();
                if extra && out[start..pos].contains(&127) {
                    let mut row = out[start..pos].to_vec();
                    if attrs {
                        super::literals::restore_attrs(&mut row, &mut tails, end - start)?;
                    }
                    pos = start + super::literals::restore_row(&row, &mut out[start..end],
                        &mut side, &mut last)?;
                }
                if id != 0 { refs.push(start..pos); }
            }
            if pos == end { break; }
            out[pos] = b'\n';
            pos += 1;
        }
    }
    ensure!(tails.is_empty() && side.iter().all(|s| s.is_empty()), "Trailing extra text fields");
    ensure!(tags.is_empty() && indices.is_empty() && src.is_empty() && pos == expected,
        "Trailing text data");
    ensure!(templates.iter().all(|t| t.fields.iter().all(|f| f.input.is_empty())),
        "Trailing text fields");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(index: usize, raw: &[u8]) -> Result<Vec<u8>> {
        let filtered = encode(index, raw)?;
        assert_eq!(decode(index, &filtered, raw.len())?, raw);
        assert_eq!(encode(index, raw)?, filtered);
        assert!(decode(index, &filtered, raw.len() - 1).is_err());
        assert!(decode(index, &filtered, raw.len() + 1).is_err());
        assert!(decode(index, &filtered[..filtered.len() - 1], raw.len()).is_err());
        let mut extra = filtered.clone();
        extra.push(0);
        assert!(decode(index, &extra, raw.len()).is_err());
        Ok(filtered)
    }

    #[test]
    fn rank_lanes_reset_per_item_and_cross_varint_boundaries() -> Result<()> {
        let mut codes = Vec::new();
        for rank in (0..=8192).rev() {
            put(&mut codes, 2 * rank);
        }
        for rank in [8192, 64, 3, 64, 8192, 0] {
            put(&mut codes, 2 * rank + 1);
        }
        let mut raw = Vec::new();
        append(&mut raw, &codes);
        append(&mut raw, b"");
        append(&mut raw, &[0, 2, 1, 3, 2, 0]);
        round_trip(12, &raw)?;
        assert!(encode(12, &[1, 2]).is_err());
        assert!(decode(12, &[2, 1, 2, 0, 0], 2).is_err());
        assert!(decode(12, &[2, 1, 0, 1, 0], 2).is_err());
        Ok(())
    }

    #[test]
    fn literal_rows_shared_rows_and_numeric_spellings() -> Result<()> {
        let mut raw = Vec::new();
        append(&mut raw, b"");
        append(&mut raw, b"\n\nfirst\n\xff\0tail\n");
        for i in 0u64..20 {
            let line = format!("row {i} {:04} 0x{:08x} 9 {:020} {}\n",
                40 - i, u32::MAX - i as u32, i, if i == 0 { "01" } else { "123" });
            let mut item = line.into_bytes();
            item.extend_from_slice(b"first\n\xff\0tail\n\n");
            append(&mut raw, &item);
        }
        append(&mut raw, &vec![b'2'; MAX_LINE + 1]);
        for index in [23, 42] {
            let encoded = round_trip(index, &raw)?;
            let mut input = &encoded[..];
            sized(&mut input)?;
            let refs = sized(&mut input)?;
            assert_eq!(refs.is_empty(), index == 23);
            assert!(number(&mut input)? > 0);
        }
        Ok(())
    }

    #[test]
    fn refuses_bad_lengths_and_forward_references() -> Result<()> {
        for index in [12, 23, 42] {
            assert!(decode(index, &[0xff; 10], 12).is_err());
            assert!(decode(index, &[0], usize::MAX).is_err());
            assert!(encode(index, &[0x80, 0]).is_err());
        }
        let raw = [1, b'x', 1, b'x'];
        let mut encoded = encode(42, &raw)?;
        let mut src = encoded.as_slice();
        sized(&mut src)?;
        let n = number(&mut src)?;
        assert_eq!(n, 2);
        let offset = encoded.len() - src.len();
        encoded[offset] = 2;
        assert!(decode(42, &encoded, raw.len()).is_err());
        // An overlarge field count cannot trigger a corresponding allocation.
        let mut bad = vec![1, 0, 0, 1];
        put(&mut bad, u64::MAX);
        assert!(decode(23, &bad, 1).is_err());
        assert!(decode(23, &[1, 0, 0, 0, 1, 1], 1).is_err());
        assert!(encode(11, &raw).is_err());
        Ok(())
    }
}
