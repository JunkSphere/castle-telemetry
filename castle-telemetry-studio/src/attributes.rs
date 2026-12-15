//! Compact change histories for attributes captured directly from script objects.
//! The catalogue is display metadata only. No field is synthesized from it.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

pub static VANILLA: LazyLock<BTreeSet<&'static str>> = LazyLock::new(|| {
    include_str!("vanilla.txt")
        .lines()
        .filter(|s| !s.is_empty())
        .collect()
});

pub fn vanilla_path(name: &str) -> bool {
    if VANILLA.contains(name) {
        return true;
    }
    for base in ["resists", "magic_unlocks", "combo_unlocks"] {
        if let Some(suffix) = name.strip_prefix(base)
            && (suffix == ".length"
                || suffix
                    .strip_prefix('[')
                    .and_then(|s| s.strip_suffix(']'))
                    .is_some_and(|s| s.parse::<u16>().is_ok()))
        {
            return true;
        }
    }
    false
}
#[derive(Clone, Debug, Default)]
struct Life {
    last: Option<u64>,
    baselines: Vec<u64>,
    columns: BTreeMap<u32, Vec<Change>>,
    live: usize,
}
#[derive(Clone, Debug, Default)]
struct Change {
    tick: u64,
    tag: u32,
    bits: u32,
    a: u32,
    b: u32,
    status: u8,
}
impl Change {
    fn cell(&self, texts: &[String]) -> Value {
        let mut c = json!({"status":match self.status{0=>"missing",1=>"ok",2=>"fault",_=>"unsupported"},"type":self.tag});
        if self.status != 1 {
            return c;
        }
        c["raw_bits"] = format!("0x{:08x}", self.bits).into();
        match self.tag {
            0x80000000 => c["value"] = Value::Null,
            2 => c["value"] = Value::Bool(self.bits & 255 != 0),
            4 => c["value"] = (self.bits as i32).into(),
            16 => c["value"] = json!(f32::from_bits(self.bits)),
            8 => {
                c["name_id"] = (self.bits & 65535).into();
                c["string_status"] = self.b.into();
                c["value"] = texts[self.a as usize].clone().into();
            }
            _ if self.a != 0 => {
                c["object"] = format!("0x{:08x}", self.a).into();
                c["allocation_cookie"] = self.b.into();
            }
            _ => {}
        }
        c
    }
}
fn number(n: &Value) -> Result<u32> {
    Ok(u32::try_from(
        n.as_u64().context("Missing attribute number")?,
    )?)
}

#[derive(Clone, Debug, Default)]
pub struct Index {
    lookup: BTreeMap<String, u32>,
    names: BTreeMap<u32, String>,
    labels: BTreeSet<String>,
    lives: BTreeMap<(u32, u64), Life>,
    texts: Vec<String>,

    changes: usize,

    pub observed: BTreeSet<String>,
    pub samples: u64,
    pub partial: u64,
    pub max_per_actor: usize,
    pub issues: u32,
}
impl Index {
    // An excerpt begins mid-life. Encode exactly the active cells at its
    // first observation, omitting fields that were removed or reset earlier.
    pub(crate) fn selection_attrs(
        &self,
        v: &mut Value,
        named: &mut BTreeSet<u32>,
        initial: bool,
    ) -> Result<()> {
        let uid = v["uid"].as_u64().context("Missing actor UID")?;
        let ctx = number(&v["context"])?;
        let tick = v["tick"].as_u64().context("Missing tick")?;
        let a = &mut v["attrs"];
        a.as_object_mut()
            .context("Invalid actor baseline")?
            .remove("names");
        if uid != 0 && initial && a["reset"] != true {
            let life = self
                .lives
                .get(&(ctx, uid))
                .context("Missing actor timeline")?;
            let base = life.baselines.partition_point(|n| *n <= tick);
            let start = *life
                .baselines
                .get(base.checked_sub(1).context("No actor baseline")?)
                .context("Missing actor baseline")?;
            let mut cells = Vec::new();
            for (&id, col) in &life.columns {
                let end = col.partition_point(|c| c.tick <= tick);
                if end == 0 {
                    continue;
                }
                let cell = &col[end - 1];
                if cell.tick < start || cell.status == 0 {
                    continue;
                }
                let mut row = vec![
                    id.into(),
                    cell.status.into(),
                    cell.tag.into(),
                    cell.bits.into(),
                ];
                if cell.tag == 8 {
                    row.push(self.texts[cell.a as usize].clone().into());
                    row.push(cell.b.into());
                } else if cell.a != 0 || cell.b != 0 {
                    row.push(cell.a.into());
                    row.push(cell.b.into());
                }
                cells.push(Value::Array(row));
            }
            ensure!(
                a["count"] == cells.len(),
                "Actor baseline mismatch at {tick} for #{uid}"
            );
            a["reset"] = true.into();
            a["changes"] = Value::Array(cells);
        }
        let mut names = Vec::new();
        if let Some(rows) = a["changes"].as_array() {
            for row in rows {
                let id = number(&row[0])?;
                if named.insert(id) {
                    names.push(json!([
                        id,
                        self.names.get(&id).context("Missing property name")?
                    ]));
                }
            }
        }
        if !names.is_empty() {
            a["names"] = Value::Array(names);
        }
        Ok(())
    }

