//! Read-only Steam PAK reader. Container derivation and checksum adapted from
//! Ethan Roseman's MIT-licensed decoder (tools/vendor/LICENSE.ethteck).
//! Only one bounded in-memory ZIP member is accepted. No file is extracted.
use anyhow::{Context, Result, bail, ensure};
use std::io::Read;

pub(super) const LIMIT: usize = 32 * 1024 * 1024;
fn u16_at(data: &[u8], at: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(
        data.get(at..at + 2)
            .context("Short PAK field")?
            .try_into()?,
    ))
}
fn u32_at(data: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        data.get(at..at + 4)
            .context("Short PAK field")?
            .try_into()?,
    ))
}
fn unpack(input: &[u8]) -> Result<(&str, Vec<u8>)> {
    ensure!(
        input.len() <= LIMIT && input.len() >= 52,
        "Invalid PAK length"
    );
    let end = (input.len().saturating_sub(65557)..=input.len() - 22)
        .rev()
        .find(|&i| {
            &input[i..i + 4] == b"PK\x05\x06"
                && i + 22 + usize::from(u16_at(input, i + 20).unwrap_or(0)) == input.len()
        })
        .context("No ZIP directory in PAK")?;
    ensure!(
        u32_at(input, end + 4)? == 0 && u32_at(input, end + 8)? == 0x10001,
        "Expected a single Steam PAK member"
    );
    let central = u32_at(input, end + 16)? as usize;
    ensure!(
        central + 46 <= end && &input[central..central + 4] == b"PK\x01\x02",
        "Invalid PAK directory"
    );
    let name_size = u16_at(input, central + 28)? as usize;
    ensure!(
        name_size <= 256 && central + 46 + name_size <= end,
        "Invalid PAK member name"
    );
    let name = std::str::from_utf8(&input[central + 46..central + 46 + name_size])?;
    let size = u32_at(input, central + 24)? as usize;
    let stored = u32_at(input, central + 20)? as usize;
    let local = u32_at(input, central + 42)? as usize;
    ensure!(
        local + 30 <= central && &input[local..local + 4] == b"PK\x03\x04",
        "Invalid member header"
    );
    ensure!(
        (24..=LIMIT).contains(&size) && size.is_multiple_of(8) && stored <= LIMIT,
        "Unsupported asset size"
    );
    let method = u16_at(input, central + 10)?;
    ensure!(
        u16_at(input, central + 8)? & 1 == 0 && method == u16_at(input, local + 8)?,
        "Unsupported ZIP encoding"
    );
    let offset = local
        + 30
        + usize::from(u16_at(input, local + 26)?)
        + usize::from(u16_at(input, local + 28)?);
    ensure!(
        offset + stored <= central
            && u16_at(input, local + 26)? as usize == name_size
            && &input[local + 30..local + 30 + name_size] == name.as_bytes(),
        "Inconsistent PAK member"
    );
    let packed = &input[offset..offset + stored];
    let mut bytes = Vec::with_capacity(size);
    match method {
        0 => bytes.extend_from_slice(packed),
        8 => {
            flate2::read::DeflateDecoder::new(packed)
                .take(size as u64 + 1)
                .read_to_end(&mut bytes)?;
        }
        _ => bail!("Unsupported PAK compression {method}"),
    }
    ensure!(
        bytes.len() == size && crc32fast::hash(&bytes) == u32_at(input, central + 16)?,
        "PAK member failed its CRC check"
    );
    Ok((name, bytes))
}

