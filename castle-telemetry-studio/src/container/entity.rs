//! Group recurring lines across at most eight length-prefixed fields
//! blocks. The grouping keys are encoder hints only. Reconstruction
//! uses the exact original gaps, line order, and verbatim non-entity bytes.
use super::{COMPRESSED_BLOCK, delta::{get, put}};
use anyhow::{Context, Result, ensure};
use std::{cmp::Reverse, collections::HashMap, io::Write};

const LIMIT: usize = 8 * (COMPRESSED_BLOCK + 4);
const MAX_LANES: usize = 65536;
// Eight integer columns, three pairs of decimal flags and magnitudes,
// then attribute IDs and attribute values. All histories restart per chunk.
const PREDICTED_COLUMNS: usize = 16;
const LOG_COLUMNS: usize = PREDICTED_COLUMNS + 2;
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
fn number(src: &[u8], id: usize) -> Option<(u32, u8, usize)> {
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
    Some((magnitude, scale | if signed { 128 } else { 0 }, n + usize::from(signed)))
}

// Integer subtraction wraps before ZigZag encoding, including for raw
// attribute bits. No floating-point arithmetic is needed to invert it.
fn difference(dst: &mut Vec<u8>, previous: &mut u32, value: u32) {
    let d = value.wrapping_sub(*previous);
    put(dst, u64::from((d << 1) ^ 0u32.wrapping_sub(d >> 31)));
    *previous = value;
}

fn restore(src: &mut &[u8], previous: &mut u32) -> Result<u32> {
    let code = u32::try_from(get(src)?)?;
    *previous = previous.wrapping_add((code >> 1) ^ 0u32.wrapping_sub(code & 1));
    Ok(*previous)
}

struct History {
    integers: [u32; 8],
    decimals: [[u32; 256]; 3],
    positions: [u8; 3],
    attributes: [u32; 512],
}

impl Default for History {
    fn default() -> Self {
        Self {
            integers: [0; 8],
            decimals: [[0; 256]; 3],
            positions: [0; 3],
            attributes: [0; 512],
        }
    }
}

impl History {
    // Predict the nth decimal from the same position in an earlier line.
    // Wrapping positions and shared attribute slots bound the history size.
    fn decimal(&mut self, kind: usize) -> &mut u32 {
        let index = self.positions[kind];
        self.positions[kind] = index.wrapping_add(1);
        &mut self.decimals[kind][usize::from(index)]
    }

    fn attribute(&mut self, id: u32) -> &mut u32 {
        &mut self.attributes[id as usize % 512]
    }
}

#[derive(Default)]
struct Values {
    history: History,
    columns: [Vec<u8>; PREDICTED_COLUMNS],
    codes: Vec<u8>,
}

// Most commas do not introduce a predicted field. Select one possible
// key before doing the full comparison, including for partial rows.
fn numeric_field(src: &[u8]) -> Option<(usize, &[u8])> {
    if src.first() == Some(&21) { return Some((10, &src[1..])); }
    let id = match src.get(2)? {
        b'f' => 0, b'i' => 1, b'c' => 3, b'd' => 4, b's' => 5, b'u' => 6, b'a' => 7,
        b'b' if src.starts_with(KEYS[2]) => 2,
        b'b' if src.starts_with(KEYS[8]) => 8,
        b'b' => 9,
        _ => return None,
    };
    Some((id, src.strip_prefix(KEYS[id])?))
}

impl Values {
    fn add(&mut self, row: &[u8]) -> Option<()> {
        self.history.positions = [0; 3];
        let mut src = row;
        let mut start = 0;
        while let Some((&b, tail)) = src.split_first() {
            let at = row.len() - src.len();
            let field = src;
            src = tail;
            match b {
                4 | 5 => { get(&mut src).ok()?; continue; }
                23 | 24 => {
                    let id = u32::try_from(get(&mut src).ok()?).ok()?;
                    let raw = u32::try_from(get(&mut src).ok()?).ok()?;
                    put(&mut self.columns[14], u64::from(id));
                    difference(&mut self.columns[15], self.history.attribute(id), raw);
                    self.codes.extend_from_slice(&row[start..=at]);
                    start = row.len() - src.len();
                    continue;
                }
                6..=8 | 11 | 12 | 25..=30 => return None,
                b',' | 21 => {}
                _ => continue,
            }
            let Some((id, data)) = numeric_field(field) else { continue };
            let Some((value, flags, width)) = number(data, id) else { continue };
            if id < 8 {
                difference(&mut self.columns[id], &mut self.history.integers[id], value);
            } else {
                let i = 8 + 2 * (id - 8);
                self.columns[i].push(flags);
                difference(&mut self.columns[i + 1], self.history.decimal(id - 8), value);
            }
            self.codes.extend_from_slice(&row[start..at]);
            self.codes.push(TAGS[id]);
            src = &data[width..];
            start = row.len() - src.len();
        }
        self.codes.extend_from_slice(&row[start..]);
        Some(())
    }
}

