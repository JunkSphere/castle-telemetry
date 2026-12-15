//! Read the supplied build's English ntext column from a local installation.
//! The support file contains file offsets only. Unmatched builds are ignored.
use super::bits::Reader;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path};
const INDEX: &[u8; 1214 * 4] = include_bytes!("english_offsets.bin");
const VERIFIED: &str = "c3c9e0aa7a59dc390841c80c63f894719a8618d6ac4cd786ea84c148eac2f75e";
pub fn english(root: &Path) -> Option<BTreeMap<u16, String>> {
    let file = root.parent()?.join("castle.exe");
    let meta = file.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() != 3_171_336 {
        return None;
    }
    let bytes = crate::assets::read_limited(&file, 3_171_336).ok()?;
    if crate::container::hex(&Sha256::digest(&bytes)) != VERIFIED {
        return None;
    }
    let mut result = BTreeMap::new();
    for (id, off) in INDEX.as_chunks::<4>().0.iter().enumerate() {
        let start = u32::from_le_bytes(*off) as usize;
        let Some(rest) = bytes.get(start..) else {
            continue;
        };
        let units = rest.as_chunks::<2>().0;
        let Some(len) = units.iter().take(4096).position(|u| *u == [0; 2]) else {
            continue;
        };
        let s: Vec<_> = units[..len]
            .iter()
            .map(|u| u16::from_le_bytes(*u))
            .collect();
        if let Ok(text) = String::from_utf16(&s) {
            result.insert(id as u16, text);
        }
    }
    Some(result)
}
/// Match only literal, unbranched 'instance.ntext = integer' in the
/// observed parent frame. This is metadata, never an ActionScript player.
pub fn labels<'a>(code: &'a [u8], out: &mut BTreeMap<&'a str, u16>) {
    let mut r = Reader::new(code);
    fn atom<'a>(r: &mut Reader<'a>, pool: &[&'a str]) -> Option<&'a str> {
        match r.byte().ok()? {
            0 => r.name().ok(),
            8 => pool.get(r.byte().ok()? as usize).copied(),
            9 => pool.get(r.word().ok()? as usize).copied(),
            _ => None,
        }
    }
    let mut pool = Vec::new();
    let mut last = None;
    let mut loaded = false;
    let mut target = None;
    let mut found = Vec::new();
    while let Ok(op) = r.byte() {
        if op == 0 {
            break;
        }
        if matches!(op, 0x99 | 0x9d | 0x8a | 0x8d | 0x3e | 0x8f) {
            return;
        }
        let data = if op >= 0x80 {
            let Ok(n) = r.word() else { return };
            let Ok(block) = r.take(n as usize) else {
                return;
            };
            block
        } else {
            &[]
        };
        if op == 0x88 {
            let mut table = Reader::new(data);
            let Ok(n) = table.word() else { return };
            pool.clear();
            for _ in 0..n {
                let Ok(text) = table.name() else { return };
                pool.push(text);
            }
            if table.remaining() != 0 {
                return;
            }
        }
        if op == 0x4f
            && let Some(item) = target.take()
        {
            found.push(item);
        }
        target = None;
        if op == 0x1c && last.is_some() && !loaded {
            loaded = true;
            continue;
        }
        if op == 0x96 {
            let mut args = Reader::new(data);
            let field = atom(&mut args, &pool);
            if let Some(name) = last.take()
                && loaded
                && field == Some("ntext")
                && args.byte().ok() == Some(7)
                && let Ok(bytes) = args.take(4)
                && args.remaining() == 0
                && let Ok(key) = u16::try_from(u32::from_le_bytes(bytes.try_into().unwrap()))
            {
                target = Some((name, key));
                loaded = false;
                continue;
            }
            last = field.filter(|s| !s.is_empty() && args.remaining() == 0);
        } else {
            last = None;
        }
        loaded = false;
    }
    out.extend(found);
}
#[test]
fn only_literal_writes() {
    let mut got = BTreeMap::new();
    labels(
        b"\x96\x07\0\0text1\0\x1c\x96\x0c\0\0ntext\0\x07]\x01\0\0O\0",
        &mut got,
    );
    assert_eq!(got.get("text1"), Some(&349));
    got.clear();
    labels(
        b"\x9d\x02\0\x02\0\x96\x07\0\0text1\0\x1c\x96\x0c\0\0ntext\0\x07]\x01\0\0O\0",
        &mut got,
    );
    assert!(got.is_empty());
}

#[test]
fn pooled_text_is_literal_and_in_range() {
    let mut out = BTreeMap::new();
    let mut ops = vec![0x88, 14, 0, 2, 0];
    ops.extend(b"text1\0ntext\0");
    ops.extend([
        0x96, 2, 0, 8, 0, 0x1c, 0x96, 7, 0, 8, 1, 7, 83, 1, 0, 0, 0x4f, 0,
    ]);
    labels(&ops, &mut out);
    assert_eq!(out.get("text1"), Some(&339));
    let mut invalid = ops.clone();
    invalid[21] = 2;
    let mut bad = BTreeMap::new();
    labels(&invalid, &mut bad);
    assert!(bad.is_empty());
}
