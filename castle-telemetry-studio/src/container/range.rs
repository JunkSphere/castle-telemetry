//! Binary range coder with inclusive 32-bit endpoints. The caller supplies
//! each probability of one in units of 1/65536 and determines the bit count.
use anyhow::{Context, Result, ensure};

const TOP: u32 = 1 << 24;

#[derive(Clone, Copy)]
struct Interval {
    lo: u32,
    hi: u32,
}

impl Default for Interval {
    fn default() -> Self { Self { lo: 0, hi: u32::MAX } }
}

impl Interval {
    #[inline]
    fn middle(self, probability: u32) -> u32 {
        self.lo + ((u64::from(self.hi - self.lo) * u64::from(probability)) >> 16) as u32
    }

    #[inline]
    fn narrow(&mut self, mid: u32, bit: u32) {
        if bit == 1 { self.hi = mid; } else { self.lo = mid + 1; }
    }

    #[inline]
    fn shift(&mut self) {
        self.lo <<= 8;
        self.hi = (self.hi << 8) | 255;
    }
}

#[derive(Default)]
pub(super) struct Encoder {
    interval: Interval,
    bytes: Vec<u8>,
}

impl Encoder {
    #[inline]
    pub(super) fn bit(&mut self, probability: u32, bit: u32) {
        debug_assert!((1..65536).contains(&probability) && bit <= 1);
        let mid = self.interval.middle(probability);
        self.interval.narrow(mid, bit);
        while self.interval.lo ^ self.interval.hi < TOP {
            self.bytes.push((self.interval.lo >> 24) as u8);
            self.interval.shift();
        }
    }

    pub(super) fn finish(mut self) -> Vec<u8> {
        self.bytes.extend_from_slice(&self.interval.lo.to_be_bytes());
        self.bytes
    }
}

pub(super) struct Decoder<'a> {
    interval: Interval,
    code: u32,
    bytes: &'a [u8],
}

impl<'a> Decoder<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Result<Self> {
        let (head, bytes) = bytes.split_at_checked(4).context("Short range code")?;
        let code = u32::from_be_bytes(head.try_into()?);
        Ok(Self { interval: Interval::default(), code, bytes })
    }

    #[inline]
    pub(super) fn bit(&mut self, probability: u32) -> Result<u32> {
        ensure!((1..65536).contains(&probability), "Invalid range probability");
        let mid = self.interval.middle(probability);
        let bit = u32::from(self.code <= mid);
        self.interval.narrow(mid, bit);
        while self.interval.lo ^ self.interval.hi < TOP {
            let (&next, tail) = self.bytes.split_first().context("Truncated range code")?;
            self.bytes = tail;
            self.interval.shift();
            self.code = (self.code << 8) | u32::from(next);
        }
        Ok(bit)
    }

    pub(super) fn finish(self) -> Result<()> {
        ensure!(self.bytes.is_empty() && self.code == self.interval.lo, "Wrong range terminator");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_probabilities_use_big_endian_low_endpoint() {
        let mut coder = Encoder::default();
        for bit in [1, 0, 0, 1, 1, 0, 1, 0] { coder.bit(32768, bit); }
        assert_eq!(coder.finish(), [0x65, 0, 0, 0, 0]);
    }

    #[test]
    fn extreme_probabilities_and_exact_consumption() {
        let mut encoder = Encoder::default();
        let data = [(1, 1), (65535, 0), (574, 0), (14973, 1), (49999, 0)];
        for (p, bit) in data { encoder.bit(p, bit); }
        let packed = encoder.finish();
        let check = |src: &[u8]| -> Result<()> {
            let mut decoder = Decoder::new(src)?;
            for (p, bit) in data { ensure!(decoder.bit(p)? == bit, "Wrong bit"); }
            decoder.finish()
        };
        check(&packed).unwrap();
        for i in 0..packed.len() { assert!(check(&packed[..i]).is_err()); }
        let mut bad = packed;
        *bad.last_mut().unwrap() ^= 1;
        assert!(check(&bad).is_err());
        bad.push(0);
        assert!(check(&bad).is_err());
        let mut decoder = Decoder::new(&[0; 4]).unwrap();
        for p in [0, 65536] { assert!(decoder.bit(p).is_err()); }
    }
}
