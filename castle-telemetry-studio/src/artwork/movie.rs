#[path = "world.rs"]
pub(super) mod world;
use super::bits::{Reader, Tint};
use crate::assets::{Line, Point as Waypoint, Scene};
use anyhow::{Context, Result, bail, ensure};
use std::collections::BTreeMap;
use vello_cpu::kurbo::{Affine, Point, Rect};

#[derive(Clone)]
pub(super) struct Place<'a> {
    pub id: u16,
    pub matrix: Affine,
    pub name: &'a str,
    pub tint: Tint,
    pub mask_to: u16,
    rotation_property: Option<&'a str>,
    pub scripted: bool,
    pub button: Option<(u16, bool)>,
}

pub(super) type Frame<'a> = BTreeMap<u16, Place<'a>>;
#[derive(Default)]
struct Clip<'a> {
    frames: Vec<Frame<'a>>,
    kind: i32,
    selector: Option<Part>,
    first_stop: Option<usize>,
    frame_actions: bool,
    button_art: bool,
    hit: u8,
    labels: BTreeMap<&'a str, usize>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Part {
    Helmet,
    Emblem,
    Shield,
    Weapon,
    Flag,
    Wings,
}

/// Only recognise the literal AVM1 _root.f_X(this) idiom followed by
/// Pop, Stop, End. Never execute or search for arbitrary script strings.
fn selector(code: &[u8]) -> Option<Part> {
    let suffix =
        code.strip_prefix(b"\x96\x06\0\0this\0\x1c\x96\x0c\0\x07\x01\0\0\0\0_root\0\x1c\x96")?;
    let (&length, rest) = suffix.split_first()?;
    let name = rest
        .strip_prefix(b"\0\0")?
        .strip_suffix(b"\0\x52\x17\x07\0")?;
    if length as usize != name.len() + 2 {
        return None;
    }
    match name {
        b"f_Helmet" => Some(Part::Helmet),
        b"f_Emblem" | b"f_Belt" => Some(Part::Emblem),
        b"f_Shield" => Some(Part::Shield),
        b"f_Weapon" => Some(Part::Weapon),
        b"f_Flag" => Some(Part::Flag),
        b"f_Wings" => Some(Part::Wings),
        _ => None,
    }
}
pub(super) struct Shape<'a> {
    pub tag: u16,
    pub bounds: Rect,
    pub bytes: std::borrow::Cow<'a, [u8]>,
}
#[derive(Default)]
pub(super) struct Movie<'a> {
    clips: BTreeMap<u16, Clip<'a>>,
    pub shapes: BTreeMap<u16, Shape<'a>>,
    // Decoded geometry is immutable for the lifetime of this movie.
    // A symbol ID by itself must never be reused across PAKs.
    pub(super) paths: BTreeMap<u16, super::render::ShapeCache>,
    actor_frames: bool,
    exact_root_size: bool,
    labels: BTreeMap<u16, Option<u16>>,
    pub(super) captions: BTreeMap<u16, world::FieldLabel>,
    /// Zero for standalone movies. For level actors use their own timeline.
    pub root: u16,
}
#[derive(Clone, Copy)]
pub(super) struct View {
    pub id: u16,
    pub frame: usize,
    pub map: bool,
}

