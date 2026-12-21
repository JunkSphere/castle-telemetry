//! A drawing refers to the latest node in its chain. At any instant
//! only one position per chain is eligible. Rank large steps among these
//! positions, so changes elsewhere in the drawing do not shift the code.
use super::super::{COMPRESSED_BLOCK, LIMIT, MEMBERS, density};
use crate::container::delta::{get, put};
use anyhow::{Result, ensure};

const NODES: usize = COMPRESSED_BLOCK / 88;
const SMALL: usize = 16;

// Fenwick tree of still-eligible positions in one member.
struct Active {
    tree: Vec<i32>,
    live: Vec<bool>,
    pos: usize,
}

impl Active {
    fn change(&mut self, index: usize, add: bool) {
        self.live[index] = add;
        let mut i = index + 1;
        while i < self.tree.len() {
            self.tree[i] += if add { 1 } else { -1 };
            i += i & i.wrapping_neg();
        }
    }

    fn rank(&self, mut index: usize) -> i32 {
        let mut sum = 0;
        while index != 0 {
            sum += self.tree[index];
            index &= index - 1;
        }
        sum
    }

    fn select(&self, mut rank: i32) -> Result<usize> {
        ensure!(rank >= 0, "Negative drawing rank");
        let mut step = self.tree.len().next_power_of_two() / 2;
        let mut i = 0;
        while step != 0 {
            let j = i + step;
            if j < self.tree.len() && self.tree[j] <= rank {
                rank -= self.tree[j];
                i = j;
            }
            step >>= 1;
        }
        ensure!(i < self.pos && self.live[i], "Missing drawing rank");
        Ok(i)
    }

    fn push(&mut self, distance: usize) -> Result<()> {
        ensure!(self.pos < self.live.len() && distance <= self.pos, "Invalid reference position");
        if distance != 0 {
            let old = self.pos - distance;
            ensure!(self.live[old], "Reused drawing reference");
            self.change(old, false);
        }
        self.change(self.pos, true);
        self.pos += 1;
        Ok(())
    }
}

fn transform(mut src: &[u8], dir: &[u8], count: usize, inverse: bool, limit: usize) -> Result<Vec<u8>> {
    ensure!(src.len() <= LIMIT && limit <= LIMIT && (2..=MEMBERS).contains(&count)
        && dir.first().is_some_and(|m| m & 8 != 0), "Expected packed drawing references");
    let (_, lengths, _) = density::layout(dir, count)?;
    let mut out = Vec::new();
    for mut left in lengths {
        let size = left.min(NODES);
        let mut active = Active { tree: vec![0; size + 1], live: vec![false; size], pos: 0 };
        let (mut distance, mut previous, mut rank) = (0usize, 0usize, 0i32);
        while left != 0 {
            let token = usize::try_from(get(&mut src)?)?;
            let high = token >> 2;
            ensure!(high <= NODES * 2 + SMALL && token & 3 != 3, "Invalid drawing rank code");
            if token & 3 != 2 {
                let literal = token & 3 == 1;
                ensure!(high < left && (literal || distance != 0), "Invalid drawing rank run");
                for _ in 0..=high { active.push(if literal { 0 } else { distance })?; }
                left -= high + 1;
                put(&mut out, token as u64);
            } else {
                let (step, encoded) = if inverse && high >= SMALL {
                    let d = (high - SMALL) as i32;
                    rank += (d >> 1) ^ -(d & 1);
                    let next = active.pos - active.select(rank)?;
                    let step = 2 * next.abs_diff(distance) + usize::from(next < distance);
                    ensure!(step > SMALL, "Noncanonical ranked drawing step");
                    distance = next;
                    (step, step - 1)
                } else {
                    let step = if high == 0 { previous ^ 1 } else { high + 1 };
                    ensure!((2..=2 * NODES).contains(&step), "Invalid drawing step");
                    let half = step >> 1;
                    if step & 1 == 0 {
                        distance += half;
                    } else {
                        ensure!(half < distance, "Invalid drawing backstep");
                        distance -= half;
                    }
                    ensure!(distance <= active.pos, "Missing drawing reference");
                    let next = active.rank(active.pos - distance);
                    let delta = next - rank;
                    rank = next;
                    let encoded = if high < SMALL { high } else {
                        SMALL + ((delta << 1) ^ (delta >> 31)) as usize
                    };
                    (step, encoded)
                };
                active.push(distance)?;
                previous = step;
                let width = 1 + usize::from(step >= 128) + usize::from(step >= 16384);
                ensure!(left >= width, "Truncated drawing rank member");
                left -= width;
                put(&mut out, (encoded * 4 + 2) as u64);
            }
            ensure!(out.len() <= limit, "Oversized drawing rank output");
        }
    }
    ensure!(src.is_empty() && (!inverse || out.len() == limit), "Wrong drawing rank length");
    Ok(out)
}

pub(super) fn encode(src: &[u8], dir: &[u8], count: usize) -> Result<Vec<u8>> {
    transform(src, dir, count, false, LIMIT)
}

pub(super) fn decode(src: &[u8], dir: &[u8], count: usize, expected: usize) -> Result<Vec<u8>> {
    transform(src, dir, count, true, expected)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directory(len: u8) -> Vec<u8> {
        let mut dir = vec![8, 0, 0];
        for _ in 0..2 { dir.extend([0, 0, 0, 0, 0, 0, len, 0, 0, 0]); }
        dir
    }

    #[test]
    fn ranks_follow_latest_nodes_and_reset_per_member() -> Result<()> {
        // 40 literals, a step back 40, three unchanged distances, then
        // a short step back to distance 39 and a jump to distance 10.
        let mut row = vec![1; 40];
        row.extend([80, 0, 0, 0, 3, 59]);
        let raw = row.repeat(2);
        let dir = directory(row.len() as u8);
        let packed = super::super::super::refs::encode(&raw, &[46, 46]).unwrap();
        let data = encode(&packed, &dir, 2)?;
        assert_eq!(decode(&data, &dir, 2, packed.len())?, packed);
        for end in 0..data.len() {
            assert!(decode(&data[..end], &dir, 2, packed.len()).is_err());
        }
        assert!(decode(&data, &dir, 2, packed.len() - 1).is_err());
        Ok(())
    }

    #[test]
    fn rejects_bad_or_empty_history() {
        let dir = directory(2);
        for bad in [0, 2, 3, 66] {
            assert!(decode(&[bad], &dir, 2, 1).is_err());
        }
        assert!(encode(&[1], &[], usize::MAX).is_err());
    }
}
