//! The level PAK is a symbol library. A playback instance is a separate
//! per-tick node in the native display tree. No action bytecode is embedded.
use super::*;
use crate::artwork::render;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Placement {
    pub id: u16,
    pub depth: u16,
    pub name: String,
    transform: [f64; 6],
    tint: Tint,
    mask: u16,
}
impl Placement {
    fn new(depth: u16, p: &Place<'_>) -> Self {
        Self {
            id: p.id,
            depth,
            name: p.name.to_owned(),
            transform: p.matrix.as_coeffs(),
            tint: p.tint,
            mask: p.mask_to,
        }
    }
    pub fn colour(&self) -> Colour {
        Colour(self.tint.without_alpha())
    }
    pub fn coefficients(&self) -> [f64; 6] {
        self.transform
    }
    pub fn origin(&self) -> [f64; 2] {
        [self.transform[4] / 20., self.transform[5] / 20.]
    }
    fn place(&self) -> Place<'_> {
        Place {
            id: self.id,
            matrix: Affine::new(self.transform),
            name: &self.name,
            tint: self.tint,
            mask_to: self.mask,
            rotation_property: None,
            scripted: false,
            button: None,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VectorShape {
    tag: u16,
    bounds: [f64; 4],
    #[serde(with = "vector_bytes")]
    pub(crate) data: std::sync::Arc<Vec<u8>>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FieldLabel {
    pub text: String,
    pub origin: [f64; 2],
    pub height: f64,
    pub align: u8,
    pub colour: [u8; 4],
}
#[derive(Default, Clone, Debug, Serialize, Deserialize)]
pub struct World {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub captions: BTreeMap<u16, FieldLabel>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub empty_stage: BTreeSet<u16>,
    #[serde(default)]
    pub art_revision: u8,
    pub items: Vec<Placement>,
    pub clips: BTreeMap<u16, Vec<Vec<Placement>>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shared_shapes: BTreeMap<u16, crate::vanilla::ShapeRef>,
    pub shapes: BTreeMap<u16, VectorShape>,
    pub omitted: usize,
    pub rect: [f64; 4],
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stage: Vec<Vec<Placement>>,
}
/// Colour is inherited down the recorded instance chain. Alpha is
/// kept separate so opacity-only changes reuse the same cached bitmap.
#[derive(Clone, Copy, Debug)]
pub struct Colour(Tint);
impl Default for Colour {
    fn default() -> Self {
        Self(Tint::IDENTITY)
    }
}
impl Colour {
    pub fn key(self) -> [u64; 6] {
        self.0.rgb()
    }
    pub fn compose(self, child: Self) -> Self {
        Self(self.0.compose(child.0))
    }
}
pub struct Pixels {
    pub size: [usize; 2],
    pub rect: [f64; 4],
    pub rgba: Vec<u8>,
}
pub type MaskGroup = Vec<(u16, [u64; 6])>;
impl Pixels {
    fn from_raster(t: render::Raster) -> Self {
        let size = [t.pixels.width() as usize, t.pixels.height() as usize];
        let mut rgba = Vec::with_capacity(size[0] * size[1] * 4);
        for p in t.pixels.data() {
            rgba.extend_from_slice(&[p.r, p.g, p.b, p.a]);
        }
        Self {
            size,
            rect: t.rect,
            rgba,
        }
    }
}
impl World {
    pub(in crate::artwork) fn has_edit_text(&self) -> bool {
        !self.captions.is_empty() || self.shapes.values().any(|s| s.tag == 37)
    }
    pub(in crate::artwork) fn edit_shape(&self, id: u16) -> bool {
        self.shapes.get(&id).is_some_and(|s| s.tag == 37)
    }
    /// Get clip limits, colour and alpha only from an exact authored placement.
    /// Symbol numbers are local to a movie. The caller checks ownership first.
    pub fn paint_info(
        &self,
        parent: Option<u16>,
        frame: u16,
        depth: i32,
        symbol: u16,
    ) -> Option<(i32, f32, Colour)> {
        let slot = u16::try_from(depth.checked_add(16384)?).ok()?;
        let index = usize::from(frame.checked_sub(1)?);
        let page = match parent {
            None => self.stage.get(index),
            Some(parent) => self.clips.get(&parent)?.get(index),
        }?;
        let pos = page.binary_search_by_key(&slot, |p| p.depth).ok()?;
        let placement = &page[pos];
        if placement.id != symbol {
            return None;
        }
        let opacity = f32::from(placement.tint.apply([255; 4])[3]) / 255.;
        Some((
            i32::from(placement.mask) - 16384,
            opacity,
            placement.colour(),
        ))
    }

    /// Paint a single recorded leaf with any active clip paths in leaf space.
    /// Every mask consists of its actual visible shape instances. Wrapping the
    /// paths in one-frame clips lets the normal vector renderer combine them
    /// without choosing an unobserved sprite frame.
    fn plane(&self, id: u16, colour: Colour) -> Option<Pixels> {
        let shape = self.shapes.get(&id)?;
        if shape.tag != 149 || shape.data.len() < 4 {
            return None;
        }
        let raw = &shape.data;
        let w = u16::from_le_bytes([raw[0], raw[1]]) as usize;
        let h = u16::from_le_bytes([raw[2], raw[3]]) as usize;
        if w == 0 || h == 0 || w > 4096 || h > 4096 || w * h * 4 + 4 != raw.len() {
            return None;
        }
        let k = colour.key().map(f64::from_bits);
        let mut rgba = raw[4..].to_vec();
        for p in rgba.as_chunks_mut::<4>().0 {
            for c in 0..3 {
                let v = (k[c] * f64::from(p[c]) + k[3 + c]).clamp(0., 255.);
                p[c] = (v * f64::from(p[3]) / 255.).round() as u8;
            }
        }
        Some(Pixels {
            size: [w, h],
            rect: shape.bounds.map(|x| x / 20.),
            rgba,
        })
    }
    pub fn masked_leaf(&self, id: u16, groups: &[MaskGroup]) -> Result<Pixels> {
        self.coloured_leaf(id, groups, Colour::default())
    }
    pub fn coloured_leaf(&self, id: u16, groups: &[MaskGroup], colour: Colour) -> Result<Pixels> {
        self.leaf_image(
            id,
            groups,
            colour,
            render::Playback {
                crop_masked_leaf: !groups.is_empty(),
                ..Default::default()
            },
        )
    }

    fn leaf_image(
        &self,
        id: u16,
        groups: &[MaskGroup],
        colour: Colour,
        playback: render::Playback,
    ) -> Result<Pixels> {
        if groups.is_empty()
            && let Some(pic) = self.plane(id, colour)
        {
            return Ok(pic);
        }
        ensure!(
            groups.len() <= 8 && groups.iter().map(Vec::len).sum::<usize>() <= 128,
            "Mask budget exceeded"
        );
        let mut movie = Movie::default();
        let mut root = Frame::new();
        let mut next = 1u16;
        let mut leaf = |source: u16, key: u16, matrix: Affine| -> Result<Place<'static>> {
            let s = self.shapes.get(&source).context("Missing stencil vector")?;
            let [x, y, r, b] = s.bounds;
            movie.shapes.insert(
                key,
                Shape {
                    tag: s.tag,
                    bounds: Rect::new(x, y, r, b),
                    bytes: s.data.as_slice().into(),
                },
            );
            Ok(Place {
                id: key,
                matrix,
                name: "",
                tint: Tint::IDENTITY,
                mask_to: 0,
                rotation_property: None,
                scripted: false,
                button: None,
            })
        };
        let end = (groups.len() + 1) as u16;
        for (slot, group) in groups.iter().enumerate() {
            ensure!(!group.is_empty(), "Empty stencil");
            let mut stencil = Frame::new();
            for &(source, bits) in group {
                let mut coeffs = bits.map(f64::from_bits);
                coeffs[4] *= 20.;
                coeffs[5] *= 20.;
                ensure!(
                    coeffs.iter().all(|x| x.is_finite() && x.abs() < 1e10),
                    "Invalid stencil matrix"
                );
                stencil.insert(next, leaf(source, next, Affine::new(coeffs))?);
                next += 1;
            }
            movie.clips.insert(
                next,
                Clip {
                    frames: vec![stencil],
                    ..Default::default()
                },
            );
            root.insert(
                (slot + 1) as u16,
                Place {
                    id: next,
                    matrix: Affine::IDENTITY,
                    name: "",
                    tint: Tint::IDENTITY,
                    mask_to: end,
                    rotation_property: None,
                    scripted: false,
                    button: None,
                },
            );
            next += 1;
        }
        let mut visible = leaf(id, next, Affine::IDENTITY)?;
        visible.tint = colour.0;
        root.insert(end, visible);
        movie.clips.insert(
            0,
            Clip {
                frames: vec![root],
                ..Default::default()
            },
        );
        let raster = render::raster(
            &movie,
            View {
                id: 0,
                frame: 0,
                map: false,
            },
            2_097_152,
            2048,
            None,
            playback,
            false,
        )?;
        ensure!(raster.warnings.is_empty(), "Incomplete masked artwork");
        Ok(Pixels::from_raster(raster))
    }

    pub(crate) fn validate(&self) -> Result<()> {
        let finite = |v: &[f64]| v.iter().all(|x| x.is_finite() && x.abs() < 1e9);
        ensure!(
            finite(&self.rect) && self.rect[0] < self.rect[2] && self.rect[1] < self.rect[3],
            "Invalid world bounds"
        );
        for (&id, c) in &self.captions {
            ensure!(
                id != 0
                    && self.shapes.get(&id).is_none_or(|s| s.tag == 37)
                    && !self.clips.contains_key(&id)
                    && finite(&c.origin)
                    && c.height.is_finite()
                    && c.height > 0.
                    && c.height <= 3277.
                    && c.align <= 3,
                "Invalid text field"
            );
        }
        for &f in &self.empty_stage {
            ensure!(
                f > 0
                    && self
                        .stage
                        .get(usize::from(f - 1))
                        .is_some_and(Vec::is_empty),
                "Invalid empty frame"
            );
        }
        for (&id, clip) in &self.clips {
            ensure!(
                id != 0 && !self.shapes.contains_key(&id) && u16::try_from(clip.len()).is_ok(),
                "Invalid sprite"
            );
        }
        for (&id, s) in &self.shapes {
            ensure!(
                id != 0
                    && matches!(s.tag, 2 | 22 | 32 | 83 | 37 | 11 | 33 | 148 | 149)
                    && finite(&s.bounds)
                    && s.data.len() <= 16 * 1024 * 1024,
                "Invalid vector shape"
            );
        }
        for p in self
            .items
            .iter()
            .chain(self.stage.iter().flatten())
            .chain(self.clips.values().flatten().flatten())
        {
            ensure!(
                p.id > 0 && p.name.len() <= 1024 && finite(&p.transform),
                "Invalid placement"
            );
        }
        Ok(())
    }
    pub fn bounds_for_leaf(&self, id: u16) -> Option<[f64; 4]> {
        self.shapes.get(&id).map(|s| s.bounds.map(|n| n / 20.))
    }
    pub fn frames(&self, id: u16) -> usize {
        self.clips.get(&id).map_or(1, |frames| frames.len().max(1))
    }
    /// Common registration bounds across the chosen timeline keep a moving
    /// sprite from jumping or resizing as the individual rasters change.
    pub fn preview_bounds(&self, root: u16, track: u16) -> Option<[f64; 4]> {
        fn bounds(
            w: &World,
            id: u16,
            track: u16,
            depth: usize,
            budget: &mut usize,
            seen: &mut BTreeMap<u16, Option<Rect>>,
        ) -> Option<Rect> {
            if depth > 32 || *budget == 0 {
                return None;
            }
            *budget -= 1;
            if let Some(b) = seen.get(&id) {
                return *b;
            }
            seen.insert(id, None);
            let b = if let Some(s) = w.shapes.get(&id) {
                let [x, y, r, b] = s.bounds;
                Some(Rect::new(x, y, r, b))
            } else {
                let mut total: Option<Rect> = None;
                let clip = w.clips.get(&id)?;
                for p in clip
                    .iter()
                    .take(if id == track { clip.len() } else { 1 })
                    .flatten()
                {
                    if *budget == 0 {
                        break;
                    }
                    if let Some(child) = bounds(w, p.id, track, depth + 1, budget, seen) {
                        let region = Affine::new(p.transform).transform_rect_bbox(child);
                        if region.is_finite() {
                            total = Some(total.map_or(region, |b| b.union(region)));
                        }
                    }
                }
                total
            };
            seen.insert(id, b);
            b
        }
        let mut budget = 50000;
        let b = bounds(self, root, track, 0, &mut budget, &mut BTreeMap::new())?;
        (budget > 0
            && b.width() > 0.
            && b.height() > 0.
            && b.is_finite()
            && b.width() < 1e10
            && b.height() < 1e10)
            .then(|| [b.x0, b.y0, b.x1, b.y1].map(|x| x / 20.))
    }

    /// Isolate a symbol for the artwork browser. Live playback requests
    /// individual shapes only. Nested preview clips use their first artwork.
    pub fn render(
        &self,
        id: u16,
        item: Option<usize>,
        phase: usize,
        hidden: &BTreeSet<u16>,
    ) -> Result<Pixels> {
        self.preview(id, id, item, phase, hidden)
    }

    /// A child timeline can be viewed inside its single-frame wrapper.
    /// Preview frames never enter the recorded world display list.
    pub fn preview(
        &self,
        id: u16,
        track: u16,
        item: Option<usize>,
        phase: usize,
        hidden: &BTreeSet<u16>,
    ) -> Result<Pixels> {
        self.preview_inner(id, track, item, phase, hidden, None)
    }
    fn preview_inner(
        &self,
        id: u16,
        track: u16,
        item: Option<usize>,
        phase: usize,
        hidden: &BTreeSet<u16>,
        guide: Option<Tint>,
    ) -> Result<Pixels> {
        if phase == 0
            && !hidden.contains(&id)
            && let Some(pic) = self.plane(id, Colour::default())
        {
            return Ok(pic);
        }
        ensure!(
            id != 0 && track != 0 && phase < self.frames(track) && !hidden.contains(&id),
            "Invalid preview"
        );
        let mut root = if let Some(index) = item {
            self.items
                .get(index)
                .filter(|p| p.id == id)
                .context("Unknown placement")?
                .place()
        } else {
            Place {
                id,
                matrix: Affine::IDENTITY,
                name: "",
                tint: Tint::IDENTITY,
                mask_to: 0,
                rotation_property: None,
                scripted: false,
                button: None,
            }
        };
        let magnification = if let Some(t) = guide {
            root.tint = t;
            root.matrix = Affine::scale(8.);
            8.
        } else if self
            .shapes
            .get(&id)
            .is_some_and(|s| matches!(s.tag, 11 | 33 | 37))
        {
            root.matrix = Affine::scale(3.);
            3.
        } else {
            1.
        };
        let mut m = Movie::default();
        m.clips.insert(
            0,
            Clip {
                frames: vec![Frame::from([(1, root)])],
                ..Default::default()
            },
        );
        let mut todo = vec![id];
        let mut seen = BTreeSet::new();
        while let Some(symbol) = todo.pop() {
            if symbol == 0 || !seen.insert(symbol) {
                continue;
            }
            if let Some(s) = self.shapes.get(&symbol) {
                let [x, y, r, b] = s.bounds;
                m.shapes.insert(
                    symbol,
                    Shape {
                        tag: s.tag,
                        bounds: Rect::new(x, y, r, b),
                        bytes: s.data.as_slice().into(),
                    },
                );
            } else if let Some(frame) = self
                .clips
                .get(&symbol)
                .and_then(|f| f.get(if symbol == track { phase } else { 0 }))
            {
                let mut list = Frame::new();
                let mut mask = 0;
                for p in frame {
                    if mask > 0 && p.depth <= mask {
                        continue;
                    }
                    if hidden.contains(&p.id) {
                        if p.mask > p.depth {
                            mask = p.mask;
                        }
                        continue;
                    }
                    list.insert(p.depth, p.place());
                    todo.push(p.id);
                }
                m.clips.insert(
                    symbol,
                    Clip {
                        frames: vec![list],
                        ..Default::default()
                    },
                );
            }
        }
        let (pixels, side) = if self.map_id() == Some(id) {
            (12_000_000, 4096)
        } else if guide.is_some() || self.shapes.contains_key(&id) || item.is_some() {
            (2097152, 2048)
        } else {
            (262144, 512)
        };
        let t = render::raster(
            &m,
            View {
                id: 0,
                frame: 0,
                map: false,
            },
            pixels,
            side,
            None,
            Default::default(),
            false,
        )?;
        let mut image = Pixels::from_raster(t);
        image.rect = image.rect.map(|v| v / magnification);
        Ok(image)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuideKind {
    Bsp,
    Waypoint,
    Other,
}
pub struct Guide {
    pub id: u16,
    pub matrix: [f64; 6],
    pub kind: GuideKind,
    pub label: String,
    tint: Tint,
}
impl Guide {
    pub fn key(&self) -> (u16, [u64; 6], [u8; 2]) {
        (
            self.id,
            self.tint.rgb(),
            [self.tint.apply([0; 4])[3], self.tint.apply([255; 4])[3]],
        )
    }
}

impl World {
    /// Only a single, closed, filled rectangular path is safe to use as
    /// a text scissor. A shape's bounding box alone does not establish this.
    pub fn rectangular_mask(&self, id: u16) -> Option<[f64; 4]> {
        use vello_cpu::kurbo::PathEl::{ClosePath, LineTo, MoveTo};
        let s = self.shapes.get(&id)?;
        if !matches!(s.tag, 2 | 22 | 32 | 83) {
            return None;
        }
        let [l, t, r, b] = s.bounds;
        let shape = Shape {
            tag: s.tag,
            bounds: Rect::new(l, t, r, b),
            bytes: s.data.as_slice().into(),
        };
        let fills = crate::artwork::shapes::paths(&shape, &mut 10000).ok()?;
        let [fill] = fills.as_slice() else {
            return None;
        };
        if fill.width.is_some() {
            return None;
        }
        let [
            MoveTo(a),
            LineTo(b),
            LineTo(c),
            LineTo(d),
            LineTo(end),
            ClosePath,
        ] = fill.path.elements()
        else {
            return None;
        };
        if end != a || a.x == c.x || a.y == c.y {
            return None;
        }
        let u = Point::new(a.x, c.y);
        let v = Point::new(c.x, a.y);
        if !((*b == u && *d == v) || (*b == v && *d == u)) {
            return None;
        }
        Some([a.x.min(c.x), a.y.min(c.y), a.x.max(c.x), a.y.max(c.y)].map(|v| v / 20.))
    }

    /// The optional library preview is local to the map clip. Use the
    /// solid paper colour from the stage underneath it, if one exists.
    pub fn map_paper(&self) -> Option<[u8; 4]> {
        use vello_cpu::kurbo::Shape as _;
        let id = self.map_id()?;
        let page = self.stage.first()?;
        let p = page.first()?;
        if p.id == id || p.mask > p.depth {
            return None;
        }
        let s = self.shapes.get(&p.id)?;
        let [l, t, r, b] = s.bounds;
        let shape = Shape {
            tag: s.tag,
            bounds: Rect::new(l, t, r, b),
            bytes: s.data.as_slice().into(),
        };
        let fills = crate::artwork::shapes::paths(&shape, &mut 10000).ok()?;
        let [solid] = fills.as_slice() else {
            return None;
        };
        if solid.width.is_some() || (solid.path.area().abs() - shape.bounds.area()).abs() > 1. {
            return None;
        }
        let color = p.tint.apply(solid.color);
        (color[3] == 255).then_some(color)
    }
    pub fn map_id(&self) -> Option<u16> {
        self.stage
            .first()?
            .iter()
            .find(|p| p.name == "map" && self.clips.contains_key(&p.id))
            .map(|p| p.id)
    }
    /// Compare adjacent authored display lists, retaining source order.
    /// Unchanged scene placements must not be painted a second time.
    pub fn guides(&self) -> Vec<Guide> {
        let Some(mut page) = self.stage.first() else {
            return vec![];
        };
        let mut root = None;
        for _ in 0..9 {
            let Some(p) = page.iter().find(|p| p.name == "game") else {
                break;
            };
            let Some(frames) = self.clips.get(&p.id) else {
                return vec![];
            };
            let Some(first) = frames.first() else {
                return vec![];
            };
            page = first;
            root = Some(frames);
        }
        let Some(second) = root.and_then(|v| v.get(1)) else {
            return vec![];
        };
        struct Walk<'a> {
            world: &'a World,
            left: usize,
            out: Vec<Guide>,
        }
        impl Walk<'_> {
            fn add(&mut self, p: &Placement, m: Affine, tint: Tint, path: &str, depth: u8) {
                if self.left == 0 || depth > 32 || path.len() > 1024 {
                    return;
                }
                self.left -= 1;
                let child = p.place();
                let mut name = path.to_owned();
                if !name.is_empty() {
                    name.push('/');
                }
                name.push_str(&label(p.depth, &child));
                let m = m * child.matrix;
                let tint = tint.compose(p.tint);
                let children = self.world.clips.get(&p.id).and_then(|v| v.first());
                let named = |n: &str| children.is_some_and(|v| v.iter().any(|p| p.name == n));
                let kind = if named("bsp1") && named("bsp2") {
                    GuideKind::Bsp
                } else if named("trailnode") {
                    GuideKind::Waypoint
                } else {
                    // A wrapper may hold different types of guides. Keep
                    // the leaves independent, with all ancestor transforms.
                    if let Some(items) = children {
                        for c in items {
                            self.add(c, m, tint, &name, depth + 1);
                        }
                        return;
                    }
                    GuideKind::Other
                };
                let mut matrix = m.as_coeffs();
                matrix[4] /= 20.;
                matrix[5] /= 20.;
                if matrix.iter().all(|v| v.is_finite() && v.abs() < 1e9) {
                    self.out.push(Guide {
                        id: p.id,
                        kind,
                        label: name,
                        matrix,
                        tint,
                    });
                }
            }
        }
        let mut walk = Walk {
            world: self,
            left: 100000,
            out: vec![],
        };
        for p in second {
            let same = page
                .binary_search_by_key(&p.depth, |v| v.depth)
                .ok()
                .is_some_and(|i| {
                    let a = &page[i];
                    a.id == p.id
                        && a.name == p.name
                        && a.transform == p.transform
                        && a.tint.rgb() == p.tint.rgb()
                        && a.tint.apply([255; 4])[3] == p.tint.apply([255; 4])[3]
                });
            if !same {
                walk.add(p, Affine::IDENTITY, Tint::IDENTITY, "", 0);
            }
        }
        walk.out
    }
    pub fn guide_art(&self, g: &Guide, hidden: &BTreeSet<u16>) -> Result<Pixels> {
        self.preview_inner(g.id, g.id, None, 0, hidden, Some(g.tint))
    }
}

impl Movie<'_> {
    pub(crate) fn world(&self, view: View) -> Result<World> {
        let mut w = World {
            art_revision: 5,
            captions: self.captions.clone(),
            ..Default::default()
        };
        let keep = |p: &Place<'_>| {
            p.id != 0
                && (self.captions.contains_key(&p.id)
                    || self.shapes.contains_key(&p.id)
                    || self.clips.contains_key(&p.id))
        };
        let collect = |f: &Frame<'_>| {
            f.iter()
                .filter(|(_, p)| keep(p))
                .map(|(&d, p)| Placement::new(d, p))
                .collect::<Vec<_>>()
        };
        let selected = self.frame(view.id, view.frame).context("No game frame")?;
        w.items = collect(selected);
        w.omitted = selected.len() - w.items.len();
        // Copy the complete definition table, not the descendants of one
        // gameplay frame. Stage siblings and clips introduced later matter.
        for (&id, s) in &self.shapes {
            if id == 0 {
                continue;
            }
            let k = s.bounds;
            w.shapes.insert(
                id,
                VectorShape {
                    tag: s.tag,
                    bounds: [k.x0, k.y0, k.x1, k.y1],
                    data: s.bytes.to_vec().into(),
                },
            );
        }
        for (&id, c) in &self.clips {
            let frames = c.frames.iter().map(collect).collect();
            if id == 0 {
                w.empty_stage = c
                    .frames
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| f.is_empty())
                    .map(|(j, _)| (j + 1) as u16)
                    .collect();
                w.stage = frames;
            } else {
                w.clips.insert(id, frames);
            }
        }
        ensure!(!w.shapes.is_empty(), "No supported vectors");
        // Standalone stage libraries are positioned from recorded matrices,
        // independent of a playable level's bounds.
        w.rect = if view.id == 0 {
            [0., 0., 1., 1.]
        } else {
            render::level_bounds(self, view)?
        };
        w.validate()?;
        Ok(w)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cropped_leaf_matches_the_full_raster_on_its_original_pixel_grid() {
        // Use bitmap-derived paths so this exercises vector clipping without
        // game files. Cover both ends of the union, a reflected part, a
        // second mask and a moving edge at a fractional pixel position.
        let solid = |width: f64, height: f64| VectorShape {
            tag: 148,
            bounds: [0., 0., width * 20., height * 20.],
            data: std::sync::Arc::new(vec![255; 64 * 64 * 4]),
        };
        let mut w = World::default();
        w.shapes.insert(1, solid(320., 192.));
        w.shapes.insert(2, solid(32., 32.));
        let part = |coeffs: [f64; 6]| (2, coeffs.map(f64::to_bits));
        for x in [94.25, 95.75] {
            let groups = [
                vec![
                    part([1., 0., 0., 1., x, 68.75]),
                    part([-1., 0., 0., 1., x + 80., 68.75]),
                ],
                vec![part([3., 0., 0., 1., x - 8., 84.5])],
            ];
            let full = w
                .leaf_image(1, &groups, Colour::default(), Default::default())
                .unwrap();
            let crop = w.masked_leaf(1, &groups).unwrap();
            let [fw, fh] = full.size;
            let [cw, ch] = crop.size;
            assert!(cw * ch < fw * fh / 4);
            let dx = crop.rect[0] - full.rect[0];
            let dy = crop.rect[1] - full.rect[1];
            assert_eq!(dx, dx.round());
            assert_eq!(dy, dy.round());
            assert_eq!(crop.rect[2] - crop.rect[0], cw as f64);
            assert_eq!(crop.rect[3] - crop.rect[1], ch as f64);
            let mut restored = vec![0u8; full.rgba.len()];
            for (row, bytes) in crop.rgba.chunks_exact(cw * 4).enumerate() {
                let start = ((row + dy as usize) * fw + dx as usize) * 4;
                restored[start..start + bytes.len()].copy_from_slice(bytes);
            }
            assert!(restored == full.rgba, "pixel change at x = {x}");
        }
    }

    #[test]
    #[ignore = "Set CT_LEVEL_PAK to a local level PAK"]
    fn full_stage_roundtrip() {
        let raw = std::fs::read(std::env::var_os("CT_LEVEL_PAK").unwrap()).unwrap();
        let bytes = crate::artwork::pak::decode(&raw).unwrap();
        let movie = Movie::parse(&bytes).unwrap();
        let view = movie.view().unwrap();
        let world = movie.world(view).unwrap();
        let compressed = serde_json::to_vec(&world).unwrap();
        let w: World = serde_json::from_slice(&compressed).unwrap();
        w.validate().unwrap();
        assert_eq!(w.shapes.len(), movie.shapes.len());
        assert_eq!(w.clips.len() + 1, movie.clips.len());
        let mut shown = 0;
        for p in w
            .items
            .iter()
            .filter(|p| p.name.to_lowercase().contains("plate"))
        {
            println!("plate example {} #{} depth {}", p.name, p.id, p.depth);
        }
        for p in w.stage[0].iter().filter(|p| p.name.starts_with("bg")) {
            assert!(w.clips.contains_key(&p.id));
            if let Ok(tile) = w.render(p.id, None, 0, &BTreeSet::new()) {
                assert!(tile.rgba.as_chunks::<4>().0.iter().any(|px| px[3] != 0));
                shown += 1;
            }
        }
        println!(
            "{} shapes, {} sprites, {} stage layers, {shown} background previews",
            w.shapes.len(),
            w.clips.len(),
            w.stage[0].len()
        );
        if let Some(s) = w.items.iter().find(|p| p.name == "blacksmith") {
            let body = w.clips[&s.id][0]
                .iter()
                .find(|p| p.name == "body")
                .unwrap()
                .id;
            println!("blacksmith body {body} has {} frames", w.frames(body));
            assert!(w.frames(body) > 1);
            let frames = (0..w.frames(body))
                .filter_map(|f| {
                    w.render(body, None, f, &BTreeSet::new())
                        .ok()
                        .map(|p| p.rgba)
                })
                .collect::<BTreeSet<_>>();
            assert!(frames.len() > 1);
            println!("{} distinct blacksmith body previews", frames.len());
            assert!(w.preview_bounds(s.id, body).is_some());
            let inside = (0..w.frames(body))
                .filter_map(|f| {
                    w.preview(s.id, body, None, f, &BTreeSet::new())
                        .ok()
                        .map(|p| p.rgba)
                })
                .collect::<BTreeSet<_>>();
            assert!(inside.len() > 1);
            println!(
                "{} distinct body frames inside the blacksmith sprite",
                inside.len()
            );
        }
    }
}