// The first 18 bytes of each NREC table are used by the key schedule.
const SEEDS: [[u8; 18]; 4] = [
    [
        0x1b, 0xbf, 0x18, 0xcc, 0x86, 0x5d, 0xf4, 0x25, 0x07, 0xc3, 0xe5, 0xb3, 0xb9, 0x04, 0x5a,
        0x14, 0xd7, 0xfc,
    ],
    [
        0x24, 0x53, 0x4a, 0x1e, 0xda, 0x06, 0x85, 0x5f, 0x7a, 0xc1, 0xb6, 0x8a, 0x76, 0x41, 0x20,
        0xcb, 0x1f, 0xce,
    ],
    [
        0x77, 0x82, 0x1e, 0x54, 0x89, 0xd7, 0x87, 0xb6, 0x05, 0xf9, 0x64, 0xcc, 0x57, 0x0b, 0xcf,
        0x8b, 0xf8, 0xd2,
    ],
    [
        0x5a, 0x8d, 0x84, 0x20, 0x6e, 0x90, 0xfb, 0x91, 0x1f, 0x48, 0xe0, 0xee, 0xc2, 0x03, 0xa2,
        0xaf, 0x60, 0x2f,
    ],
];
const INDEX: [[usize; 4]; 4] = [
    [8, 10, 12, 17],
    [1, 2, 10, 15],
    [0, 9, 12, 16],
    [5, 6, 11, 14],
];
struct Fish([u32; 1042]);
impl Fish {
    fn new(key: &[u8]) -> Self {
        let mut state = Self([0; 1042]);
        for (v, b) in state
            .0
            .iter_mut()
            .zip(include_bytes!("pi.bin").chunks_exact(4))
        {
            *v = u32::from_be_bytes(b.try_into().unwrap());
        }
        for i in 0..18 {
            state.0[i] ^= u32::from_be_bytes(std::array::from_fn(|j| key[(4 * i + j) % key.len()]));
        }
        let mut pair = [0, 0];
        for i in (0..1042).step_by(2) {
            pair = state.transform::<false>(pair);
            state.0[i..i + 2].copy_from_slice(&pair);
        }
        state
    }
    fn transform<const REVERSE: bool>(&self, [mut l, mut r]: [u32; 2]) -> [u32; 2] {
        let key = |i: usize| self.0[if REVERSE { 17 - i } else { i }];
        let s = &self.0[18..];
        for i in 0..16 {
            l ^= key(i);
            let [a, b, c, d] = l.to_be_bytes().map(usize::from);
            r ^= (s[a].wrapping_add(s[256 + b]) ^ s[512 + c]).wrapping_add(s[768 + d]);
            std::mem::swap(&mut l, &mut r);
        }
        [r ^ key(17), l ^ key(16)]
    }
}

pub(super) fn decode(input: &[u8]) -> Result<Vec<u8>> {
    let (name, mut bytes) = unpack(input)?;
    let name = name.to_ascii_uppercase();
    ensure!(name.ends_with(".NREC"), "Expected a Steam NREC asset");
    let hash = name
        .bytes()
        .fold(0u32, |h, b| h.wrapping_mul(37).wrapping_add(u32::from(b)));
    let k = bytes.len() / 16 % 16;
    let mut key = SEEDS[k % 4];
    for (i, b) in INDEX[k / 4].into_iter().zip(hash.to_le_bytes()) {
        key[i] = b;
    }
    let cipher = Fish::new(&key);
    for block in bytes.as_chunks_mut::<8>().0 {
        let [x, y] = cipher.transform::<true>([
            u32::from_le_bytes(block[..4].try_into()?),
            u32::from_le_bytes(block[4..].try_into()?),
        ]);
        block[..4].copy_from_slice(&x.to_le_bytes());
        block[4..].copy_from_slice(&y.to_le_bytes());
    }
    let end = bytes.len() - 4;
    let stored = u32_at(&bytes, end)?;
    let (mut state, mut sum) = (0xd971_u16, 0_u32);
    for &b in bytes[..end].iter().chain(&[0; 4]) {
        let value = u16::from(b) ^ (state >> 8);
        state = state
            .wrapping_add(value)
            .wrapping_mul(0xce6d)
            .wrapping_add(0x58bf);
        sum = sum.wrapping_add(u32::from(value));
    }
    ensure!(stored == sum, "NREC checksum failed");
    if matches!(&bytes[..4], b"PDAG" | b"GADP") {
        return Ok(bytes);
    }
    let start = u32_at(&bytes, 20)? as usize;
    let len = u32_at(&bytes, 16)? as usize;
    ensure!(
        start >= 24 && len >= 12 && start + len <= end,
        "Invalid movie range"
    );
    bytes.copy_within(start..start + len, 0);
    bytes.truncate(len);
    if bytes.starts_with(b"CWS") {
        let mut data = b"FWS".to_vec();
        data.extend_from_slice(&bytes[3..8]);
        flate2::read::ZlibDecoder::new(&bytes[8..])
            .take(LIMIT as u64)
            .read_to_end(&mut data)?;
        ensure!(data.len() <= LIMIT, "Inflated movie too large");
        return Ok(data);
    }
    ensure!(
        bytes.starts_with(b"FWS"),
        "No supported static movie in PAK"
    );
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_block() {
        let fish = Fish::new(&[0; 8]);
        assert_eq!(fish.transform::<false>([0, 0]), [0x4ef99745, 0x6198dd78]);
        assert_eq!(fish.transform::<true>([0x4ef99745, 0x6198dd78]), [0, 0]);
    }
    #[test]
    fn malformed_zip_rejected() {
        for len in [0, 8, 32, 54, 200] {
            assert!(decode(&vec![0; len]).is_err());
        }
    }
}
