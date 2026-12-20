//! Demo codec 4. Move draw nodes out of the JSON and predict a clip from
//! its last appearance in this block. Never use a resource pack to *decode*
//! a recording: Studio can need these placements to select the pack itself.
//! A bad prediction only costs bytes. The recorded values always win.
use super::{COMPRESSED_BLOCK, delta::{self, get, put}};
use anyhow::{Context, Result, ensure};
use memchr::{memchr, memchr2, memmem};
use std::{collections::HashMap, io::Write};

const NODE: usize = 44;
const NODES: &[u8] = b",\"nodes\":\"";
const COLOURS: &[u8] = b",\"colours\":\"";
const HEX: &[u8] = b"0123456789abcdef";
type Node = [u8; NODE];

fn take<'a>(src: &mut &'a [u8], len: usize) -> Result<&'a [u8]> {
    let (part, rest) = src.split_at_checked(len).context("Short drawing column")?;
    *src = rest;
    Ok(part)
}

fn column<'a>(src: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = usize::try_from(get(src)?)?;
    take(src, n)
}

fn clocks(input: &[u8]) -> Result<(&[u8], &[u8])> {
    let mut body = input;
    for _ in 0..3 { column(&mut body)?; }
    Ok((&input[..input.len() - body.len()], body))
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn parent(node: &Node) -> u16 {
    u16::from_le_bytes([node[0], node[1]])
}

#[derive(Default)]
struct Drawings {
    parents: Vec<u8>,
    literal: Vec<u8>,
    cookies: Vec<u8>,
    colours: Vec<u8>,
    refs: Vec<u8>,
    masks: Vec<u8>,
    patches: Vec<u8>,
    previous_parent: u16,
    distance: usize,
    // Each clip has an allocation cookie. Static children without a cookie
    // can instead be followed by their parent, symbol and drawing depth.
    path: Vec<u64>,
    history: HashMap<u64, (usize, Node)>,
}

impl Drawings {
    fn node(&mut self, node: Node) {
        let parent = parent(&node);
        self.parents.extend(parent.wrapping_sub(self.previous_parent).to_le_bytes());
        self.previous_parent = parent;
        let life = word(&node, 40);
        let symbol = u16::from_le_bytes([node[2], node[3]]);
        if parent == 0 { self.path.clear(); }
        let ancestor = self.path.get((parent as usize).wrapping_sub(1)).copied().unwrap_or(0);
        let key = if life != 0 {
            u64::from(life) << 16 | u64::from(symbol)
        } else {
            // This key is an encoder hint, never a proof of identity.
            (ancestor.wrapping_mul(0x100000001b3) ^ (u64::from(word(&node, 4)) << 16)
                ^ u64::from(symbol)) | (1 << 63)
        };
        self.path.push(key);
        let index = self.parents.len() / 2 - 1;
        if let Some((old, base)) = self.history.insert(key, (index, node))
            && base[2..4] == node[2..4] && base[40..] == node[40..]
        {
            // Runs of consecutive nodes usually keep the same back distance,
            // even when a new actor has changed their absolute indices.
            let distance = index - old;
            let change = distance.abs_diff(self.distance) as u64;
            put(&mut self.refs, 2 * change + u64::from(distance < self.distance));
            self.distance = distance;
            let mut mask = 0;
            for i in 0..9 {
                let at = 4 + i * 4;
                let diff = word(&node, at).wrapping_sub(word(&base, at));
                if diff != 0 {
                    mask |= 1 << i;
                    self.patches.extend(diff.to_le_bytes());
                }
            }
            put(&mut self.masks, mask);
        } else {
            put(&mut self.refs, 1);
            self.literal.extend_from_slice(&node[2..40]);
            self.cookies.extend_from_slice(&node[40..]);
        }
    }
}

fn nibble(x: u8) -> Option<u8> {
    match x {
        b'0'..=b'9' => Some(x - b'0'),
        b'a'..=b'f' => Some(x - b'a' + 10),
        _ => None,
    }
}

// Leave incomplete fields, capitalised hex and unknown layouts literal.
// No JSON parser, float conversion, or dependency on preceding blocks.
pub(super) fn encode(input: &[u8]) -> Option<Vec<u8>> {
    let (prefix, body) = clocks(input).ok()?;
    if input.len() > COMPRESSED_BLOCK || memchr2(4, 5, body).is_some()
        || memmem::find(body, NODES).is_none()
    {
        return None;
    }
    let mut art = Drawings::default();
    let mut text = Vec::with_capacity(body.len() / 2);
    let mut last = 0;
    let mut binary = [0u8; 28 * NODE];
    for pos in memchr::memchr_iter(b',', body) {
        let tail = &body[pos..];
        let (marker, field) = if tail.starts_with(NODES) {
            (4, NODES)
        } else if tail.starts_with(COLOURS) {
            (5, COLOURS)
        } else {
            continue;
        };
        let value = &tail[field.len()..];
        let Some(n) = memchr(b'"', value) else { break };
        let len = n / 2;
        if n % 2 != 0 || (marker == 4 && (len == 0 || len % NODE != 0 || len > binary.len()))
            || (marker == 5 && len > 1024)
        {
            continue;
        }
        let data = &mut binary[..len];
        if data.iter_mut().zip(value[..n].as_chunks::<2>().0).try_for_each(|(dst, pair)| {
            *dst = (nibble(pair[0])? << 4) | nibble(pair[1])?;
            Some(())
        }).is_none() {
            continue;
        }
        if marker == 4 {
            for &node in data.as_chunks::<NODE>().0 { art.node(node); }
        } else {
            art.colours.extend_from_slice(data);
        }
        text.extend_from_slice(&body[last..pos]);
        text.push(marker);
        put(&mut text, len as u64);
        last = pos + field.len() + n + 1;
    }
    if art.parents.is_empty() { return None; }
    text.extend_from_slice(&body[last..]);
    art.literal.append(&mut art.cookies);
    if art.masks.is_empty() { art.refs.clear(); }
    let mut out = Vec::with_capacity(input.len());
    out.extend_from_slice(prefix);
    for col in [art.parents, art.literal, art.colours, art.refs, art.masks, art.patches] {
        put(&mut out, col.len() as u64);
        out.extend_from_slice(&col);
    }
    out.extend_from_slice(&text);
    (out.len() < input.len()).then_some(out)
}

fn restore_nodes(
    parents: &[u8], literal: &[u8], mut refs: &[u8], mut masks: &[u8],
    mut patches: &[u8], raw: usize,
) -> Result<Vec<u8>> {
    let count = parents.len() / 2;
    ensure!(count != 0 && parents.len() % 2 == 0 && count <= raw / (2 * NODE)
        && literal.len() % 42 == 0 && literal.len() / 42 <= count, "Invalid drawing size");
    let (mut mid, mut cookies) = literal.split_at(literal.len() / 42 * 38);
    let referenced = !refs.is_empty();
    let mut out = Vec::with_capacity(count * NODE);
    let mut distance = 0usize;
    let mut parent = 0u16;
    for (index, &step) in parents.as_chunks::<2>().0.iter().enumerate() {
        parent = parent.wrapping_add(u16::from_le_bytes(step));
        let code = if referenced { get(&mut refs)? } else { 1 };
        let mut node = [0; NODE];
        if code == 1 {
            node[2..40].copy_from_slice(take(&mut mid, 38)?);
            node[40..].copy_from_slice(take(&mut cookies, 4)?);
        } else {
            let diff = usize::try_from(code / 2)?;
            distance = if code & 1 == 0 { distance.checked_add(diff) } else { distance.checked_sub(diff) }
                .context("Invalid drawing distance")?;
            ensure!((1..=index).contains(&distance), "Drawing reference outside block");
            let at = (index - distance) * NODE;
            node.copy_from_slice(&out[at..at + NODE]);
            let mask = get(&mut masks)?;
            ensure!(mask < 512, "Invalid drawing mask");
            for bit in 0..9 {
                if mask & (1 << bit) != 0 {
                    let at = 4 + bit * 4;
                    let value = word(&node, at).wrapping_add(word(take(&mut patches, 4)?, 0));
                    node[at..at + 4].copy_from_slice(&value.to_le_bytes());
                }
            }
        }
        node[..2].copy_from_slice(&parent.to_le_bytes());
        out.extend_from_slice(&node);
    }
    ensure!(mid.is_empty() && cookies.is_empty() && refs.is_empty() && masks.is_empty()
        && patches.is_empty(), "Unused drawing data");
    Ok(out)
}

pub(super) fn expand(input: &[u8], raw: usize) -> Result<Vec<u8>> {
    ensure!((1..=COMPRESSED_BLOCK).contains(&raw) && input.len() <= raw, "Invalid scene block");
    let (header, mut body) = clocks(input)?;
    let parents = column(&mut body)?;
    let literal = column(&mut body)?;
    let mut colours = column(&mut body)?;
    let refs = column(&mut body)?;
    let masks = column(&mut body)?;
    let patches = column(&mut body)?;
    let data = restore_nodes(parents, literal, refs, masks, patches, raw)?;
    let mut nodes = data.as_slice();
    let mut out = vec![0u8; raw];
    let mut dst = out.as_mut_slice();
    dst.write_all(header)?;
    while let Some(pos) = memchr2(4, 5, body) {
        dst.write_all(&body[..pos])?;
        let marker = body[pos];
        body = &body[pos + 1..];
        let len = usize::try_from(get(&mut body)?)?;
        let bytes = if marker == 4 {
            ensure!(len != 0 && len % NODE == 0 && len <= 28 * NODE, "Invalid node page");
            dst.write_all(NODES)?;
            take(&mut nodes, len)?
        } else {
            ensure!(len <= 1024, "Invalid colour page");
            dst.write_all(COLOURS)?;
            take(&mut colours, len)?
        };
        let (text, tail) = dst.split_at_mut_checked(len * 2).context("Scene expansion overflow")?;
        for (pair, &v) in text.chunks_exact_mut(2).zip(bytes) {
            pair[0] = HEX[(v >> 4) as usize];
            pair[1] = HEX[(v & 15) as usize];
        }
        dst = tail;
        dst.write_all(b"\"")?;
    }
    ensure!(nodes.is_empty() && colours.is_empty(), "Unused scene fields");
    dst.write_all(body)?;
    let used = raw - dst.len();
    out.truncate(used);
    Ok(out)
}

pub(super) fn decode(input: &[u8], raw: usize) -> Result<Vec<u8>> {
    delta::decode(&expand(input, raw)?, raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut rows = Vec::new();
        // Reorder the same two clips, skip a sibling, renumber parents and
        // wrap every patchable word. Keep the symbol and lifetime constant.
        for (i, cookie) in [1u32, 2, 1, 1, 2, 1].into_iter().enumerate() {
            let mut node = [if i % 2 == 0 { 0xff } else { 0 }; NODE];
            node[0..2].copy_from_slice(&(i as u16 % 2).to_le_bytes());
            node[2..4].copy_from_slice(&79u16.to_le_bytes());
            node[40..].copy_from_slice(&cookie.to_le_bytes());
            let hex = crate::container::hex(&node);
            let colour = if i == 3 { "ffaacc" } else { "" };
            writeln!(rows, "{{\"event\":\"display_tree\",\"tick\":{i},\"nodes\":\"{hex}\",\"colours\":\"{colour}\"}}").unwrap();
        }
        rows
    }

    #[test]
    fn changes_and_incomplete_fields_are_lossless() {
        let mut raw = sample();
        raw.extend_from_slice(br#","nodes":"ABCDEF","nodes":"xy","colours":"0","nodes":"01234"#);
        let columns = delta::encode(&raw).unwrap();
        let packed = encode(&columns).unwrap();
        assert_eq!(expand(&packed, raw.len()).unwrap(), columns);
        assert_eq!(decode(&packed, raw.len()).unwrap(), raw);
        for i in 0..packed.len() {
            assert!(decode(&packed[..i], raw.len()).is_err());
        }
        for i in [0, 1, raw.len() - 1, raw.len() + 1, COMPRESSED_BLOCK + 1] {
            assert!(decode(&packed, i).is_err());
        }
        for c in [4, 5] {
            let mut text = columns.clone();
            text.push(c);
            assert!(encode(&text).is_none());
        }
        for pos in 0..raw.len() {
            for fragment in [&raw[..pos], &raw[pos..]] {
                if let Some(encoded) = delta::encode(fragment).and_then(|v| encode(&v)) {
                    assert_eq!(decode(&encoded, fragment.len()).unwrap(), fragment);
                }
            }
        }
    }

    #[test]
    fn bounds_history_and_rejects_unconsumed_data() {
        let parents = [0, 0, 0xff, 0xff];
        let literal = [39; 42];
        let restore = |refs: &[u8], masks: &[u8], changes: &[u8]| {
            restore_nodes(&parents, &literal, refs, masks, changes, 176)
        };
        assert!(restore(&[1, 2], &[0], &[]).is_ok());
        for refs in [&[0, 1][..], &[1, 0], &[1, 4], &[1, 3], &[1], &[1, 2, 0]] {
            assert!(restore(refs, &[0], &[]).is_err());
        }
        assert!(restore(&[1, 2], &[0x80, 4], &[]).is_err());
        assert!(restore(&[1, 2], &[1], &[1, 2, 3]).is_err());
        assert!(restore(&[1, 2], &[0, 0], &[]).is_err());
        assert!(restore(&[1, 2], &[0], &[0]).is_err());
        assert!(restore_nodes(&parents, &[0; 84], &[], &[], &[], 175).is_err());
        assert!(restore_nodes(&parents, &[0; 84], &[], &[], &[], 176).is_ok());
    }
}
