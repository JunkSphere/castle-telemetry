//! Optional preprocessing of one scene text body. The first ULEB is its
//! original byte length. Seven byte-length-prefixed ZigZag columns follow,
//! then the body. Clock and scene markers retain their original meaning.
use super::{COMPRESSED_BLOCK, delta::{get, put}};
use anyhow::{Context, Result, ensure};
use std::io::Write;

const KEYS: [&[u8]; 7] = [
    b",\"call_id\":", b",\"parent_call_id\":", b",\"duration_qpc\":",
    b",\"native_update_counter\":", b",\"begin_qpc\":", b",\"attribute_qpc\":",
    b",\"snapshot_qpc\":",
];
// Reserve control bytes other than JSON whitespace and the scene markers.
const FIRST: u8 = 14;
const LAST: u8 = FIRST + KEYS.len() as u8 - 1;
const FLOAT: u8 = LAST + 1;
const INTEGER: u8 = FLOAT + 1;
const ATTR_FLOAT: u8 = INTEGER + 1;
const ATTR_INT: u8 = ATTR_FLOAT + 1;
const RAW: &[u8] = b"\"raw_bits\":\"0x";
const TYPE_FLOAT: &[u8] = b"\",\"status\":\"ok\",\"type\":16,\"value\":";
const TYPE_INT: &[u8] = b"\",\"status\":\"ok\",\"type\":4,\"value\":";

// Accept canonical decimal integers only. A clock or drawing marker may
// immediately follow a number whose original delimiter was a comma.
fn unsigned(src: &[u8]) -> Option<(u64, &[u8])> {
    let end = src.iter().take(21).position(|b| !b.is_ascii_digit())?;
    if end == 0 || (end > 1 && src[0] == b'0') { return None; }
    let (digits, rest) = src.split_at(end);
    Some((std::str::from_utf8(digits).ok()?.parse().ok()?, rest))
}

fn counter(src: &[u8]) -> Option<(usize, u64, &[u8])> {
    let id = match *src.get(2)? {
        b'c' => 0, b'p' => 1, b'd' => 2, b'n' => 3, b'b' => 4, b'a' => 5, b's' => 6,
        _ => return None,
    };
    let (value, rest) = unsigned(src.strip_prefix(KEYS[id])?)?;
    matches!(rest.first().copied(), Some(b',' | b'}' | 1..=5)).then_some((id, value, rest))
}

// The decimal stays verbatim, including sign, exponent and trailing zeroes.
// Only suppress raw_bits if parsing those exact bytes reproduces every bit.
fn bits(marker: u8, src: &[u8]) -> Option<u32> {
    let end = src.iter().take(33).position(|&b| b == b'}')?;
    let value = std::str::from_utf8(&src[..end]).ok()?;
    if marker == INTEGER {
        return Some(value.parse::<i32>().ok()? as u32);
    }
    let number = value.parse::<f32>().ok()?;
    number.is_finite().then_some(number.to_bits())
}

fn property(src: &[u8]) -> Option<(u8, &[u8])> {
    let (hex, tail) = src.strip_prefix(RAW)?.split_at_checked(8)?;
    if !hex.iter().all(|&b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) { return None; }
    let recorded = u32::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?;
    let (marker, value) = if let Some(value) = tail.strip_prefix(TYPE_FLOAT) {
        (FLOAT, value)
    } else {
        (INTEGER, tail.strip_prefix(TYPE_INT)?)
    };
    (bits(marker, value)? == recorded).then_some((marker, value))
}

fn attribute(src: &[u8]) -> Option<(u8, u64, u64, &[u8])> {
    let (id, rest) = unsigned(src.strip_prefix(b"[")?)?;
    let (marker, value) = if let Some(value) = rest.strip_prefix(b",1,16,") {
        (ATTR_FLOAT, value)
    } else {
        (ATTR_INT, rest.strip_prefix(b",1,4,")?)
    };
    let (raw, rest) = unsigned(value)?;
    if id > u32::MAX as u64 || raw > u32::MAX as u64 { return None; }
    Some((marker, id, raw, rest.strip_prefix(b"]")?))
}

