//! Bake observed poses into independent, demand-loaded lossless
//! sheets. Playback needs neither the original movies nor an ActionScript VM.
use super::{
    auto::Builder,
    movie::Movie,
    render::{self, Outfit, Raster},
};
use crate::{
    animation::{Animation, Layer, Pose, Tile, tile_key},
    assets::Sprite,
};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use vello_cpu::Pixmap;

type PackedTiles = BTreeMap<([u8; 32], usize, usize), (String, [f32; 4])>;
pub(super) const SIDE: usize = 512;

#[derive(Default, Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(super) struct Frame {
    pub popup: u16,
    pub root: u16,
    pub total: u16,
    pub body: u16,
    pub duration: u16,
    age: u64,
    nested: [u16; 4],
    flexible: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(super) enum Key {
    Dressed(Outfit),
    Enemy((u32, u64)),
    Effects,
}
impl Frame {
    pub fn root_only(root: u16, total: u16) -> Self {
        Self {
            root,
            total,
            ..Default::default()
        }
    }
    // An effect either has a body selector, or exactly one unnamed
    // moving child at its root (dust and healing). Do not infer new FX.
    pub fn effect(
        [root, total]: [u16; 2],
        [body, duration]: [u16; 2],
        [child, n]: [u16; 2],
        [inner, k]: [u16; 2],
    ) -> Self {
        if root == 0 || root > total || body > duration || inner > k || (inner == 0) != (k == 0) {
            return Self::default();
        }
        let (duration, age) = if body == 0 {
            if duration != 0 || child == 0 || child > n || inner != 0 {
                return Self::default();
            }
            (n, u64::from(child - 1))
        } else {
            (duration, 0)
        };
        Self {
            root,
            total,
            body,
            duration,
            age,
            nested: [inner, k, 0, 0],
            flexible: false,
            popup: 0,
        }
    }
}
type Parts = BTreeMap<(u16, u16), BTreeMap<String, std::collections::BTreeSet<(u16, u16)>>>;
type Counts = BTreeMap<Frame, u64>;
#[derive(Default)]
pub(super) struct Index {
    pub palettes: BTreeMap<u16, BTreeMap<String, u16>>,
    jobs: BTreeMap<Key, Counts>,
    shots: BTreeMap<[u16; 4], std::collections::BTreeSet<[u16; 2]>>,
    parts: BTreeMap<(u32, u64), Parts>,
    pub samples: u64,
    pub effects: std::collections::BTreeSet<(String, u16, u16)>,
}
impl Index {
    pub fn parts(
        &mut self,
        id: (u32, u64),
        root: u16,
        step: u16,
        parts: BTreeMap<String, [f64; 4]>,
    ) {
        if root == 0 || step == 0 {
            return;
        }
        let target = self
            .parts
            .entry(id)
            .or_default()
            .entry((root, step))
            .or_default();
        for (name, [_, _, phase, count]) in parts {
            if name.is_empty()
                || name.len() > 64
                || phase < 1.
                || phase > count
                || count > 65535.
                || phase.fract() != 0.
                || count.fract() != 0.
            {
                continue;
            }
            let frames = target.entry(name).or_default();
            {
                frames.insert((phase as u16, count as u16));
            }
        }
    }
    pub fn frame(
        &mut self,
        _id: (u32, u64),
        _tick: u64,
        [root, total]: [u16; 2],
        [body, duration]: [u16; 2],
        [child, n]: [u16; 2],
        nested: [u16; 4],
    ) -> Frame {
        let mut age = 0;
        let mut duration = duration;
        if body == 0 && (child != 0 || n != 0) {
            if child == 0 || child > n {
                return Frame::default();
            }
            duration = n;
            age = u64::from(child - 1);
        }
        Frame {
            root,
            total,
            body,
            duration,
            age,
            nested,
            flexible: false,
            popup: 0,
        }
    }
    pub fn shot(&mut self, pose: [u16; 4], inner: [u16; 2]) {
        let phases = self.shots.entry(pose).or_default();
        if inner[0] <= inner[1] {
            phases.insert(inner);
        }
    }
    pub fn effect(&mut self, role: String, pose: Frame) {
        if pose.root == 0 {
            return;
        }
        let mut pose = pose;
        pose.flexible = matches!(role.as_str(), "fx" | "impact");
        self.effects.insert((role, pose.root, pose.total));
        self.observe(Key::Effects, pose);
    }
    pub fn observe(&mut self, key: Key, f: Frame) {
        if f.root == 0 || f.total == 0 || f.root > f.total {
            return;
        }
        self.samples += 1;
        *self.jobs.entry(key).or_default().entry(f).or_default() += 1;
    }
    pub fn needed(&self) -> bool {
        !self.jobs.is_empty() || !self.shots.is_empty()
    }
}