// In a Log the decimal and the hexadecimal bits of a property often
// encode the same single-precision value. Keep the literal if either
// spelling is unusual, or if the printed precision lost even one bit.
const PROPERTY: &[u8] = br#""status":"ok","type":16,"raw_bits":"0x"#;

fn property(field: &[u8]) -> Option<(u32, u8, usize)> {
    let body = field.strip_prefix(PROPERTY)?;
    let bits = body.get(..8)?;
    if !bits.iter().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b)) { return None; }
    let raw = u32::from_str_radix(std::str::from_utf8(bits).ok()?, 16).ok()?;
    let token = body[8..].strip_prefix(br#"","value":"#)?;
    let (magnitude, flags, width) = number(token, 10)?;
    if token.get(width) != Some(&b'}') { return None; }
    let parsed = std::str::from_utf8(&token[..width]).ok()?.parse::<f32>().ok()?;
    if !parsed.is_finite() || parsed.to_bits() != raw { return None; }
    Some((magnitude, flags, field.len() - token.len() + width))
}

// At this stage 23 and 24 no longer have inline operands. The operands
// of 4 and 5 still need to be skipped, even if a byte looks like a tag.
fn logged_properties(codes: &[u8]) -> Option<[Vec<u8>; 3]> {
    let (mut flags, mut magnitudes, mut output) = (Vec::new(), Vec::new(), Vec::new());
    let mut previous = [0; 256];
    let mut position = 0u8;
    let mut src = codes;
    let mut start = 0;
    while let Some((&b, tail)) = src.split_first() {
        let at = codes.len() - src.len();
        src = tail;
        match b {
            4 | 5 => { get(&mut src).ok()?; }
            b'\n' => position = 0,
            31 => return None,
            b'"' => {
                let Some((value, sign, width)) = property(&codes[at..]) else { continue };
                flags.push(sign);
                difference(&mut magnitudes, &mut previous[usize::from(position)], value);
                position = position.wrapping_add(1);
                output.extend_from_slice(&codes[start..at]);
                output.push(31);
                start = at + width;
                src = &codes[start..];
            }
            _ => {}
        }
    }
    output.extend_from_slice(&codes[start..]);
    Some([flags, magnitudes, output])
}

// Adjacent updates to one actor, drawing page, or function tend to have
// identical fields. Grouping unrelated lines merely costs extra bytes.
fn lane_key(row: &[u8], include_sorted: bool) -> Option<(u8, u32)> {
    // Earlier exports sorted the keys of rebased actors. Group those lines
    // separately from native rows with the same UID, preserving both layouts.
    if include_sorted && row.starts_with(b"{\"allocation_cookie\":")
        && memchr::memmem::find(row, b",\"event\":\"entity\"").is_some()
    {
        let pos = memchr::memmem::rfind(row, KEYS[6])?;
        return Some((15, digits(&row[pos + KEYS[6].len()..])?.0));
    }
    let event = row.strip_prefix(b"{\"event\":\"")?.split(|&b| b == b'"').next()?;
    let (kind, key): (u8, &[u8]) = match event {
        b"entity" => (0, KEYS[6]),
        b"visual_tree" => (1, KEYS[6]),
        b"display_tree" => (2, b",\"first\":"),
        b"screen_tree" => (3, b",\"first\":"),
        b"camera_state" => return Some((4, 0)),
        b"call_enter" => (5, b",\"name_id\":"),
        b"call_exit" => (6, b",\"name_id\":"),
        b"display_text" => (7, b",\"node\":"),
        b"attack_tree" => (8, b",\"first\":"),
        b"input_state" => return Some((9, 0)),
        b"key_queries" => return Some((10, 0)),
        b"player_name" => return Some((11, 0)),
        b"tick_begin" => return Some((12, 0)),
        b"tick_end" => return Some((13, 0)),
        b"sound" => return Some((14, 0)),
        _ => return None,
    };
    let pos = memchr::memmem::rfind(row, key)?;
    let (number, _) = digits(&row[pos + key.len()..])?;
    Some((kind, number))
}

