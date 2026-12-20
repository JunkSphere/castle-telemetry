//! Group mode 8. Runs of literal nodes and unchanged back distances are
//! common. A changed distance often returns to its old value just after a
//! subtree, so remember the last non-run step within the current member.
use super::{COMPRESSED_BLOCK, LIMIT, MEMBERS, take};
use crate::container::delta::{get, put};
use anyhow::{Result, ensure};

const MAX_STEP: u64 = 2 * (COMPRESSED_BLOCK / 88) as u64;

pub(super) fn encode(data: &[u8], lengths: &[usize]) -> Option<Vec<u8>> {
    if data.len() > LIMIT || lengths.len() > MEMBERS { return None; }
    let mut src = data;
    let mut out = Vec::new();
    for &len in lengths {
        if len > COMPRESSED_BLOCK { return None; }
        let mut row = take(&mut src, len).ok()?;
        let mut previous = 0u64;
        while let Some(&tag) = row.first() {
            if tag < 2 {
                let count = row.iter().take_while(|&&b| b == tag).count();
                put(&mut out, (count as u64 - 1) * 4 + u64::from(tag));
                row = &row[count..];
            } else {
                let code = get(&mut row).ok()?;
                if !(2..=MAX_STEP).contains(&code) { return None; }
                let high = if code == (previous ^ 1) { 0 } else { code - 1 };
                put(&mut out, high * 4 + 2);
                previous = code;
            }
            if out.len() >= data.len() { return None; }
        }
    }
    (src.is_empty() && out.len() < data.len()).then_some(out)
}

pub(super) fn decode(mut data: &[u8], lengths: &[usize]) -> Result<Vec<u8>> {
    ensure!(lengths.len() <= MEMBERS && lengths.iter().all(|&n| n <= COMPRESSED_BLOCK),
        "Invalid drawing reference lengths");
    let size = lengths.iter().sum::<usize>();
    ensure!(data.len() < size && size <= LIMIT, "Invalid packed drawing reference size");
    let mut out = Vec::with_capacity(size);
    for &len in lengths {
        let end = out.len() + len;
        let mut previous = 0u64;
        while out.len() < end {
            let token = get(&mut data)?;
            let high = token >> 2;
            match token & 3 {
                tag @ (0 | 1) => {
                    ensure!(high < (end - out.len()) as u64, "Invalid drawing reference run");
                    out.resize(out.len() + high as usize + 1, tag as u8);
                }
                2 => {
                    let code = if high == 0 { previous ^ 1 } else { high + 1 };
                    ensure!((2..=MAX_STEP).contains(&code), "Invalid drawing reference step");
                    put(&mut out, code);
                    previous = code;
                }
                _ => anyhow::bail!("Unknown drawing reference tag"),
            }
        }
        ensure!(out.len() == end, "Incorrect drawing reference length");
    }
    ensure!(data.is_empty(), "Trailing drawing references");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_steps_reverse_and_restart_at_each_member() -> Result<()> {
        let refs = [1, 1, 1, 6, 0, 0, 0, 7, 1, 6, 1, 1, 1, 7, 0, 0, 0];
        let lengths = [10, 0, 7];
        let packed = encode(&refs, &lengths).unwrap();
        assert_eq!(packed, [9, 22, 8, 2, 1, 2, 9, 26, 8]);
        assert_eq!(decode(&packed, &lengths)?, refs);
        let mut bad = packed;
        bad[7] = 2;
        assert!(decode(&bad, &lengths).is_err());
        let mut wide = vec![1; 100];
        put(&mut wide, 200);
        put(&mut wide, 201);
        let packed = encode(&wide, &[wide.len()]).unwrap();
        assert_eq!(decode(&packed, &[wide.len()])?, wide);
        Ok(())
    }

    #[test]
    fn bad_runs_and_spurious_tokens_are_rejected() {
        assert!(encode(&[1, 2], &[2]).is_none());
        assert!(encode(&[1, 1, 1, 1], &[3]).is_none());
        assert!(decode(&[12], &[3]).is_err());
        assert!(decode(&[3], &[8]).is_err());
        assert!(decode(&[8, 8], &[3]).is_err());
        assert!(decode(&[2], &[5]).is_err());
        assert!(decode(&[0x80], &[5]).is_err());
        assert!(decode(&[8], &[COMPRESSED_BLOCK + 1]).is_err());
    }
}
