//! Standalone offline coverage audit. Run cargo run --release --example
//! recording_audit -- session.cctlog > coverage.tsv. Place any referenced
//! art packs in resource_packs beside the example executable before opening a linked log.
#![allow(dead_code)]
use castle_telemetry_studio::{
    artwork,
    session::{self, Session},
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
// Offline audit output keeps stable field names regardless of Studio's UI language.
mod i18n {
    pub fn tr(key: &str) -> &str { key }
}
#[path = "../src/gui/attributes.rs"]
mod attributes;
#[path = "../src/gui/tree.rs"]
mod tree;

#[derive(Default)]
struct Counts {
    n: u64,
    first: u64,
    last: u64,
    unique: u64,
    units: BTreeSet<u64>,
}
type Key = (u32, String, String, String, String);
#[derive(Default)]
struct Check {
    stats: BTreeMap<Key, Counts>,
    at: u64,
    ctx: u32,
    name: String,
}
impl Check {
    fn add(&mut self, kind: &str, role: &str, key: &str, uid: u64, n: u64) {
        if n == 0 {
            return;
        }
        let r = self
            .stats
            .entry((
                self.ctx,
                self.name.clone(),
                kind.into(),
                role.into(),
                key.into(),
            ))
            .or_default();
        if r.n == 0 {
            r.first = self.at
        }
        if r.n == 0 || self.at != r.last {
            r.unique += 1
        }
        if uid != 0 {
            r.units.insert(uid);
        }
        r.n += n;
        r.last = self.at;
    }
    fn one(&mut self, kind: &str) {
        self.add(kind, "", "", 0, 1)
    }
}
fn main() -> anyhow::Result<()> {
    let path = std::env::args().nth(1).unwrap();
    let mut file = Session::open(Path::new(&path), |_| {})?;
    let info = file.info.clone();
    let cat = info.assets.as_ref().unwrap();
    let mut c = Check::default();
    let chosen = info.preferred_context();
    eprintln!(
        "{} records. Preferred {chosen}. {:?} {:?}",
        info.ticks.len(),
        info.context_details,
        info.warnings
    );
    let mut shape_seen = BTreeSet::new();
    let mut invalid = BTreeSet::new();
    for (i, t) in info.ticks.iter().enumerate() {
        if i % 5000 == 0 {
            eprintln!("{i} of {}", info.ticks.len())
        }
        c.ctx = t.context;
        c.at = t.tick;
        if c.name != t.scene() {
            c.name = t.scene().to_owned()
        }
        c.one("indexed");
        if t.flags() != 0 {
            c.add("flags", "", &format!("0x{:x}", t.flags()), 0, 1);
        }
        if !info.context_details[&t.context].gameplay() {
            c.one("auxiliary");
            continue;
        }
        let d = match file.detail(i) {
            Ok(d) => d,
            Err(e) => {
                c.add("read_error", "", &e.to_string(), 0, 1);
                continue;
            }
        };
        c.one("read");
        let w = cat
            .manifest
            .scenes
            .iter()
            .find(|s| s.name == t.scene())
            .and_then(|s| s.world.as_ref());
        let mut locals = BTreeSet::new();
        if let Some(w) = w {
            match tree::Tree::read(&d.records) {
                Err(e) => c.add("invalid_tree", "", e, 0, 1),
                Ok(None) => c.one("missing_tree"),
                Ok(Some(tr)) => {
                    c.one("tree");
                    if tr.world_only {
                        c.one("world_only")
                    }
                    let plan = world::build(w, &tr, &d.records);
                    let mut n = [0u64; 6];
                    for (j, node) in tr.nodes.iter().enumerate() {
                        let ink = &plan[j];
                        n[0] += 1;
                        if !node.visible {
                            continue;
                        }
                        if ink.0 {
                            n[1] += 1;
                            continue;
                        }
                        if ink.1 {
                            n[2] += 1;
                            continue;
                        }
                        if node.clip {
                            n[3] += 1;
                            if node.total > 0 && (node.frame == 0 || node.frame > node.total) {
                                c.add(
                                    "clip_frame_outside_recorded_total",
                                    "",
                                    &format!("#{} {}/{}", node.symbol, node.frame, node.total),
                                    0,
                                    1,
                                )
                            }
                            if let Some(v) = w.clips.get(&node.symbol)
                                && node.frame as usize > v.len()
                                && node.parent.is_some()
                            {
                                c.add(
                                    "outside_local_timeline",
                                    "",
                                    &format!("#{} {}/{}", node.symbol, node.frame, v.len()),
                                    0,
                                    1,
                                )
                            }
                            continue;
                        }
                        if !w.shapes.contains_key(&node.symbol) {
                            n[5] += 1;
                            c.add(
                                "missing_local_symbol",
                                "",
                                &format!("#{}", node.symbol),
                                0,
                                1,
                            );
                            continue;
                        }
                        n[4] += 1;
                        let key = (t.scene(), node.symbol);
                        if shape_seen.insert(key)
                            && let Err(e) = w.masked_leaf(node.symbol, &[])
                        {
                            invalid.insert(key);
                            eprintln!("Leaf {} #{} {e}", t.scene(), node.symbol)
                        }
                        if invalid.contains(&key) {
                            c.add("leaf_probe_failed", "", &format!("#{}", node.symbol), 0, 1)
                        }
                        if let Some(k) = ink.2 {
                            locals.insert(k);
                        }
                    }
                    for (k, count) in [
                        "nodes",
                        "external_nodes",
                        "masked_or_zero_opacity",
                        "local_clips",
                        "local_shapes",
                        "unresolved_leaves",
                    ]
                    .into_iter()
                    .zip(n)
                    {
                        c.add(k, "", "", 0, count)
                    }
                }
            }
        } else {
            c.one("no_level_dictionary")
        }
        for a in attributes::styled(&d, Some(&info)) {
            let v = a.record;
            let role = a.role();
            let uid = v["uid"].as_u64().unwrap_or(0);
            c.add("entity", role, "", uid, 1);
            if !a.active()
                || v["display_visible"] == false
                || session::display_position(v).is_none()
            {
                c.add("inactive_or_hidden", role, "", uid, 1);
                continue;
            }
            if castle_telemetry_studio::animation::is_popup(v) {
                c.add("popup", role, "", uid, 1);
                continue;
            }
            if world::key(v).is_some_and(|k| locals.contains(&k)) {
                c.add("level_actor", role, "", uid, 1);
                continue;
            }
            if let Some(s) = &a.animation {
                c.add(
                    if s.tile.blank {
                        "blank_tile"
                    } else if s.estimated {
                        "estimated_selector"
                    } else {
                        "atlas_pose"
                    },
                    role,
                    "",
                    uid,
                    1,
                );
                if !s.tile.blank && cat.image(&s.tile.sheet).is_none() {
                    c.add("absent_atlas_sheet", role, &s.tile.sheet, uid, 1)
                }
            } else {
                let name = if a.sprite.is_some() {
                    "static_sprite"
                } else {
                    "no_atlas_match"
                };
                let id = a
                    .boss_name()
                    .or_else(|| v["fx_label"].as_str())
                    .unwrap_or("");
                let num = |k: &str| v[k].as_u64().unwrap_or(0);
                let props = &v["properties"];
                let item = ["e_type", "item_type", "animal_type", "p_type"]
                    .into_iter()
                    .filter_map(|k| props[k]["value"].as_f64().map(|val| format!("{k}={val}")))
                    .collect::<Vec<_>>()
                    .join(" ");
                let label = format!(
                    "{id} {item} root {}/{} body length {}",
                    num("frame"),
                    num("frames"),
                    num("body_frames")
                );
                c.add(name, role, &label, uid, 1);
            }
        }
    }
    eprintln!(
        "{} distinct level shapes, {} single-leaf failures",
        shape_seen.len(),
        invalid.len()
    );
    println!(
        "context\tscene\tcheck\trole\tdetail\tobservations\tticks\tfirst\tlast\tdistinct_ids\tfirst_ids"
    );
    for ((ctx, name, k, r, t), v) in c.stats {
        let ids = v
            .units
            .iter()
            .take(5)
            .map(u64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        println!(
            "{ctx}\t{name}\t{k}\t{r}\t{}\t{}\t{}\t{}\t{}\t{}\t{ids}",
            t.replace(['\n', '\t', '\r'], " "),
            v.n,
            v.unique,
            v.first,
            v.last,
            v.units.len()
        )
    }
    Ok(())
}
#[path = "audit_world.rs"]
mod world;