pub(super) fn encode(text: &[u8]) -> Option<Vec<u8>> {
    encode_with(text, false)
}

/// Optional compression trial for previously exported selections. Both
/// layouts use the existing lane commands and the same decoder.
pub(crate) fn regroup(text: &[u8]) -> Option<Vec<u8>> {
    encode_with(text, true)
}

fn encode_with(text: &[u8], include_sorted: bool) -> Option<Vec<u8>> {
    if text.is_empty() || text.len() > LIMIT { return None; }
    let mut ids = HashMap::new();
    let mut lanes: Vec<(usize, u8, Vec<&[u8]>)> = Vec::new();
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
            let Some(key) = lane_key(row, include_sorted) else { continue };
            let id = *ids.entry(key).or_insert(lanes.len());
            if id == lanes.len() {
                if lanes.len() == MAX_LANES { return None; }
                lanes.push((id, key.0, Vec::new()));
            }
            let lane = &mut lanes[id].2;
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
    // Place similar lines together. Only the encoder needs to sort them.
    lanes.sort_unstable_by_key(|(id, kind, rows)| (*kind, Reverse(rows.len()), *id));
    let mut ranks = vec![0; lanes.len()];
    for (rank, (id, _, lane)) in lanes.into_iter().enumerate() {
        ranks[id] = rank;
        let mut size = 0;
        for row in lane {
            values.add(row)?;
            size += row.len();
        }
        put(&mut lengths, size as u64);
    }
    let mut commands = order.as_slice();
    let mut ranked = Vec::with_capacity(order.len());
    while !commands.is_empty() {
        let c = get(&mut commands).ok()?;
        put(&mut ranked, 2 * ranks[(c >> 1) as usize] as u64 + (c & 1));
    }
    let mut out = Vec::new();
    // A zero decoded length is impossible in the original entity format.
    put(&mut out, 0);
    let mut extra = None;
    if let Some(packed) = super::writes::encode(&rest)
        && let Some([flags, magnitudes, codes]) = logged_properties(&values.codes)
    {
        put(&mut out, 0);
        rest = packed;
        extra = Some([flags, magnitudes]);
        values.codes = codes;
    }
    put(&mut out, text.len() as u64);
    for col in [gaps, ranked, lengths, rest].into_iter().chain(values.columns) {
        append(&mut out, &col);
    }
    if let Some(columns) = extra {
        for col in columns { append(&mut out, &col); }
    }
    out.extend_from_slice(&values.codes);
    (out.len() < text.len()).then_some(out)
}