fn outfit(s: &Sprite) -> Option<Outfit> {
    let index = |k: &str| {
        s.properties
            .get(k)
            .and_then(|v| v.as_u64())
            .and_then(|i| u16::try_from(i).ok())
            .unwrap_or(0)
    };
    let helmet = index("helmet");
    if helmet == 0 || !s.source_id().starts_with("actor-player") {
        return None;
    }
    Some(Outfit {
        helmet,
        emblem: index("emblem"),
        shield: index("shield"),
        weapon: index("weapon"),
        flag: index("@flag"),
        wings: index("@wings"),
        beefy: s
            .properties
            .get("@beefy")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
    })
}
#[derive(Default)]
struct Group {
    actor_detail: bool,
    rules: Vec<usize>,
    counts: Counts,
    player: bool,
    parts: Parts,
}
type Groups = BTreeMap<Option<Outfit>, Group>;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct Task {
    popup: u16,
    actor_detail: bool,
    outfit: Option<Outfit>,
    root: u16,
    id: u16,
    body_total: u16,
    period: u16,
    step: u16,
    root_only: bool,
    inner: Option<(u16, u16, u16)>, // symbol, one-based frame, total
    laser: u16,
    spin: Option<(u16, u16)>,
}
fn unnamed(m: &Movie<'_>, id: u16, frame: usize) -> Option<u16> {
    let mut ids = m
        .frame(id, frame)?
        .values()
        .filter(|p| p.name.is_empty() && m.count(p.id) > 1 && m.part(p.id).is_none());
    let first = ids.next()?.id;
    ids.next().is_none().then_some(first)
}
impl Task {
    fn resolve(m: &Movie<'_>, o: Option<Outfit>, f: Frame) -> Option<Self> {
        if f.total as usize != m.count(m.root) || f.root == 0 {
            return None;
        }
        let root = usize::from(f.root - 1);
        if f.flexible && f.popup == 0 && crate::animation::popup_label(m.label(root)) {
            // An unmeasured number or a wider numeric layout must never
            // turn into a looping digit strip in the fallback atlas.
            return None;
        }
        let mut task = Self {
            popup: f.popup,
            actor_detail: o.is_some(),
            outfit: o,
            root: f.root,
            id: 0,
            body_total: f.duration,
            period: 0,
            step: f.body,
            root_only: false,
            inner: None,
            laser: 0,
            spin: None,
        };
        if f.body > 0 {
            task.id = m.placed(m.root, root, "body")?;
            if f.duration == 0 || f.body > f.duration || m.count(task.id) != usize::from(f.duration)
            {
                return None;
            }
            let [inner, n, laser, l] = f.nested;
            let current = usize::from(f.body - 1);
            if let Some(id) = m.placed(task.id, current, "body")
                && inner > 0
                && inner <= n
                && m.count(id) == usize::from(n)
            {
                task.inner = Some((id, inner, n));
            }
            // Both vanilla and the mod put the tumble in the final
            // uppercut and reuse that very symbol in other aerial actions.
            // Match the symbol itself so unrelated eight-frame clips stay put.
            if task.inner.is_none()
                && let Some(id) = unnamed(m, task.id, current)
            {
                let label = m.label(root);
                let tornado = label == "tornado" && f.duration == 2 && m.count(id) == 15;
                if inner > 0 && inner <= n && m.count(id) == usize::from(n) {
                    task.inner = Some((id, inner, n));
                }
                if tornado && let Some((_, position, _)) = task.inner {
                    let total = l;
                    let frame = m.frame(id, usize::from(position - 1))?;
                    let mut spins = frame
                        .values()
                        .filter(|p| p.name.is_empty() && m.count(p.id) == usize::from(total));
                    if let Some(layer) = spins.next()
                        && spins.next().is_none()
                        && laser > 0
                        && laser <= l
                        && matches!(l, 11 | 22)
                    {
                        task.spin = Some((layer.id, laser));
                    }
                }
            }
            if laser > 0
                && laser <= l
                && let Some(id) = m.placed(task.id, current, "laser")
                && m.count(id) == usize::from(l)
                && m.initial_stop(id)
            {
                task.laser = laser;
            }
        } else {
            if m.placed(m.root, root, "body").is_some() {
                return None;
            }
            // A lock is two parallel playheads. Require both independent counters.
            if m.label(root) == "swordlock" && f.duration == 5 {
                let mut ids = m
                    .frame(m.root, root)?
                    .values()
                    .filter(|p| p.name.is_empty() && m.count(p.id) > 1);
                let a = ids.next()?.id;
                let b = ids.next()?.id;
                let (first, second) = if m.count(a) == 5 { (a, b) } else { (b, a) };
                if m.count(first) != 5
                    || m.count(second) != 2
                    || ids.next().is_some()
                    || f.nested[1] != 2
                    || !(1..=2).contains(&f.nested[0])
                {
                    return None;
                }
                task.id = first;
                task.period = 5;
                task.body_total = 0;
                task.step = (f.age % 5) as u16 + 1;
                task.inner = Some((second, f.nested[0], 2));
                return Some(task);
            }
            // The verified roll, beetle and Frost King poses place one
            // unnamed moving clip. Multiple possible clips are ambiguous.
            let mut ids = m
                .frame(m.root, root)?
                .values()
                .filter(|p| {
                    (f.flexible || p.name.is_empty()) && m.count(p.id) > 1 && m.part(p.id).is_none()
                })
                .map(|p| p.id);
            // Some transitions are root-only (including empty poses).
            // No child counter is inferred for a single root-only image.
            task.id = ids.next().unwrap_or_default();
            if ids.next().is_some() {
                // A level actor such as a painting has a recorded root pose,
                // but no unique moving child. Keep the authored root display
                // list and identify the frozen subclips explicitly in Inspect.
                if (m.root == 0 && !f.flexible) || f.duration != 0 {
                    return None;
                }
                task.id = 0;
                task.root_only = true;
            }
            if f.flexible && f.duration == 0 && task.id != 0 {
                return None;
            }
            task.period = if task.id == 0 {
                1
            } else {
                u16::try_from(m.count(task.id)).ok()?
            };
            if (task.period > 1 || f.duration != 0) && f.duration != task.period {
                return None;
            }
            task.body_total = 0;
            task.step = 1 + (f.age % u64::from(task.period)) as u16;
        }
        Some(task)
    }
    fn reflected(self, m: &Movie<'_>) -> bool {
        m.frame(m.root, usize::from(self.root - 1))
            .is_some_and(|frame| {
                frame.values().any(|p| {
                    let [a, b, c, d, _, _] = p.matrix.as_coeffs();
                    p.name == "body" && p.id == self.id && a < 0. && d > 0. && a * d - b * c < 0.
                })
            })
    }
    fn prompt(self, m: &Movie<'_>) -> Option<(u16, u16)> {
        if self.outfit.is_none()
            || self.period != 41
            || !(30..=37).contains(&self.step)
            || m.label(usize::from(self.root - 1)) != "burried"
        {
            return None;
        }
        let wrapper = unnamed(m, self.id, usize::from(self.step - 1))?;
        let stick = unnamed(m, wrapper, 0)?;
        (m.count(wrapper) == 2 && m.count(stick) == 9).then_some((wrapper, stick))
    }
    fn render(self, m: &Movie<'_>, side: u32, prompt: u16, button_flip: bool) -> Result<Raster> {
        let step = usize::from(self.step - 1);
        if self.period > 0 {
            render::animated(
                m,
                m.root,
                usize::from(self.root - 1),
                side,
                self.outfit,
                render::Playback {
                    actor_detail: self.actor_detail,
                    child: (self.id != 0).then_some((self.id, step)),
                    spin: self.inner.map(|(id, i, _)| (id, usize::from(i - 1))),
                    prompt: self.prompt(m).map(|(w, s)| (w, s, prompt)),
                    ..Default::default()
                },
            )
        } else {
            render::animated(
                m,
                self.id,
                step,
                side,
                self.outfit,
                render::Playback {
                    actor_detail: self.actor_detail,
                    popup: self.popup,
                    face: prompt,
                    child: self.inner.map(|(id, i, _)| (id, usize::from(i - 1))),
                    laser: self.laser,
                    spin: self.spin.map(|(id, i)| (id, usize::from(i - 1))),
                    mirror: self.reflected(m),
                    button_flip,
                    ..Default::default()
                },
            )
        }
    }
}

