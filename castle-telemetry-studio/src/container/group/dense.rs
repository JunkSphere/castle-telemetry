//! Seekable maximum-compression Log windows (codecs 8 and 9).
//!
//! Adjacent groups share entropy coding but never prediction history. A
//! seek inflates one bounded window, then reverses only the requested
//! group's predictors. The original frame CRCs and logical offsets remain
//! the final authority, including for partial reads and recovery.
mod attributes;
mod bwt;
mod depth;
mod gaps;
mod lanes;
mod matrices;
mod mixed;
mod sorted;
mod subcolumns;
mod tempo;
mod tints;
mod write_fields;
mod blocks;
mod clock;
mod coordinates;
mod graphics;
mod literals;
mod mix;
mod patches;
mod ranks;
mod write_clock;
mod decimal;
mod drawing;
mod filters;
mod rng;
mod text;
mod writer;

pub(crate) use writer::repack;
use super::{Container, LIMIT, MAX_FRAME, MEMBERS, Packet, get, put, take};
use crate::container::{LoadControl, rng_columns};
use anyhow::{Context, Result, ensure};
use std::io::{Read, Seek, SeekFrom};

const VERSION: u8 = 5;
const FIELDS: usize = 43;
const WINDOW: usize = 256 * MAX_FRAME;
const GROUPS: usize = 32;
const RNG_COUNT: usize = 128;
const STORED: usize = 64 * MAX_FRAME;

struct Layout {
    count: usize,
    flags: u64,
    original: [usize; FIELDS],
    encoded: [usize; FIELDS],
}

fn number(src: &mut &[u8]) -> Result<usize> {
    Ok(usize::try_from(get(src)?)?)
}

fn load(c: &mut Container, id: usize, max: usize) -> Result<(usize, usize, Vec<u8>)> {
    let mut tag = [0; 4];
    c.source.seek(SeekFrom::Start(c.frames[id].offset))?;
    c.source.read_exact(&mut tag)?;
    let index = u16::from_le_bytes([tag[0], tag[1]]) as usize;
    let count = u16::from_le_bytes([tag[2], tag[3]]) as usize;
    let first = id.checked_sub(index).context("Missing dense group start")?;
    ensure!((2..=max).contains(&count) && index < count && count <= c.frames.len() - first,
        "Invalid dense frame count");
    let mut payload = Vec::new();
    for (i, f) in c.frames[first..first+count].iter().enumerate() {
        c.load.check()?;
        ensure!(f.codec == c.frames[id].codec && f.stored >= 5, "Invalid dense group member");
        c.source.seek(SeekFrom::Start(f.offset))?;
        c.source.read_exact(&mut tag)?;
        ensure!(u16::from_le_bytes([tag[0], tag[1]]) as usize == i
            && u16::from_le_bytes([tag[2], tag[3]]) as usize == count, "Out-of-order dense frames");
        let at = payload.len();
        let end = at + f.stored - 4;
        ensure!(end <= STORED, "Oversized dense payload");
        payload.resize(end, 0);
        c.source.read_exact(&mut payload[at..])?;
    }
    Ok((first, count, payload))
}

pub(crate) struct Window {
    first: usize,
    end: usize,
    layouts: Vec<Layout>,
    columns: Vec<Vec<u8>>,
}

