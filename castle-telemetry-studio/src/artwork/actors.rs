//! One streaming pass over the recording. Join by context and actor life,
//! not by slot. Include visible death timelines after AI deactivation.
use super::{
    auto::Builder,
    locate::{Library, Target},
    motion,
    movie::Movie,
    pak,
    render::{self, Outfit},
};
use crate::assets::Sprite;
use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

type Life = (u32, u64);
type Instances = BTreeMap<String, BTreeMap<Life, u16>>;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Cell {
    object: String,
    allocation_cookie: u32,
    status: String,
    value: Value,
    uid: u64,
    string_status: Option<u8>,
}
impl Cell {
    fn number(&self) -> Option<f64> {
        (self.status == "ok").then(|| self.value.as_f64()).flatten()
    }
    fn index(&self) -> u16 {
        self.number()
            .filter(|x| *x >= 1. && *x <= 512. && x.fract() == 0.)
            .unwrap_or_default() as u16
    }
    fn enabled(&self) -> bool {
        self.status == "ok" && (self.value == true || self.number().is_some_and(|x| x != 0.))
    }
    fn text(&self) -> Option<&str> {
        if self.status != "ok" || self.string_status.is_some_and(|n| n != 1) {
            return None;
        }
        self.value
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 64)
    }
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Properties {
    helmet: Cell,
    shield: Cell,
    emblem: Cell,
    weapon: Cell,
    flag: Cell,
    wings: Cell,
    beefy: Cell,
    e_type: Cell,
    instance_name: Cell,
    spawn_family: Cell,
    animal_type: Cell,
    item_type: Cell,
    gem_type: Cell,
    weapon_type: Cell,
    active: Cell,
    health: Cell,
    x: Cell,
    y: Cell,
}
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Record {
    display_visible: Option<bool>,
    object: String,
    allocation_cookie: u32,
    parent_call_id: u64,
    display_number: Option<i64>,
    display_critical: Option<bool>,
    fx_label: String,
    event: String,
    context: u32,
    tick: u64,
    uid: u64,
    role: String,
    slot: Option<u64>,
    properties: Properties,
    call_id: u64,
    name: String,
    args: Vec<Cell>,
    r#return: Cell,
    frame: u16,
    frames: u16,
    body_frame: u16,
    body_frames: u16,
    inner_frame: u16,
    inner_frames: u16,
    spin_frame: u16,
    spin_frames: u16,
    laser_frame: u16,
    laser_frames: u16,
    child_frame: u16,
    child_frames: u16,
    attrs: Option<Changes>,
    body_parts: BTreeMap<String, [f64; 4]>,
    source: String,
}
#[derive(Default)]
struct LifeInfo {
    cosmetics: [u16; 2],
    birth: Option<u64>,
    family: String,
    appearance: Option<Look>,
}
#[derive(Clone, Default)]
struct Look {
    outfit: Outfit,
    enemy_type: u16,
    instance: String,
    spawn: String,
}
impl From<Properties> for Look {
    fn from(p: Properties) -> Self {
        let beefy = p.beefy.enabled();
        Self {
            outfit: Outfit {
                helmet: p.helmet.index(),
                emblem: p.emblem.index(),
                shield: p.shield.index(),
                weapon: if beefy { 0 } else { p.weapon.index() },
                beefy,
                flag: cosmetic(p.flag.index()),
                wings: cosmetic(p.wings.index()),
            },
            enemy_type: p.e_type.index(),
            instance: p.instance_name.text().unwrap_or_default().to_owned(),
            spawn: p.spawn_family.text().unwrap_or_default().to_owned(),
        }
    }
}
#[derive(Ord, PartialOrd, Eq, PartialEq, Clone, Debug)]
struct Human {
    role: String,
    outfit: Outfit,
    enemy_type: u16,
}
struct Sample {
    inactive_teleport: bool,
    motion: motion::Frame,
    tick: u64,
    uid: u64,
    role: String,
    x: Option<f64>,
    y: Option<f64>,
}
#[derive(Default)]
pub(super) struct Index {
    pub screens: bool,
    pub legacy_actor_movies: bool,
    pub legacy_frost_poses: bool,
    pub needs_frost_poses: bool,
    pub needs_actor_movies: bool,
    pub preview_differences: BTreeSet<String>,
    pub paranoid: bool,
    pub gameplay_scripts: bool,
    pub recorded_movies: BTreeSet<String>,
    pub attack_trees: bool,
    pub visual_trees: bool,
    pub field_ids: BTreeSet<u16>,
    pub sky_lengths: BTreeSet<u16>,
    // Revision 1 linked artwork was generated from the first child only.
    pub first_sky_lengths: BTreeSet<u16>,
    heal_calls: BTreeSet<Life>,
    palettes: BTreeMap<(u32, String, u32), u16>,
    lives: BTreeMap<Life, LifeInfo>,
    cosmetic_ids: [u32; 2],
    pub motion: motion::Index,
    new_enemy: BTreeMap<Life, String>,
    active: BTreeMap<u32, Vec<Sample>>,
    humans: BTreeMap<Human, usize>,
    external: BTreeMap<String, BTreeSet<Life>>,
    enemy_lengths: BTreeSet<u16>,
    unknown: BTreeSet<Life>,
    placed: BTreeMap<String, Instances>,
    aliases: BTreeMap<Life, super::aliases::Alias>,
    // Art is shared by every occurrence of this type.
    animals: BTreeSet<u16>,
    orb_poses: BTreeSet<(u16, u16)>,
    items: BTreeSet<(u16, u16)>,
    // Root and body playheads are one-based. Their totals also have to
    // match the local movie. A recycled item_type is not a sprite key.
    shots: BTreeSet<[u16; 4]>,