// Leave a transparent gutter between cells so bilinear filtering cannot
// introduce colours from a neighbouring animation.
#[derive(Default)]
struct Sheets {
    page: Option<Pixmap>,
    queue: Vec<(usize, Pixmap)>,
    x: usize,
    y: usize,
    row: usize,
    number: usize,
    cached: PackedTiles,
}
impl Sheets {
    fn flush(&mut self, b: &mut Builder) -> Result<()> {
        if let Some(pixels) = self.page.take() {
            self.queue.push((self.number, pixels));
            // The previous page is no longer attached even if spooling fails.
            self.number += 1;
            self.x = 0;
            self.y = 0;
            self.row = 0;
            if self.queue.len() >= 12 {
                self.drain(b)?;
            }
        }
        Ok(())
    }
    fn drain(&mut self, b: &mut Builder) -> Result<()> {
        let n = self.queue.len();
        let mut pages = self.queue.drain(..);
        super::work::ordered(
            n,
            |_| Ok(pages.next().unwrap()),
            |(id, p)| Ok((id, crate::assets::encode_sheet(p)?)),
            |(id, bytes)| b.sheet(format!("motion-{id}"), bytes),
        )
    }
    fn add(&mut self, b: &mut Builder, r: Raster) -> Result<Option<Tile>> {
        let bounds = r.rect.map(|v| v as f32);
        let [l, t, right, bottom] = bounds;
        if bounds.iter().any(|v| !v.is_finite() || v.abs() > 10000.)
            || right <= l
            || bottom <= t
            || right - l > 10000.
            || bottom - t > 10000.
        {
            return Ok(None);
        }
        let w = r.pixels.width() as usize;
        let h = r.pixels.height() as usize;
        let blank = w == 2 && h == 2 && r.pixels.data().iter().all(|px| px.a == 0);
        let key = (Sha256::digest(r.pixels.data_as_u8_slice()).into(), w, h);
        if let Some((sheet, uv)) = self.cached.get(&key) {
            return Ok(Some(Tile {
                blank,
                sheet: sheet.clone(),
                uv: *uv,
                bounds,
            }));
        }
        if self.x + w + 2 > SIDE {
            self.x = 0;
            self.y += self.row;
            self.row = 0;
        }
        if self.y + h + 2 > SIDE {
            self.flush(b)?;
        }
        ensure!(w + 2 <= SIDE && h + 2 <= SIDE, "Pose larger than page");
        let pixels = self
            .page
            .get_or_insert_with(|| Pixmap::new(SIDE as u16, SIDE as u16));
        let (x, y) = (self.x + 1, self.y + 1);
        for (i, line) in r.pixels.data().chunks_exact(w).enumerate() {
            let start = SIDE * (y + i) + x;
            pixels.data_mut()[start..start + w].copy_from_slice(line);
        }
        self.row = self.row.max(h + 2);
        self.x += w + 2;
        let uv = [x, y, x + w, y + h].map(|p| p as f32 / SIDE as f32);
        let sheet = format!("motion-{}", self.number);
        self.cached.insert(key, (sheet.clone(), uv));
        Ok(Some(Tile {
            sheet,
            uv,
            bounds,
            blank,
        }))
    }
}

