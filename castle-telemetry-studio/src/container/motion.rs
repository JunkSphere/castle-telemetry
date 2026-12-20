//! Group the changes to each drawing together within a single Demo member.
//! A codec 4 reference inherits its literal's symbol and allocation cookie.
//! Following those references gives both sides the same ordering, with no
//! extra IDs on disk and no dependency on another member or an art pack.
use super::{COMPRESSED_BLOCK, delta::{get, put}};
use anyhow::{Context, Result, ensure};

const MIDDLE: usize = 38; // symbol through the last matrix element
const LITERAL: usize = MIDDLE + 4;

fn word(src: &mut &[u8]) -> Result<u32> {
    let (head, tail) = src.split_at_checked(4).context("Short drawing word")?;
    *src = tail;
    Ok(u32::from_le_bytes(head.try_into()?))
}

fn read_delta(src: &mut &[u8]) -> Result<u32> {
    let z = u32::try_from(get(src)?)?;
    Ok((z >> 1) ^ 0u32.wrapping_sub(z & 1))
}

fn write_delta(dst: &mut Vec<u8>, d: u32) {
    put(dst, u64::from((d << 1) ^ 0u32.wrapping_sub(d >> 31)));
}

// Count changes per literal, recording each change's owner in drawing
// order. Even several references to the same earlier node are unambiguous.
fn chains(count: usize, mut refs: &[u8]) -> Result<(Vec<usize>, Vec<usize>)> {
    let mut owner = Vec::with_capacity(count);
    let mut lengths = Vec::new();
    let mut changes = Vec::new();
    let explicit = !refs.is_empty();
    let mut distance = 0usize;
    for i in 0..count {
        let command = if explicit { get(&mut refs)? } else { 1 };
        if command == 1 {
            owner.push(lengths.len());
            lengths.push(0);
            continue;
        }
        let delta = usize::try_from(command / 2)?;
        distance = if command & 1 == 0 {
            distance.checked_add(delta)
        } else {
            distance.checked_sub(delta)
        }.context("Invalid motion reference")?;
        ensure!((1..=i).contains(&distance), "Motion reference outside member");
        let id = owner[i - distance];
        lengths[id] += 1;
        owner.push(id);
        changes.push(id);
    }
    ensure!(refs.is_empty(), "Trailing motion references");
    Ok((lengths, changes))
}

fn transform(
    parents: &[u8], literal: &[u8], refs: &[u8], mut masks: &[u8], mut patches: &[u8],
    inverse: bool, limit: usize,
) -> Result<[Vec<u8>; 3]> {
    // A node consumes at least 88 hex characters in the final recording.
    // Bound allocations before reading any attacker-controlled counts.
    let count = parents.len() / 2;
    ensure!(count != 0 && parents.len() % 2 == 0 && count <= COMPRESSED_BLOCK / 88,
        "Invalid motion node count");
    let (mut offsets, changes) = chains(count, refs)?;
    let mut size = offsets.len() * LITERAL;
    ensure!(size + changes.len() <= limit, "Oversized motion data");

    let (middle, mut cookies) = literal.split_at_checked(offsets.len() * MIDDLE)
        .context("Short motion literals")?;
    let mut literals = middle.to_vec();
    let mut previous = 0u32;
    let mut keys = Vec::with_capacity(offsets.len());
    for (id, row) in middle.as_chunks::<MIDDLE>().0.iter().enumerate() {
        let clip = row[12] & 1 != 0;
        let cookie = if inverse {
            let value = if clip { previous.wrapping_add(read_delta(&mut cookies)?) } else { 0 };
            literals.extend_from_slice(&value.to_le_bytes());
            value
        } else {
            let value = word(&mut cookies)?;
            if clip {
                write_delta(&mut literals, value.wrapping_sub(previous));
            } else {
                ensure!(value == 0, "Non-clip drawing has an allocation cookie");
            }
            value
        };
        if clip { previous = cookie; }
        if offsets[id] != 0 {
            keys.push((u16::from_le_bytes([row[0], row[1]]), cookie, id));
        }
    }
    ensure!(cookies.is_empty(), "Trailing motion cookies");

    // Prefix sums turn chain lengths into write positions. The ordinal
    // breaks ties for shapes that share both symbol and zero cookie.
    keys.sort_unstable();
    let mut next = 0;
    for (_, _, id) in keys {
        let n = offsets[id];
        offsets[id] = next;
        next += n;
    }
    let mut order = vec![0; changes.len()];
    for (draw, id) in changes.into_iter().enumerate() {
        let grouped = offsets[id];
        offsets[id] += 1;
        if inverse { order[grouped] = draw; } else { order[draw] = grouped; }
    }

    let mut entries = vec![(0u16, 0usize); order.len()];
    let mut words = Vec::new();
    for dst in order {
        let mask = u16::try_from(get(&mut masks)?)?;
        ensure!(mask < 512, "Invalid motion mask");
        size += 1 + usize::from(mask >= 128) + 4 * mask.count_ones() as usize;
        ensure!(size <= limit, "Oversized motion data");
        entries[dst] = (mask, words.len());
        for _ in 0..mask.count_ones() {
            words.push(if inverse { read_delta(&mut patches)? } else { word(&mut patches)? });
        }
    }
    ensure!(masks.is_empty() && patches.is_empty(), "Trailing motion data");
    let mut bits = Vec::with_capacity(entries.len());
    let mut values = Vec::with_capacity(words.len() * 4);
    for (mask, start) in entries {
        put(&mut bits, u64::from(mask));
        for &value in &words[start..start + mask.count_ones() as usize] {
            if inverse {
                values.extend_from_slice(&value.to_le_bytes());
            } else {
                write_delta(&mut values, value);
            }
        }
    }
    Ok([literals, bits, values])
}

