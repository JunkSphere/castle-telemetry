//! In maximum mode, predict tree depths and colours using the same previous
//! drawing as the motion stream. Corrections are member-local. The outer
//! section lengths never change, so old and new predictors can be mixed.
use super::{Cache, COLUMNS, DIRECTORY, COMPRESSED_BLOCK, adaptive, section, take};
use crate::container::{LoadControl, delta::{get, put}};
use anyhow::{Context, Result, ensure};

pub(super) const DEPTH: u8 = 64;
pub(super) const TINT: u8 = 128;
const LITERAL: usize = usize::MAX;
const NODES: usize = COMPRESSED_BLOCK / 88;

fn links(mut src: &[u8]) -> Result<Vec<usize>> {
    ensure!(!src.is_empty() && src.len() <= NODES * 3, "Missing or oversized drawing references");
    let mut out = Vec::new();
    let mut distance = 0usize;
    while !src.is_empty() {
        ensure!(out.len() < NODES, "Too many drawing references");
        let n = usize::try_from(get(&mut src)?)?;
        if n == 1 {
            out.push(LITERAL);
            continue;
        }
        distance = if n & 1 == 0 {
            distance.checked_add(n >> 1)
        } else {
            distance.checked_sub(n >> 1)
        }.context("Invalid drawing distance")?;
        ensure!((1..=out.len()).contains(&distance), "Invalid drawing reference");
        out.push(out.len() - distance);
    }
    Ok(out)
}

fn pad(data: &[u8], n: usize) -> Option<Vec<u8>> {
    let mut v = Vec::new();
    put(&mut v, data.len() as u64);
    if v.len() + data.len() >= n { return None; }
    v.extend_from_slice(data);
    v.resize(n, 0);
    Some(v)
}

fn payload(mut src: &[u8]) -> Result<&[u8]> {
    let n = usize::try_from(get(&mut src)?)?;
    let data = take(&mut src, n)?;
    ensure!(!src.is_empty() && src.iter().all(|&x| x == 0), "Invalid drawing padding");
    Ok(data)
}

fn depth<'a>(src: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = if src.first() == Some(&255) { 3 } else { 1 };
    take(src, n)
}

fn pack_depth(mut src: &[u8], refs: &[usize]) -> Option<Vec<u8>> {
    let size = src.len();
    let mut values = Vec::with_capacity(refs.len());
    let (mut literals, mut corrections) = (Vec::new(), Vec::new());
    let mut gap = 0;
    for &link in refs {
        let d = depth(&mut src).ok()?;
        if link == LITERAL {
            literals.extend_from_slice(d);
        } else if d[0] == 255 || d[0] != values[link] {
            put(&mut corrections, gap);
            corrections.extend_from_slice(d);
            gap = 0;
        } else {
            gap += 1;
        }
        values.push(d[0]);
    }
    if !src.is_empty() { return None; }
    literals.extend_from_slice(&corrections);
    pad(&literals, size)
}

