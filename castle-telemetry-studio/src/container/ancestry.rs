//! Store preorder depths in place of the scene member's wrapping u16 parent
//! deltas. A member may begin partway through a tree, so no state crosses
//! the member boundary and unknown parents are always stored literally.
use super::COMPRESSED_BLOCK;
use anyhow::{Context, Result, ensure};

const LITERAL: u8 = 255;

#[derive(Default)]
struct Path {
    // Strictly increasing one-based node indices, at most 254 entries.
    ancestors: Vec<u16>,
    index: usize,
}

impl Path {
    fn advance(&mut self, depth: u8) {
        self.index += 1;
        if depth == LITERAL {
            // A missing parent says nothing about the known prefix. Keep it
            // available for later siblings, but never guess this node's depth.
            return;
        }
        if depth == 0 {
            self.index = 1;
        }
        self.ancestors.truncate(usize::from(depth));
        if depth < LITERAL - 1 && let Ok(index) = u16::try_from(self.index) {
            self.ancestors.push(index);
        }
    }
}

pub(super) fn encode(parents: &[u8]) -> Option<Vec<u8>> {
    if parents.is_empty() || parents.len() > COMPRESSED_BLOCK || parents.len() % 2 != 0 {
        return None;
    }
    let mut path = Path::default();
    let mut parent = 0u16;
    let mut size = parents.len() / 2;
    let mut out = Vec::with_capacity(parents.len());
    for &step in parents.as_chunks::<2>().0 {
        parent = parent.wrapping_add(u16::from_le_bytes(step));
        let depth = if parent == 0 {
            0
        } else if let Ok(i) = path.ancestors.binary_search(&parent) {
            (i + 1) as u8
        } else {
            // Every node already needs one token. Only literals cost extra.
            size += 2;
            if size >= parents.len() {
                return None;
            }
            LITERAL
        };
        out.push(depth);
        if depth == LITERAL {
            out.extend(parent.to_le_bytes());
        }
        path.advance(depth);
    }
    Some(out)
}

pub(super) fn decode(mut input: &[u8], limit: usize) -> Result<Vec<u8>> {
    let packed = input.len();
    let limit = limit.min(COMPRESSED_BLOCK);
    ensure!(packed > 0 && packed < limit, "Invalid ancestry column size");
    let mut out = Vec::with_capacity((2 * packed).min(limit));
    let mut path = Path::default();
    let mut previous = 0u16;
    while let Some((&depth, rest)) = input.split_first() {
        ensure!(out.len() + 2 <= limit, "Oversized ancestry column");
        input = rest;
        let parent = match depth {
            0 => 0,
            LITERAL => {
                let (bytes, tail) = input.split_first_chunk::<2>().context("Short literal parent")?;
                input = tail;
                let value = u16::from_le_bytes(*bytes);
                ensure!(value != 0, "Invalid literal root");
                value
            }
            d => *path.ancestors.get(usize::from(d) - 1).context("Invalid drawing depth")?,
        };
        path.advance(depth);
        // The tree resets the path, but only the member resets the delta.
        out.extend(parent.wrapping_sub(previous).to_le_bytes());
        previous = parent;
    }
    ensure!(out.len() > packed, "Uncompressed ancestry column");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(parents: &[u16]) -> Vec<u8> {
        let mut raw = Vec::new();
        let mut last = 0;
        for &p in parents {
            raw.extend(p.wrapping_sub(last).to_le_bytes());
            last = p;
        }
        let packed = encode(&raw).unwrap();
        assert!(packed.len() < raw.len());
        assert_eq!(decode(&packed, raw.len()).unwrap(), raw);
        assert!(decode(&packed, raw.len() - 1).is_err());
        packed
    }

    #[test]
    fn sibling_depths_and_repeated_roots() {
        assert_eq!(round_trip(&[0, 1, 2, 2, 1, 5, 0, 1, 1]), [0, 1, 2, 2, 1, 2, 0, 1, 1]);
    }

    #[test]
    fn partial_first_tree_and_missing_parents_keep_absolute_indices() {
        let partial = [0x1234, 0x1234, 0xffff, 0, 1, 1, 3, 0, 1, 1, 1];
        let wire = [255, 52, 18, 255, 52, 18, 255, 255, 255, 0, 1, 1, 2, 0, 1, 1, 1];
        for _ in 0..2 {
            assert_eq!(round_trip(&partial), wire);
        }
        // Node 2 is already off the path. Later node 5 is still addressable.
        assert_eq!(round_trip(&[0, 1, 1, 2, 3, 5, 1, 6, 7]),
            [0, 1, 1, 255, 2, 0, 2, 3, 1, 255, 6, 0, 2]);
    }

    #[test]
    fn deep_nodes_escape_then_return_to_a_known_ancestor() {
        let mut parents: Vec<u16> = (0..=256).collect();
        parents.extend([254, 1, 0, 1]);
        let wire = round_trip(&parents);
        assert_eq!(&wire[254..], &[254, 255, 255, 0, 255, 0, 1, 254, 1, 0, 1]);
        let mut wide = vec![1u16; 65_538];
        wide[0] = 0;
        wide.extend([0, 1]);
        round_trip(&wide);
    }

    #[test]
    fn malformed_or_unprofitable_columns() {
        for raw in [&[][..], &[0], &[1, 0], &[5, 0, 251, 255]] {
            assert!(encode(raw).is_none());
        }
        for packed in [&[][..], &[1], &[0, 2], &[0, 255], &[0, 255, 1],
            &[0, 1, 1, 255, 0, 0], &[255, 5, 0, 0]]
        {
            assert!(decode(packed, 64).is_err());
        }
        assert!(decode(&[0, 1, 1], 5).is_err());
        assert!(decode(&[0], 0).is_err());
    }
}
