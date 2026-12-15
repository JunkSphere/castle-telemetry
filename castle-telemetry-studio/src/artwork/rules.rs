//! Strictly static inspection of root AVM1 declarations in a CTACT001 archive.
//! Never dispatch a function, follow a branch, or accept a number from a script
//! as a resource size. Unsupported control flow leaves the rule unknown.
pub mod level;
use super::{
    bits::Reader,
    pak,
    scripts::{self, Archive},
};
use crate::container::hex;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
pub struct Rules {
    pub functions: BTreeMap<String, String>,
    pub weapons: BTreeMap<u32, u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub stats: Table,
}
pub const FIELDS: [&str; 8] = [
    "weapon_strength",
    "weapon_defense",
    "weapon_magic",
    "weapon_agility",
    "weapon_critical",
    "weapon_magic_type",
    "weapon_magic_chance",
    "weapon_level",
];
pub type Stats = [Option<i32>; 8];
pub type Table = BTreeMap<u32, Stats>;
// The 0.6.18 packs predate the extra columns. Each of the two tables was
// extracted independently from a known f_WeaponStats body, including its
// referenced constants. Do not choose one by edition/filename or scene name.
static COMPAT: std::sync::LazyLock<BTreeMap<String, Table>> = std::sync::LazyLock::new(|| {
    serde_json::from_str(include_str!("weapon_tables.json")).expect("bundled equipment tables")
});
fn chances(table: &Table) -> BTreeMap<u32, u32> {
    table
        .iter()
        .filter_map(|(&id, v)| Some((id, u32::try_from(v[4]?).ok()?)))
        .collect()
}
impl Rules {
    pub fn table(&self) -> Option<&Table> {
        if !self.stats.is_empty() {
            return Some(&self.stats);
        }
        let old = COMPAT.get(self.functions.get("f_WeaponStats")?)?;
        (old.len() == self.weapons.len()
            && old.iter().all(|(id, v)| {
                v[4].and_then(|x| u32::try_from(x).ok()) == self.weapons.get(id).copied()
            }))
        .then_some(old)
    }
}
fn word(v: &[u8]) -> Result<u16> {
    Ok(u16::from_le_bytes(v.try_into()?))
}
fn zero(v: &mut &[u8]) -> Result<usize> {
    let end = v
        .iter()
        .position(|&b| b == 0)
        .context("Unterminated name")?;
    *v = &v[end + 1..];
    Ok(end)
}
fn op<'a>(r: &mut Reader<'a>) -> Result<(u8, &'a [u8])> {
    let tag = r.byte()?;
    let n = if tag < 128 { 0 } else { r.word()? as usize };
    Ok((tag, r.take(n)?))
}
#[derive(Debug, PartialEq, Copy, Clone)]
enum Atom<'a> {
    Reg(u8),
    N(u32),
    Text(&'a [u8]),
    Other,
}
fn push<'a>(mut p: &'a [u8], pool: &[&'a [u8]], mut emit: impl FnMut(Atom<'a>)) -> Result<()> {
    use Atom::*;
    while let Some((&t, tail)) = p.split_first() {
        p = tail;
        if t == 0 {
            let src = p;
            let n = zero(&mut p)?;
            emit(Text(&src[..n]));
            continue;
        }
        let len = *([0, 4, 0, 0, 1, 1, 8, 4, 1, 2]
            .get(t as usize)
            .context("Unknown push")?);
        let b = p.get(..len).context("Truncated push")?;
        p = &p[len..];
        emit(match t {
            4 => Reg(b[0]),
            1 => {
                let x = f32::from_le_bytes(b.try_into()?) as f64;
                if f64::from(x as i32) == x {
                    N(x as i32 as u32)
                } else {
                    Other
                }
            }
            6 => {
                let mut raw: [u8; 8] = b.try_into()?;
                raw.rotate_left(4);
                let x = f64::from_le_bytes(raw);
                if f64::from(x as i32) == x {
                    N(x as i32 as u32)
                } else {
                    Other
                }
            }
            7 => N(u32::from_le_bytes(b.try_into()?)),
            8 | 9 => {
                let id = if t == 8 {
                    b[0] as usize
                } else {
                    word(b)? as usize
                };
                Text(pool.get(id).context("Missing constant")?)
            }
            _ => Other,
        });
    }
    Ok(())
}
fn fingerprint(header: &[u8], code: &[u8], pool: &[&[u8]]) -> Result<String> {
    let mut h = Sha256::new();
    h.update((header.len() as u32).to_le_bytes());
    h.update(header);
    h.update(code);
    // Include the strings actually read. Editing a separate routine, or adding a
    // new unused constant, need not invalidate this one. Relocated indices may
    // conservatively produce an unknown function.
    let mut r = Reader::new(code);
    while r.remaining() > 0 {
        let (tag, bytes) = op(&mut r)?;
        match tag {
            0x96 | 0xa0..=0xa2 => push(bytes, pool, |v| {
                if let Atom::Text(t) = v {
                    h.update((t.len() as u32).to_le_bytes());
                    h.update(t);
                }
            })?,
            0..=0x7f | 0x87 | 0x99 | 0x9d => {}
            _ => bail!("Unsupported function action"),
        }
    }
    Ok(hex(&h.finalize()))
}
fn assignment(row: &mut Stats, atoms: &[Atom<'_>]) -> Result<()> {
    let [Atom::Reg(1), Atom::Text(name), Atom::N(v)] = atoms else {
        bail!("Non-constant weapon assignment")
    };
    if let Some(i) = FIELDS.iter().position(|s| s.as_bytes() == *name) {
        row[i] = Some(*v as i32);
    }
    Ok(())
}
fn weapon_table(code: &[u8], pool: &[&[u8]]) -> Result<Table> {
    use Atom::*;
    // Recognise the simple register-based f_WeaponStats switch. Require straight
    // constant stores and a common exit. Never evaluate code to infer a value.
    let mut ops = Vec::new();
    let mut r = Reader::new(code);
    while r.remaining() > 0 {
        let at = code.len() - r.remaining();
        let (tag, bytes) = op(&mut r)?;
        let mut a = Vec::new();
        if tag == 0x96 {
            push(bytes, pool, |v| a.push(v))?
        }
        let to = if matches!(tag, 0x99 | 0x9d) {
            let delta = word(bytes)? as i16;
            ensure!(delta >= 0, "Back edge");
            code.len() - r.remaining() + delta as usize
        } else {
            0
        };
        ops.push((at, tag, a, to, bytes));
    }
    let mut i = 0;
    let mut init = [None; 8];
    while i + 1 < ops.len() && ops[i + 1].1 == 0x4f {
        assignment(&mut init, &ops[i].2)?;
        i += 2;
    }
    ensure!(
        init[4] == Some(0)
            && i + 4 < ops.len()
            && ops[i].2 == [Reg(2)]
            && ops[i + 1].1 == 0x87
            && ops[i + 1].4 == [0],
        "Unknown weapon switch"
    );
    i += 2;
    let mut targets = BTreeMap::new();
    while i + 2 < ops.len() && ops[i + 1].1 == 0x66 && ops[i + 2].1 == 0x9d {
        let id = match ops[i].2.as_slice() {
            [N(v)] if targets.is_empty() => *v,
            [Reg(0), N(v)] => *v,
            _ => bail!("Dynamic weapon case"),
        };
        ensure!(
            targets.insert(ops[i + 2].3, id).is_none(),
            "Ambiguous weapon target"
        );
        i += 3;
    }
    ensure!(
        !targets.is_empty() && ops.get(i).is_some_and(|o| o.1 == 0x99),
        "No default exit"
    );
    let exit = ops[i].3;
    i += 1;
    let mut out = BTreeMap::new();
    while i < ops.len() && ops[i].0 < exit {
        let n = targets
            .remove(&ops[i].0)
            .context("Unexpected code between cases")?;
        let mut row = init;
        while i + 1 < ops.len() && ops[i + 1].1 == 0x4f {
            assignment(&mut row, &ops[i].2)?;
            i += 2;
        }
        let fallthrough = ops.get(i).is_some_and(|o| o.0 == exit);
        ensure!(
            (fallthrough || ops.get(i).is_some_and(|o| o.1 == 0x99 && o.3 == exit))
                && out.insert(n, row).is_none(),
            "Unexpected case exit"
        );
        if !fallthrough {
            i += 1;
        }
    }
    ensure!(
        targets.is_empty() && ops.get(i).map_or(code.len(), |o| o.0) == exit,
        "Invalid switch destination"
    );
    ensure!(
        i == ops.len() || (i + 2 == ops.len() && ops[i].4 == [3] && ops[i + 1].1 == 0x3e),
        "Nontrivial weapon postprocessing"
    );
    Ok(out)
}
fn inspect(data: &[u8]) -> Result<Rules> {
    let mut tags = Reader::new(data);
    ensure!(tags.take(8)? == b"CTACT001", "Wrong archive header");
    tags.byte()?;
    let mut out = Rules::default();
    let mut seen = BTreeSet::new();
    while tags.remaining() > 0 {
        let root = tags.word()? == 0;
        tags.take(8)?;
        let tag = tags.word()?;
        let n = u32::from_le_bytes(tags.take(4)?.try_into()?) as usize;
        let data = tags.take(n)?;
        if !root || tag != 12 {
            continue;
        }
        let mut r = Reader::new(data);
        let mut pool = Vec::new();
        while r.remaining() > 0 {
            let (t, p) = op(&mut r)?;
            if t == 0 {
                break;
            }
            if t == 0x88 {
                pool.clear();
                let mut q = p.get(2..).context("Missing constant pool")?;
                for _ in 0..word(&p[..2])? {
                    let src = q;
                    let n = zero(&mut q)?;
                    pool.push(&src[..n]);
                }
                continue;
            }
            if !matches!(t, 0x9b | 0x8e) {
                continue;
            }
            let mut q = p;
            let end = zero(&mut q)?;
            ensure!(q.len() >= 4, "Bad function header");
            let code = r.take(word(&q[q.len() - 2..])? as usize)?;
            let Ok(name) = std::str::from_utf8(&p[..end]) else {
                continue;
            };
            if !matches!(
                name,
                "f_Damage"
                    | "f_WeaponStats"
                    | "f_MeleeCheckHit"
                    | "f_MagicExplosionCheckHit"
                    | "f_StompCheckHit"
                    | "f_ProjectileHit"
                    | "f_FireBurnHit"
                    | "f_ExplosionCheckHit"
                    | "f_AddItem"
                    | "f_EnemyDropItem"
                    | "f_SetTargets"
                    | "f_CheckEQ"
            ) {
                continue;
            }
            if !seen.insert(name) {
                out.functions.remove(name);
                if name == "f_WeaponStats" {
                    out.weapons.clear();
                    out.stats.clear();
                }
                continue;
            }
            if t != 0x8e {
                continue;
            }
            if let Ok(hash) = fingerprint(p, code, &pool) {
                out.functions.insert(name.into(), hash);
            }
            if name == "f_WeaponStats"
                && q.starts_with(&[2, 0])
                && q.get(5..)
                    .is_some_and(|s| s.starts_with(b"\x01zone\0\x02num\0"))
            {
                out.stats = weapon_table(code, &pool).unwrap_or_default();
                out.weapons = chances(&out.stats);
            }
        }
    }
    Ok(out)
}
pub fn from_pak(raw: &[u8]) -> Result<Rules> {
    inspect(&scripts::actions(&pak::decode(raw)?)?.1)
}
pub fn from_archive(doc: &Archive) -> Result<Rules> {
    inspect(&doc.decode()?)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_pushes_and_unresolved_stores() {
        use Atom::*;
        let mut bytes = vec![7, 255, 255, 255, 255, 6];
        let mut double = (-4f64).to_le_bytes();
        double.rotate_left(4);
        bytes.extend(double);
        bytes.push(1);
        bytes.extend(3.25f32.to_le_bytes());
        let mut v = vec![];
        push(&bytes, &[], |a| v.push(a)).unwrap();
        assert_eq!(v, [N(u32::MAX), N((-4i32) as u32), Other]);
        let mut row = [None; 8];
        assert!(assignment(&mut row, &[Reg(1), Text(b"weapon_strength"), Other]).is_err());
        assert!(Rules::default().table().is_none());
    }
    #[test]
    fn strings_in_other_functions_do_not_affect_rule() {
        let hash = |pool: &[&[u8]]| fingerprint(b"a", &[0x96, 2, 0, 8, 0], pool);
        assert_eq!(
            hash(&[b"crit", b"a"]).unwrap(),
            hash(&[b"crit", b"kill"]).unwrap()
        );
        assert_ne!(hash(&[b"crit"]).unwrap(), hash(&[b"skip"]).unwrap());
        assert!(hash(&[]).is_err());
        assert!(inspect(b"CTACT001\x07\x03").is_err());
    }
    #[test]
    #[ignore = "Local reference data"]
    fn read_main_files() {
        let base = std::env::var_os("CT_BASELINES").unwrap();
        for (n, d) in ["game/data", "mods/crusades"].into_iter().enumerate() {
            let b =
                std::fs::read(std::path::Path::new(&base).join(d).join("game/main.pak")).unwrap();
            let r = from_pak(&b).unwrap();
            println!("{} {} {:?}", d, r.weapons.len(), r.functions.keys());
            assert_eq!(r.stats.len(), if n == 0 { 85 } else { 89 });
            let mut old = r.clone();
            old.stats.clear();
            assert_eq!(old.table(), Some(&r.stats));
            old.weapons.clear();
            assert_eq!(old.table(), None);
            assert_eq!(r.stats[&22], [-1, 0, 3, 3, 0, 0, 0, 15].map(Some));
            assert!(r.functions.contains_key("f_Damage"));
            assert_eq!(r.weapons[&25], 100);
        }
    }
}
