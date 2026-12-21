//! A motion change consists of a nine-bit mask and one delta per set bit.
//! Keep the nonzero mask next to its exact delta bytes so recurring motions
//! can match across both columns. An empty run leaves one zero in that same
//! stream and its positive length in the other. Order restarts per group.
use super::super::LIMIT;
use crate::container::delta::{get, put};
use anyhow::{Result, ensure};

fn mask<'a>(input: &mut &'a [u8]) -> Result<(&'a [u8], u32)> {
    let start = *input;
    let bits = get(input)?;
    ensure!(bits < 512, "Invalid motion change mask");
    Ok((&start[..start.len() - input.len()], bits.count_ones()))
}

fn deltas<'a>(input: &mut &'a [u8], count: u32) -> Result<&'a [u8]> {
    let start = *input;
    for _ in 0..count {
        u32::try_from(get(input)?)?;
    }
    Ok(&start[..start.len() - input.len()])
}

fn check_sizes(masks: usize, changes: usize) -> Result<()> {
    ensure!((1..=LIMIT).contains(&masks) && changes <= LIMIT - masks,
        "Invalid motion column lengths");
    Ok(())
}

pub(super) fn encode(mut masks: &[u8], mut patches: &[u8]) -> Result<[Vec<u8>; 2]> {
    check_sizes(masks.len(), patches.len())?;
    let mut runs = Vec::new();
    let mut merged = Vec::new();
    while !masks.is_empty() {
        let (bytes, count) = mask(&mut masks)?;
        merged.extend_from_slice(bytes);
        if count == 0 {
            let extra = masks.iter().take_while(|&&b| b == 0).count();
            masks = &masks[extra..];
            put(&mut runs, (extra + 1) as u64);
        } else {
            merged.extend_from_slice(deltas(&mut patches, count)?);
        }
        ensure!(runs.len() + merged.len() <= LIMIT, "Oversized motion changes");
    }
    ensure!(patches.is_empty(), "Extra motion patches");
    Ok([runs, merged])
}

pub(super) fn decode(
    mut runs: &[u8], mut merged: &[u8], expected_masks: usize, expected_patches: usize,
) -> Result<[Vec<u8>; 2]> {
    check_sizes(expected_masks, expected_patches)?;
    check_sizes(merged.len(), runs.len())?;
    ensure!(expected_patches < merged.len() && runs.len() <= expected_masks,
        "Invalid motion stream sizes");
    let mut masks = Vec::with_capacity(expected_masks);
    let mut patches = Vec::with_capacity(expected_patches);
    while !merged.is_empty() {
        let (bytes, count) = mask(&mut merged)?;
        if count == 0 {
            let n = usize::try_from(get(&mut runs)?)?;
            ensure!(n > 0 && n <= expected_masks - masks.len() && merged.first() != Some(&0),
                "Invalid empty motion run");
            masks.resize(masks.len() + n, 0);
        } else {
            let data = deltas(&mut merged, count)?;
            ensure!(bytes.len() <= expected_masks - masks.len()
                && data.len() <= expected_patches - patches.len(), "Oversized motion entry");
            masks.extend_from_slice(bytes);
            patches.extend_from_slice(data);
        }
    }
    ensure!(runs.is_empty() && masks.len() == expected_masks && patches.len() == expected_patches,
        "Incorrect motion column lengths");
    Ok([masks, patches])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paired_changes_keep_zero_deltas_and_runs_across_members() -> Result<()> {
        let mut masks = vec![0; 128];
        masks.extend([129, 1, 0, 2, 0, 0]);
        let patches = [0, 255, 255, 255, 255, 15, 128, 1];
        let [runs, merged] = encode(&masks, &patches)?;
        assert_eq!(runs, [128, 1, 1, 2]);
        assert_eq!(merged, [0, 129, 1, 0, 255, 255, 255, 255, 15, 0, 2, 128, 1, 0]);
        assert_eq!(decode(&runs, &merged, masks.len(), patches.len())?, [masks.clone(), patches.to_vec()]);
        for n in 0..merged.len() {
            assert!(decode(&runs, &merged[..n], masks.len(), patches.len()).is_err());
        }
        for n in 0..runs.len() {
            assert!(decode(&runs[..n], &merged, masks.len(), patches.len()).is_err());
        }
        Ok(())
    }

    #[test]
    fn all_masks_and_empty_lanes() -> Result<()> {
        let mut masks = Vec::new();
        let mut patches = Vec::new();
        for n in 1u64..512 {
            put(&mut masks, n);
            for bit in 0..n.count_ones() { put(&mut patches, 1 << bit); }
        }
        let [runs, merged] = encode(&masks, &patches)?;
        assert!(runs.is_empty());
        assert_eq!(decode(&runs, &merged, masks.len(), patches.len())?, [masks, patches]);
        assert_eq!(decode(&[3], &[0], 3, 0)?, [vec![0; 3], vec![]]);
        Ok(())
    }

    #[test]
    fn rejects_invalid_runs_and_unknown_patch_layouts() {
        assert!(encode(&[], &[]).is_err());
        assert!(encode(&[128, 4], &[]).is_err());
        assert!(encode(&[0], &[1]).is_err());
        assert!(encode(&[1], &[128, 0]).is_err());
        assert!(encode(&[1], &[255, 255, 255, 255, 16]).is_err());
        assert!(decode(&[2], &[0], 1, 0).is_err());
        assert!(decode(&[0], &[0], 1, 0).is_err());
        assert!(decode(&[1, 1], &[0, 0], 2, 0).is_err());
        assert!(decode(&[1, 1], &[0], 2, 0).is_err());
        assert!(decode(&[1], &[0], usize::MAX, 0).is_err());
        assert!(decode(&[], &[1, 1], 1, usize::MAX).is_err());
        assert!(decode(&[], &[1, 1], 1, 0).is_err());
    }
}