// Recognize only the two literal n_type assignments verified in the
// supplied levels and the reference template. Never interpret bytecode.
fn literal_type(code: &[u8]) -> Option<i32> {
    for pre in [
        &b"\x96\x0d\x00\x00n_type\x00\x07"[..],
        &b"\x88\x09\x00\x01\x00n_type\x00\x96\x02\x00\x08\x00\x96\x05\x00\x07"[..],
    ] {
        if let Some(suffix) = code.strip_prefix(pre)
            && suffix.len() == 6
            && suffix[4..] == [0x1d, 0]
        {
            return Some(i32::from_le_bytes(suffix[..4].try_into().ok()?));
        }
    }
    None
}
// Read a deliberately small subset of placement metadata. No actions
// run here. Recognize a direct this.body._rotation = _parent.<field>
// assignment in an EnterFrame handler, irrespective of symbol numbers,
// clip names or the order of strings in its AVM1 constant pool.
fn rotation_assignment(bytes: &[u8]) -> Option<&str> {
    let mut actions = Reader::new(bytes);
    let mut pool = Vec::new();
    let mut tail = Vec::new();
    for _ in 0..1024 {
        let op = actions.byte().ok()?;
        if op == 0 {
            break;
        }
        let data = if op >= 128 {
            let n = actions.word().ok()?;
            actions.take(n as usize).ok()?
        } else {
            &[]
        };
        if op == 0x88 {
            let mut strings = Reader::new(data);
            let count = strings.word().ok()?;
            if count > 256 {
                return None;
            }
            pool.clear();
            tail.clear();
            for _ in 0..count {
                pool.push(strings.name().ok()?);
            }
            continue;
        }
        let name = match (op, data) {
            (0x96, [8, i]) => pool.get(usize::from(*i)).copied(),
            (0x96, [0, rest @ ..]) => std::str::from_utf8(rest.strip_suffix(&[0])?).ok(),
            _ => None,
        };
        tail.push((op, name));
        if op == 0x4f
            && tail.len() >= 10
            && let [
                (0x96, Some("this")),
                (0x1c, _),
                (0x96, Some("body")),
                (0x4e, _),
                (0x96, Some("_rotation")),
                (0x96, Some("_parent")),
                (0x1c, _),
                (0x96, Some(key)),
                (0x4e, _),
                (0x4f, _),
            ] = &tail[tail.len() - 10..]
            && !key.is_empty()
            && key.len() <= 64
            && key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        {
            return Some(key);
        }
    }
    None
}
fn clip_actions(bytes: &[u8], event: u32) -> Option<&[u8]> {
    let mut r = Reader::new(bytes);
    r.take(6).ok()?; // reserved + SWF 6 event flags
    for _ in 0..32 {
        let flags = u32::from_le_bytes(r.take(4).ok()?.try_into().ok()?);
        if flags == 0 {
            return None;
        }
        let n = u32::from_le_bytes(r.take(4).ok()?.try_into().ok()?) as usize;
        let actions = r.take(n).ok()?;
        if flags == event {
            return Some(actions);
        }
    }
    None
}
// f_GetButtonArt reads its wrapper's u_temp on load and stops on that
// glyph. The four-frame wrapper still plays. Accept only literal settings.
fn button_choice(code: &[u8]) -> Option<(u16, bool)> {
    // Some wrappers write a literal to body.u_temp without a constant pool.
    if let Some(&[value, 0, 0, 0, 0x4f, 0]) =
        code.strip_prefix(b"\x96\x06\0\0body\0\x1c\x96\x0d\0\0u_temp\0\x07")
        && (1..=4).contains(&value)
    {
        return Some((u16::from(value), false));
    }
    let mut r = Reader::new(code);
    if r.byte().ok()? != 0x88 {
        return None;
    }
    let n = r.word().ok()? as usize;
    let mut pool = Reader::new(r.take(n).ok()?);
    let count = pool.word().ok()?;
    if count > 64 {
        return None;
    }
    let names = (0..count)
        .map(|_| pool.name())
        .collect::<Result<Vec<_>>>()
        .ok()?;
    let [0x96, 7, 0, 8, i, 7, value, 0, 0, 0, 0x1d] = *r.take(11).ok()? else {
        return None;
    };
    if names.get(usize::from(i)) != Some(&"u_temp") {
        return None;
    }
    let flip = names.contains(&"_xscale") && code.ends_with(b"\x07\xff\xff\xff\xff\x0c\x23\0");
    Some((
        if (1..=4).contains(&value) {
            u16::from(value)
        } else {
            5
        },
        flip,
    ))
}
fn placement<'a>(kind: u16, bytes: &'a [u8], frame: &mut Frame<'a>) -> Result<()> {
    let mut r = Reader::new(bytes);
    if kind == 4 {
        let id = r.word()?;
        let depth = r.word()?;
        let matrix = r.matrix()?;
        let tint = if r.remaining() > 0 {
            Tint::read(&mut r, false)?
        } else {
            Tint::IDENTITY
        };
        frame.insert(
            depth,
            Place {
                id,
                name: "",
                matrix,
                tint,
                mask_to: 0,
                rotation_property: None,
                scripted: false,
                button: None,
            },
        );
        return Ok(());
    }
    let f = r.byte()?;
    let ext = if kind == 70 { r.byte()? } else { 0 };
    let depth = r.word()?;
    if ext & 8 != 0 || (ext & 16 != 0 && f & 2 != 0) {
        r.name()?;
    }
    let mut obj = if f & 1 != 0 {
        frame.remove(&depth)
    } else {
        None
    }
    .unwrap_or(Place {
        id: 0,
        name: "",
        matrix: Affine::IDENTITY,
        tint: Tint::IDENTITY,
        mask_to: 0,
        rotation_property: None,
        scripted: false,
        button: None,
    });
    if f & 2 != 0 {
        obj.id = r.word()?;
    }
    if f & 4 != 0 {
        obj.matrix = r.matrix()?;
    }
    if f & 8 != 0 {
        obj.tint = Tint::read(&mut r, true)?;
    }
    if f & 16 != 0 {
        r.word()?;
    }
    if f & 32 != 0 {
        obj.name = r.name()?;
    }
    if f & 64 != 0 {
        obj.mask_to = r.word()?;
    }
    if f & 128 != 0 {
        obj.scripted = true;
        if kind == 26 {
            let data = r.take(r.remaining())?;
            obj.rotation_property = clip_actions(data, 2).and_then(rotation_assignment);
            obj.button = clip_actions(data, 1).and_then(button_choice);
        }
    }
    frame.insert(depth, obj);
    Ok(())
}
impl<'a> Movie<'a> {
    #[cfg(test)]
    pub fn parse(bytes: &'a [u8]) -> Result<Self> {
        Self::load(bytes, false, &BTreeMap::new())
    }
    pub fn localised(bytes: &'a [u8], strings: &BTreeMap<u16, String>) -> Result<Self> {
        Self::load(bytes, false, strings)
    }
    pub fn for_actors(bytes: &'a [u8]) -> Result<Self> {
        Self::load(bytes, true, &BTreeMap::new())
    }

