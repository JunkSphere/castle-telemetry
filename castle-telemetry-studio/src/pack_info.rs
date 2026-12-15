//! The final bytes of a resource pack are a UTF-8 JSON description, its
//! little-endian length, then CCTMETA1. The page index and page IDs do not
//! depend on a display name or on the path at which a pack was installed.
use crate::{container::hex, vanilla::Edition};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
const MARK: &[u8; 8] = b"CCTMETA1";
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Meta {
    pub key: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    pub index: String,
}
pub fn digest(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 || !s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?
    }
    Some(out)
}
impl Meta {
    pub fn label(&self) -> String {
        if self.version.is_empty() {
            self.name.clone()
        } else {
            format!("{} {}", self.name, self.version)
        }
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.key.is_empty()
                && self.key.len() <= 100
                && self
                    .key
                    .bytes()
                    .all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || x == b'-'),
            "Invalid pack key"
        );
        ensure!(
            !self.name.trim().is_empty()
                && self.name.trim() == self.name
                && self.name.len() <= 256
                && self.version.len() <= 80
                && !self
                    .name
                    .chars()
                    .chain(self.version.chars())
                    .any(|c| c.is_control()
                        || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')),
            "Invalid pack name or version"
        );
        ensure!(digest(&self.index).is_some(), "Invalid pack index digest");
        Ok(())
    }
    pub fn write(&self, mut f: impl Write) -> Result<()> {
        self.validate()?;
        let data = serde_json::to_vec(self)?;
        f.write_all(&data)?;
        f.write_all(&u32::try_from(data.len())?.to_le_bytes())?;
        f.write_all(MARK)?;
        Ok(())
    }
    pub fn read(f: &mut File) -> Result<(Option<Self>, u64)> {
        let len = f.metadata()?.len();
        if len < 12 {
            return Ok((None, len));
        }
        f.seek(SeekFrom::End(-12))?;
        let mut b = [0; 12];
        f.read_exact(&mut b)?;
        if &b[4..] != MARK {
            return Ok((None, len));
        }
        let size = u32::from_le_bytes(b[..4].try_into()?) as u64;
        ensure!(
            size <= 4096 && size + 12 <= len,
            "Bad resource pack metadata length"
        );
        let end = len - size - 12;
        f.seek(SeekFrom::Start(end))?;
        let mut bytes = vec![0; size as usize];
        f.read_exact(&mut bytes)?;
        let m = serde_json::from_slice::<Self>(&bytes)?;
        m.validate()?;
        Ok((Some(m), end))
    }
    pub fn open(p: &Path) -> Result<Option<Self>> {
        Ok(Self::read(&mut File::open(p)?)?.0)
    }
    pub fn edition(&self) -> Option<Edition> {
        for id in [Edition::Vanilla0614, Edition::Troll512v0614] {
            if self.index == id.index() {
                return Some(id);
            }
        }
        Some(Edition::Mod(digest(&self.index)?))
    }
}
#[derive(Clone, Debug)]
pub struct Item {
    pub id: Edition,
    pub label: String,
    pub path: PathBuf,
    pub present: bool,
}
pub fn scan(folder: &Path) -> Vec<Item> {
    let mut by_id = BTreeMap::new();
    let mut paths: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("cctpack"))
        })
        .collect();
    paths.sort();
    for path in paths {
        let (id, label) = match Meta::open(&path) {
            Ok(Some(meta)) => {
                let Some(id) = meta.edition() else { continue };
                (id, meta.label())
            }
            Ok(None) => {
                let Some((id, label)) = crate::mod_pack::legacy_identity(&path) else {
                    continue;
                };
                (id, label)
            }
            Err(_) => continue,
        };
        by_id.entry(id).or_insert(Item {
            id,
            label,
            path,
            present: true,
        });
    }
    for id in [Edition::Vanilla0614, Edition::Troll512v0614] {
        by_id.entry(id).or_insert_with(|| {
            let path = id.location_in(folder.parent().unwrap_or(folder));
            Item {
                id,
                label: id.label().into(),
                present: path.is_file(),
                path,
            }
        });
    }
    let mut v: Vec<_> = by_id.into_values().collect();
    v.sort_by_key(|r| {
        (
            match r.id {
                Edition::Vanilla0614 => 0,
                Edition::Troll512v0614 => 1,
                _ => 2,
            },
            r.label.to_lowercase(),
        )
    });
    v
}
pub fn installed() -> Vec<Item> {
    crate::mod_pack::folder().map_or_else(|_| vec![], |f| scan(&f))
}
pub fn fallback(id: Edition) -> String {
    match id {
        Edition::Mod(x) => format!("Mod {}", hex(&x[..6])),
        _ => id.label().into(),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn renamed_pack_and_unicode_title() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("resource_packs");
        fs::create_dir(&dir).unwrap();
        let p = dir.join("any-file.cctpack");
        let mut f = File::create(&p).unwrap();
        f.write_all(b"payload").unwrap();
        let m = Meta {
            key: "extra".into(),
            name: "Test λ".into(),
            version: "17.4".into(),
            index: "aa".repeat(32),
        };
        m.write(f).unwrap();
        assert_eq!(Meta::open(&p).unwrap(), Some(m));
        assert_eq!(scan(&dir).last().unwrap().label, "Test λ 17.4");
        fs::write(&p, b"\xff\xff\xff\xffCCTMETA1").unwrap();
        assert!(Meta::open(&p).is_err());
    }
}
