//! Static source hints, never execution evidence. Only report literal SetMember
//! pairs in level actions. Do not interpret jumps, evaluate a condition or
//! infer which instance a variable referred to.
use super::*;
use std::sync::{Arc, LazyLock};
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Write {
    pub symbol: u16,
    pub frame: u32,
    pub function: String,
    pub field: String,
    pub value: i32,
}
pub type Library = BTreeMap<String, Vec<Write>>;
pub static BUNDLED: LazyLock<Library> = LazyLock::new(|| {
    serde_json::from_str(include_str!("level_writes.json")).expect("level weapon evidence")
});
fn scan(data: &[u8], symbol: u16, frame: u32, out: &mut BTreeSet<Write>) -> Result<()> {
    let mut pending = vec![(data, Arc::<Vec<&[u8]>>::default(), &b""[..])];
    while let Some((body, mut pool, function)) = pending.pop() {
        let mut r = Reader::new(body);
        let mut literal = None;
        let mut variable = false;
        let mut loaded = false;
        while r.remaining() > 0 {
            let (tag, p) = op(&mut r)?;
            if tag == 0 {
                break;
            }
            if tag == 0x4f
                && let Some((field, value)) = literal.take()
            {
                out.insert(Write {
                    symbol,
                    frame,
                    function: String::from_utf8_lossy(function).into_owned(),
                    field,
                    value,
                });
            }
            literal = None;
            let got_var = tag == 0x1c && variable;
            variable = false;
            match tag {
                0x88 => {
                    let mut q = p.get(2..).context("Missing constants")?;
                    let mut strings = Vec::new();
                    for _ in 0..word(&p[..2])? {
                        let src = q;
                        let n = zero(&mut q)?;
                        strings.push(&src[..n]);
                    }
                    pool = Arc::new(strings);
                }
                0x8e | 0x9b => {
                    let mut header = p;
                    let n = zero(&mut header)?;
                    ensure!(header.len() >= 4, "Invalid function declaration");
                    let size = word(&p[p.len() - 2..])? as usize;
                    pending.push((r.take(size)?, pool.clone(), &p[..n]));
                }
                // On these level timelines, a named receiver can be encoded
                // as A0 / GetVariable / A3 / SetMember. Both payloads use the
                // same typed push encoding. Do not extend the MAIN recogniser.
                0x96 | 0xa0 | 0xa3 => {
                    let mut atoms = Vec::new();
                    push(p, &pool, |x| atoms.push(x))?;
                    variable = tag != 0xa3 && matches!(atoms.as_slice(), [Atom::Text(_)]);
                    let pair = match atoms.as_slice() {
                        [Atom::Reg(_), Atom::Text(k), Atom::N(v)] if tag == 0x96 => Some((*k, *v)),
                        [Atom::Text(k), Atom::N(v)] if loaded && tag != 0xa0 => Some((*k, *v)),
                        _ => None,
                    };
                    if let Some((field, v)) = pair
                        && let Ok(k) = std::str::from_utf8(field)
                        && (k == "weapon" || FIELDS.contains(&k))
                    {
                        literal = Some((k.to_owned(), v as i32));
                    }
                }
                _ => {}
            }
            loaded = got_var;
        }
    }
    Ok(())
}
fn extract(data: &[u8]) -> Result<Vec<Write>> {
    let mut r = Reader::new(data);
    ensure!(r.take(8)? == b"CTACT001", "Unknown archive");
    r.byte()?;
    let mut writes = BTreeSet::new();
    while r.remaining() > 0 {
        let symbol = r.word()?;
        let frame = u32::from_le_bytes(r.take(4)?.try_into()?);
        r.take(4)?;
        let tag = r.word()?;
        let len = u32::from_le_bytes(r.take(4)?.try_into()?) as usize;
        let body = r.take(len)?;
        match tag {
            12 => scan(body, symbol, frame, &mut writes)?,
            59 if len >= 2 => scan(&body[2..], word(&body[..2])?, frame, &mut writes)?,
            _ => {}
        }
    }
    Ok(writes.into_iter().collect())
}
pub fn from_archive(doc: &Archive) -> Result<Vec<Write>> {
    extract(&doc.decode()?)
}
pub fn from_pak(data: &[u8]) -> Result<Vec<Write>> {
    extract(&scripts::actions(&pak::decode(data)?)?.1)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn literal_requires_member_store() {
        let mut out = BTreeSet::new();
        let mut p = vec![4, 1, 0];
        p.extend(b"weapon\0");
        p.extend([7, 97, 0, 0, 0]);
        let mut data = vec![0x96, p.len() as u8, 0];
        data.extend(p);
        scan(&data, 3, 2, &mut out).unwrap();
        assert!(out.is_empty());
        data.push(0x4f);
        scan(&data, 3, 2, &mut out).unwrap();
        assert_eq!(out.first().unwrap().value, 97);
        assert!(scan(&data[..5], 1, 1, &mut out).is_err());
    }
    #[test]
    #[ignore = "Reference PAK files required"]
    fn reference_level_assignments() {
        use std::{fs, path::Path};
        let base = std::env::var_os("CT_BASELINES").unwrap();
        let mut all = Library::new();
        for folder in ["game/data/levels", "mods/crusades/levels", "mods/bossr/levels"] {
            let dir = Path::new(&base).join(folder);
            if !dir.is_dir() {
                continue;
            }
            for entry in fs::read_dir(dir).unwrap() {
                let p = entry.unwrap().path();
                if p.extension().is_none_or(|e| !e.eq_ignore_ascii_case("pak")) {
                    continue;
                }
                let b = fs::read(&p).unwrap();
                let w = from_pak(&b).unwrap_or_default();
                if folder == "game/data/levels" {
                    match p.file_stem().unwrap().to_str().unwrap() {
                        "level10" => assert!(w.iter().any(|a| a.function == "f_BringHorn"
                            && a.field == "weapon"
                            && a.value == 98)),
                        "level20" => assert!(w.iter().any(|a| a.symbol == 374
                            && a.frame == 2
                            && a.field == "weapon_magic_chance"
                            && a.value == 1)),
                        "level43" => assert!(w.iter().any(|a| a.function == "f_BringHorn"
                            && a.field == "weapon"
                            && a.value == 97)),
                        _ => {}
                    }
                }
                if !w.is_empty() {
                    all.insert(hex(&Sha256::digest(&b)), w);
                }
            }
        }
        println!("{} distinct PAKs with literal equipment writes", all.len());
        if let Some(path) = std::env::var_os("CT_WRITE_LEVEL_EVIDENCE") {
            fs::write(path, serde_json::to_vec(&all).unwrap()).unwrap();
        } else {
            assert_eq!(*BUNDLED, all);
        }
    }
}