impl Window {
    fn parse(mut src: &[u8], first: usize, count: usize, control: &LoadControl) -> Result<Self> {
        let version = take(&mut src, 1)?[0];
        ensure!(matches!(version, 1..=VERSION), "Unsupported dense Log format");
        let n = number(&mut src)?;
        ensure!((1..=GROUPS).contains(&n), "Invalid dense group count");
        let mut layouts = Vec::with_capacity(n);
        let mut sizes = [0; FIELDS];
        let mut frames = 0;
        let mut available = WINDOW;
        for _ in 0..n {
            let mut layout = Layout {
                count: number(&mut src)?, flags: get(&mut src)?,
                original: [0; FIELDS], encoded: [0; FIELDS],
            };
            for (i, total) in sizes.iter_mut().enumerate() {
                layout.original[i] = number(&mut src)?;
                let len = number(&mut src)?;
                available = available.checked_sub(len).context("Oversized dense window")?;
                layout.encoded[i] = len;
                *total += len;
            }
            ensure!(version >= 2 || layout.flags & filters::V2 == 0, "Unexpected predictor version");
            ensure!(version >= 3 || layout.flags & filters::V3 == 0, "Unexpected predictor extension");
            ensure!(version >= 4 || layout.flags & filters::V4 == 0, "Unexpected lossless extension");
            ensure!(version >= 5 || layout.flags & filters::V5 == 0, "Unexpected timing or motion extension");
            layout.validate()?;
            frames += layout.count;
            layouts.push(layout);
        }
        ensure!(frames == count, "Wrong dense member count");
        let columns = blocks::decode(&mut src, &sizes, &layouts, version, control)?;
        ensure!(src.is_empty(), "Trailing dense payload");
        Ok(Self { first, end: first + count, layouts, columns })
    }

    fn group(&self, id: usize) -> Result<(usize, usize, Vec<Vec<u8>>)> {
        let mut first = self.first;
        let mut offsets = [0usize; FIELDS];
        for layout in &self.layouts {
            if (first..first + layout.count).contains(&id) {
                let parts = self.columns.iter().enumerate().map(|(i, data)| {
                    data[offsets[i]..offsets[i] + layout.encoded[i]].to_vec()
                }).collect();
                return Ok((first, layout.count, filters::decode(layout, parts)?));
            }
            first += layout.count;
            for (at, size) in offsets.iter_mut().zip(layout.encoded) { *at += size; }
        }
        anyhow::bail!("Missing Log group")
    }
}

pub(super) fn read(c: &mut Container, id: usize) -> Result<(usize, usize, Vec<Vec<u8>>)> {
    if !c.dense.as_ref().is_some_and(|w| (w.first..w.end).contains(&id)) {
        c.dense = None;
        let (first, count, data) = load(c, id, GROUPS * MEMBERS)?;
        c.dense = Some(Window::parse(&data, first, count, &c.load)?);
    }
    c.dense.as_ref().context("Missing Log window")?.group(id)
}

pub(crate) struct RngCache {
    first: usize,
    columns: Vec<Vec<u8>>,
}

fn read_rng(mut src: &[u8], sizes: &[usize]) -> Result<Vec<Vec<u8>>> {
    let version = take(&mut src, 1)?[0];
    ensure!(matches!(version, 1 | 2), "Unsupported dense RNG format");
    let len = number(&mut src)?;
    ensure!(len <= LIMIT, "Oversized dense RNG data");
    let packed = blocks::unpack(&mut src, len, None)?;
    ensure!(src.is_empty(), "Trailing RNG data");
    let mut packets = rng::decode(&packed, sizes)?;
    if version == 2 {
        rng_columns::continuous(&mut packets, true)?;
    }
    Ok(packets)
}

pub(crate) fn rng_packet(c: &mut Container, id: usize) -> Result<Packet> {
    if !c.rng_group.as_ref().is_some_and(|w| (w.first..w.first + w.columns.len()).contains(&id)) {
        c.rng_group = None;
        let (first, count, data) = load(c, id, RNG_COUNT)?;
        let sizes: Vec<_> = c.frames[first..first+count].iter().map(|f| f.raw).collect();
        c.rng_group = Some(RngCache { first, columns: read_rng(&data, &sizes)? });
    }
    let group = c.rng_group.as_ref().context("Missing RNG data")?;
    let mut frame = c.frames[id].clone();
    let packed = rng_columns::decode(&group.columns[id-group.first], frame.raw)?;
    frame.codec = 0; // Packet::decode still checks the length and CRC.
    Ok(Packet { frame, packed })
}