pub(super) fn encode(text: &[u8]) -> Option<Vec<u8>> {
    if text.is_empty() || text.len() > COMPRESSED_BLOCK { return None; }
    let mut cols: [Vec<u8>; KEYS.len()] = Default::default();
    let mut prev = [0u64; KEYS.len()];
    let mut body = Vec::with_capacity(text.len());
    let mut input = text;
    let mut start = 0;
    while let Some((&b, tail)) = input.split_first() {
        let at = text.len() - input.len();
        let src = input;
        input = tail;
        match b {
            4 | 5 => { get(&mut input).ok()?; continue; }
            FIRST..=ATTR_INT => return None,
            b',' => {
                let Some((id, value, rest)) = counter(src) else { continue };
                let delta = value.wrapping_sub(prev[id]);
                prev[id] = value;
                put(&mut cols[id], (delta << 1) ^ 0u64.wrapping_sub(delta >> 63));
                body.extend_from_slice(&text[start..at]);
                body.push(FIRST + id as u8);
                input = rest;
            }
            b'"' => {
                let Some((marker, rest)) = property(src) else { continue };
                body.extend_from_slice(&text[start..at]);
                body.push(marker);
                input = rest;
            }
            b'[' => {
                let Some((marker, id, raw, rest)) = attribute(src) else { continue };
                body.extend_from_slice(&text[start..at]);
                body.push(marker);
                put(&mut body, id);
                put(&mut body, raw);
                input = rest;
            }
            _ => continue,
        }
        start = text.len() - input.len();
    }
    if start == 0 { return None; }
    body.extend_from_slice(&text[start..]);
    let mut packed = Vec::with_capacity(body.len() + cols.iter().map(Vec::len).sum::<usize>() + 32);
    put(&mut packed, text.len() as u64);
    for col in cols {
        put(&mut packed, col.len() as u64);
        packed.extend_from_slice(&col);
    }
    packed.extend_from_slice(&body);
    (packed.len() < text.len()).then_some(packed)
}

