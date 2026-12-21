//! Predict preorder depths of literal nodes from their matrix identities.
//! Each dictionary entry has a last depth and a contextual depth indexed
//! by the preceding literal's depth. New entries borrow these histories
//! from their symbol. Explicit parent indices and sparse corrections pass
//! through verbatim. All histories reset at the beginning of a group.
use super::{LIMIT, number, take};
use super::super::{adaptive, artopt, density};
use anyhow::{Result, ensure};

const MATRIX: usize = 38;
const SLOTS: usize = 1 << 16;
const EXPLICIT: u8 = 255;

fn part<'a>(src: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = number(src)?;
    take(src, n)
}

fn slot(id: usize, depth: u8) -> usize {
    let key = id as u32 ^ (u32::from(depth) * 19831);
    (key.wrapping_mul(2654435761) >> 16) as usize
}

fn transform(
    mut data: &[u8], mut matrix: &[u8], dir: &[u8], count: usize, inverse: bool,
) -> Result<Vec<u8>> {
    ensure!(data.len() <= LIMIT && matrix.len() <= LIMIT, "Oversized literal depth input");
    let (rows, _, _) = density::layout(dir, count)?;
    let required = adaptive::DRAW | artopt::DEPTH;
    ensure!(rows.iter().all(|&(flags, _)| flags & required == required),
        "Expected predicted depths and literal matrices");
    let table = part(&mut matrix)?;
    let mut keys = part(&mut matrix)?;
    let mut counts = part(&mut matrix)?;
    ensure!(table.len() % MATRIX == 0 && table.len() / MATRIX <= 1 << 18,
        "Invalid depth matrix table");
    let entries = table.as_chunks::<MATRIX>().0;
    let mut last = vec![EXPLICIT; entries.len()];
    let mut symbols = vec![0; SLOTS];
    let mut by_id = vec![EXPLICIT; SLOTS];
    let mut by_symbol = vec![EXPLICIT; SLOTS];
    let mut previous = 0;
    let mut out = Vec::with_capacity(data.len());

    for _ in 0..count {
        let before = data;
        let size = number(&mut data)?;
        out.extend_from_slice(&before[..before.len() - data.len()]);
        let mut row = take(&mut data, size)?;
        let literals = number(&mut counts)?;
        ensure!(literals <= size && literals <= keys.len(), "Invalid literal depth count");
        for _ in 0..literals {
            let id = number(&mut keys)?;
            ensure!(id < entries.len(), "Missing depth matrix");
            let byte = take(&mut row, 1)?[0];
            if byte == EXPLICIT {
                out.push(EXPLICIT);
                out.extend_from_slice(take(&mut row, 2)?);
                continue;
            }
            let entry = &entries[id];
            let symbol = u16::from_le_bytes([entry[0], entry[1]]) as usize;
            let a = slot(id, previous);
            let b = slot(symbol, previous);
            let (context, fallback) = if last[id] == EXPLICIT {
                (by_symbol[b], symbols[symbol])
            } else {
                (by_id[a], last[id])
            };
            let predicted = if context == EXPLICIT { fallback } else { context };
            // Residues are in 0..255. The explicit marker stays unambiguous.
            let shift = if inverse { predicted } else { EXPLICIT - predicted };
            let value = ((u16::from(byte) + u16::from(shift)) % 255) as u8;
            out.push(value);
            previous = if inverse { value } else { byte };
            last[id] = previous;
            symbols[symbol] = previous;
            by_id[a] = previous;
            by_symbol[b] = previous;
        }
        out.extend_from_slice(row);
    }
    ensure!(data.is_empty() && keys.is_empty() && counts.is_empty(), "Extra depth inputs");
    Ok(out)
}

pub(super) fn encode(data: &[u8], matrix: &[u8], dir: &[u8], count: usize) -> Result<Vec<u8>> {
    transform(data, matrix, dir, count, false)
}

pub(super) fn decode(data: &[u8], matrix: &[u8], dir: &[u8], count: usize) -> Result<Vec<u8>> {
    transform(data, matrix, dir, count, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (Vec<u8>, Vec<u8>) {
        let mut dir = vec![0, 68, 68];
        dir.resize(23, 0);
        let mut table = vec![76];
        table.extend([0; MATRIX]);
        table.extend([0; MATRIX]);
        table[1 + MATRIX + 4] = 42; // A new matrix for the same symbol.
        table.extend([6, 0, 0, 1, 1, 0, 0, 2, 3, 3]);
        (dir, table)
    }

    #[test]
    fn predicts_across_members_and_preserves_explicit_and_corrected_parents() -> Result<()> {
        let (dir, matrix) = fixture();
        let raw = [5, 254, 254, 254, 7, 2, 5, 255, 8, 1, 0, 254];
        let packed = encode(&raw, &matrix, &dir, 2)?;
        assert_eq!(packed, [5, 254, 0, 0, 7, 2, 5, 255, 8, 1, 1, 0]);
        assert_eq!(decode(&packed, &matrix, &dir, 2)?, raw);
        for n in 0..packed.len() {
            assert!(decode(&packed[..n], &matrix, &dir, 2).is_err());
        }
        Ok(())
    }

    #[test]
    fn rejects_missing_depth_keys_and_partial_explicit_parents() {
        let (mut dir, mut matrix) = fixture();
        let raw = [3, 1, 2, 3, 3, 4, 5, 6];
        assert!(decode(&[3, 1, 2, 255, 3, 4, 5, 6], &matrix, &dir, 2).is_err());
        matrix[78] = 2;
        assert!(decode(&raw, &matrix, &dir, 2).is_err());
        matrix[78] = 0;
        dir[1] &= !artopt::DEPTH;
        assert!(encode(&raw, &matrix, &dir, 2).is_err());
    }
}
