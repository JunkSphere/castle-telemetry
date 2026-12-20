//! Codec 3 preconditions gameplay bytes before Zstandard. Each of three columns
//! (qpc, seq, tick) is a ULEB128 byte length followed by ZigZag ULEB128 deltas.
//! Values start from zero in every block and wrap modulo 2^64. In the remaining
//! body, bytes 1..=3 stand for the entire comma-prefixed key and decimal value.
//! Unrecognised bytes, including fields split across blocks, stay literal.
use super::COMPRESSED_BLOCK;
use anyhow::{Context, Result, bail, ensure};
use std::io::Write;

const KEYS: [&[u8]; 3] = [b",\"qpc\":", b",\"seq\":", b",\"tick\":"];

pub(super) fn put(dst: &mut Vec<u8>, mut n: u64) {
    while n >= 128 {
        dst.push(n as u8 | 128);
        n >>= 7;
    }
    dst.push(n as u8);
}

pub(super) fn get(src: &mut &[u8]) -> Result<u64> {
    let mut value = 0;
    for shift in (0..=63).step_by(7) {
        let (&byte, rest) = src.split_first().context("Truncated metadata integer")?;
        *src = rest;
        ensure!(shift != 63 || byte <= 1, "Metadata integer overflow");
        value |= u64::from(byte & 127) << shift;
        if byte < 128 {
            ensure!(shift == 0 || byte != 0, "Overlong metadata integer");
            return Ok(value);
        }
    }
    bail!("Oversized metadata integer")
}

// Only replace canonical unsigned decimals that we can reproduce exactly.
fn decimal(src: &[u8]) -> Option<(u64, usize)> {
    let mut value = 0u64;
    for (i, &b) in src.iter().take(21).enumerate() {
        if matches!(b, b',' | b'}') && i > 0 {
            return Some((value, i));
        }
        if !b.is_ascii_digit() || (i > 0 && src[0] == b'0') {
            return None;
        }
        value = value.checked_mul(10)?.checked_add(u64::from(b - b'0'))?;
    }
    None
}

pub(super) fn encode(raw: &[u8]) -> Option<Vec<u8>> {
    if raw.is_empty() || raw.len() > COMPRESSED_BLOCK || memchr::memchr3(1, 2, 3, raw).is_some() {
        return None;
    }
    let mut prev = [0u64; 3];
    let mut fields: [Vec<u8>; 3] = Default::default();
    let mut body = Vec::with_capacity(raw.len());
    let mut start = 0;
    for pos in memchr::memchr_iter(b',', raw) {
        let tail = &raw[pos..];
        let id = match tail.get(2).copied() {
            Some(b'q') => 0,
            Some(b's') => 1,
            Some(b't') => 2,
            _ => continue,
        };
        let Some((value, width)) = tail.strip_prefix(KEYS[id]).and_then(decimal) else {
            continue;
        };
        let delta = value.wrapping_sub(prev[id]);
        put(&mut fields[id], (delta << 1) ^ (0u64.wrapping_sub(delta >> 63)));
        prev[id] = value;
        body.extend_from_slice(&raw[start..pos]);
        body.push(id as u8 + 1);
        start = pos + KEYS[id].len() + width;
    }
    if start == 0 {
        return None;
    }
    body.extend_from_slice(&raw[start..]);
    let len = body.len() + fields.iter().map(Vec::len).sum::<usize>();
    let mut encoded = Vec::with_capacity(len + 12);
    for field in &fields {
        put(&mut encoded, field.len() as u64);
        encoded.extend_from_slice(field);
    }
    encoded.extend_from_slice(&body);
    (encoded.len() < raw.len()).then_some(encoded)
}

pub(super) fn decode(mut input: &[u8], raw: usize) -> Result<Vec<u8>> {
    ensure!(
        (1..=COMPRESSED_BLOCK).contains(&raw) && input.len() <= raw,
        "Invalid metadata block size"
    );
    let mut prev = [0u64; 3];
    let mut fields: [&[u8]; 3] = [&[]; 3];
    for field in &mut fields {
        let len = usize::try_from(get(&mut input)?)?;
        let (column, rest) = input.split_at_checked(len).context("Truncated metadata column")?;
        *field = column;
        input = rest;
    }
    // Write through a fixed slice so even malformed expansions cannot grow it.
    let mut bytes = vec![0; raw];
    let mut dst = bytes.as_mut_slice();
    let mut start = 0;
    for pos in memchr::memchr3_iter(1, 2, 3, input) {
        let id = usize::from(input[pos] - 1);
        dst.write_all(&input[start..pos])?;
        let n = get(&mut fields[id])?;
        let value = prev[id].wrapping_add((n >> 1) ^ (0u64.wrapping_sub(n & 1)));
        prev[id] = value;
        dst.write_all(KEYS[id])?;
        write!(dst, "{value}")?;
        start = pos + 1;
    }
    dst.write_all(&input[start..])?;
    ensure!(dst.is_empty(), "Wrong metadata expansion length");
    ensure!(fields.iter().all(|f| f.is_empty()), "Unused metadata values");
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_format_and_backward_clock() {
        let raw = br#", "event":"x","seq":1,"qpc":3,"tick":0,"qpc":2}"#;
        let packed = b"\x02\x06\x01\x01\x02\x01\x00, \"event\":\"x\"\x02\x01\x03\x01}";
        assert_eq!(encode(raw).unwrap().as_slice(), packed);
        assert_eq!(decode(packed, raw.len()).unwrap().as_slice(), raw);
    }

    #[test]
    fn arbitrary_fragments_round_trip() {
        let data = concat!(
            "raw 雪,\"tick\":9223372036854775808,\"seq\":18446744073709551615,",
            "\"qpc\":18446744073709551616,\"tick\":0,\"seq\":0,\"qpc\":-1,",
            "\"seq\":012,\"seq\":1.5,\"seq\":3e2,\"qpc\":1234567890123,\"tick\":42}"
        ).as_bytes();
        assert!(encode(data).is_some());
        for i in 0..=data.len() {
            for fragment in [&data[..i], &data[i..]] {
                if let Some(packed) = encode(fragment) {
                    assert_eq!(decode(&packed, fragment.len()).unwrap(), fragment);
                }
            }
        }
        for marker in 1..=3 {
            let mut bad = data.to_vec();
            bad.push(marker);
            assert!(encode(&bad).is_none());
        }
        assert!(encode(&[]).is_none());
        assert!(encode(&vec![0; COMPRESSED_BLOCK + 1]).is_none());
    }

    #[test]
    fn rejects_invalid_columns_and_expansion() {
        for bad in [
            b"\x04\x01".as_slice(),
            b"\x80\x00\x00\x00",
            b"\x00\x00\x00\x02",
            b"\x01\x80\x00\x00\x01",
            b"\x02\x00\x00\x00\x00\x01",
        ] {
            assert!(decode(bad, 8).is_err());
        }
        let overflow = b"\x0a\xff\xff\xff\xff\xff\xff\xff\xff\xff\x02\x00\x00\x01";
        assert!(decode(overflow, 26).is_err());
        let block = b"\x01\x02\x00\x00\x01";
        assert_eq!(decode(block, 8).unwrap().as_slice(), b",\"qpc\":1");
        for len in [0, 7, 9, COMPRESSED_BLOCK + 1] {
            assert!(decode(block, len).is_err());
        }
    }
}