pub(super) fn decode(mut input: &[u8], limit: usize) -> Result<Vec<u8>> {
    let packed = input.len();
    let len = usize::try_from(get(&mut input)?)?;
    ensure!(packed < len && len <= limit.min(COMPRESSED_BLOCK), "Invalid field block size");
    let mut cols: [&[u8]; KEYS.len()] = [&[]; KEYS.len()];
    for col in &mut cols {
        let n = usize::try_from(get(&mut input)?)?;
        let (field, tail) = input.split_at_checked(n).context("Truncated field column")?;
        *col = field;
        input = tail;
    }
    let mut prev = [0u64; KEYS.len()];
    let mut output = vec![0; len];
    let mut dst = output.as_mut_slice();
    let body = input;
    let mut start = 0;
    while let Some((&b, tail)) = input.split_first() {
        let at = body.len() - input.len();
        input = tail;
        if matches!(b, 4 | 5) {
            // A drawing length can contain any of the field marker bytes.
            get(&mut input)?;
            continue;
        }
        if !(FIRST..=ATTR_INT).contains(&b) { continue; }
        dst.write_all(&body[start..at])?;
        match b {
            FIRST..=LAST => {
                let id = usize::from(b - FIRST);
                let code = get(&mut cols[id])?;
                prev[id] = prev[id].wrapping_add((code >> 1) ^ 0u64.wrapping_sub(code & 1));
                dst.write_all(KEYS[id])?;
                write!(dst, "{}", prev[id])?;
            }
            FLOAT | INTEGER => {
                let raw = bits(b, input).context("Invalid property number")?;
                dst.write_all(RAW)?;
                write!(dst, "{raw:08x}")?;
                dst.write_all(if b == FLOAT { TYPE_FLOAT } else { TYPE_INT })?;
            }
            _ => {
                let id = u32::try_from(get(&mut input)?)?;
                let raw = u32::try_from(get(&mut input)?)?;
                let ty = if b == ATTR_FLOAT { 16 } else { 4 };
                write!(dst, "[{id},1,{ty},{raw}]")?;
            }
        }
        start = body.len() - input.len();
    }
    dst.write_all(&body[start..])?;
    ensure!(dst.is_empty() && cols.iter().all(|c| c.is_empty()), "Unused field data or wrong length");
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(text: &[u8]) -> Vec<u8> {
        let packed = encode(text).unwrap();
        assert_eq!(decode(&packed, text.len()).unwrap(), text);
        packed
    }

    #[test]
    fn counters_are_independent_and_wrap() {
        let text = br#","call_id":3,"call_id":2}"#;
        let packed = round_trip(text);
        assert_eq!(packed, [25, 2, 6, 1, 0, 0, 0, 0, 0, 0, FIRST, FIRST, b'}']);
        let text = concat!(
            r#","parent_call_id":18446744073709551615,"duration_qpc":1,"begin_qpc":100"#,
            r#","attribute_qpc":20,"snapshot_qpc":80,"native_update_counter":9,"call_id":1"#,
            r#","begin_qpc":50,"parent_call_id":0"#, "\x01\x02\x03}"
        );
        round_trip(text.as_bytes());
    }

    #[test]
    fn scene_lengths_are_opaque_and_decimal_text_survives() {
        let mut text = Vec::new();
        for marker in FIRST..=ATTR_INT {
            text.extend([5, marker]);
        }
        // A length of 44 happens to equal the comma in a counter key.
        text.extend_from_slice(b"\x04\x2c\"call_id\":7,\x04\xf8\x08");
        text.extend_from_slice(concat!(
            r#"{"raw_bits":"0x3dcccccd","status":"ok","type":16,"value":0.100000001}"#,
            r#"{"raw_bits":"0x80000000","status":"ok","type":16,"value":-0.00e+0}"#,
            r#"{"raw_bits":"0xffffffff","status":"ok","type":4,"value":-1}"#,
            r#"[[22,1,16,4294967295],[23,1,4,4]]"#
        ).as_bytes());
        let packed = round_trip(&text);
        assert!(packed.len() < text.len() / 2);
        for i in 0..=text.len() {
            for fragment in [&text[..i], &text[i..]] {
                if let Some(packed) = encode(fragment) {
                    assert_eq!(decode(&packed, fragment.len()).unwrap(), fragment);
                }
            }
        }
    }

    #[test]
    fn ambiguous_or_unprofitable_input_is_left_alone() {
        for text in [
            br#"{"raw_bits":"0x80000000","status":"ok","type":16,"value":0}"#.as_slice(),
            br#"{"raw_bits":"0x7f800000","status":"ok","type":16,"value":1e99}"#,
            br#"{"raw_bits":"0xFFFFFFFF","status":"ok","type":4,"value":-1}"#,
            br#","call_id":00,"call_id":18446744073709551616,"call_id":23.5}"#,
            br#"[003,1,16,2],[1,1,4,4294967296]"#,
            b"[1,1,4,1]", b"", b"no fields",
        ] {
            assert!(encode(text).is_none());
        }
        for marker in FIRST..=ATTR_INT {
            let mut bad = br#","call_id":1,"call_id":2}"#.to_vec();
            bad.push(marker);
            assert!(encode(&bad).is_none());
        }
        assert!(encode(b",\"call_id\":1,\"call_id\":2}\x05\x80").is_none());
    }

    #[test]
    fn malformed_fields_and_excess_output_fail() {
        let text = br#","call_id":3,"call_id":2}"#;
        let packed = round_trip(text);
        assert!(decode(&packed, text.len() - 1).is_err());
        for i in 0..packed.len() {
            assert!(decode(&packed[..i], text.len()).is_err());
        }
        for tail in [
            &[4, 128][..], &[5, 128, 0], &[FLOAT, b'}'], &[INTEGER], &[FIRST],
            &[ATTR_INT, 1], &[ATTR_FLOAT, 255, 255, 255, 255, 16, 0],
        ] {
            let mut bad = vec![60, 0, 0, 0, 0, 0, 0, 0];
            bad.extend_from_slice(tail);
            assert!(decode(&bad, 60).is_err());
        }
        let mut extra = packed.clone();
        extra[1] += 1;
        extra.insert(4, 0);
        assert!(decode(&extra, text.len()).is_err());
        let mut short = packed;
        short[0] -= 1;
        assert!(decode(&short, text.len()).is_err());
    }
}