pub(super) fn encode(
    parents: &[u8], literal: &[u8], refs: &[u8], masks: &[u8], patches: &[u8],
) -> Option<[Vec<u8>; 3]> {
    transform(parents, literal, refs, masks, patches, false, COMPRESSED_BLOCK).ok()
}

pub(super) fn decode(
    parents: &[u8], literal: &[u8], refs: &[u8], masks: &[u8], patches: &[u8], limit: usize,
) -> Result<[Vec<u8>; 3]> {
    transform(parents, literal, refs, masks, patches, true, limit.min(COMPRESSED_BLOCK))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_references_and_wraps_clip_cookies() -> Result<()> {
        let mut literals = vec![0; 3 * MIDDLE];
        literals[0] = 6;
        literals[12] = 1;
        literals[MIDDLE] = 1;
        literals[MIDDLE + 12] = 1;
        literals[2 * MIDDLE] = 4;
        literals.extend_from_slice(&[255, 255, 255, 255, 3, 0, 0, 0, 0, 0, 0, 0]);
        let parents = [0; 16];
        // A B C A B A C B. Sorted changes are B B C A A.
        let refs = [1, 1, 1, 6, 0, 3, 4, 3];
        let masks = [129, 2, 0, 1, 4, 2];
        let patches: Vec<_> = [0i32, -1, i32::MIN, 17, -2]
            .into_iter().flat_map(i32::to_le_bytes).collect();
        let [lit, bits, data] = encode(&parents, &literals, &refs, &masks, &patches).unwrap();
        assert_eq!(&lit[3 * MIDDLE..], &[1, 8]);
        assert_eq!(bits, [0, 2, 4, 129, 2, 1]);
        assert_eq!(data, [3, 34, 0, 1, 255, 255, 255, 255, 15]);
        let n = literals.len() + masks.len() + patches.len();
        assert_eq!(decode(&parents, &lit, &refs, &bits, &data, n)?,
            [literals, masks.to_vec(), patches]);
        assert!(decode(&parents, &lit, &refs, &bits, &data, n - 1).is_err());
        assert!(decode(&parents, &lit, &refs, &bits, &data[..8], n).is_err());
        Ok(())
    }

    #[test]
    fn implicit_literals_and_bad_columns() -> Result<()> {
        let parents = [0; 2];
        let mut literal = vec![0; LITERAL];
        let [lit, bits, data] = encode(&parents, &literal, &[], &[], &[]).unwrap();
        assert_eq!(lit.len(), MIDDLE);
        assert_eq!(decode(&parents, &lit, &[], &bits, &data, LITERAL)?[0], literal);
        literal[MIDDLE] = 1;
        assert!(encode(&parents, &literal, &[], &[], &[]).is_none());
        for bad in [&[0][..], &[2], &[1, 1], &[3], &[129, 0]] {
            assert!(decode(&parents, &lit, bad, &[], &[], 100).is_err());
        }
        assert!(decode(&parents, &lit, &[], &[0], &[], 100).is_err());
        assert!(decode(&parents, &lit, &[], &[], &[0], 100).is_err());
        assert!(decode(&parents, &literal, &[], &[], &[], 100).is_err());
        assert!(decode(&[0; 4], &lit, &[1, 2], &[128, 4], &[], 100).is_err());
        assert!(decode(&[0; 4], &lit, &[1, 2], &[1], &[255, 255, 255, 255, 16], 100).is_err());
        Ok(())
    }
}
