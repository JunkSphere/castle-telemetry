//! Lossless QPC transform for a single grouped scene member. Entity rows
//! often reuse one timestamp while intervening visual pages advance the clock.
//! Store recent timestamps by move-to-front index. Split new forward steps
//! into the first ULEB byte and its continuation so small steps group well.
use super::{COMPRESSED_BLOCK, delta::{get, put}};
use anyhow::{Context, Result, bail, ensure};

const RECENT: usize = 16;
const FORWARD: u8 = RECENT as u8;
const BACKWARD: u8 = FORWARD + 1;

#[derive(Default)]
struct Clock {
    recent: [u64; RECENT],
    peak: u64,
}

impl Clock {
    fn index(&self, stamp: u64) -> usize {
        self.recent.iter().position(|&x| x == stamp).unwrap_or(RECENT)
    }

    fn remember(&mut self, stamp: u64, index: usize) {
        self.recent.copy_within(..index.min(RECENT - 1), 1);
        self.recent[0] = stamp;
        self.peak = self.peak.max(stamp);
    }
}

// Each of tags, forward first bytes, forward continuations and backward
// distances carries its own ULEB byte length. A tag represents one QPC.
pub(super) fn encode(mut qpc: &[u8], _text: &[u8]) -> Option<Vec<u8>> {
    if qpc.len() > COMPRESSED_BLOCK { return None; }
    let mut clock = Clock::default();
    let mut tags = Vec::new();
    let mut low = Vec::new();
    let mut high = Vec::new();
    let mut back = Vec::new();
    while !qpc.is_empty() {
        let code = get(&mut qpc).ok()?;
        let step = (code >> 1) ^ 0u64.wrapping_sub(code & 1);
        let stamp = clock.recent[0].wrapping_add(step);
        let index = clock.index(stamp);
        if index < RECENT {
            tags.push(index as u8);
        } else if stamp >= clock.peak {
            tags.push(FORWARD);
            let distance = stamp - clock.peak;
            if distance < 128 {
                low.push(distance as u8);
            } else {
                low.push(distance as u8 | 128);
                put(&mut high, distance >> 7);
            }
        } else {
            tags.push(BACKWARD);
            put(&mut back, clock.peak - stamp);
        }
        if tags.len() + low.len() + high.len() + back.len() > COMPRESSED_BLOCK {
            return None;
        }
        clock.remember(stamp, index);
    }
    let mut out = Vec::new();
    for col in [tags, low, high, back] {
        put(&mut out, col.len() as u64);
        if out.len() + col.len() > COMPRESSED_BLOCK { return None; }
        out.extend_from_slice(&col);
    }
    Some(out)
}

fn column<'a>(src: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = usize::try_from(get(src)?)?;
    let (col, rest) = src.split_at_checked(n).context("Truncated clock column")?;
    *src = rest;
    Ok(col)
}

pub(super) fn decode(mut input: &[u8], _text: &[u8], limit: usize) -> Result<Vec<u8>> {
    ensure!(input.len() <= COMPRESSED_BLOCK, "Oversized clock block");
    let limit = limit.min(COMPRESSED_BLOCK);
    let tags = column(&mut input)?;
    ensure!(tags.len() <= limit, "Too many clock values");
    let mut low = column(&mut input)?;
    let mut high = column(&mut input)?;
    let mut back = column(&mut input)?;
    ensure!(input.is_empty(), "Trailing clock data");
    let mut clock = Clock::default();
    let mut out = Vec::with_capacity(tags.len());
    for &tag in tags {
        let stamp = match tag {
            FORWARD => {
                let (&first, rest) = low.split_first().context("Missing clock step")?;
                low = rest;
                let mut n = u64::from(first & 127);
                if first >= 128 {
                    let upper = get(&mut high)?;
                    ensure!(upper > 0 && upper <= u64::MAX >> 7, "Invalid clock continuation");
                    n |= upper << 7;
                }
                clock.peak.checked_add(n).context("Clock step overflow")?
            }
            BACKWARD => {
                let n = get(&mut back)?;
                ensure!(n != 0, "Invalid backward clock step");
                clock.peak.checked_sub(n).context("Clock step underflow")?
            }
            i if i < FORWARD => clock.recent[usize::from(i)],
            _ => bail!("Invalid clock tag"),
        };
        let index = usize::from(tag).min(RECENT);
        ensure!(clock.index(stamp) == index, "Noncanonical clock reference");
        let step = stamp.wrapping_sub(clock.recent[0]);
        put(&mut out, (step << 1) ^ 0u64.wrapping_sub(step >> 63));
        ensure!(out.len() <= limit, "Oversized clock expansion");
        clock.remember(stamp, index);
    }
    ensure!(low.is_empty() && high.is_empty() && back.is_empty(), "Unused clock values");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deltas(stamps: &[u64]) -> Vec<u8> {
        let mut qpc = Vec::new();
        let mut previous = 0;
        for &stamp in stamps {
            let d = stamp.wrapping_sub(previous);
            put(&mut qpc, (d << 1) ^ 0u64.wrapping_sub(d >> 63));
            previous = stamp;
        }
        qpc
    }

    #[test]
    fn wire_format_and_member_reset() {
        let qpc = deltas(&[10, 10, 139, 10, 130, 139]);
        let wire = [6, 16, 0, 16, 1, 17, 2, 2, 10, 129, 1, 1, 1, 9];
        assert_eq!(encode(&qpc, &[]).unwrap(), wire);
        assert_eq!(decode(&wire, &[], qpc.len()).unwrap(), qpc);
        for i in 0..wire.len() {
            assert!(decode(&wire[..i], &[], qpc.len()).is_err());
        }
        assert!(decode(&wire, &[], qpc.len() - 1).is_err());
        assert_eq!(encode(&[], &[]).unwrap(), [0; 4]);
        assert!(decode(&[0; 4], &[], 0).unwrap().is_empty());
    }

    #[test]
    fn wrapping_deltas_and_eviction() {
        let mut stamps = vec![0, 127, 255, 256, u64::MAX, 0, u64::MAX, 1 << 63];
        stamps.extend(1..80);
        stamps.extend([u64::MAX, 0, 1, 0, 1]);
        let qpc = deltas(&stamps);
        let packed = encode(&qpc, &[]).unwrap();
        assert_eq!(decode(&packed, &[], qpc.len()).unwrap(), qpc);
    }

    #[test]
    fn rejects_invalid_steps_tags_and_lengths() {
        assert!(encode(&[128], &[]).is_none());
        assert!(encode(&[128, 0], &[]).is_none());
        for bad in [
            &[1, 18, 0, 0, 0][..], &[1, 1, 0, 0, 0],
            &[1, 16, 1, 0, 0, 0], &[1, 16, 1, 128, 1, 0, 0],
            &[1, 17, 0, 0, 1, 0], &[1, 17, 0, 0, 1, 1],
            &[0, 0, 0, 0, 0], &[0, 1, 1, 0, 0],
        ] {
            assert!(decode(bad, &[], 100).is_err());
        }
        let mut overflow = vec![1, 16, 1, 128, 9];
        put(&mut overflow, 1 << 57);
        overflow.push(0);
        assert!(decode(&overflow, &[], 100).is_err());
    }
}