#[derive(Default)]
struct Bake {
    sheets: Sheets,
    matched: u64,
    failed: usize,
    blank: u64,
    root_only: u64,
    errors: BTreeMap<String, usize>,
}
impl Bake {
    /// The outer body can be a selector rather than an animation. Follow
    /// a single named "body" or unambiguous unnamed visual, exactly as
    /// observed by the plugin. Use the matched PAK, never projectile IDs.
    fn projectiles(&mut self, b: &mut Builder, m: &Movie<'_>, index: &Index) -> Result<()> {
        let mut film = Animation {
            total: m.count(m.root) as u16,
            ..Default::default()
        };
        let mut rules = Vec::new();

        for i in 0..b.manifest.sprites.len() {
            let s = &b.manifest.sprites[i];
            if s.role != "projectile" {
                continue;
            }
            let number = |key: &str| {
                s.properties
                    .get(key)
                    .and_then(|v| v.as_u64())
                    .and_then(|n| u16::try_from(n).ok())
                    .unwrap_or(0)
            };
            let [root, total, step, count] =
                ["@frame", "@frames", "@body_frame", "@body_frames"].map(number);
            let Some(seen) = index.shots.get(&[root, total, step, count]) else {
                continue;
            };
            if total != film.total || root == 0 || step == 0 || step > count {
                continue;
            }
            let Some(selector) = m.placed(m.root, usize::from(root - 1), "body") else {
                continue;
            };
            if m.count(selector) != usize::from(count) {
                continue;
            }
            let Some(list) = m.frame(selector, usize::from(step - 1)) else {
                continue;
            };
            let mut children = list.values().filter(|p| p.name == "body");
            let child = if let Some(body) = children.next() {
                if children.next().is_some() {
                    continue;
                }
                body
            } else {
                let mut moving = list
                    .values()
                    .filter(|p| p.name.is_empty() && m.count(p.id) > 1);
                let Some(child) = moving.next() else {
                    continue;
                };
                if moving.next().is_some() {
                    continue;
                }
                child
            };
            let Ok(n) = u16::try_from(m.count(child.id)) else {
                continue;
            };
            if n < 2 || m.part(child.id).is_some() {
                continue;
            }
            let phases: Vec<u16> = seen
                .iter()
                .filter_map(|&[j, t]| (t == n && j > 0 && j <= n).then_some(j))
                .collect();
            if phases.is_empty() {
                continue;
            }

            let mut tiles = BTreeMap::new();
            for &phase in &phases {
                let playback = render::Playback {
                    child: Some((child.id, usize::from(phase - 1))),
                    ..Default::default()
                };
                let Ok(raster) =
                    render::animated(m, selector, usize::from(step - 1), 128, None, playback)
                else {
                    continue;
                };
                if let Some(tile) = self.sheets.add(b, raster)? {
                    tiles.insert(tile_key(step, phase, n, 0), tile);
                }
            }
            if tiles.is_empty() {
                continue;
            }
            let pose = film.poses.entry(root).or_insert_with(|| Pose {
                label: m.label(usize::from(root - 1)).to_owned(),
                body_total: count,
                ..Default::default()
            });
            pose.tiles.extend(tiles);
            rules.push(i);
        }
        if !rules.is_empty() {
            b.report.details.push(format!(
                "Projectile animations  {} selections with moving children with recorded playheads",
                rules.len()
            ));
            let id = b.manifest.animations.len();
            for i in rules {
                b.manifest.sprites[i].animation = Some(id);
            }
            b.manifest.animations.push(film);
        }
        Ok(())
    }
    fn layers(
        &mut self,
        b: &mut Builder,
        m: &Movie<'_>,
        task: Task,
        parts: &Parts,
        side: u32,
    ) -> Result<Vec<Layer>> {
        let step = usize::from(task.step - 1);
        let Some(list) = m.frame(task.id, step) else {
            return Ok(vec![]);
        };
        if list.values().any(|p| p.mask_to != 0) {
            return Ok(vec![]);
        }
        let requested = parts.get(&(task.root, task.step));
        let legacy = task.body_total == 9
            && m.placed(task.id, step, "head").is_some()
            && m.placed(task.id, step, "body").is_some()
            && m.pose("go").is_some();
        if !legacy && requested.is_none() {
            return Ok(vec![]);
        }
        let mut groups: Vec<(u16, u16, &str, [f32; 2], u16)> = vec![];
        let mut seen = std::collections::BTreeSet::new();
        for (&depth, place) in list {
            let name = place.name;
            let count = m.count(place.id) as u16;
            let movable = count > 0
                && ((legacy && matches!(name, "head" | "head2" | "body"))
                    || requested
                        .and_then(|p| p.get(name))
                        .is_some_and(|frames| frames.iter().any(|f| f.1 == count)));
            if movable {
                if !seen.insert(name) {
                    return Ok(vec![]);
                }
                let [_, _, _, _, x, y] = place.matrix.as_coeffs();
                if x.abs() > 200000. || y.abs() > 200000. {
                    return Ok(vec![]);
                }
                groups.push((
                    depth,
                    depth,
                    name,
                    [(x / 20.) as f32, (y / 20.) as f32],
                    count,
                ));
            } else if let Some(last) = groups.last_mut().filter(|l| l.2.is_empty()) {
                last.1 = depth;
            } else {
                groups.push((depth, depth, "", [0.; 2], 0));
            }
        }
        if seen.is_empty() {
            return Ok(vec![]);
        }
        let mut layers = Vec::new();

        let reflected = task.reflected(m);
        for (start, end, name, origin, total) in groups {
            let mut images = BTreeMap::new();
            let recorded = requested
                .and_then(|req| req.get(name))
                .into_iter()
                .flatten()
                .filter(|(_, n)| *n == total)
                .map(|(i, _)| *i);
            for phase in std::iter::once(0).chain(recorded) {
                let Ok(image) = render::animated(
                    m,
                    task.id,
                    step,
                    side,
                    None,
                    render::Playback {
                        actor_detail: task.actor_detail,
                        range: Some((start, end)),
                        direct_frame: phase.checked_sub(1).map(usize::from),
                        mirror: reflected,
                        ..Default::default()
                    },
                ) else {
                    return Ok(vec![]);
                };
                let Some(tile) = self.sheets.add(b, image)? else {
                    return Ok(vec![]);
                };
                images.insert(phase, tile);
            }
            layers.push(Layer {
                name: name.into(),
                origin,
                total,
                reflected,
                images,
            });
        }
        Ok(layers)
    }
    fn movie(
        &mut self,
        b: &mut Builder,
        m: &Movie<'_>,
        stem: &str,
        groups: &Groups,
        progress: &mut impl FnMut(&str),
    ) -> Result<()> {
        let mut tasks = BTreeMap::<Task, u64>::new();
        for (&outfit, g) in groups {
            b.load.check()?;
            for (&f, &count) in &g.counts {
                if let Some(mut t) = Task::resolve(m, outfit, f) {
                    t.actor_detail |= g.actor_detail;
                    let item = tasks.entry(t).or_default();
                    *item += count;
                }
            }
        }
        if tasks.is_empty() {
            return Ok(());
        }
        // BTree order groups consecutive frames of each outfit and action on
        // the same page. Frequency-based ordering scatters an action over many
        // pages and hurts forward and reverse playback.
        let mut ready = BTreeMap::<Option<Outfit>, Animation>::new();
        let count = tasks.len();
        let mut done = 0;
        let mut layered = 0;
        let mut tasks = tasks.into_iter();
        super::work::ordered(
            count,
            |i| Ok((i, tasks.next().unwrap())),
            |(i, (task, samples))| {
                let side = if task.actor_detail {
                    160
                } else if count > 200 {
                    128
                } else {
                    148
                };
                let raster = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    task.render(m, side, 0, false)
                }));
                Ok((i, task, samples, side, raster))
            },
            |(i, task, samples, side, result)| {
                b.load.check()?;
                if i % 64 == 0 {
                    progress(&format!("Animating {stem} · {i} / {count} poses…"));
                }
                let raster = match result {
                    Ok(Ok(image)) => image,
                    failure => {
                        self.failed += 1;
                        if let Ok(Err(e)) = failure
                            && self.errors.len() < 32
                        {
                            let msg = format!(
                                "{} at {} ({})",
                                e,
                                task.root,
                                m.label(usize::from(task.root - 1))
                            );
                            *self.errors.entry(msg).or_default() += 1;
                        }
                        return Ok(());
                    }
                };
                let Some(tile) = self.sheets.add(b, raster)? else {
                    self.failed += 1;
                    return Ok(());
                };
                if tile.blank {
                    self.blank += samples;
                }
                if task.root_only {
                    self.root_only += samples;
                }
                let anim = ready.entry(task.outfit).or_default();
                anim.total = m.count(m.root) as u16;
                let pose = anim.poses.entry(task.root).or_insert_with(|| Pose {
                    label: {
                        let label = m.label(usize::from(task.root - 1));
                        if task.root_only {
                            if label.len() <= 114 {
                                format!("{label} (root only)")
                            } else {
                                "Root only".to_owned()
                            }
                        } else {
                            label.to_owned()
                        }
                    },
                    body_total: task.body_total,
                    period: task.period,
                    rotation: if task.period == 1 {
                        m.rotation(usize::from(task.root - 1))
                    } else {
                        None
                    },
                    ..Default::default()
                });
                let (_, inner, total) = task.inner.unwrap_or_default();
                let key = tile_key(
                    task.step,
                    inner,
                    total,
                    task.spin.map_or(task.laser, |(_, i)| i),
                );
                if task.popup != 0 {
                    // Retain the base key for the library and old art-coverage
                    // checks. Session playback only accepts the exact value key.
                    pose.tiles
                        .entry(u64::from(task.step))
                        .or_insert_with(|| tile.clone());
                    pose.tiles
                        .insert(crate::animation::popup_key(task.step, task.popup), tile);
                    return Ok(());
                }
                pose.tiles.insert(key, tile);
                if key == u64::from(task.step)
                    && task.body_total > 0
                    && let Some((kind, total)) = m.hit_selector(task.id, usize::from(task.step - 1))
                {
                    for i in 1..=total {
                        if let Ok(image) = task.render(m, side, i, false)
                            && let Some(pic) = self.sheets.add(b, image)?
                        {
                            pose.tiles.insert(
                                tile_key(task.step, i, total, 0xfff0 + u16::from(kind)),
                                pic,
                            );
                        }
                    }
                }
                if task.outfit.is_some()
                    && task.body_total > 0
                    && key == u64::from(task.step)
                    && m.frame(task.id, usize::from(task.step - 1))
                        .is_some_and(|list| {
                            list.values()
                                .any(|p| p.button.is_some_and(|(_, flip)| flip))
                        })
                    && let Ok(image) = task.render(m, side, 0, true)
                    && let Some(tile) = self.sheets.add(b, image)?
                {
                    pose.left_buttons.insert(task.step, tile);
                }
                if task.prompt(m).is_some() && groups[&task.outfit].player {
                    for phase in 1..=9 {
                        if let Ok(image) = task.render(m, side, phase, false)
                            && let Some(tile) = self.sheets.add(b, image)?
                        {
                            pose.tiles.insert(tile_key(task.step, phase, 9, 0), tile);
                        }
                    }
                }
                if task.outfit.is_none()
                    && stem != "fx"
                    && task.body_total > 0
                    && key == u64::from(task.step)
                {
                    let layers = self.layers(b, m, task, &groups[&None].parts, side)?;
                    if !layers.is_empty() {
                        pose.layers.insert(task.step, layers);
                        layered += 1;
                    }
                }
                done += 1;
                self.matched += samples;
                Ok(())
            },
        )?;
        if layered > 0 {
            b.report.details.push(format!(
                "{stem}.pak  {layered} poses with separately positioned body layers"
            ));
        }
        for (outfit, anim) in ready {
            let id = b.manifest.animations.len();
            for &i in &groups[&outfit].rules {
                b.manifest.sprites[i].animation = Some(id);
            }
            b.manifest.animations.push(anim);
        }
        b.report.details.push(format!(
            "{stem}.pak  {done} of {count} requested action frames"
        ));
        Ok(())
    }
}
impl Index {
    /// If a movie has no usable idle pose, build the thumbnail from an
    /// observed, nonblank frame of this actor. Never choose an unrelated clip.
    pub fn preview(
        &self,
        m: &Movie<'_>,
        ids: &std::collections::BTreeSet<(u32, u64)>,
    ) -> Option<render::Image> {
        let mut counts = BTreeMap::new();
        for &id in ids {
            for (&f, n) in self.jobs.get(&Key::Enemy(id)).into_iter().flatten() {
                if let Some(task) = Task::resolve(m, None, f) {
                    *counts.entry(task).or_insert(0u64) += n;
                }
            }
        }
        let mut tasks: Vec<_> = counts.into_iter().collect();
        tasks.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        for (task, _) in tasks {
            let Ok(raster) = task.render(m, 240, 0, false) else {
                continue;
            };
            if raster.pixels.data().iter().any(|p| p.a != 0) {
                return raster.encode().ok();
            }
        }
        None
    }