    pub sources: BTreeMap<String, Target>,
    legacy_level5: bool,
    legacy_candidates: BTreeMap<Life, String>,
}
fn external_name(raw: &str) -> Option<String> {
    if raw == "e_scorpion" {
        return Some("escorp".into());
    }
    let part = raw.strip_prefix("e_")?;
    if part.is_empty()
        || part.len() > 60
        || !part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
    {
        return None;
    }
    Some(format!("e{}", part.to_ascii_lowercase()))
}
fn cosmetic(n: u16) -> u16 {
    if n > 1 { n } else { 0 }
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Changes {
    reset: bool,
    names: Vec<(u32, String)>,
    changes: Vec<SelectorDelta>,
}
// A change may include an unrelated string or reference after the numeric fields.
#[derive(Deserialize)]
struct SelectorDelta(
    u32,
    #[serde(default)] u32,
    #[serde(default)] u32,
    #[serde(default)] u32,
    #[serde(default)] serde::de::IgnoredAny,
    #[serde(default)] serde::de::IgnoredAny,
);
impl Changes {
    fn update(&self, ids: &mut [u32; 2], state: &mut [u16; 2]) {
        if self.reset {
            *state = [0; 2];
        }
        for (id, name) in &self.names {
            match name.as_str() {
                "flag" => ids[0] = *id,
                "wings" => ids[1] = *id,
                _ => (),
            }
        }
        for (i, &id) in ids.iter().enumerate() {
            if id != 0
                && let Some(row) = self.changes.iter().find(|r| r.0 == id)
            {
                let number = match (row.1, row.2, row.3) {
                    (1, 4, n) => u16::try_from(n).unwrap_or(0),
                    (1, 16, n) => {
                        let f = f32::from_bits(n);
                        if f.is_finite() && f.fract() == 0. && f <= 65535. {
                            f as u16
                        } else {
                            0
                        }
                    }
                    _ => 0,
                };
                state[i] = cosmetic(number);
            }
        }
    }
}

// Most samples in a long session are effects. Their position, stats and
// attribute objects are irrelevant for choosing a tile. These rows avoid
// creating an entire actor record and owned JSON for every particle.
#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct Effect {
    context: u32,
    uid: u64,
    frame: u16,
    frames: u16,
    body_frame: u16,
    body_frames: u16,
    child_frame: u16,
    child_frames: u16,
    inner_frame: u16,
    inner_frames: u16,
    allocation_cookie: u32,
    display_number: Option<i64>,
    display_critical: Option<bool>,
    fx_label: String,
    object: String,
    role: String,
}
pub(super) enum Parsed {
    Effect(Effect),
    Actor(Box<Record>),
}
impl Parsed {
    pub(super) fn read(line: &[u8]) -> Option<Self> {
        if memchr::memmem::find(line, br#""fx_label":"#).is_some()
            && memchr::memmem::find(line, br#""attrs""#).is_none()
            && let Ok(fx) = serde_json::from_slice::<Effect>(line)
            && crate::session::is_effect(&fx.role)
        {
            return Some(Self::Effect(fx));
        }
        serde_json::from_slice::<Record>(line)
            .ok()
            .map(|r| Self::Actor(Box::new(r)))
    }
}
impl Index {
    pub(super) fn prepared(&mut self, row: Parsed) {
        match row {
            Parsed::Effect(fx) => self.accept_fx(fx),
            Parsed::Actor(e) => self.accept(*e),
        }
    }
    fn accept_fx(&mut self, e: Effect) {
        let ctx = e.context;
        let mut pose = if matches!(e.role.as_str(), "impact" | "fx")
            && e.body_frame == 0
            && e.body_frames == 0
            && e.child_frame == 0
            && e.child_frames == 0
            && e.frame > 0
            && e.frame <= e.frames
        {
            motion::Frame::root_only(e.frame, e.frames)
        } else {
            motion::Frame::effect(
                [e.frame, e.frames],
                [e.body_frame, e.body_frames],
                [e.child_frame, e.child_frames],
                [e.inner_frame, e.inner_frames],
            )
        };
        if let (Some(number), Some(critical)) = (e.display_number, e.display_critical) {
            let palette = if e.fx_label == "beefycount" {
                2
            } else {
                self.palettes
                    .get(&(ctx, e.object, e.allocation_cookie))
                    .copied()
                    .unwrap_or(0)
            };
            if let Some(code) = crate::animation::popup_code(number, critical, palette) {
                pose.popup = code;
                if palette != 0 {
                    self.motion
                        .palettes
                        .entry(e.frame)
                        .or_default()
                        .insert(format!("{ctx}/{}", e.uid), palette);
                }
            }
        }
        self.motion.effect(e.role, pose);
    }
}
impl Index {
    pub fn observe(&mut self, line: &[u8]) {
        // Historical sessions lack some of these records. Incomplete metadata
        // must not prevent background extraction.
        let Ok(e) = serde_json::from_slice::<Record>(line) else {
            return;
        };
        self.accept(e);
    }
    pub(super) fn accept(&mut self, e: Record) {
        let ctx = e.context;
        let id = (ctx, e.uid);
        if let Some(attrs) = &e.attrs {
            let mut unused = [0; 2];
            let dst = if e.uid != 0 && matches!(e.role.as_str(), "player" | "ally" | "enemy") {
                &mut self.lives.entry(id).or_default().cosmetics
            } else {
                &mut unused
            };
            attrs.update(&mut self.cosmetic_ids, dst);
        }
        if e.event == "entity" && e.role == "enemy" && !e.body_parts.is_empty() {
            self.motion.parts(id, e.frame, e.body_frame, e.body_parts);
        }
        if e.event == "call_enter" {
            if e.name == "f_Heal" {
                self.heal_calls.insert((ctx, e.call_id));
            }
            if e.name == "f_ShowVal"
                && let Some(dest) = e.args.first()
                && !dest.object.is_empty()
            {
                // MAIN supplies the palette as an AS object. Use the verified
                // call sites, never infer a crit from a large damage value.
                let palette = if e.args.get(4).is_some_and(Cell::enabled) {
                    // The fifth argument selects the custom colour sequence.
                    // An AS object identity alone is not a measured RGB value.
                    crate::animation::CUSTOM_POPUP
                } else if e.args.len() >= 4 {
                    u16::from(e.args[1].number().is_some_and(|n| n <= 0.))
                } else if self.heal_calls.contains(&(ctx, e.parent_call_id)) {
                    1
                } else {
                    2
                };
                self.palettes
                    .insert((ctx, dest.object.clone(), dest.allocation_cookie), palette);
            }
            if e.name == "f_NewEnemy"
                && e.call_id != 0
                && let Some(name) = e.args.first().and_then(Cell::text)
            {
                self.new_enemy.insert((ctx, e.call_id), name.to_owned());
            }
            return;
        }
        if e.event == "call_exit" {
            self.heal_calls.remove(&(ctx, e.call_id));
            if let Some(family) = self.new_enemy.remove(&(ctx, e.call_id))
                && e.r#return.uid > 0
                && e.r#return.status == "ok"
            {
                self.lives.entry((ctx, e.r#return.uid)).or_default().family = family;
            }
            return;
        }
        if e.event == "entity" {
            let p = &e.properties;
            if e.role == "enemy" && e.frame > 0 && e.frame <= e.frames {
                self.enemy_lengths.insert(e.frames);
            }
            if crate::session::is_effect(&e.role) {
                self.accept_fx(Effect {
                    context: e.context,
                    uid: e.uid,
                    frame: e.frame,
                    frames: e.frames,
                    body_frame: e.body_frame,
                    body_frames: e.body_frames,
                    child_frame: e.child_frame,
                    child_frames: e.child_frames,
                    inner_frame: e.inner_frame,
                    inner_frames: e.inner_frames,
                    allocation_cookie: e.allocation_cookie,
                    display_number: e.display_number,
                    display_critical: e.display_critical,
                    fx_label: e.fx_label,
                    object: e.object,
                    role: e.role,
                });
                return;
            }
            if e.role == "projectile" {
                let pose = [e.frame, e.frames, e.body_frame, e.body_frames];
                if e.frame != 0
                    && e.frame <= e.frames
                    && e.body_frame != 0
                    && e.body_frame <= e.body_frames
                {
                    self.motion.shot(pose, [e.inner_frame, e.inner_frames]);
                    self.shots.insert(pose);
                }
                return;
            }
            if e.role == "animal" {
                if p.animal_type.index() > 0 && p.active.enabled() {
                    self.animals.insert(p.animal_type.index());
                    self.orb_poses.insert((e.frame, e.frames));
                }
                return;
            }
            if e.role == "drop" {
                let item = p.item_type.index();
                let variant = match item {
                    9 | 15 => p.gem_type.index(),
                    14 => p.weapon_type.index(),
                    _ => 0,
                };
                if item > 0 {
                    self.items.insert((item, variant));
                }
                return;
            }
        }
        if e.uid == 0 {
            return;
        }
        let playhead = if e.event == "entity" {
            self.motion.frame(
                id,
                e.tick,
                [e.frame, e.frames],
                [e.body_frame, e.body_frames],
                [e.child_frame, e.child_frames],
                if e.spin_frame > 0 {
                    [e.inner_frame, e.inner_frames, e.spin_frame, e.spin_frames]
                } else {
                    [e.inner_frame, e.inner_frames, e.laser_frame, e.laser_frames]
                },
            )
        } else {
            motion::Frame::default()
        };
        let life = self.lives.entry(id).or_default();
        match e.event.as_str() {
            "identity" if e.source == "f_InsertEnemy_return" => life.birth = Some(e.tick),
            "appearance" => life.appearance = Some(e.properties.into()),
            "entity" if matches!(e.role.as_str(), "player" | "enemy" | "ally") => {
                let child = [e.child_frame.into(), e.child_frames.into()];
                let active = e.properties.active.enabled()
                    || crate::session::finishing_pose(
                        e.display_visible, e.properties.health.number(), child,
                        [e.body_frame.into(), e.body_frames.into()],
                    )
                    || (e.properties.active.status.is_empty()
                        || e.properties.active.status == "missing")
                        && e.slot == Some(0)
                        && e.role == "enemy";
                // The appearance may follow this sample. Check the identity
                // and level when the tick is complete, before adding poses.
                if !active && (self.legacy_frost_poses || e.role != "enemy"
                    || !crate::session::frost_teleport(
                        e.display_visible, [e.frame.into(), e.frames.into()], child,
                    ))
                {
                    return;
                }
                let batch = self.active.entry(ctx).or_default();
                if batch.first().is_some_and(|s| s.tick != e.tick) {
                    batch.clear();
                }
                {
                    batch.push(Sample {
                        inactive_teleport: !active,
                        motion: playhead,
                        tick: e.tick,
                        uid: e.uid,
                        role: e.role,
                        x: e.properties.x.number(),
                        y: e.properties.y.number(),
                    });
                }
            }
            _ => {}
        }
    }
    pub fn tick(&mut self, ctx: u32, tick: u64, scene: Option<&str>) {
        let Some(batch) = self.active.remove(&ctx) else {
            return;
        };
        for s in batch.into_iter().filter(|s| s.tick == tick) {
            let id = (ctx, s.uid);
            let Some(life) = self.lives.get(&id) else {
                continue;
            };
            let Some(look) = &life.appearance else {
                continue;
            };
            let pool = if !look.spawn.is_empty() {
                &look.spawn
            } else {
                &life.family
            };
            let name = if !pool.is_empty() {
                pool
            } else {
                &look.instance
            };
            if s.inactive_teleport {
                if name != "e_boss" || !matches!((scene, s.motion.total),
                    (Some("level83"), 8) | (Some("level51" | "soulflylevel30"), 7))
                {
                    continue;
                }
                self.needs_frost_poses = true;
            }
            let is_player = s.role != "enemy";
            let human = is_player
                || name == "e_human"
                || name.trim_end_matches(|c: char| c.is_ascii_digit()) == "e_human"
                || (pool.is_empty() && !name.starts_with("e_") && look.enemy_type != 0);
            if human && look.outfit.helmet != 0 {
                let key = Human {
                    role: s.role,
                    outfit: Outfit {
                        flag: life.cosmetics[0].max(look.outfit.flag),
                        wings: life.cosmetics[1].max(look.outfit.wings),
                        ..look.outfit
                    },
                    enemy_type: if is_player { 0 } else { look.enemy_type },
                };
                self.motion
                    .observe(motion::Key::Dressed(key.outfit), s.motion);
                *self.humans.entry(key).or_default() += 1;
                continue;
            }
            self.motion.observe(motion::Key::Enemy(id), s.motion);
            if !human
                && let Some(scene) = scene
                && s.motion.total > 0
                && !name.is_empty()
            {
                if let Some(alias) = super::aliases::alias(scene, name, s.motion.total)
                    .or_else(|| {
                        if self.legacy_actor_movies {
                            None
                        } else {
                            super::aliases::bossr(scene, name, pool, s.motion)
                        }
                    })
                {
                    self.aliases.insert(id, alias);
                }
                if !name.starts_with("e_") && scene.len() <= 100 {
                    self.placed
                        .entry(scene.to_ascii_lowercase())
                        .or_default()
                        .entry(name.clone())
                        .or_default()
                        .insert(id, s.motion.total);
                }
            }
            if !human && let Some(mut stem) = external_name(name) {
                // For numbered pool instances only strip the suffix when
                // the exact asset is absent and its family is unambiguous.
                if pool.is_empty()
                    && !self
                        .sources
                        .get(&stem)
                        .is_some_and(|v| !v.hashes.is_empty())
                {
                    let base = stem.trim_end_matches(|c: char| c.is_ascii_digit());
                    if self.sources.get(base).is_some_and(|v| !v.hashes.is_empty()) {
                        stem = base.into();
                    }
                }
                self.external.entry(stem).or_default().insert(id);
                continue;
            }
            self.unknown.insert(id);
            // Pre-0.4 captures lack instance names. Version-specific evidence
            // is checked again after scanning all source hashes. These are the
            // exact f_InsertEnemy birth coordinates in this level's script.
            if !is_player
                && life.birth == Some(tick)
                && scene == Some("soulflylevel5")
                && name.is_empty()
                && look.outfit.helmet == 0
                && look.enemy_type == 0
            {
                let key = match (s.x, s.y) {
                    (Some(4500.), Some(-500.)) => "ewarmach2",
                    (Some(4600.), Some(-500.)) | (Some(11700.), Some(-900.)) => "ebarboss2",
                    _ => continue,
                };
                self.legacy_candidates.insert(id, key.to_owned());
            }
        }
    }
    pub fn complete(&mut self, scenes: &BTreeMap<String, Target>) {
        let mut resolved_probes = BTreeSet::new();
        for (id, mut alias) in std::mem::take(&mut self.aliases) {
            if alias.pak == "escorp"
                && self.sources.get("main").is_some_and(|t| {
                    t.hashes.contains(
                        "e2c802702fae514de8f9959573a6bd2776bf3184c04b794c72c787d9fc63e84b",
                    )
                })
            {
                alias = super::aliases::troll_scorpion();
            }
            if !alias.confirmed(scenes, &self.sources)
                || (alias.is_bossr()
                    && (self.preview_differences.contains(alias.owner)
                        || self.preview_differences.contains(alias.pak)))
            {
                continue;
            }
            // Respect an actual named replacement captured in a mod.
            if self.external.iter().any(|(stem, ids)| {
                ids.contains(&id)
                    && stem != alias.pak
                    && self.sources.get(stem).is_some_and(|s| {
                        (!s.hashes.is_empty() || (alias.is_bossr() && s.ambiguous))
                            && !alias.known_probe(stem, s)
                    })
            }) {
                continue;
            }
            let bossr = alias.is_bossr();
            self.needs_actor_movies |= bossr;
            if bossr
                && let Some(look) = self.lives.get(&id).and_then(|l| l.appearance.as_ref())
                && let Some(probe) = external_name(&look.instance)
            {
                resolved_probes.insert(probe);
            }
            for (stem, ids) in &mut self.external {
                if ids.remove(&id) && bossr {
                    resolved_probes.insert(stem.clone());
                }
            }
            self.external
                .entry(alias.pak.into())
                .or_default()
                .insert(id);
            // Keep a verified alias strict when reading the actual movie, but
            // never count its digest as an extra observation from the recorder.
            let source = self.sources.entry(alias.pak.into()).or_default();
            if source.hashes.is_empty() {
                source.alias_only = true;
                source.hashes.insert(alias.pak_hash.into());
            }
            self.unknown.remove(&id);
        }
        // A failed e_poopN or e_batN probe can also have a failed
        // family probe. Keep it if any actor still needs that family.
        for stem in &resolved_probes {
            let base = stem.trim_end_matches(|c: char| c.is_ascii_digit());
            for name in [stem.as_str(), base] {
                if self.sources.get(name).is_some_and(|s| {
                    s.unavailable && !s.ambiguous && s.hashes.is_empty()
                }) && !self.external.iter().any(|(key, ids)| {
                    !ids.is_empty()
                        && (key == name || key.trim_end_matches(|c: char| c.is_ascii_digit()) == name)
                }) {
                    self.sources.remove(name);
                }
            }
        }
        // e_boss is an instance name. Once every use was resolved, a failed
        // probe for eboss.pak must not block automatic folder artwork.
        if self.external.get("eboss").is_some_and(BTreeSet::is_empty)
            && self.sources.get("eboss").is_some_and(|t| t.unavailable && t.hashes.is_empty())
        {
            self.sources.remove("eboss");
        }
        self.external.retain(|_, ids| !ids.is_empty());
        // Only search a level movie whose identity was recorded at capture.
        self.placed.retain(|stem, _| {
            let Some(target) = scenes.get(stem) else {
                return false;
            };
            if target.hashes.len() != 1
                || target.names.is_empty()
                || self.sources.contains_key(stem)
            {
                return false;
            }
            self.sources.insert(
                stem.clone(),
                Target {
                    hashes: target.hashes.clone(),
                    folders: target.folders.clone(),
                    ..Default::default()
                },
            );
            true
        });
        self.legacy_level5 = scenes.get("soulflylevel5").is_some_and(|v| {
            v.hashes.len() == 1
                && v.hashes
                    .contains("b076f00b53681dbdeb9483a08d7404bd744d1c0019a0b828c6cd99d909f8d9bb")
        });
        if self.legacy_level5 {
            for (id, stem) in &self.legacy_candidates {
                self.external.entry(stem.clone()).or_default().insert(*id);
                self.unknown.remove(id);
            }
        }
        self.unknown
            .retain(|id| !self.external.values().any(|ids| ids.contains(id)));
        self.lives.clear();
    }
    pub fn needed(&self) -> bool {
        !self.external.is_empty()
            || !self.humans.is_empty()
            || !self.animals.is_empty()
            || !self.items.is_empty()
            || !self.shots.is_empty()
            || !self.motion.effects.is_empty()
    }
    fn read(&self, data: &Library, stem: &str, automatic: bool) -> Result<(Vec<u8>, String)> {
        let fallback = Target::default();
        let target = self.sources.get(stem).unwrap_or(&fallback);
        let (bytes, hash) = data.visual(stem, target, automatic)?;
        let verified = if target.substitute {
            "artwork preview, different PAK"
        } else if target.alias_only {
            "verified alias SHA-256"
        } else if target.hashes.contains(&hash) {
            "capture SHA-256"
        } else {
            "local name only"
        };
        Ok((
            pak::decode(&bytes)?,
            format!("{stem}.pak  {verified}  {hash}"),
        ))
    }
    // Some enemies are named children of the game clip, with no enemy PAK.
    // Resolve the placement by name and require the recorded timeline length.
    pub fn level_sprites(
        &mut self,
        b: &mut Builder,
        data: &Library,
        automatic: bool,
        progress: &mut impl FnMut(&str),
    ) {
        for (stem, instances) in &std::mem::take(&mut self.placed) {
            if b.load.cancelled() { return; }
            progress(&format!("Checking {stem} character instances…"));
            let result = guard(|| {
                let (bytes, _) = self.read(data, stem, automatic)?;
                let mut movie = Movie::for_actors(&bytes)?;
                let view = movie.view()?;
                let mut groups = BTreeMap::<u16, (BTreeSet<Life>, BTreeSet<String>)>::new();
                for (name, ids) in instances {
                    let Some(symbol) = movie.placed(view.id, view.frame, name) else {
                        continue;
                    };
                    if movie.named(view.id, name) != Some(symbol) {
                        continue;
                    }
                    for (&id, &count) in ids {
                        if self.unknown.contains(&id) && movie.count(symbol) == usize::from(count) {
                            let g = groups.entry(symbol).or_default();
                            g.0.insert(id);
                            g.1.insert(name.clone());
                        }
                    }
                }
                for (symbol, (ids, names)) in groups {
                    movie.root = symbol;
                    let Some(image) = self.motion.preview(&movie, &ids) else {
                        continue;
                    };
                    let proto = b.character(image, "scene", false)?;
                    for &(ctx, uid) in &ids {
                        let mut rule = proto.clone();
                        rule.role = "enemy".into();
                        rule.properties.insert("@context".into(), ctx.into());
                        rule.properties.insert("@uid".into(), uid.into());
                        b.movies.insert((ctx, uid), (stem.clone(), symbol));
                        b.manifest.sprites.push(rule);
                        self.unknown.remove(&(ctx, uid));
                    }
                    b.report.details.push(format!(
                        "{stem}.pak  game symbol {symbol}, {} frames, {} identities",
                        movie.count(symbol),
                        ids.len()
                    ));
                    b.dynamic.entry(stem.clone()).or_default().extend(names);
                }
                Ok(())
            });
            if let Err(e) = result {
                b.report.skipped.push(format!("{stem} characters  {e:#}"));
            }
        }
    }
    pub fn animate(
        &self,
        b: &mut Builder,
        data: &Library,
        automatic: bool,
        progress: &mut impl FnMut(&str),
    ) -> Result<()> {
        guard(|| {
            self.motion.bake(
                b,
                |stem| self.read(data, stem, automatic).map(|(d, _)| d),
                progress,
            )
        })
    }
    // A successful actor_source can describe a numbered replacement or an
    // alternate PAK even if no appearance directly names it. Keep only
    // observed, unambiguous sources. Playback must still match the entire
    // display branch before it can select one of these extra dictionaries.
    fn additional_movies(&self) -> impl Iterator<Item = &str> {
        self.sources.iter().filter_map(move |(stem, src)| {
            (!self.enemy_lengths.is_empty()
                && stem.starts_with('e')
                && !self.external.contains_key(stem)
                && src.hashes.len() == 1 && !src.substitute
                && !src.ambiguous && !src.alias_only)
                .then_some(stem.as_str())
        })
    }

    fn retain_candidate(&self, b: &mut Builder, stem: &str, movie: &Movie<'_>) -> Result<()> {
        if !b.legacy_actor_movies
            && u16::try_from(movie.count(0)).ok().is_some_and(|n| self.enemy_lengths.contains(&n))
        {
            let world = movie.world(super::movie::View { id: 0, frame: 0, map: false })?;
            b.manifest.movies.insert(format!("@actor-candidate-{stem}"), world);
            b.needs_actor_movies = true;
            b.report.details.push(format!("{stem}.pak  available for exact enemy subtree matching"));
        }
        Ok(())
    }
    pub fn add(
        &self,
        b: &mut Builder,
        data: &Library,
        automatic: bool,
        progress: &mut impl FnMut(&str),
    ) {
        if !self.unknown.is_empty() {
            b.report.details.push(format!(
                "{} active identities without a usable sprite key, using markers",
                self.unknown.len()
            ));
        }
        if self.legacy_level5 && !self.legacy_candidates.is_empty() {
            b.report.details.push(format!("{} legacy boss matches by exact level fingerprint, insertion tick and scripted position",self.legacy_candidates.len()));
        }
        if self.visual_trees || self.attack_trees || !self.shots.is_empty() {
            progress("Preparing projectile frames…");
            let result = guard(|| {
                let (bytes, info) = self.read(data, "fx", automatic)?;
                let movie = Movie::for_actors(&bytes)?;
                let mut ready = 0;
                if self.visual_trees {
                    let key = "@pooled".to_string();
                    match guard(|| {
                        movie.world(super::movie::View {
                            id: 0,
                            frame: 0,
                            map: false,
                        })
                    }) {
                        Ok(w) => {
                            b.manifest.movies.insert(key, w);
                        }
                        Err(err) => b
                            .report
                            .skipped
                            .push(format!("fx.pak pickup and effect placements  {err}")),
                    }
                }
                if self.attack_trees && !self.sources.get("fx").is_some_and(|src| src.substitute) {
                    b.manifest.fx_frames = movie.count(0);
                    b.manifest.fx_bounds = movie
                        .shapes
                        .iter()
                        .map(|(&id, s)| {
                            let q = s.bounds;
                            (id, [q.x0 / 20., q.y0 / 20., q.x1 / 20., q.y1 / 20.])
                        })
                        .collect();
                }
                for &[frame, frames, body_frame, body_frames] in &self.shots {
                    if movie.count(0) != usize::from(frames) {
                        continue;
                    }
                    let Some(body) = movie.placed(0, usize::from(frame - 1), "body") else {
                        continue;
                    };
                    if movie.count(body) != usize::from(body_frames) {
                        continue;
                    }
                    let Ok(image) = guard(|| {
                        render::world_sprite(&movie, body, usize::from(body_frame - 1), None)
                    }) else {
                        continue;
                    };
                    let mut rule = b.character(image, "fx", false)?;
                    rule.role = "projectile".into();
                    rule.properties = BTreeMap::from([
                        ("@frame".into(), frame.into()),
                        ("@frames".into(), frames.into()),
                        ("@body_frame".into(), body_frame.into()),
                        ("@body_frames".into(), body_frames.into()),
                    ]);
                    b.manifest.sprites.push(rule);
                    ready += 1;
                }
                let total = self.shots.len();
                b.report
                    .details
                    .push(format!("{info}  {ready} of {total} projectile poses"));
                if ready < total {
                    b.report.skipped.push(
                        "Some projectile frames were unavailable. Studio will show markers.".into(),
                    );
                }
                Ok(())
            });
            if let Err(e) = result {
                b.report
                    .skipped
                    .push(format!("Projectile frames from fx.pak  {e:#}"));
            }
        }
        for (stem, role, pose, named, attribute) in [
            ("animals", "animal", "follow", "body", "animal_type"),
            ("fx", "drop", "item", "item", "item_type"),
        ] {
            let keys: Vec<_> = if role == "animal" {
                self.animals.iter().map(|&k| (k, 0)).collect()
            } else {
                self.items.iter().copied().collect()
            };
            let pickup = role == "animal" && !b.legacy_actor_movies
                && (self.screens || self.visual_trees)
                && self.sources.get(stem).is_some_and(|s| s.hashes.len() == 1);
            if keys.is_empty() && !pickup {
                continue;
            }
            progress(&format!("Preparing {stem}…"));
            let result = guard(|| {
                let (bytes, info) = self.read(data, stem, automatic)?;
                let movie = Movie::for_actors(&bytes)?;
                // 015. The notification can precede the active companion
                // and does not require a usable "follow" standing pose.
                let selection = || -> Result<(usize, u16)> {
                    let frame = movie.pose(pose).context("Missing root pose")?;
                    let body = movie.placed(0, frame, "body").context("Missing body clip")?;
                    Ok((frame, movie.placed(body, 0, named).context("No type selector")?))
                };
                let selected = selection();
                if role == "animal" && (pickup || selected.is_ok()) {
                    match movie.world(super::movie::View {
                        id: 0,
                        frame: 0,
                        map: false,
                    }) {
                        Ok(w) => {
                            b.manifest.movies.insert("@animals".to_string(), w);
                            b.needs_actor_movies |= keys.is_empty() || selected.is_err();
                        }
                        Err(err) => b
                            .report
                            .skipped
                            .push(format!("Animal placements unavailable ({err})")),
                    }
                }
                if keys.is_empty() {
                    return Ok(());
                }
                let (frame, selector) = selected?;
                if role == "animal" {
                    for &(index, total) in &self.orb_poses {
                        if let Ok(pic) = render::orb_shadow(&movie, frame, index, total) {
                            let mut shadow = b.character(pic, stem, false)?;
                            shadow.role = "orb_shadow".into();
                            shadow.properties.insert("frame".into(), index.into());
                            shadow.properties.insert("frames".into(), total.into());
                            b.manifest.sprites.push(shadow);
                        }
                    }
                }
                let start = b.manifest.sprites.len();
                let total = keys.len();
                for (kind, variant) in keys {
                    let frame = usize::from(kind - 1);
                    let id = selector;
                    let mut choice = None;
                    let mut filter = BTreeMap::from([(attribute.to_owned(), Value::from(kind))]);
                    if role == "drop" && matches!(kind, 9 | 15 | 14) {
                        if variant == 0 {
                            continue;
                        }
                        let (sub, key) = if kind == 14 {
                            (
                                movie
                                    .placed(id, frame, "body")
                                    .and_then(|n| movie.placed(n, 0, "body")),
                                "weapon_type",
                            )
                        } else {
                            (movie.variant(id, frame), "gem_type")
                        };
                        let Some(sub) = sub else {
                            continue;
                        };
                        choice = Some((sub, usize::from(variant - 1)));
                        filter.insert(key.to_owned(), Value::from(variant));
                    }
                    if movie.frame(id, frame).is_none() {
                        continue;
                    }
                    let Ok(image) = guard(|| render::world_sprite(&movie, id, frame, choice))
                    else {
                        continue;
                    };
                    let mut rule = b.character(image, stem, false)?;
                    rule.role = role.into();
                    rule.properties = filter;
                    b.manifest.sprites.push(rule);
                }
                let ready = b.manifest.sprites.len() - start;
                b.report
                    .details
                    .push(format!("{info}  {ready} of {total} {role} sprites"));
                if ready < total {
                    b.report.skipped.push(format!(
                        "{} unresolved {role} types use markers",
                        total - ready
                    ));
                }
                Ok(())
            });
            if let Err(e) = result {
                b.report.skipped.push(format!("{stem}.pak  {e:#}"));
            }
        }
        if !b.legacy_actor_movies {
            for stem in self.additional_movies() {
                if b.load.cancelled() { return; }
                if let Err(e) = guard(|| {
                    let (bytes, _) = self.read(data, stem, automatic)?;
                    self.retain_candidate(b, stem, &Movie::for_actors(&bytes)?)
                }) {
                    b.report.skipped.push(format!("{stem}.pak  extra enemy dictionary  {e:#}"));
                }
            }
        }
        for (stem, ids) in &self.external {
            if b.load.cancelled() { return; }
            progress(&format!("Preparing {stem}…"));
            let result = guard(|| {
                let (bytes, info) = self.read(data, stem, automatic)?;
                let movie = Movie::for_actors(&bytes)?;
                let preview = ["stand", "idle", "walk", "normal", "wait"]
                    .into_iter()
                    .find_map(|label| {
                        let frame = movie.pose(label)?;
                        render::sprite(&movie, 0, frame, 240)
                            .ok()
                            .map(|png| (png, label))
                    })
                    .or_else(|| {
                        self.motion
                            .preview(&movie, ids)
                            .map(|img| (img, "observed frame"))
                    });
                let Some((image, label)) = preview else {
                    // 017. A scripted enemy may not have any renderable
                    // static frame. Its captured parts can still be drawn.
                    self.retain_candidate(b, stem, &movie)?;
                    anyhow::bail!("No usable idle or observed pose");
                };
                let proto = b.external_character(image, stem)?;
                // External actors use their own symbol namespace. Preserve the dictionary
                // so recorded affine transforms can be applied to individual leaves.
                if let Ok(w) = guard(|| {
                    movie.world(super::movie::View {
                        id: 0,
                        frame: 0,
                        map: false,
                    })
                }) {
                    b.manifest.movies.insert(format!("@{}", proto.image), w);
                }
                for &(ctx, uid) in ids {
                    b.movies.insert((ctx, uid), (stem.clone(), 0));
                    let mut s = proto.clone();
                    s.role = "enemy".into();
                    s.properties.insert("@uid".into(), uid.into());
                    s.properties.insert("@context".into(), ctx.into());
                    b.manifest.sprites.push(s);
                }
                b.report
                    .details
                    .push(format!("{info}  {label}, {} identities", ids.len()));
                Ok(())
            });
            if let Err(e) = result {
                b.report
                    .skipped
                    .push(format!("{stem}.pak  {} identities, {e:#}", ids.len()));
            }
        }
        if self.humans.is_empty() {
            return;
        }
        let mut work: Vec<_> = self.humans.iter().collect();
        work.sort_by_key(|(h, n)| (h.role == "enemy", std::cmp::Reverse(**n)));
        let mut poses = BTreeMap::new();
        let mut issues = BTreeSet::new();
        for stem in ["player", "player_new"] {
            if b.load.cancelled() { return; }
            if work.is_empty() {
                break;
            }
            if !data.has(stem) {
                continue;
            }
            progress(&format!("Reading {stem}.pak…"));
            let result = guard(|| {
                let (bytes, info) = self.read(data, stem, automatic)?;
                let movie = Movie::for_actors(&bytes)?;
                // A recorded clip can resolve even when an appearance field is
                // outside its selector (e.g. the extreme-death helmet). Keep
                // the PAK dictionary, never clamp an AS value to guess a pose.
                if self
                    .sources
                    .get(stem)
                    .is_some_and(|src| src.hashes.len() == 1)
                {
                    match movie.world(super::movie::View {
                        id: 0,
                        frame: 0,
                        map: false,
                    }) {
                        Ok(world) => {
                            b.manifest.movies.insert(format!("@{stem}"), world);
                        }
                        Err(e) => b
                            .report
                            .skipped
                            .push(format!("{stem} display dictionary: {e}")),
                    }
                }
                let start = b.manifest.sprites.len();
                let mut attempts = 0;
                work.retain(|(human, _)| {
                    if b.load.cancelled() { return true; }
                    let o = human.outfit;
                    if !poses.contains_key(&o) {
                        if attempts % 8 == 0 {
                            progress(&format!("Rendering character pose {}…", poses.len() + 1));
                        }
                        attempts += 1;
                        match guard(|| b.character(render::dressed(&movie, o, 144)?, stem, false)) {
                            Ok(pose) => {
                                poses.insert(o, pose);
                            }
                            Err(e) => {
                                issues.insert(e.to_string());
                                return true;
                            }
                        }
                    }
                    b.manifest.sprites.push(human.rule(&poses[&o], false));
                    false
                });
                b.report.details.push(format!(
                    "{info}  {} standing rules",
                    b.manifest.sprites.len() - start
                ));
                Ok(())
            });
            if let Err(e) = result {
                b.report.skipped.push(format!("{stem}.pak  {e:#}"));
            }
        }
        // Classic HUD portrait fallback. A missing weapon selector must never
        // silently substitute another weapon.
        if !work.is_empty() && data.has("main") {
            progress("Preparing HUD portraits for unmatched outfits…");
            let result = guard(|| {
                let (bytes, info) = self.read(data, "main", automatic)?;
                let movie = Movie::for_actors(&bytes)?;
                let pic = movie.portraits()?;
                let mut portraits = BTreeMap::new();
                let start = b.manifest.sprites.len();
                work.retain(|(h, _)| {
                    if b.load.cancelled() { return true; }
                    let key = h.outfit.helmet;
                    if let std::collections::btree_map::Entry::Vacant(entry) = portraits.entry(key)
                    {
                        match guard(|| {
                            b.character(
                                render::sprite(&movie, pic, key as usize - 1, 104)?,
                                "portrait",
                                true,
                            )
                        }) {
                            Ok(pose) => {
                                entry.insert(pose);
                            }
                            Err(e) => {
                                issues.insert(e.to_string());
                                return true;
                            }
                        }
                    }
                    let rule = h.rule(&portraits[&key], true);
                    if !b.manifest.sprites[start..]
                        .iter()
                        .any(|s| s.role == rule.role && s.properties == rule.properties)
                    {
                        b.manifest.sprites.push(rule);
                    }
                    false
                });
                b.report.details.push(format!(
                    "{info}  {} portrait rules",
                    b.manifest.sprites.len() - start
                ));
                Ok(())
            });
            if let Err(e) = result {
                b.report.skipped.push(format!("main.pak  {e:#}"));
            }
        }
        if !work.is_empty() {
            b.report.skipped.push(format!("{} unmatched humanoid appearances. Check player.pak, main.pak and the recorded selectors.",work.len()));
        }
        for issue in issues.iter().take(4) {
            b.report
                .details
                .push(format!("Standing pose fallback  {issue}"));
        }
    }
}
fn guard<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err(anyhow::anyhow!("Static character renderer failed")))
}
impl Human {
    fn rule(&self, source: &Sprite, portrait: bool) -> Sprite {
        let mut rule = source.clone();
        rule.role = self.role.clone();
        let o = self.outfit;
        let mut add = |name: &str, n: u16| {
            if n != 0 {
                rule.properties.insert(name.into(), n.into());
            }
        };
        add("helmet", o.helmet);
        add("e_type", self.enemy_type);
        if !portrait {
            add("emblem", o.emblem);
            add("shield", o.shield);
            add("@flag", o.flag);
            add("@wings", o.wings);
            if !o.beefy {
                add("weapon", o.weapon);
            }
            // An unavailable (or zero) item is never a wildcard for a future
            // equip change. In particular avoid the unarmed pose hiding a weapon.
            for (part, id) in [
                ("weapon", o.weapon),
                ("shield", o.shield),
                ("emblem", o.emblem),
            ] {
                if id == 0 && !(part == "weapon" && o.beefy) {
                    rule.properties.insert(format!("@no_{part}"), true.into());
                }
            }
            rule.properties.insert("@beefy".into(), o.beefy.into());
        }
        rule
    }
}

#[cfg(test)]
#[path = "actor_tests.rs"]
mod tests;