    /// Resolve an instance through authored display lists. No symbol number
    /// is assumed, and reused names with different symbols are ambiguous.
    pub fn named(&self, parent: u16, name: &str) -> Option<u16> {
        let mut id = None;
        for placement in self
            .clips
            .get(&parent)?
            .frames
            .iter()
            .flat_map(|f| f.values())
            .filter(|p| p.name == name)
        {
            if id.is_some_and(|previous| previous != placement.id) {
                return None;
            }
            id = Some(placement.id);
        }
        id
    }
    /// Follow the named body on a specific root pose, since many FX poses
    /// use the same instance name with unrelated symbols.
    pub fn placed(&self, id: u16, frame: usize, name: &str) -> Option<u16> {
        let mut ids = self
            .frame(id, frame)?
            .values()
            .filter(|p| p.name == name)
            .map(|p| p.id);
        let first = ids.next()?;
        ids.next().is_none().then_some(first)
    }
    pub fn variant(&self, id: u16, frame: usize) -> Option<u16> {
        let mut ids = self
            .frame(id, frame)?
            .values()
            .filter(|p| !matches!(p.name, "shadow" | "shadow_pt") && self.frame(p.id, 1).is_some())
            .map(|p| p.id);
        let first = ids.next()?;
        ids.next().is_none().then_some(first)
    }
    pub fn portraits(&self) -> Result<u16> {
        let hud = self
            .named(0, "hud1")
            .context("No unambiguous hud1 clip in MAIN")?;
        let pic = self.named(hud, "pic").context("No HUD portrait holder")?;
        self.named(pic, "pic").context("No HUD portrait timeline")
    }
    pub fn omit_actors(&mut self, view: View, names: &std::collections::BTreeSet<String>) {
        if let Some(frame) = self
            .clips
            .get_mut(&view.id)
            .and_then(|c| c.frames.get_mut(view.frame))
        {
            frame.retain(|_, p| !names.contains(p.name));
        }
    }
    pub fn pose(&self, label: &str) -> Option<usize> {
        let index = *self.clips.get(&self.root)?.labels.get(label)?;
        self.frame(self.root, index).map(|_| index)
    }
    // Rotate the combined raster only if the binding covers its entire
    // visible branch. Leave other layers and multi-part actors alone.
    pub fn rotation(&self, root: usize) -> Option<crate::animation::Rotation> {
        let mut visible = self.frame(self.root, root)?.values().filter(|p| {
            !matches!(
                p.name,
                "zone" | "wall" | "hitzone" | "shadow" | "shadow_pt" | "punch_pt" | "overlay"
            )
        });
        let outer = visible.next()?;
        let property = outer.rotation_property?;
        if visible.next().is_some() || self.count(outer.id) != 1 {
            return None;
        }
        let branch = self.frame(outer.id, 0)?;
        let body = branch.values().next()?;
        if branch.len() != 1 || body.name != "body" {
            return None;
        }
        let [a, b, c, d, x, y] = (outer.matrix * body.matrix).as_coeffs();
        if b != 0.
            || c != 0.
            || a == 0.
            || d == 0.
            || (a.abs() - d.abs()).abs() > 0.001
            || x.abs() > 200000.
            || y.abs() > 200000.
        {
            return None;
        }
        Some(crate::animation::Rotation {
            property: property.to_owned(),
            reflected: outer.matrix.determinant() < 0.,
            pivot: [(x / 20.) as f32, (y / 20.) as f32],
        })
    }
    pub fn hit_kind(&self, id: u16) -> u8 {
        self.clips.get(&id).map_or(0, |c| c.hit)
    }
    pub fn hit_selector(&self, id: u16, step: usize) -> Option<(u8, u16)> {
        let mut clips = self
            .frame(id, step)?
            .values()
            .filter(|p| self.hit_kind(p.id) > 0);
        let id = clips.next()?.id;
        if clips.next().is_some() {
            return None;
        }
        let count = self.count(self.placed(id, 0, "face")?);
        (1..=64)
            .contains(&count)
            .then_some((self.hit_kind(id), count as u16))
    }
    pub fn button_art(&self, id: u16) -> bool {
        self.clips.get(&id).is_some_and(|c| c.button_art)
    }
    pub fn initial_stop(&self, id: u16) -> bool {
        self.first_stop(id) == Some(0)
    }
    pub fn first_stop(&self, id: u16) -> Option<usize> {
        self.clips.get(&id)?.first_stop
    }
    pub fn count(&self, id: u16) -> usize {
        self.clips.get(&id).map_or(0, |c| c.frames.len())
    }
    pub fn label(&self, frame: usize) -> &str {
        self.clip_label(self.root, frame)
    }
    pub fn clip_label(&self, id: u16, frame: usize) -> &str {
        self.clips
            .get(&id)
            .and_then(|c| {
                c.labels.iter().find_map(|(k, v)| {
                    (*v == frame && k.len() <= 128 && !k.chars().any(char::is_control))
                        .then_some(*k)
                })
            })
            .unwrap_or("")
    }
    pub fn part(&self, id: u16) -> Option<Part> {
        self.clips.get(&id)?.selector
    }
    fn load(bytes: &'a [u8], actor_frames: bool, strings: &BTreeMap<u16, String>) -> Result<Self> {
        ensure!(
            bytes.len() >= 8 && bytes.starts_with(b"FWS"),
            "The asset is not a movie"
        );
        let mut reader = Reader::new(&bytes[8..]);
        reader.rect()?;
        reader.word()?;
        let count = reader.word()?;
        // The declared FWS length in retail PAKs can precede the true End
        // tag. Traverse complete tag lengths within the verified NREC range.
        let mut movie = Self {
            actor_frames,
            exact_root_size: u32::from_le_bytes(bytes[4..8].try_into()?) as usize == bytes.len(),
            ..Default::default()
        };
        movie.parse_clip(0, reader, count, strings)?;
        if actor_frames {
            movie.paths = movie
                .shapes
                .keys()
                .map(|&id| (id, Default::default()))
                .collect();
        }
        Ok(movie)
    }
    fn parse_clip(
        &mut self,
        id: u16,
        mut r: Reader<'a>,
        count: u16,
        strings: &BTreeMap<u16, String>,
    ) -> Result<()> {
        let mut labels = BTreeMap::new();
        let mut clip = Clip::default();
        let mut placed = Frame::new();
        let mut fonts = BTreeMap::new();
        let mut fields = Vec::new();
        let mut frames = 0usize;

        loop {
            let (kind, bytes) = r.tag()?;
            if kind == 12 {
                if !strings.is_empty() {
                    super::locale::labels(bytes, &mut labels);
                }
                clip.frame_actions = true;
                // Only a literal AVM1 Stop + End. Do not interpret scripts.
                if self.actor_frames && bytes == [7, 0] {
                    clip.first_stop.get_or_insert(frames);
                }
            }
            match kind {
                0 => {
                    ensure!(bytes.is_empty(), "Unexpected End tag payload");
                    break;
                }
                1 => {
                    {
                        ensure!(
                            frames < usize::from(u16::MAX),
                            "Clip frame does not fit the SWF frame count"
                        );
                        if !labels.is_empty() {
                            for p in placed.values() {
                                if let Some(&key) = labels.get(p.name) {
                                    self.labels
                                        .entry(p.id)
                                        .and_modify(|v| {
                                            if *v != Some(key) {
                                                *v = None
                                            }
                                        })
                                        .or_insert(Some(key));
                                }
                            }
                            labels.clear();
                        }
                        clip.frames.push(placed.clone());
                    }
                    frames += 1;
                    // Some editors omit End after the final ShowFrame. A child
                    // is bounded by DefineSprite. For the root, require the
                    // FWS length to agree with the enclosing movie as well.
                    if (id != 0 || self.exact_root_size)
                        && bytes.is_empty()
                        && r.remaining() == 0
                        && frames == usize::from(count)
                    {
                        break;
                    }
                }
                2 | 22 | 32 | 83 if id == 0 => {
                    let mut shape = Reader::new(bytes);
                    let key = shape.word()?;
                    let bounds = shape.rect()?;
                    if kind == 83 {
                        shape.rect()?;
                        shape.byte()?;
                    }
                    self.shapes.insert(
                        key,
                        Shape {
                            tag: kind,
                            bounds,
                            bytes: shape.take(shape.remaining())?.into(),
                        },
                    );
                }
                48 | 75 if id == 0 => {
                    if let Ok((key, font)) = super::text::Font::parse(kind, bytes) {
                        fonts.insert(key, font);
                    }
                }
                11 | 33 | 37 if id == 0 => fields.push((kind, bytes)),
                148 if id == 0 => {
                    if let Some((key, shape)) = super::text::bitmap(bytes).or_else(|| {
                        (!self.actor_frames)
                            .then(|| super::text::colour_plane(bytes))
                            .flatten()
                    }) {
                        self.shapes.insert(key, shape);
                    }
                }
                39 if id == 0 => {
                    let mut inner = Reader::new(bytes);
                    let symbol = inner.word()?;
                    ensure!(symbol != 0, "Invalid sprite index");
                    let n = inner.word()?;
                    self.parse_clip(symbol, inner, n, strings)?;
                }
                43 if self.actor_frames => {
                    let label = Reader::new(bytes).name()?;
                    if !label.is_empty() {
                        clip.labels
                            .entry(label)
                            .and_modify(|i| *i = usize::MAX)
                            .or_insert(frames);
                    }
                }
                12 if frames == 0 => {
                    // Match the three observed first-frame face selectors by digest.
                    // Do not include or execute game code in the viewer.
                    if self.actor_frames
                        && matches!(bytes.len(), 77 | 129)
                        && bytes.windows(8).any(|w| w == b"face_hit")
                    {
                        use sha2::{Digest, Sha256};
                        clip.hit = match crate::container::hex(&Sha256::digest(bytes)).as_str() {
                            "f6e41949dab817a3ccd17a694be5f8bf004b0a09960f5c95977e630dadcf2cef" => 1,
                            "9e05c0b2a290ebbe8e02bca3ec087b307129f0c7d57d33d0154c3e8087fa3db4" => 2,
                            "44f9e1d71773935efcfe16e98c931fab30432d1ab72f9ce1eb926baba95e271b" => 2,
                            _ => 0,
                        };
                    }
                    if self.actor_frames && bytes==b"\x96\x09\0\0_parent\0\x1c\x96\x08\0\0u_temp\0\x4e\x96\x06\0\0this\0\x1c\x96\x0c\0\x07\x02\0\0\0\0_root\0\x1c\x96\x10\0\0f_GetButtonArt\0\x52\x17\0"{
                        clip.button_art=true;
                    }
                    if self.actor_frames
                        && let Some(part) = selector(bytes)
                    {
                        clip.selector = Some(part);
                    }
                    if let Some(value) = literal_type(bytes) {
                        clip.kind = value;
                    }
                }
                4 | 26 | 70 => {
                    placement(kind, bytes, &mut placed)?;
                    // Some zero-frame static sprites consist entirely of
                    // placements. A complete final placement at the exact
                    // DefineSprite boundary can also end this display list.
                    if id != 0 && count == 0 && frames == 0 && r.remaining() == 0 {
                        break;
                    }
                }
                5 | 28 => {
                    let mut u = Reader::new(bytes);
                    if kind == 5 {
                        u.word()?;
                    }
                    placed.remove(&u.word()?);
                }
                _ => {}
            }
        }
        // Editors can leave a stale count after adding or removing frames.
        // Only accept a short count when an explicit End consumes the exact
        // declared file. Never pad the timeline with unrecorded frames.
        if id == 0 {
            let declared = usize::from(count);
            let complete = r.remaining() == 0 && declared > 0 && frames > 0;
            ensure!(
                frames == declared || (complete && (frames > declared || self.exact_root_size)),
                "Root movie frame count mismatch"
            );
        }
        if id != 0 && frames == 0 && !placed.is_empty() {
            clip.frames.push(placed);
        }
        // Resolve glyphs after the complete font dictionary is known.
        for (kind, bytes) in fields {
            let mut budget = 16 * 1024 * 1024;
            let id = bytes.first_chunk::<2>().map(|v| u16::from_le_bytes(*v));
            let label = id
                .and_then(|k| self.labels.get(&k).copied().flatten())
                .and_then(|k| strings.get(&k))
                .map(String::as_str);
            if let Ok((key, shape)) = super::text::field(kind, bytes, &fonts, &mut budget, label) {
                self.shapes.entry(key).or_insert(shape);
            }
            // The desktop renderer uses the native bitmap face even when
            // the authoring font happened to include every letter.
            if kind == 37
                && let Some(key) = id
                && let Ok(field) = super::text::literal_field(bytes, label, self.shapes.contains_key(&key))
            {
                self.captions.insert(key, field);
            }
        }
        self.clips.insert(id, clip);
        Ok(())
    }
    pub fn frame(&self, id: u16, number: usize) -> Option<&Frame<'a>> {
        self.clips.get(&id)?.frames.get(number)
    }
    pub fn view(&self) -> Result<View> {
        let mut id = 0;
        for _ in 0..9 {
            let frame = self.frame(id, 0).context("No display list for the scene")?;
            if let Some(game) = frame.values().find(|o| o.name == "game") {
                id = game.id;
            } else if id != 0 {
                let frame = if self.frame(id, 2).is_some() { 2 } else { 0 };
                return Ok(View {
                    id,
                    frame,
                    map: false,
                });
            } else if let Some(map) = frame.values().find(|o| o.name == "map") {
                ensure!(self.frame(map.id, 0).is_some(), "No map display list");
                return Ok(View {
                    id: map.id,
                    frame: 0,
                    map: true,
                });
            } else {
                bail!("No game or map object in this scene");
            }
        }
        bail!("Cyclic or overlong game hierarchy")
    }
    pub fn geometry(&self, view: View, name: &str) -> Result<Scene> {
        let mut scene = Scene {
            name: name.to_string(),
            ..Scene::default()
        };
        let mut visits = 0;
        if !view.map
            && let Some(frame) = self.frame(view.id, 1)
        {
            for (&depth, obj) in frame {
                self.geometry_at(
                    obj.id,
                    obj.matrix,
                    &label(depth, obj),
                    &mut scene,
                    0,
                    &mut visits,
                )?;
            }
        }
        Ok(scene)
    }
    fn geometry_at(
        &self,
        id: u16,
        m: Affine,
        path: &str,
        scene: &mut Scene,
        depth: usize,
        visits: &mut usize,
    ) -> Result<()> {
        *visits += 1;
        ensure!(
            *visits <= 100_000 && depth <= 32 && path.len() <= 1024,
            "BSP hierarchy exceeds limits"
        );
        let Some(frame) = self.frame(id, 0) else {
            return Ok(());
        };
        let marker = |name: &str| {
            frame.values().find(|o| o.name == name).map(|child| {
                let p = m * child.matrix * Point::ORIGIN;
                [p.x / 20., p.y / 20.]
            })
        };
        if let (Some(a), Some(b)) = (marker("bsp1"), marker("bsp2")) {
            scene.lines.push(Line {
                a,
                b,
                kind: self.clips[&id].kind,
                label: path.into(),
            });
        } else if let Some(xy) = marker("trailnode") {
            scene.points.push(Waypoint {
                xy,
                label: path.into(),
            });
        } else {
            for (&d, o) in frame {
                if self.clips.contains_key(&o.id) {
                    self.geometry_at(
                        o.id,
                        m * o.matrix,
                        &format!("{path}/{}", label(d, o)),
                        scene,
                        depth + 1,
                        visits,
                    )?;
                }
            }
        }
        Ok(())
    }
}
fn label(depth: u16, obj: &Place<'_>) -> String {
    if obj.name.is_empty() {
        format!("depth{depth}")
    } else {
        obj.name.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selector_requires_literal_call_not_a_coincidental_name() {
        let action=b"\x96\x06\0\0this\0\x1c\x96\x0c\0\x07\x01\0\0\0\0_root\0\x1c\x96\x0a\0\0f_Weapon\0\x52\x17\x07\0";
        assert_eq!(selector(action), Some(Part::Weapon));
        assert_eq!(selector(b"f_Weapon"), None);
        for end in 0..action.len() {
            assert_eq!(selector(&action[..end]), None);
        }
    }
    fn tag(kind: u16, body: &[u8]) -> Vec<u8> {
        assert!(body.len() < 63);
        let mut out = ((kind << 6) | body.len() as u16).to_le_bytes().to_vec();
        out.extend_from_slice(body);
        out
    }
    fn put(slot: u8, id: u8, name: &str) -> Vec<u8> {
        let mut data = vec![0x22, slot, 0, id, 0];
        data.extend_from_slice(name.as_bytes());
        data.push(0);
        tag(26, &data)
    }
    fn movie(name: &str, frames: u8) -> Vec<u8> {
        // A synthetic movie with a marker having an incorrect frame count
        // like several early mods. The two placements are the segment ends.
        let mut bytes = b"FWS\x07\0\0\0\0\0\0\x1e\x01\0".to_vec();
        let mut marker = vec![2, 0, 0, 0];
        marker.extend(put(1, 3, "bsp1"));
        marker.extend(put(2, 4, "bsp2"));
        marker.extend(tag(12, b"\x96\x0d\0\0n_type\0\x07\x05\0\0\0\x1d\0"));
        marker.extend(tag(1, &[]));
        marker.extend(tag(0, &[]));
        bytes.extend(tag(39, &marker));
        let mut view = vec![1, 0, frames, 0];
        view.extend(tag(1, &[]));
        if frames >= 2 {
            view.extend(put(1, 2, "wall"));
            view.extend(tag(1, &[]));
        }
        if frames >= 3 {
            view.extend(tag(1, &[]));
        }
        view.extend(tag(0, &[]));
        bytes.extend(tag(39, &view));
        bytes.extend(put(1, 1, name));
        bytes.extend(tag(1, &[]));
        bytes.extend(tag(0, &[]));
        bytes
    }
    #[test]
    fn bounded_sprite_can_end_after_last_showframe_only() {
        let mut stream=tag(1,&[]);stream.extend(tag(1,&[]));
        let parse=|id,count,b:&[u8]|Movie::default().parse_clip(id,Reader::new(b),count,&BTreeMap::new());
        assert!(parse(269,2,&stream).is_ok());
        assert!(parse(269,3,&stream).is_err());
        assert!(parse(0,2,&stream).is_err());
        stream.push(0);
        assert!(parse(269,2,&stream).is_err());
    }
    #[test]
    fn static_clip_requires_a_complete_final_placement() {
        let mut data = put(1, 3, "layer");
        data.extend(put(2, 4, "sky"));
        let parse = |id, n, bytes: &[u8]| {
            let mut movie = Movie::default();
            movie.parse_clip(id, Reader::new(bytes), n, &BTreeMap::new())?;
            Ok::<_, anyhow::Error>(movie.frame(id, 0).unwrap().len())
        };
        assert_eq!(parse(12, 0, &data).unwrap(), 2);
        assert!(parse(0, 0, &data).is_err());
        assert!(parse(12, 1, &data).is_err());
        assert!(parse(12, 0, &data[..data.len() - 1]).is_err());
        data.push(0);
        assert!(parse(12, 0, &data).is_err());
    }
    #[test]
    fn root_without_end_requires_matching_size_and_count() {
        let mut data = movie("game", 3);
        data.truncate(data.len() - 2);
        let n = data.len() as u32;
        data[4..8].copy_from_slice(&n.to_le_bytes());
        assert_eq!(Movie::parse(&data).unwrap().count(0), 1);
        data[4..8].copy_from_slice(&(n + 2).to_le_bytes());
        assert!(Movie::parse(&data).is_err());
        data[4..8].copy_from_slice(&n.to_le_bytes());
        data[11] = 2;
        assert!(Movie::parse(&data).is_err());
        data.extend(tag(0, &[]));
        assert!(Movie::parse(&data).is_err());
        data[4..8].copy_from_slice(&(n + 2).to_le_bytes());
        assert_eq!(Movie::parse(&data).unwrap().count(0), 1);
        data.pop();
        data[4..8].copy_from_slice(&(n + 1).to_le_bytes());
        assert!(Movie::parse(&data).is_err());
    }
    #[test]
    fn additional_complete_root_frames_do_not_require_invented_frames() {
        let mut stream=tag(1,&[]);
        stream.extend(tag(1,&[]));
        let parse=|count,b:&[u8]|{
            let mut m=Movie::default();
            m.parse_clip(0,Reader::new(b),count,&BTreeMap::new())?;
            Ok::<_,anyhow::Error>(m.count(0))
        };
        assert!(parse(1,&stream).is_err());
        stream.extend(tag(0,&[]));
        assert_eq!(parse(1,&stream).unwrap(),2);
        assert!(parse(3,&stream).is_err());
        assert!(parse(0,&stream).is_err());
        stream.push(0);
        assert!(parse(1,&stream).is_err());
    }
    #[test]
    fn art_frame_selection_is_independent_of_bsp_frame() {
        for (name, frames, art, map) in [
            ("game", 2, 0, false),
            ("game", 3, 2, false),
            ("map", 1, 0, true),
        ] {
            let bytes = movie(name, frames);
            let m = Movie::parse(&bytes).unwrap();
            let view = m.view().unwrap();
            assert_eq!((view.frame, view.map), (art, map));
            let scene = m.geometry(view, "level").unwrap();
            if map {
                assert!(scene.lines.is_empty());
            } else {
                assert_eq!(scene.lines.len(), 1);
                assert_eq!(scene.lines[0].kind, 5);
            }
        }
    }
    #[test]
    fn malformed_movie_fails_without_following_untrusted_lengths() {
        let bytes = movie("game", 3);
        for len in 0..bytes.len() {
            assert!(Movie::parse(&bytes[..len]).is_err());
        }
    }
}

#[cfg(test)]
#[test]
#[ignore = "Needs CT_GAME_DATA with matching English installation"]
fn local_stage_evidence() {
    let dir = std::path::PathBuf::from(std::env::var_os("CT_GAME_DATA").unwrap());
    let strings = super::locale::english(&dir).unwrap();
    for name in ["game/animals", "levels/level19", "game/ending8"] {
        let bytes =
            super::pak::decode(&std::fs::read(dir.join(format!("{name}.pak"))).unwrap()).unwrap();
        let m = Movie::localised(&bytes, &strings).unwrap();
        if name.ends_with("animals") {
            let follow = Movie::for_actors(&bytes).unwrap().pose("follow").unwrap();
            assert!(m.frame(0, 1).unwrap().is_empty());
            let (&slot, _) = m.frame(0, follow).unwrap().first_key_value().unwrap();
            assert!(!m.frame(0, 21).unwrap().contains_key(&slot));
        }
        if name.ends_with("level19") {
            assert!((63..=74).all(|k| m.shapes.contains_key(&k) || m.captions.contains_key(&k)));
            // Keep the layout for a sampled value. Never render the template.
            assert_eq!(m.captions[&109].text, "");
        }
        if name.ends_with("ending8") {
            assert!((272..=280).all(|k| m.shapes.contains_key(&k)));
        }
    }
}