fn restore_values(mut src: &[u8], size: usize, predicted: bool, logged: bool) -> Result<Vec<u8>> {
    let mut columns: [&[u8]; LOG_COLUMNS] = [&[]; LOG_COLUMNS];
    let count = if logged { LOG_COLUMNS } else if predicted { PREDICTED_COLUMNS } else { TAGS.len() };
    let mut properties = [0; 256];
    let mut position = 0u8;
    for col in &mut columns[..count] { *col = column(&mut src)?; }
    let mut history = History::default();
    let mut pair = Vec::with_capacity(10);
    let mut out = vec![0; size];
    let mut dst = out.as_mut_slice();
    let codes = src;
    let mut start = 0;
    while let Some((&b, tail)) = src.split_first() {
        let at = codes.len() - src.len();
        src = tail;
        if b == b'\n' {
            history.positions = [0; 3];
            position = 0;
            continue;
        }
        if logged && b == 31 {
            let flags = take(&mut columns[16], 1)?[0];
            let scale = flags & 127;
            ensure!(scale <= 9, "Invalid property precision");
            let value = restore(&mut columns[17], &mut properties[usize::from(position)])?;
            position = position.wrapping_add(1);
            let sign = if flags & 128 != 0 { "-" } else { "" };
            let token = if scale == 0 {
                format!("{sign}{value}")
            } else {
                let base = 10u32.pow(scale.into());
                format!("{sign}{}.{:0width$}", value / base, value % base, width = scale as usize)
            };
            let v = token.parse::<f32>()?;
            ensure!(v.is_finite(), "Invalid property value");
            dst.write_all(&codes[start..at])?;
            dst.write_all(PROPERTY)?;
            write!(dst, r#"{:08x}","value":{token}"#, v.to_bits())?;
            start = codes.len() - src.len();
            continue;
        }
        if predicted && matches!(b, 23 | 24) {
            let id = u32::try_from(get(&mut columns[14])?)?;
            let raw = restore(&mut columns[15], history.attribute(id))?;
            dst.write_all(&codes[start..=at])?;
            pair.clear();
            put(&mut pair, u64::from(id));
            put(&mut pair, u64::from(raw));
            dst.write_all(&pair)?;
            start = codes.len() - src.len();
            continue;
        }
        if matches!(b, 4 | 5 | 23 | 24) {
            skip(b, &mut src)?;
            continue;
        }
        if !matches!(b, 6..=8 | 11 | 12 | 25..=30) { continue; }
        let id = TAGS.iter().position(|&tag| tag == b).context("Unknown entity tag")?;
        dst.write_all(&codes[start..at])?;
        dst.write_all(KEYS[id])?;
        if id < 8 {
            let value = if predicted {
                restore(&mut columns[id], &mut history.integers[id])?
            } else {
                u32::try_from(get(&mut columns[id])?)?
            };
            write!(dst, "{value}")?;
        } else {
            let i = if predicted { 8 + 2 * (id - 8) } else { id };
            let flags = take(&mut columns[i], 1)?[0];
            let scale = flags & 127;
            ensure!(scale <= 9, "Invalid entity precision");
            if flags & 128 != 0 { dst.write_all(b"-")?; }
            let value = if predicted {
                restore(&mut columns[i + 1], history.decimal(id - 8))?
            } else {
                u32::from_le_bytes(take(&mut columns[i], 4)?.try_into()?)
            };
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
    let first = get(&mut input)?;
    let predicted = first == 0;
    let second = if predicted { get(&mut input)? } else { first };
    let logged = second == 0;
    let len = usize::try_from(if logged { get(&mut input)? } else { second })?;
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
    let expanded;
    if logged {
        expanded = super::writes::decode(rest, len - size)?;
        rest = &expanded;
    }
    let data = restore_values(input, size, predicted, logged)?;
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
    fn predicted_keys_match_only_complete_fields() {
        for (id, key) in KEYS.iter().enumerate() {
            let field = [*key, b"123"].concat();
            assert_eq!(numeric_field(&field), Some((id, b"123".as_slice())));
            for i in 0..key.len() {
                assert!(numeric_field(&key[..i]).is_none());
            }
        }
        assert!(numeric_field(b",\"body_offset_z\":1").is_none());
    }

    #[test]
    fn exact_order_duplicates_and_opaque_lengths() {
        let data = example();
        let packed = encode(&data).unwrap();
        assert_eq!(packed[0], 0);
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
    fn regroup_recognises_sorted_actors_with_binary_attribute_operands() {
        let actor = b"{\"allocation_cookie\":3,\"attrs\":[\x17\x0a\x19,\x18\x1a\x0a],\"event\":\"entity\",\"frame\":4,\"uid\":9}\n";
        let other = b"{\"allocation_cookie\":3,\"event\":\"appearance\",\"uid\":9}\n";
        assert_eq!(lane_key(actor, false), None);
        assert_eq!(lane_key(actor, true), Some((15, 9)));
        assert_eq!(lane_key(br#"{"event":"entity","uid":9}"#, true), Some((0, 9)));
        assert_eq!(lane_key(other, true), None);
        let mut input = Vec::new();
        block(&mut input, &actor.repeat(8));
        block(&mut input, other);
        block(&mut input, &actor.repeat(8));
        assert!(encode(&input).is_none());
        let packed = regroup(&input).unwrap();
        assert_eq!(decode(&packed, input.len()).unwrap(), input);
        assert!(decode(&packed, input.len() - 1).is_err());
    }

    #[test]
    fn regroup_preserves_native_rows_and_interleaved_log_writes() {
        let native = example();
        assert_eq!(regroup(&native), encode(&native));
        let mut body = Vec::new();
        for i in 0..32 {
            writeln!(body, r#"{{"event":"entity","uid":7,"frame":{i}}}"#).unwrap();
            writeln!(body, r#"{{"event":"attribute_writes","values":[[{i},75000000,7,"move",[16,1073741824],[16,1065353216]]]}}"#).unwrap();
            writeln!(body, r#"{{"allocation_cookie":2,"event":"entity","frame":{i},"uid":7}}"#).unwrap();
        }
        let mut input = Vec::new();
        block(&mut input, &body);
        let ordinary = encode(&input).unwrap();
        let regrouped = regroup(&input).unwrap();
        assert_eq!(&regrouped[..2], &[0, 0]);
        assert!(regrouped.len() < ordinary.len());
        for packed in [ordinary, regrouped] {
            assert_eq!(decode(&packed, input.len()).unwrap(), input);
        }
    }

    #[test]
    fn log_columns_keep_signed_zero_mismatches_and_literal_tags() {
        let mut rows = Vec::new();
        for i in 0..80 {
            writeln!(rows, r#"{{"event":"attribute_writes","values":[[{i},75000000,9,"move",[16,1073741824],[16,1065353216]]]}}"#).unwrap();
            writeln!(rows, r#"{{"event":"entity","uid":7,"frame":{i},"x":{{"status":"ok","type":16,"raw_bits":"0x80000000","value":-0.000}},"y":{{"status":"ok","type":16,"raw_bits":"0x3f800001","value":1}}}}"#).unwrap();
        }
        let mut data = Vec::new();
        block(&mut data, &rows);
        let packed = encode(&data).unwrap();
        assert_eq!(&packed[..2], &[0, 0]);
        assert!(packed.contains(&31));
        assert_eq!(decode(&packed, data.len()).unwrap(), data);
        assert!(logged_properties(&[31]).is_none());
        assert_eq!(logged_properties(&[4, 31]).unwrap()[2], [4, 31]);
        let mut input = &packed[2..];
        get(&mut input).unwrap();
        for _ in 0..20 { column(&mut input).unwrap(); }
        let flags = column(&mut input).unwrap();
        assert_eq!(flags, &[131u8; 80]);
        let at = packed.len() - input.len() - flags.len();
        let mut bad = packed;
        bad[at] = 10;
        assert!(decode(&bad, data.len()).is_err());
    }

    #[test]
    fn legacy_columns_remain_readable() {
        // Pre-predictor chunks stored the ID directly, interleaved the
        // decimal flags and little-endian magnitude, and kept attribute
        // operands inline (including 10, which is not a line ending here).
        let row = b"{\"event\":\"entity\",\"uid\":3,\"v\":{\x15-0.10},\"a\":\x17\x0a\x1e}\n";
        let codes = b"{\"event\":\"entity\"\x1a,\"v\":{\x1e},\"a\":\x17\x0a\x1e}\n";
        let expected = row.repeat(3);
        let mut packed = Vec::new();
        put(&mut packed, expected.len() as u64);
        append(&mut packed, &[0, 0, 0]);
        append(&mut packed, &[0, 1, 1]);
        append(&mut packed, &[row.len() as u8]);
        append(&mut packed, &[]);
        for i in 0..11 {
            append(&mut packed, match i {
                6 => &[3],
                10 => &[130, 10, 0, 0, 0],
                _ => &[],
            });
        }
        packed.extend_from_slice(codes);
        assert_eq!(decode(&packed, expected.len()).unwrap(), expected);
    }

    #[test]
    fn wrapped_positions_and_shared_attribute_slots_are_lossless() {
        let mut body = Vec::new();
        for n in [u32::MAX, 0, 1, 0x8000_0000] {
            write!(&mut body, "{{\"event\":\"entity\",\"uid\":1,\"frame\":{n},\"attrs\":[").unwrap();
            for (marker, id) in [(23, 1), (24, 513), (23, 1)] {
                body.push(marker);
                put(&mut body, id);
                put(&mut body, u64::from(n ^ id as u32));
            }
            body.extend_from_slice(b"],\"x\":[");
            for i in 0..260 {
                write!(&mut body, "{{\x15{}}},", n.wrapping_add(i)).unwrap();
            }
            body.extend_from_slice(b"{\x15-0.000000001}]}\n");
        }
        let mut data = Vec::new();
        block(&mut data, &body);
        let packed = encode(&data).unwrap();
        assert_eq!(decode(&packed, data.len()).unwrap(), data);
        let mut oversized = b"\xff\xff\xff\xff\x10".as_slice();
        assert!(restore(&mut oversized, &mut 0).is_err());
    }

    #[test]
    fn corrupt_lanes_and_columns_are_rejected() {
        let data = example();
        let packed = encode(&data).unwrap();
        for n in 0..packed.len() {
            assert!(decode(&packed[..n], data.len()).is_err());
        }
        let mut src = packed.as_slice();
        assert_eq!(get(&mut src).unwrap(), 0);
        get(&mut src).unwrap();
        for i in 0..4 + PREDICTED_COLUMNS {
            let part = column(&mut src).unwrap();
            if !matches!(i, 0 | 1 | 2 | 12 | 14 | 16 | 18 | 19) { continue; }
            assert!(!part.is_empty());
            let at = packed.len() - src.len() - part.len();
            let mut bad = packed.clone();
            if matches!(i, 0 | 18 | 19) {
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
