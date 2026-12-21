//! Native rows often repeat a recently changed value or move in steps of
//! 1/20 pixel. Keep short predictors in the tag stream, with separate
//! arguments for each fallback. Histories restart at every entity chunk.
use super::{FRACTION, chunk, fixed, predict, unzig, zig};
use crate::container::delta::{get, put};
use anyhow::{Context, Result, bail, ensure};
use std::collections::HashMap;

const ONE: i128 = 1 << FRACTION;
const MAX_CHANGES: usize = 1 << 18;
const LANES: usize = 17;

pub(super) struct Motion<'a> {
    source: [&'a [u8]; LANES],
    output: [Vec<u8>; LANES],
    changes: Vec<u32>,
    last: HashMap<u32, usize>,
    distances: [u32; 256],
    pairs: HashMap<u32, u32>,
    row: [u32; 256],
}

#[derive(Clone, Copy)]
pub(super) struct Property {
    pub index: usize,
    pub count: usize,
    pub old: u32,
    pub projected: i128,
}

impl Property {
    fn literal(self) -> (usize, u32) {
        if self.count >= 9 && self.index < 2 {
            (15 + self.index, predict(self.projected))
        } else {
            (7 + self.index.min(7), self.old)
        }
    }
}

fn shift(base: u32, arg: u32) -> Result<u32> {
    let d = i128::from(unzig(arg) as i32);
    ensure!(d.abs() <= 8191, "Invalid coordinate step");
    let amount = (d.abs() * ONE + 10) / 20;
    Ok(predict(fixed(base)? + if d < 0 { -amount } else { amount }))
}

fn offset(base: u32, bits: u32, value: i128) -> Result<Option<u32>> {
    let d = value - fixed(base)?;
    let steps = (d.abs() * 20 + ONE / 2) / ONE;
    if steps > 8191 { return Ok(None); }
    let arg = zig((if d < 0 { -steps } else { steps }) as u32);
    Ok((shift(base, arg)? == bits).then_some(arg))
}

impl<'a> Motion<'a> {
    pub(super) fn new(src: Option<&'a [u8]>) -> Result<Self> {
        let mut source = [&[] as &[u8]; LANES];
        if let Some(mut bytes) = src {
            for lane in &mut source { *lane = chunk(&mut bytes)?; }
            ensure!(bytes.is_empty(), "Extra coordinate streams");
        }
        Ok(Self {
            source, output: std::array::from_fn(|_| Vec::new()),
            changes: Vec::new(), last: HashMap::new(), distances: [0; 256],
            pairs: HashMap::new(), row: [0; 256],
        })
    }

    pub(super) fn reset(&mut self) {
        self.changes.clear();
        self.last.clear();
        self.distances.fill(0);
        self.pairs.clear();
        self.row.fill(0);
    }

    pub(super) fn record(&mut self, p: Property, bits: u32, inverse: bool) -> Result<()> {
        if p.old != bits {
            ensure!(self.changes.len() < MAX_CHANGES, "Too many coordinate changes");
            if !inverse { self.last.insert(bits, self.changes.len()); }
            self.changes.push(bits);
        }
        // Each distinct x has already occurred as a change, except +0.
        if p.index == 1 { self.pairs.insert(self.row[0], bits); }
        self.row[p.index] = bits;
        Ok(())
    }

    fn mirror(&self, j: usize) -> Result<u32> {
        ensure!(matches!(j, 5 | 7), "Invalid coordinate mirror");
        let center = self.row[if j == 5 { 3 } else { 2 }];
        Ok(predict(2 * fixed(center)? - fixed(self.row[j - 1])?))
    }

    fn choose(&mut self, p: Property, bits: u32, value: i128) -> Result<(usize, u32)> {
        let j = p.index;
        if value % ONE == 0 && predict(value) == bits
            && let Ok(n) = i32::try_from(value / ONE)
        {
            return Ok((1, zig(n as u32)));
        }
        if j == 1 && let Some(&base) = self.pairs.get(&self.row[0])
            && let Some(arg) = offset(base, bits, value)?
        {
            return Ok((3, arg));
        }
        if let Some(&index) = self.last.get(&bits) {
            let distance = (self.changes.len() - index) as u32;
            let arg = zig(distance.wrapping_sub(self.distances[j]));
            self.distances[j] = distance;
            return Ok((2, arg));
        }
        if j >= 2 && let Some(arg) = offset(self.row[j & 1], bits, value)? {
            return Ok((4, arg));
        }
        if let Some(arg) = offset(p.old, bits, value)? { return Ok((5, arg)); }
        if matches!(j, 5 | 7) {
            let arg = zig(bits.wrapping_sub(self.mirror(j)?));
            if arg < 8 { return Ok((6, arg)); }
        }
        let (lane, base) = p.literal();
        Ok((lane, zig(bits.wrapping_sub(base))))
    }