    pub fn summary(&self) -> Value {
        json!({"samples":self.samples,"partial":self.partial,"issue_flags":self.issues,
            "max_per_actor":self.max_per_actor,"changes":self.changes,"direct_and_expanded_names":self.names.len(),
            "vanilla_reference":VANILLA.len(),"observed_fields":self.observed.len(),
            "extra_fields":self.observed.iter().filter(|n|!vanilla_path(n)).collect::<Vec<_>>()})
    }
    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.labels.iter()
    }
    pub fn ingest(&mut self, e: &Value) -> Result<()> {
        if let Some(props) = e["properties"].as_object() {
            for (key, v) in props {
                if v["status"] != "missing" && !self.observed.contains(key) && key.len() <= 1024 {
                    self.observed.insert(key.clone());
                }
            }
        }
        let Some(attr) = e.get("attrs") else {
            return Ok(());
        };
        ensure!(attr.is_object(), "Invalid actor attributes");
        let ctx = number(&e["context"])?;
        let uid = e["uid"].as_u64().context("Missing attribute UID")?;
        let tick = e["tick"].as_u64().context("Missing attribute tick")?;
        let count = number(&attr["count"])? as usize;
        let flags = attr.get("flags").map(number).transpose()?.unwrap_or(0);
        let reset = attr["reset"] == true;
        self.samples += 1;
        self.max_per_actor = self.max_per_actor.max(count);
        if flags != 0 {
            self.partial += 1;
            self.issues |= flags;
        }
        if let Some(new) = attr.get("names") {
            let rows = new.as_array().context("Invalid attribute name table")?;
            for r in rows {
                let id = number(&r[0])?;
                let name = r[1].as_str().context("Missing attribute name")?;
                ensure!(
                    id > 0
                        && !name.is_empty()
                        && name.len() <= 1024
                        && self.names.insert(id, name.into()).is_none()
                        && self.labels.insert(name.into()),
                    "Conflicting attribute name"
                );
                if crate::analysis::KEYS.contains(&name) {
                    self.lookup.insert(name.to_owned(), id);
                }
            }
        }
        if uid == 0 {
            ensure!(
                flags != 0 && count == 0,
                "Anonymous actor cannot inherit fields"
            );
            return Ok(());
        }
        let life = self.lives.entry((ctx, uid)).or_default();
        ensure!(
            life.last.is_none_or(|t| t <= tick),
            "Out-of-order actor snapshots"
        );
        ensure!(reset || life.last.is_some(), "Actor delta has no baseline");
        ensure!(
            flags == 0 || reset,
            "Incomplete actor snapshot requires a reset"
        );
        life.last = Some(tick);
        if reset {
            life.baselines.push(tick);
            life.live = 0;
        }
        let baseline = *life.baselines.last().context("Missing actor baseline")?;
        if let Some(rows) = attr.get("changes") {
            let changes = rows.as_array().context("Invalid actor change list")?;
            self.changes += changes.len();
            let mut previous = 0;
            for change in changes {
                let a = change.as_array().context("Expected an attribute tuple")?;
                ensure!(matches!(a.len(), 1 | 4 | 6), "Invalid attribute tuple");
                let id = number(&a[0])?;
                ensure!(id > previous, "Unordered or duplicate actor attribute");
                previous = id;
                let name = self
                    .names
                    .get(&id)
                    .context("Unknown attribute dictionary ID")?;
                let column = life.columns.entry(id).or_default();
                let active = !reset
                    && column
                        .last()
                        .is_some_and(|v| v.tick >= baseline && v.status != 0);
                let mut value = Change {
                    tick,
                    ..Default::default()
                };
                if a.len() == 1 {
                    ensure!(active, "Cannot remove unknown attribute");
                    life.live -= 1;
                } else {
                    if !active {
                        life.live += 1;
                    }
                    if !self.observed.contains(name) {
                        self.observed.insert(name.clone());
                    }
                    value.status = u8::try_from(number(&a[1])?)?;
                    ensure!((1..=3).contains(&value.status), "Unknown attribute status");
                    value.tag = number(&a[2])?;
                    value.bits = number(&a[3])?;
                    if value.tag == 8 {
                        ensure!(a.len() == 6, "Missing interned attribute text");
                        let s = a[4].as_str().context("Invalid attribute text")?;

                        value.a = u32::try_from(self.texts.len())?;
                        self.texts.push(s.into());
                        value.b = number(&a[5])?;
                    } else if a.len() == 6 {
                        value.a = number(&a[4])?;
                        value.b = number(&a[5])?;
                    }
                }
                column.push(value);
            }
        }
        ensure!(
            count == life.live,
            "Actor attribute count mismatch at tick {tick}, UID {uid}"
        );
        Ok(())
    }
    pub(crate) fn current<'a>(&'a self, v: &'a Value) -> impl Fn(&str) -> Option<f64> + 'a {
        let life = self.lives.get(&(
            v["context"].as_u64().unwrap_or_default() as u32,
            v["uid"].as_u64().unwrap_or_default(),
        ));
        move |key| {
            let cell = &v["properties"][key];
            if cell["status"] == "ok" {
                return crate::analysis::num(cell);
            }
            let l = life?;
            if l.last != v["tick"].as_u64() {
                return None;
            }
            let c = l.columns.get(self.lookup.get(key)?)?.last()?;
            if c.tick < *l.baselines.last()? || c.status != 1 {
                return None;
            }
            let n = match c.tag {
                2 => (c.bits & 255 != 0) as u8 as f64,
                4 => c.bits as i32 as f64,
                16 => f32::from_bits(c.bits) as f64,
                _ => return None,
            };
            n.is_finite().then_some(n)
        }
    }
    pub fn expand(&self, e: &mut Value, budget: &mut usize) -> Result<()> {
        if e["event"] != "entity" || e.get("attrs").is_none() {
            return Ok(());
        }
        let ctx = number(&e["context"])?;
        let uid = e["uid"].as_u64().context("Missing UID")?;
        let tick = e["tick"].as_u64().context("Missing tick")?;
        let flags = e["attrs"]["flags"].as_u64().unwrap_or_default();
        let count = e["attrs"]["count"].as_u64().unwrap_or_default();
        let obj = e.as_object_mut().unwrap();
        obj.remove("attrs");
        obj.insert("attribute_flags".into(), flags.into());
        obj.insert("attribute_count".into(), count.into());
        let Some(life) = self.lives.get(&(ctx, uid)) else {
            return Ok(());
        };
        let i = life.baselines.partition_point(|t| *t <= tick);
        if i == 0 {
            return Ok(());
        }
        let baseline = life.baselines[i - 1];
        let properties = obj
            .entry("properties")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .context("Invalid entity properties")?;
        for (id, history) in &life.columns {
            let end = history.partition_point(|v| v.tick <= tick);
            let Some(v) = end.checked_sub(1).map(|i| &history[i]) else {
                continue;
            };
            if v.tick < baseline || v.status == 0 {
                continue;
            }
            let name = &self.names[id];
            *budget = budget
                .checked_sub(
                    160 + name.len()
                        + if v.tag == 8 {
                            self.texts[v.a as usize].len()
                        } else {
                            0
                        },
                )
                .context("Tick attribute size overflow")?;
            if !properties.contains_key(name) || properties[name]["status"] != "ok" {
                properties.insert(name.clone(), v.cell(&self.texts));
            }
        }
        Ok(())
    }
}
pub fn issue_text(flags: u32) -> String {
    [
        (1, "unreadable memory"),
        (2, "size limit"),
        (4, "name lookup"),
        (8, "time budget"),
        (16, "queue full"),
        (32, "no stable ID"),
        (64, "incomplete pages"),
        (128, "incomplete string"),
    ]
    .into_iter()
    .filter_map(|(bit, name)| (bit & flags != 0).then_some(name))
    .collect::<Vec<_>>()
    .join(", ")
}
