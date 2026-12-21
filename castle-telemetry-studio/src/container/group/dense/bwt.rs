//! Burrows-Wheeler transform with one implicit end marker, smaller than
//! every byte. The primary index is its position in the full last column.
//! SA-IS sorts the suffixes without materialising the input as wide words.
use anyhow::{Result, ensure};

const MAX: usize = 48 << 20;
const EMPTY: u32 = u32::MAX;

trait Symbols {
    fn symbol(&self, i: usize) -> usize;
}

impl Symbols for [u8] {
    #[inline]
    fn symbol(&self, i: usize) -> usize {
        if i == self.len() { 0 } else { usize::from(self[i]) + 1 }
    }
}

impl Symbols for [u32] {
    #[inline]
    fn symbol(&self, i: usize) -> usize { self[i] as usize }
}

// Sort the suffixes before and after each L-to-S transition. Recompute
// the bucket starts for each sweep so a large recursive alphabet needs
// only one temporary array. Empty slots and suffix zero have no predecessor.
fn induce<T: Symbols + ?Sized>(
    s: &T, small: &[bool], alphabet: usize, order: &[u32], sa: &mut [u32],
) {
    let n = sa.len();
    let mut ptr = vec![0u32; alphabet + 1];
    let reset = |ptr: &mut [u32]| {
        ptr.fill(0);
        for i in 0..n { ptr[s.symbol(i) + 1] += 1; }
        for i in 1..ptr.len() { ptr[i] = ptr[i] + ptr[i - 1]; }
    };
    sa.fill(EMPTY);
    reset(&mut ptr);
    for &start in order.iter().rev() {
        let end = &mut ptr[s.symbol(start as usize) + 1];
        *end -= 1;
        sa[*end as usize] = start;
    }
    reset(&mut ptr);
    for i in 0..n {
        let pos = sa[i];
        if pos == EMPTY || pos == 0 { continue; }
        let prior = (pos - 1) as usize;
        if !small[prior] {
            let start = &mut ptr[s.symbol(prior)];
            sa[*start as usize] = pos - 1;
            *start += 1;
        }
    }
    reset(&mut ptr);
    for i in (0..n).rev() {
        let pos = sa[i];
        if pos == EMPTY || pos == 0 { continue; }
        let prior = (pos - 1) as usize;
        if small[prior] {
            let end = &mut ptr[s.symbol(prior) + 1];
            *end -= 1;
            sa[*end as usize] = pos - 1;
        }
    }
}

fn suffixes<T: Symbols + ?Sized>(s: &T, n: usize, alphabet: usize) -> Vec<u32> {
    if n == 1 { return vec![0]; }
    let mut small = vec![false; n];
    small[n - 1] = true;
    for i in (0..n - 1).rev() {
        let a = s.symbol(i);
        let b = s.symbol(i + 1);
        small[i] = if a == b { small[i + 1] } else { a < b };
    }
    let is_lms = |i: usize| i > 0 && small[i] && !small[i - 1];
    let m = (1..n).filter(|&i| is_lms(i)).count();
    let mut lms = Vec::with_capacity(m);
    for i in 1..n {
        if is_lms(i) { lms.push(i as u32); }
    }
    let mut sa = vec![EMPTY; n];
    induce(s, &small, alphabet, &lms, &mut sa);

    // Two different substrings cannot both reach the unique end marker
    // at the same offset. Compare through the next transition, inclusive.
    let equal = |a: usize, b: usize| {
        let mut j = 0;
        loop {
            if s.symbol(a + j) != s.symbol(b + j) { return false; }
            if j != 0 && (is_lms(a + j) || is_lms(b + j)) {
                return is_lms(a + j) && is_lms(b + j);
            }
            j += 1;
        }
    };
    // LMS positions are never adjacent. Halving their positions gives
    // distinct slots, which compact in place into the reduced string.
    let mut names = vec![0u32; n.div_ceil(2)];
    let mut previous = None;
    let mut name = 0u32;
    for &pos in &sa {
        let i = pos as usize;
        if !is_lms(i) { continue; }
        if let Some(last) = previous && !equal(last, i) { name += 1; }
        previous = Some(i);
        names[i / 2] = name;
    }
    if name as usize + 1 == m {
        for &pos in &lms {
            let id = names[pos as usize / 2];
            // Use the suffix array as scratch while the names are live.
            sa[id as usize] = pos;
        }
        names[..m].copy_from_slice(&sa[..m]);
        names.truncate(m);
    } else {
        for (i, &pos) in lms.iter().enumerate() {
            names[i] = names[pos as usize / 2];
        }
        names.truncate(m);
        names.shrink_to_fit();
        drop(sa);
        let mut order = suffixes(names.as_slice(), m, name as usize + 1);
        for pos in &mut order { *pos = lms[*pos as usize]; }
        names = order;
        sa = vec![EMPTY; n];
    }
    drop(lms);
    induce(s, &small, alphabet, &names, &mut sa);
    sa
}