pub(super) fn depths(input: &[u8], commands: &[u8]) -> Result<Vec<u8>> {
    let refs = links(commands)?;
    let mut src = payload(input)?;
    let mut values = vec![None; refs.len()];
    for (i, &link) in refs.iter().enumerate() {
        if link == LITERAL { values[i] = Some(depth(&mut src)?); }
    }
    let mut changes = refs.iter().enumerate().filter(|&(_, &link)| link != LITERAL);
    while !src.is_empty() {
        let gap = usize::try_from(get(&mut src)?)?;
        ensure!(gap < refs.len(), "Invalid drawing depth gap");
        let (i, _) = changes.nth(gap).context("Missing drawing depth reference")?;
        values[i] = Some(depth(&mut src)?);
    }
    let mut out = Vec::with_capacity(input.len());
    for (i, &link) in refs.iter().enumerate() {
        if values[i].is_none() {
            let previous = values[link].context("Missing drawing depth")?;
            ensure!(previous[0] != 255, "Repeated explicit parent");
            values[i] = Some(previous);
        }
        out.extend_from_slice(values[i].context("Missing drawing depth")?);
    }
    ensure!(out.len() == input.len(), "Incorrect drawing depth length");
    Ok(out)
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
struct Tint {
    status: u8,
    data: [u8; 16],
}

impl Tint {
    fn read(src: &mut &[u8], status: u8) -> Result<Self> {
        let data = if status == 1 { take(src, 16)?.try_into()? } else { [0; 16] };
        Ok(Self { status, data })
    }
    fn write(self, v: &mut Vec<u8>) {
        if self.status == 1 { v.extend_from_slice(&self.data); }
    }
}

#[derive(Default)]
struct Page {
    nodes: usize,
    colours: usize,
}

// The original scene stores page lengths in text. Read only those fields
// and skip embedded integers so their bytes cannot masquerade as markers.
fn pages(mut text: &[u8], fields: bool, count: usize) -> Result<(usize, Vec<Page>)> {
    if fields {
        get(&mut text)?;
        for _ in 0..7 {
            let n = usize::try_from(get(&mut text)?)?;
            take(&mut text, n)?;
        }
    }
    let mut remaining = count;
    let mut result = Vec::new();
    let mut prefix = 0;
    let mut pending = false;
    while let Some((&tag, tail)) = text.split_first() {
        text = tail;
        match tag {
            4 => {
                let len = usize::try_from(get(&mut text)?)?;
                ensure!(len > 0 && len % 44 == 0 && len <= 44 * 28, "Invalid drawing page");
                remaining = remaining.checked_sub(len / 44).context("Extra drawing nodes")?;
                result.push(Page { nodes: len / 44, colours: 0 });
                pending = true;
            }
            5 => {
                let len = usize::try_from(get(&mut text)?)?;
                ensure!(len <= 1024, "Invalid colour page");
                if let Some(page) = result.last_mut() {
                    ensure!(pending, "Extra drawing colour page");
                    page.colours = len;
                } else {
                    prefix += len;
                    ensure!(prefix <= COMPRESSED_BLOCK, "Oversized colour prefix");
                }
                pending = false;
            }
            23 | 24 if fields => { get(&mut text)?; get(&mut text)?; }
            _ => {}
        }
    }
    ensure!(remaining == 0, "Missing drawing nodes");
    Ok((prefix, result))
}

fn pack_tints(mut src: &[u8], refs: &[usize], text: &[u8], fields: bool) -> Result<Option<Vec<u8>>> {
    let (prefix, pages) = pages(text, fields, refs.len())?;
    let size = src.len();
    let mut out = take(&mut src, prefix)?.to_vec();
    let mut values = vec![Tint::default(); refs.len()];
    let mut at = 0;
    for p in pages {
        let mut colours = take(&mut src, p.colours)?;
        let mut next = 0;
        while !colours.is_empty() {
            let index = take(&mut colours, 1)?[0];
            let id = usize::from(index & 127);
            ensure!((next..p.nodes).contains(&id), "Unsupported colour order");
            values[at + id] = Tint::read(&mut colours, if index < 128 { 1 } else { 2 })?;
            next = id + 1;
        }
        at += p.nodes;
    }
    ensure!(src.is_empty(), "Extra colour samples");
    let mut gap = 0;
    for (i, &link) in refs.iter().enumerate() {
        let prev = if link == LITERAL { Tint::default() } else { values[link] };
        if values[i] == prev { gap += 1; continue; }
        put(&mut out, gap * 3 + u64::from(values[i].status));
        values[i].write(&mut out);
        gap = 0;
    }
    Ok(pad(&out, size))
}

pub(super) fn tints(input: &[u8], commands: &[u8], text: &[u8], fields: bool) -> Result<Vec<u8>> {
    let refs = links(commands)?;
    let (prefix, pages) = pages(text, fields, refs.len())?;
    let mut src = payload(input)?;
    let mut out = take(&mut src, prefix)?.to_vec();
    let mut values = vec![None; refs.len()];
    let mut next = 0;
    while !src.is_empty() {
        let n = get(&mut src)?;
        let gap = usize::try_from(n / 3)?;
        ensure!(gap < refs.len() - next, "Invalid colour reference gap");
        next += gap;
        values[next] = Some(Tint::read(&mut src, (n % 3) as u8)?);
        next += 1;
    }
    let mut at = 0;
    for page in pages {
        let start = out.len();
        for id in 0..page.nodes {
            let prev = refs[at];
            let t = values[at].unwrap_or_else(|| {
                if prev == LITERAL { Tint::default() } else { values[prev].unwrap_or_default() }
            });
            values[at] = Some(t);
            at += 1;
            if t.status != 0 {
                out.push(id as u8 | if t.status == 2 { 128 } else { 0 });
                t.write(&mut out);
            }
        }
        ensure!(out.len() - start == page.colours, "Wrong drawing colour page length");
    }
    ensure!(out.len() == input.len(), "Wrong drawing colour length");
    Ok(out)
}

fn compress(data: &[u8]) -> Result<Vec<u8>> {
    use zstd::zstd_safe::CParameter;
    let mut encoder = zstd::bulk::Compressor::new(22)?;
    if data.len() > 2 * 1024 * 1024 {
        encoder.set_parameter(CParameter::HashLog(22))?;
        encoder.set_parameter(CParameter::ChainLog(24))?;
    }
    let packed = encoder.compress(data)?;
    let mut out = (packed.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(&packed);
    ensure!(section(&mut out.as_slice(), data.len())? == data, "Drawing section round trip failed");
    Ok(out)
}

pub(super) fn predict(group: &mut Cache, dir: &mut [u8]) -> Result<()> {
    for (i, row) in group.rows.iter().enumerate() {
        let codes = group.columns[6][row.parts[6].clone()].to_vec();
        let commands = codes.as_slice();
        if commands.is_empty() { continue; }
        let refs = links(commands)?;
        if row.flags & adaptive::PARENT != 0 {
            let original = &group.columns[3][row.parts[3].clone()];
            if let Some(packed) = pack_depth(original, &refs) {
                ensure!(depths(&packed, commands)? == original, "Drawing depth round trip failed");
                group.columns[3][row.parts[3].clone()].copy_from_slice(&packed);
                dir[1 + i] |= DEPTH;
            }
        }
        if row.parts[5].is_empty() { continue; }
        let text = if let Some(chunks) = &mut group.chunks {
            chunks.member(&group.columns[9], &group.rows, i)?
        } else { &group.columns[9][row.parts[9].clone()] };
        let stored = &group.columns[5][row.parts[5].clone()];
        let restored;
        let raw = if row.flags & adaptive::COLOUR != 0 {
            restored = adaptive::colours(stored)?;
            restored.as_slice()
        } else { stored };
        // Unusual order, unknown format or incomplete pages remain literal.
        let Ok(Some(packed)) = pack_tints(raw, &refs, text, row.fields) else { continue };
        ensure!(tints(&packed, commands, text, row.fields)? == raw, "Drawing colour round trip failed");
        group.columns[5][row.parts[5].clone()].copy_from_slice(&packed);
        dir[1 + i] |= TINT;
    }
    Ok(())
}

pub(super) fn repack(data: &[u8], codec: u32, count: usize) -> Result<Option<Vec<u8>>> {
    if codec != 6 { return Ok(None); }
    let mut src = data;
    let mut dir = section(&mut src, DIRECTORY + count + 1)?;
    ensure!(dir.len() >= count + 1, "Short drawing directory");
    if dir[1..=count].iter().any(|&n| n & (DEPTH | TINT) != 0) { return Ok(None); }
    let mut group = Cache::parse(data, 0, count, &LoadControl::default(), codec)?;
    let mut parts = [&[][..]; COLUMNS + 1];
    for part in &mut parts[1..] {
        let first = src;
        let n = u32::from_le_bytes(take(&mut src, 4)?.try_into()?) as usize;
        take(&mut src, n)?;
        *part = &first[..4 + n];
    }
    predict(&mut group, &mut dir)?;
    let mut selected: [Option<Vec<u8>>; COLUMNS + 1] = Default::default();
    for (flag, index) in [(DEPTH, 4), (TINT, 6)] {
        if !dir[1..=count].iter().any(|&n| n & flag != 0) { continue; }
        let compressed = compress(&group.columns[index - 1])?;
        if compressed.len() >= parts[index].len() {
            for n in &mut dir[1..=count] { *n &= !flag; }
        } else {
            selected[index] = Some(compressed);
        }
    }
    if selected.iter().all(Option::is_none) { return Ok(None); }
    let mut out = compress(&dir)?;
    for i in 1..=COLUMNS { out.extend_from_slice(selected[i].as_deref().unwrap_or(parts[i])); }
    Ok((out.len() < data.len()).then_some(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depth_changes_skip_literals_and_keep_explicit_parents() -> Result<()> {
        let mut commands = vec![1, 2, 0, 1];
        commands.extend_from_slice(&[0; 40]);
        let refs = links(&commands)?;
        let mut data = vec![0, 1, 1, 255, 42, 0];
        data.extend_from_slice(&[2; 40]);
        let mut packed = pack_depth(&data, &refs).unwrap();
        assert_eq!(&packed[..9], &[8, 0, 255, 42, 0, 0, 1, 1, 2]);
        assert_eq!(depths(&packed, &commands)?, data);
        packed[7] = 99;
        assert!(depths(&packed, &commands).is_err());
        assert!(links(&[1, 0]).is_err());
        assert!(links(&[]).is_err());
        Ok(())
    }

    #[test]
    fn colour_changes_keep_page_indices_invalid_samples_and_fragments() -> Result<()> {
        let mut commands = vec![1, 2];
        commands.resize(24, 0);
        let refs = links(&commands)?;
        let mut text = vec![5, 2, 4];
        put(&mut text, 24 * 44);
        text.push(5);
        let mut data = vec![128, 129];
        for i in 0..24u8 {
            if i == 7 { data.push(135); continue; }
            if i == 11 { continue; }
            data.push(i);
            data.extend_from_slice(&[8; 16]);
        }
        put(&mut text, (data.len() - 2) as u64);
        let mut packed = pack_tints(&data, &refs, &text, false)?.unwrap();
        assert_eq!(tints(&packed, &commands, &text, false)?, data);
        let mut fields = vec![100, 0, 0, 0, 0, 0, 0, 0, 23, 4, 5];
        fields.extend_from_slice(&text);
        assert_eq!(tints(&packed, &commands, &fields, true)?, data);
        assert!(tints(&packed, &commands, &text[..3], false).is_err());
        *packed.last_mut().unwrap() = 1;
        assert!(tints(&packed, &commands, &text, false).is_err());
        Ok(())
    }
}