#[test]
#[ignore = "Set CT_LEVEL_PAK to the Crusades soulflylevel30 recording revision 82b76c9b"]
fn world_placement_round_trip_and_preview() {
    let input = std::fs::read(std::env::var_os("CT_LEVEL_PAK").unwrap()).unwrap();
    let bytes = crate::artwork::pak::decode(&input).unwrap();
    let movie = Movie::parse(&bytes).unwrap();
    let world = movie.world(movie.view().unwrap()).unwrap();
    let w: World = serde_json::from_slice(&serde_json::to_vec(&world).unwrap()).unwrap();
    w.validate().unwrap();
    assert_eq!(w.items.len(), 129);
    let comet = w.items.iter().find(|p| p.name == "comet1").unwrap();
    assert_eq!(w.frames(comet.id), 48);
    let mut first = None;
    let mut different = false;
    for i in 0..48 {
        if let Ok(tile) = w.render(comet.id, None, i, &BTreeSet::new()) {
            if let Some(ref initial) = first {
                if initial != &tile.rgba {
                    different = true;
                    break;
                }
            } else {
                first = Some(tile.rgba);
            }
        }
    }
    assert!(
        different,
        "Preview should show at least two distinct rendered frames"
    );
}

// A tagged byte string avoids decoding a large JSON number for each vector
// byte. Read previous integer arrays as well. Each shape has its own bound.
pub(in crate::artwork) mod vector_bytes {
    use serde::{
        Deserializer, Serializer,
        de::{Error, SeqAccess, Visitor},
    };
    const LIMIT: usize = 16 * 1024 * 1024;
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    pub fn serialize<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
        let packed = if bytes.len() >= 512 {
            Some(zstd::bulk::compress(bytes, 2).map_err(serde::ser::Error::custom)?)
        } else {
            None
        };
        let (tag, data) = packed
            .as_deref()
            .filter(|p| p.len() < bytes.len())
            .map_or((b'r', bytes), |p| (b'z', p));
        let mut buf = Vec::with_capacity(1 + data.len() * 2);
        buf.push(tag);
        for &v in data {
            buf.push(DIGITS[(v >> 4) as usize]);
            buf.push(DIGITS[(v & 15) as usize])
        }
        s.serialize_str(std::str::from_utf8(&buf).map_err(serde::ser::Error::custom)?)
    }
    struct Bytes;
    impl<'de> Visitor<'de> for Bytes {
        type Value = Vec<u8>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("shape bytes")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
            let mut v = Vec::new();
            while let Some(n) = a.next_element::<u8>()? {
                if v.len() >= LIMIT {
                    return Err(Error::custom("Shape too large"));
                }
                v.push(n)
            }
            Ok(v)
        }
        fn visit_str<E: Error>(self, s: &str) -> Result<Self::Value, E> {
            let Some((&tag, data)) = s.as_bytes().split_first() else {
                return Err(E::custom("Missing shape encoding"));
            };
            if !data.len().is_multiple_of(2) || data.len() > LIMIT * 2 {
                return Err(E::custom("Bad shape length"));
            }
            let mut bytes = Vec::with_capacity(data.len() / 2);
            let nibble = |b: u8| match b {
                b'0'..=b'9' => Ok(b - b'0'),
                b'a'..=b'f' => Ok(b - b'a' + 10),
                _ => Err(E::custom("Invalid shape digit")),
            };
            for &[a, b] in data.as_chunks::<2>().0 {
                bytes.push((nibble(a)? << 4) | nibble(b)?)
            }
            match tag {
                b'r' => Ok(bytes),
                b'z' => zstd::bulk::decompress(&bytes, LIMIT).map_err(E::custom),
                _ => Err(E::custom("Unknown vector format")),
            }
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(
        d: D,
    ) -> Result<std::sync::Arc<Vec<u8>>, D::Error> {
        d.deserialize_any(Bytes).map(Into::into)
    }
}