pub(super) fn encode(input: &[u8]) -> Result<(usize, Vec<u8>)> {
    ensure!(input.len() <= MAX, "Oversized BWT input");
    let sa = suffixes(input, input.len() + 1, 257);
    let mut primary = 0;
    let mut out = Vec::with_capacity(input.len());
    for (row, &pos) in sa.iter().enumerate() {
        if pos == 0 { primary = row; } else { out.push(input[pos as usize - 1]); }
    }
    Ok((primary, out))
}

pub(super) fn decode(input: &[u8], primary: usize) -> Result<Vec<u8>> {
    let n = input.len();
    ensure!(n <= MAX && primary <= n && (primary != 0 || n == 0), "Invalid BWT block");
    let mut start = [0u32; 256];
    for &b in input { start[b as usize] += 1; }
    let mut pos = 1; // Row zero is the suffix containing just the marker.
    for count in &mut start {
        let after = pos + *count;
        *count = pos;
        pos = after;
    }
    let mut links = Vec::with_capacity(n);
    for &b in input {
        let next = &mut start[b as usize];
        links.push(*next);
        *next += 1;
    }
    // Links are a permutation of 1..=n. From zero we can only stop at
    // the omitted row. An early stop leaves at least one disjoint cycle.
    let mut row = 0;
    let mut out = vec![0; n];
    for byte in out.iter_mut().rev() {
        ensure!(row != primary, "Short BWT cycle");
        let i = row - usize::from(row > primary);
        *byte = input[i];
        row = links[i] as usize;
    }
    ensure!(row == primary, "Invalid BWT cycle");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(bytes: &[u8]) -> Result<()> {
        let mut suffixes: Vec<_> = (0..=bytes.len()).collect();
        suffixes.sort_unstable_by_key(|&i| &bytes[i..]);
        let primary = suffixes.iter().position(|&i| i == 0).unwrap();
        let expected: Vec<_> = suffixes.iter().filter(|&&i| i != 0).map(|&i| bytes[i - 1]).collect();
        let encoded = encode(bytes)?;
        assert_eq!(encoded, (primary, expected));
        assert_eq!(decode(&encoded.1, encoded.0)?, bytes);
        Ok(())
    }

    #[test]
    fn exact_transform_matches_sorted_suffixes() -> Result<()> {
        assert_eq!(encode(b"banana")?, (4, b"annbaa".to_vec()));
        for len in 0..=7 {
            for mut code in 0..3usize.pow(len) {
                let mut bytes = Vec::new();
                for _ in 0..len {
                    bytes.push([0, 1, 255][code % 3]);
                    code /= 3;
                }
                check(&bytes)?;
            }
        }
        check(&(0..=255).rev().collect::<Vec<u8>>())?;
        check(b"mississippi mississippi mississippi")?;
        Ok(())
    }

    #[test]
    fn long_repetitions_and_duplicate_substrings_round_trip() -> Result<()> {
        let mut input = b"cababcabab".repeat(8192);
        input.extend([0; 8192]);
        input.extend((0..=255).cycle().take(8192));
        let (primary, transformed) = encode(&input)?;
        assert_eq!(transformed.len(), input.len());
        assert_eq!(decode(&transformed, primary)?, input);
        Ok(())
    }

    #[test]
    fn invalid_indices_and_disjoint_cycles_are_rejected() -> Result<()> {
        assert!(decode(&[], 1).is_err());
        assert!(decode(b"a", 0).is_err());
        assert!(decode(b"aa", 1).is_err());
        assert!(decode(b"aa", usize::MAX).is_err());
        assert_eq!(decode(b"aa", 2)?, b"aa");
        Ok(())
    }
}