    pub(super) fn encode(&mut self, p: Property, bits: u32, value: i128, code: u64) -> Result<()> {
        let tag = if code <= 33 {
            code as u8
        } else {
            let (lane, arg) = self.choose(p, bits, value)?;
            put(&mut self.output[lane], u64::from(arg));
            33 + lane.min(7) as u8
        };
        self.output[0].push(tag);
        Ok(())
    }

    pub(super) fn tag(&mut self) -> Result<u64> {
        let (&tag, rest) = self.source[0].split_first().context("Missing coordinate tag")?;
        self.source[0] = rest;
        ensure!(tag <= 40, "Invalid coordinate tag");
        Ok(u64::from(tag))
    }

    pub(super) fn decode(&mut self, p: Property, code: u64) -> Result<u32> {
        let j = p.index;
        let lane = match code {
            34..=39 => (code - 33) as usize,
            40 => p.literal().0,
            _ => bail!("Invalid coordinate fallback"),
        };
        let arg = u32::try_from(get(&mut self.source[lane])?)?;
        match code {
            34 => Ok(predict(i128::from(unzig(arg) as i32) * ONE)),
            35 => {
                let distance = self.distances[j].wrapping_add(unzig(arg));
                ensure!((1..=self.changes.len()).contains(&(distance as usize)),
                    "Invalid coordinate reference");
                self.distances[j] = distance;
                Ok(self.changes[self.changes.len() - distance as usize])
            }
            36 if j == 1 => {
                let base = self.pairs.get(&self.row[0]).context("Missing coordinate pair")?;
                shift(*base, arg)
            }
            37 if j >= 2 => shift(self.row[j & 1], arg),
            38 => shift(p.old, arg),
            39 if arg < 8 => Ok(self.mirror(j)?.wrapping_add(unzig(arg))),
            40 => Ok(p.literal().1.wrapping_add(unzig(arg))),
            _ => bail!("Invalid coordinate predictor"),
        }
    }

    pub(super) fn finish(self, out: &mut Vec<u8>, limit: usize, inverse: bool) -> Result<()> {
        ensure!(self.source.iter().all(|lane| lane.is_empty()), "Extra coordinate data");
        if !inverse {
            for lane in self.output {
                put(out, lane.len() as u64);
                ensure!(out.len() + lane.len() <= limit, "Oversized coordinate output");
                out.extend_from_slice(&lane);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn property(index: usize) -> Property {
        Property { index, count: 9, old: 0, projected: ONE }
    }

    #[test]
    fn fallback_tags_reproduce_exact_bits() -> Result<()> {
        // Exercise the long-code path independently of short-code selection.
        let samples = [
            (0, -2.0f32, 34), (1, 0.5, 38), (2, -1.75, 37),
            (3, 0.0625, 40), (4, -1.75, 35), (5, 1.875, 39),
            (0, -2.0, 34), (1, 0.75, 36), (2, -0.0, 40),
            (0, -0.3125, 40), (1, 0.0625, 35),
        ];
        let mut encoder = Motion::new(None)?;
        for (j, x, _) in samples {
            let bits = x.to_bits();
            encoder.encode(property(j), bits, fixed(bits)?, 100)?;
            encoder.record(property(j), bits, false)?;
        }
        let mut bytes = Vec::new();
        encoder.finish(&mut bytes, 1024, false)?;
        let mut decoder = Motion::new(Some(&bytes))?;
        for (j, x, tag) in samples {
            assert_eq!(decoder.tag()?, tag);
            let bits = decoder.decode(property(j), tag)?;
            assert_eq!(bits, x.to_bits());
            decoder.record(property(j), bits, true)?;
        }
        decoder.finish(&mut Vec::new(), 0, true)?;
        Ok(())
    }

    #[test]
    fn bad_steps_and_cross_chunk_references_are_rejected() -> Result<()> {
        let mut m = Motion::new(None)?;
        m.record(property(0), 1.25f32.to_bits(), true)?;
        m.reset();
        m.source[2] = &[2];
        assert!(m.decode(property(0), 35).is_err());
        m.source[3] = &[0];
        assert!(m.decode(property(1), 36).is_err());
        m.source[4] = &[0];
        assert!(m.decode(property(0), 37).is_err());
        m.source[6] = &[0];
        assert!(m.decode(property(1), 39).is_err());
        assert!(shift(0, zig(8192)).is_err());
        Ok(())
    }
}