    pub fn bake(
        &self,
        b: &mut Builder,
        mut read: impl FnMut(&str) -> Result<Vec<u8>>,
        progress: &mut impl FnMut(&str),
    ) -> Result<()> {
        if !self.needed() {
            return Ok(());
        }
        let mut humans = Groups::new();
        let mut other = BTreeMap::<(String, u16), Groups>::new();
        for (i, s) in b.manifest.sprites.iter().enumerate() {
            if let Some(o) = outfit(s) {
                let Some(req) = self.jobs.get(&Key::Dressed(o)) else {
                    continue;
                };
                let g = humans.entry(Some(o)).or_default();
                if g.rules.is_empty() {
                    g.counts.clone_from(req);
                }
                g.rules.push(i);
                g.player |= s.role != "enemy";
            } else if let (Some(ctx), Some(uid)) = (
                s.properties.get("@context").and_then(|v| v.as_u64()),
                s.properties.get("@uid").and_then(|v| v.as_u64()),
            ) && let Ok(ctx) = u32::try_from(ctx)
                && let Some(req) = self.jobs.get(&Key::Enemy((ctx, uid)))
                && let Some(source) = b.movies.get(&(ctx, uid))
            {
                let g = other
                    .entry(source.clone())
                    .or_default()
                    .entry(None)
                    .or_default();
                g.actor_detail = true;
                g.rules.push(i);
                if let Some(parts) = self.parts.get(&(ctx, uid)) {
                    for (frame, names) in parts {
                        let dst = g.parts.entry(*frame).or_default();
                        for (name, set) in names {
                            let frames = dst.entry(name.clone()).or_default();
                            frames.extend(set.iter().copied());
                        }
                    }
                }
                for (&r, &n) in req {
                    *g.counts.entry(r).or_default() += n;
                }
            }
        }
        let mut bake = Bake::default();
        // Manual manifests may already use a motion-N name for a background
        // or a standalone sprite. Reserve their range before packing tiles.
        let reserved = b
            .manifest
            .images
            .iter()
            .filter_map(|i| i.id.strip_prefix("motion-")?.parse::<u32>().ok())
            .max()
            .map_or(0, |i| i as usize + 1);
        bake.sheets.number = reserved;
        if !self.shots.is_empty()
            && let Ok(bytes) = read("fx")
            && let Ok(movie) = Movie::for_actors(&bytes)
        {
            bake.projectiles(b, &movie, self)?;
        }
        if let Some(counts) = self.jobs.get(&Key::Effects) {
            // One shared atlas for the observed FX poses. A missing movie,
            // selector, or incompatible counter leaves a marker at that tick.
            let start = b.manifest.animations.len();
            let groups = Groups::from([(
                None,
                Group {
                    counts: counts.clone(),
                    ..Default::default()
                },
            )]);
            let source = read("fx");
            let movie = match source {
                Ok(ref data) => Movie::for_actors(data),
                Err(error) => Err(error),
            };
            match movie {
                Err(e) => b
                    .report
                    .skipped
                    .push(format!("Magic and dust from fx.pak  {e:#}")),
                Ok(m) => {
                    // Missing optional art can be skipped. A write error or cancellation
                    // while building shared pages must stop the entire bake.
                    bake.movie(b, &m, "fx", &groups, progress)
                        .context("Could not build the effects animation sheets")?;
                    if let Some(anim) = b.manifest.animations.get_mut(start) {
                        for (root, palettes) in &self.palettes {
                            if let Some(p) = anim.poses.get_mut(root) {
                                p.popup_palette.clone_from(palettes);
                            }
                        }
                        for (role, frame, total) in &self.effects {
                            if anim.total != *total {
                                continue;
                            }
                            let Some(pose) = anim.poses.get(frame) else {
                                continue;
                            };
                            let Some(tile) = pose.tiles.values().next() else {
                                continue;
                            };
                            // This rule references only an animated tile. The
                            // viewer must never present a whole sheet as art.
                            let [l, t, r, d] = tile.bounds;
                            b.manifest.sprites.push(Sprite {
                                role: role.clone(),
                                image: tile.sheet.clone(),
                                animation: Some(start),
                                scene: String::new(),
                                size: [(r - l).into(), (d - t).into()],
                                pivot: [
                                    (-l / (r - l)).clamp(0., 1.).into(),
                                    (-t / (d - t)).clamp(0., 1.).into(),
                                ],
                                properties: BTreeMap::from([
                                    ("@frame".into(), (*frame).into()),
                                    ("@frames".into(), (*total).into()),
                                ]),
                            });
                        }
                    }
                    b.report.details.push(format!(
                        "Effects  {} of {} samples mapped to animation sheets",
                        bake.matched,
                        counts.values().sum::<u64>()
                    ));
                }
            }
        }
        for stem in ["player", "player_new"] {
            b.load.check()?;
            if humans.is_empty() {
                break;
            }
            let Ok(d) = read(stem) else { continue };
            let Ok(movie) = Movie::for_actors(&d) else {
                continue;
            };
            bake.movie(b, &movie, stem, &humans, progress)?;
            humans.retain(|_, group| {
                group
                    .rules
                    .iter()
                    .all(|&i| b.manifest.sprites[i].animation.is_none())
            });
        }
        for ((stem, root), g) in other {
            b.load.check()?;
            let Ok(d) = read(&stem) else { continue };
            let Ok(mut movie) = Movie::for_actors(&d) else {
                continue;
            };
            movie.root = root;
            bake.movie(b, &movie, &stem, &g, progress)?;
        }
        bake.sheets
            .flush(b)
            .and_then(|_| bake.sheets.drain(b))
            .context("Could not finish the animation sheet")?;
        b.report.details.push(format!(
            "Motion  {} of {} active samples mapped to animation sheets, {} unique images on {} sheets",
            bake.matched,
            self.samples,
            bake.sheets.cached.len(),
            bake.sheets.number - reserved
        ));
        if bake.blank > 0 {
            b.report.details.push(format!(
                "{} samples have empty art in the authored pose, including death flashes",
                bake.blank
            ));
        }
        if bake.root_only > 0 {
            b.report.details.push(format!("{} samples show the recorded root pose only. Multiple nested timelines have no individual counters.",bake.root_only));
        }
        if bake.matched < self.samples {
            b.report.details.push(format!("{} samples have no pre-rendered image ({} poses). Studio can still draw them from recorded placements and matching artwork.",self.samples.saturating_sub(bake.matched),bake.failed));
        }
        for (msg, n) in bake.errors.iter().take(6) {
            b.report
                .details
                .push(format!("Animation sheet omissions ×{n}  {msg}"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_page_write_does_not_leave_a_full_cursor_on_a_new_page() {
        let mut b = Builder::default();
        // Simulate a write failure on the first queued page without changing
        // permissions on the test machine's temporary directory.
        b.sheet("motion-0".into(), vec![1]).unwrap();
        let mut sheets = Sheets::default();
        for _ in 0..11 {
            sheets.page = Some(Pixmap::new(2, 2));
            sheets.flush(&mut b).unwrap();
        }
        sheets.page = Some(Pixmap::new(2, 2));
        sheets.y = SIDE;
        assert!(sheets.flush(&mut b).is_err());
        assert!(sheets.page.is_none());
        assert_eq!((sheets.number, sheets.x, sheets.y, sheets.row), (12, 0, 0, 0));
    }

    #[test]
    fn requests_after_65536_are_retained_and_repeat_frames_are_counted_once() {
        let mut index = Index::default();
        let key = Key::Enemy((1, 1));
        for age in 0..70_000 {
            index.observe(
                key,
                Frame {
                    root: 1,
                    total: 1,
                    age,
                    ..Default::default()
                },
            );
        }
        let last = Frame {
            root: 1,
            total: 1,
            age: 69_999,
            ..Default::default()
        };
        index.observe(key, last);
        assert_eq!(index.samples, 70_001);
        assert_eq!(index.jobs[&key].len(), 70_000);
        assert_eq!(index.jobs[&key][&last], 2);
    }
}

#[cfg(test)]
mod selector_checks {
    use super::*;
    #[test]
    #[ignore = "Set CT_PLAYER_PAK to a local player.pak"]
    fn player_selectors_and_five_sword_poses() {
        let input = std::fs::read(std::env::var_os("CT_PLAYER_PAK").unwrap()).unwrap();
        let bytes = super::super::pak::decode(&input).unwrap();
        let m = Movie::for_actors(&bytes).unwrap();
        let o = Some(Outfit {
            helmet: 2,
            emblem: 2,
            weapon: 3,
            shield: 2,
            ..Default::default()
        });
        let t = Frame {
            root: (m.pose("swordlock").unwrap() + 1) as u16,
            total: m.count(m.root) as u16,
            duration: 5,
            nested: [1, 2, 0, 0],
            ..Default::default()
        };
        let mut unique = std::collections::BTreeSet::new();
        for age in 0..5 {
            let task = Task::resolve(&m, o, Frame { age, ..t }).unwrap();
            unique.insert(
                task.render(&m, 180, 0, false)
                    .unwrap()
                    .encode()
                    .unwrap()
                    .png,
            );
        }
        assert_eq!(unique.len(), 5);
        let mut selected = false;
        for root in 0..m.count(m.root) {
            let Some(id) = m.placed(m.root, root, "body") else {
                continue;
            };
            for i in 0..m.count(id) {
                if let Some((_, total)) = m.hit_selector(id, i)
                    && total >= 2
                {
                    let Some(task) = Task::resolve(
                        &m,
                        o,
                        Frame {
                            root: (root + 1) as u16,
                            body: (i + 1) as u16,
                            duration: m.count(id) as u16,
                            nested: [0; 4],
                            ..t
                        },
                    ) else {
                        continue;
                    };
                    let pic = |f| {
                        task.render(&m, 180, f, false)
                            .unwrap()
                            .encode()
                            .unwrap()
                            .png
                    };
                    if pic(1) != pic(2) {
                        selected = true;
                        break;
                    }
                }
            }
            if selected {
                break;
            }
        }
        assert!(selected);
    }
}
