//! Bounds-checked SWF bit fields. The frame data contains only declarative
//! display lists. Script bytes are never evaluated.
use anyhow::{Context, Result, ensure};
use vello_cpu::kurbo::{Affine, Rect};

pub(super) struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}
impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }
    pub fn remaining(&self) -> usize {
        self.bytes.len() - self.pos.div_ceil(8)
    }
    pub fn align(&mut self) {
        self.pos = self.pos.next_multiple_of(8);
    }
    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let i = self.pos.div_ceil(8);
        let out = self.bytes.get(i..i + n).context("Truncated SWF field")?;
        self.pos = (i + n) * 8;
        Ok(out)
    }
    pub fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    pub fn word(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into()?))
    }
    pub fn name(&mut self) -> Result<&'a str> {
        let bytes = &self.bytes[self.pos.div_ceil(8)..];
        let n = bytes
            .iter()
            .take(1025)
            .position(|&b| b == 0)
            .context("Unterminated instance name")?;
        Ok(std::str::from_utf8(&self.take(n + 1)?[..n]).unwrap_or(""))
    }
    pub fn bits(&mut self, mut n: u32) -> Result<u32> {
        ensure!(
            n <= 32 && self.pos + n as usize <= self.bytes.len() * 8,
            "Truncated bit field"
        );
        let mut value = 0u32;
        while n > 0 {
            let left = 8 - (self.pos % 8) as u32;
            let take = left.min(n);
            value = (value << take)
                | (u32::from(self.bytes[self.pos / 8]) >> (left - take)) & ((1 << take) - 1);
            self.pos += take as usize;
            n -= take;
        }
        Ok(value)
    }
    pub fn flag(&mut self) -> Result<bool> {
        Ok(self.bits(1)? != 0)
    }
    pub fn signed(&mut self, n: u32) -> Result<i32> {
        if n == 0 {
            return Ok(0);
        }
        Ok(((self.bits(n)? << (32 - n)) as i32) >> (32 - n))
    }
    pub fn rect(&mut self) -> Result<Rect> {
        let n = self.bits(5)?;
        let [x0, x1, y0, y1] = [
            self.signed(n)?,
            self.signed(n)?,
            self.signed(n)?,
            self.signed(n)?,
        ]
        .map(f64::from);
        self.align();
        Ok(Rect::new(x0, y0, x1, y1))
    }
    pub fn matrix(&mut self) -> Result<Affine> {
        let mut m = [1., 0., 0., 1., 0., 0.];
        for (a, b) in [(0, 3), (1, 2)] {
            if self.flag()? {
                let n = self.bits(5)?;
                m[a] = f64::from(self.signed(n)?) / 65536.;
                m[b] = f64::from(self.signed(n)?) / 65536.;
            }
        }
        let n = self.bits(5)?;
        m[4] = f64::from(self.signed(n)?);
        m[5] = f64::from(self.signed(n)?);
        self.align();
        Ok(Affine::new(m))
    }
    pub fn tag(&mut self) -> Result<(u16, &'a [u8])> {
        let h = self.word()?;
        let n = if h & 63 == 63 {
            u32::from_le_bytes(self.take(4)?.try_into()?) as usize
        } else {
            (h & 63) as usize
        };
        Ok((h >> 6, self.take(n)?))
    }
}

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct Tint {
    multiplier: [f64; 4],
    offset: [f64; 4],
}
impl Tint {
    pub fn rgb(self) -> [u64; 6] {
        std::array::from_fn(|i| {
            if i < 3 {
                self.multiplier[i].to_bits()
            } else {
                self.offset[i - 3].to_bits()
            }
        })
    }
    pub fn colour(offset: [f64; 3]) -> Self {
        let mut t = Self::IDENTITY;
        t.offset[..3].copy_from_slice(&offset);
        t
    }
    pub fn without_alpha(mut self) -> Self {
        self.multiplier[3] = 1.;
        self.offset[3] = 0.;
        self
    }

    pub const IDENTITY: Self = Self {
        multiplier: [1.; 4],
        offset: [0.; 4],
    };
    pub fn read(r: &mut Reader<'_>, alpha: bool) -> Result<Self> {
        let mut tint = Self::IDENTITY;
        let add = r.flag()?;
        let scale = r.flag()?;
        let n = r.bits(4)?;
        let count = if alpha { 4 } else { 3 };
        if scale {
            for x in &mut tint.multiplier[..count] {
                *x = f64::from(r.signed(n)?) / 256.;
            }
        }
        if add {
            for x in &mut tint.offset[..count] {
                *x = f64::from(r.signed(n)?);
            }
        }
        r.align();
        Ok(tint)
    }
    pub fn compose(self, child: Self) -> Self {
        Self {
            multiplier: std::array::from_fn(|i| self.multiplier[i] * child.multiplier[i]),
            offset: std::array::from_fn(|i| self.offset[i] + child.offset[i] * self.multiplier[i]),
        }
    }
    pub fn apply(self, rgba: [u8; 4]) -> [u8; 4] {
        std::array::from_fn(|i| {
            (self.multiplier[i] * f64::from(rgba[i]) + self.offset[i]).round() as u8
        })
    }
}
