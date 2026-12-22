use super::{
    bits::Tint,
    movie::{Movie, Part, View},
    shapes::{self, Path},
};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;
use vello_cpu::{
    Pixmap, RenderContext, Resources,
    kurbo::{Affine, BezPath, Rect, Stroke},
    peniko::{Color, Fill},
};

pub(super) struct Raster {
    pub pixels: Pixmap,
    pub rect: [f64; 4],
    pub(super) warnings: Vec<String>,
}
pub(super) struct Image {
    pub png: Vec<u8>,
    pub rect: [f64; 4],
    pub size: [u32; 2],
    pub warnings: Vec<String>,
}
#[derive(Clone, Copy)]
struct Instance {
    id: u16,
    tx: Affine,
    tint: Tint,
    button: Option<u16>,
}
enum Command {
    Shape(Instance),
    Mask(Vec<Instance>),
    End,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Ord, PartialOrd)]
pub(super) struct Outfit {
    pub helmet: u16,
    pub emblem: u16,
    pub shield: u16,
    pub weapon: u16,
    pub flag: u16,
    pub wings: u16,
    pub beefy: bool,
}
impl Outfit {
    fn frame(self, part: Part) -> u16 {
        match part {
            Part::Helmet => self.helmet,
            Part::Emblem => self.emblem,
            Part::Weapon => self.weapon,
            Part::Shield => self.shield,
            Part::Flag => self.flag,
            Part::Wings => self.wings,
        }
    }
}
#[derive(Default)]
pub(super) struct Playback {
    /// Only for the temporary movie assembled by World::coloured_leaf.
    pub crop_masked_leaf: bool,
    pub popup: u16,
    pub actor_detail: bool,
    pub face: u16,
    pub child: Option<(u16, usize)>,
    pub laser: u16,
    pub spin: Option<(u16, usize)>,
    pub mirror: bool,
    pub button_flip: bool,
    pub range: Option<(u16, u16)>,
    pub direct_frame: Option<usize>,
    pub prompt: Option<(u16, u16, u16)>,
}
pub(super) type ShapeCache = std::sync::OnceLock<(std::sync::Arc<Vec<Path>>, usize)>;
struct Plan<'a> {
    popup: u16,
    face: u16,
    movie: &'a Movie<'a>,
    outfit: Option<Outfit>,
    variant: Option<(u16, usize)>,
    range: Option<(u16, u16)>,
    direct_frame: Option<usize>,
    prompt: Option<(u16, u16, u16)>,
    laser_frame: u16,
    spin: Option<(u16, usize)>,
    button_flip: bool,
    has_helmet: bool,
    has_weapon: bool,
    actor: bool,
    animate: bool,
    shapes: BTreeMap<u16, std::sync::Arc<Vec<Path>>>,
    draws: Vec<Command>,
    bounds: Option<Rect>,
    visits: usize,
    records: usize,
    segments: usize,
    warnings: Vec<String>,
}
impl Plan<'_> {
    fn walk(&mut self, instance: Instance, frame: usize, depth: usize, clock: usize) -> Result<()> {
        self.visits += 1;
        ensure!(
            self.visits <= 100_000 && depth <= 32,
            "Static hierarchy exceeds limits"
        );
        let Instance {
            id,
            tx,
            tint,
            button,
        } = instance;
        ensure!(
            tx.as_coeffs()
                .iter()
                .all(|n| n.is_finite() && n.abs() < 1e10),
            "Unsupported scene transform"
        );
        if let Some(shape) = self.movie.shapes.get(&id) {
            let paths = if let Some(paths) = self.shapes.get(&id) {
                paths
            } else {
                let before = self.records;
                let cache = self.movie.paths.get(&id);
                let paths = if let Some((p, cost)) = cache.and_then(|c| c.get()) {
                    self.records = self
                        .records
                        .checked_sub(*cost)
                        .context("Shape record limit exceeded")?;
                    p.clone()
                } else {
                    match shapes::paths(shape, &mut self.records) {
                        Ok(p) => {
                            let path = std::sync::Arc::new(p);
                            if let Some(cache) = cache {
                                let _ = cache.set((path.clone(), before - self.records));
                            }
                            path
                        }
                        Err(e) => {
                            ensure!(self.records > 0, "Shape record limit exceeded");
                            if self.warnings.len() < 8 {
                                self.warnings.push(format!("Skipped shape {id}: {e}"));
                            }
                            std::sync::Arc::new(vec![])
                        }
                    }
                };
                self.shapes.entry(id).or_insert(paths)
            };
            if paths.is_empty() {
                return Ok(());
            }
            self.segments += paths.iter().map(|p| p.path.elements().len()).sum::<usize>();
            ensure!(self.segments < 2_500_000, "Excessive scene complexity");
            let box_world = tx.transform_rect_bbox(shape.bounds);
            if box_world.area().abs() > 0. {
                self.bounds = Some(self.bounds.map_or(box_world, |r| r.union(box_world)));
            }
            self.draws.push(Command::Shape(instance));
        } else if let Some(list) = self.movie.frame(id, frame) {
            let mut masks = Vec::new();
            for (&slot, child) in list {
                if depth == 0 && self.range.is_some_and(|(a, b)| slot < a || slot > b) {
                    continue;
                }
                while masks.last().is_some_and(|end| slot > *end) {
                    masks.pop();
                    self.draws.push(Command::End);
                }
                // Empty zones, editor guides and collision overlays never form
                // part of a static character. Keep all level art unaffected.
                if self.actor
                    && matches!(
                        child.name,
                        "zone"
                            | "wall"
                            | "hitzone"
                            | "punch_pt"
                            | "shadow"
                            | "shadow_pt"
                            | "waterbox"
                            | "wateroverlay"
                            | "overlay"
                            | "levelup"
                    )
                {
                    continue;
                }
                if self.popup != 0 {
                    // f_ShowVal selects the digits in body.body.body.
                    // Siblings include a script-driven critical banner. Its
                    // name, frame count and playhead are independent of the
                    // recorded body. Only an actual visual tree can show it.
                    match depth {
                        0 | 1 if child.name != "body" => continue,
                        2 if !matches!(child.name, "one" | "ten" | "hundred") => continue,
                        3 if child.name == "outline" => {}
                        3.. if !self.movie.shapes.contains_key(&child.id) => continue,
                        _ => {}
                    }
                }
                // The logged body frame is authoritative. Secondary timelines
                // (e.g. a walking leg cycle) start at their placement in it.
                // Never advance a script-selected outfit part as a free cycle.
                let mut age = 0;
                if self.animate
                    && self.movie.count(child.id) > 0
                    && self.movie.part(child.id).is_none()
                {
                    age = clock;
                    if frame > 0 {
                        age = 0;
                        while age < frame.min(512)
                            && self
                                .movie
                                .frame(id, frame - 1 - age)
                                .and_then(|prev| prev.get(&slot))
                                .is_some_and(|p| p.id == child.id)
                        {
                            age += 1;
                        }
                    }
                }
                let mut selected = match self.variant {
                    Some((n, index)) if child.id == n && (!self.animate || depth == 0) => {
                        age = index;
                        index
                    }
                    // A stopped child holds its authored artwork. An explicit
                    // recorded selector above always wins, even beyond Stop.
                    _ if self.animate && self.movie.first_stop(child.id).is_some() => {
                        age = age.min(self.movie.first_stop(child.id).unwrap());
                        age
                    }
                    _ => age % self.movie.count(child.id).max(1),
                };
                if depth == 0
                    && let Some(step) = self.direct_frame
                {
                    selected = step;
                    age = step;
                }
                if let Some((wrapper, stick, step)) = self.prompt {
                    if depth == 1 && child.id == wrapper {
                        selected = usize::from(step == 0);
                        age = 0;
                    }
                    if depth == 2 && child.id == stick && step > 0 {
                        selected = usize::from(step - 1);
                        age = selected;
                    }
                }
                // The tornado wrapper can stop while its wind keeps playing.
                if (depth == 1 || (depth == 0 && self.movie.label(frame) == "swordlock"))
                    && let Some((symbol, step)) = self.spin
                    && child.id == symbol
                {
                    selected = step;
                    age = step;
                }
                // The shield flash is stopped on an empty first frame. Its
                // parent changes to walk/retreat without triggering a flash.
                if self.animate
                    && depth == 0
                    && child.name == "laser"
                    && self.movie.initial_stop(child.id)
                {
                    selected = usize::from(self.laser_frame.saturating_sub(1));
                    age = selected;
                }
                if let Some(outfit) = self.outfit
                    && let Some(part) = self.movie.part(child.id)
                {
                    if part == Part::Weapon && outfit.beefy {
                        continue;
                    }
                    age = 0;
                    let number = outfit.frame(part);
                    if matches!(part, Part::Flag | Part::Wings)
                        && (number <= 1 || usize::from(number) > self.movie.count(child.id))
                    {
                        continue;
                    }
                    if number == 0 && part != Part::Helmet {
                        continue;
                    }
                    selected = usize::from(number.checked_sub(1).context("Missing helmet")?);
                    ensure!(
                        self.movie.frame(child.id, selected).is_some(),
                        "Unavailable {part:?} frame {number}"
                    );
                    self.has_helmet |= part == Part::Helmet;
                    self.has_weapon |= part == Part::Weapon;
                }
                if self.animate && child.name == "face" && self.movie.hit_kind(id) != 0 {
                    let n = self.movie.count(child.id);
                    if n > 0 {
                        selected = if (1..=n).contains(&usize::from(self.face)) {
                            usize::from(self.face - 1)
                        } else {
                            1.min(n - 1)
                        };
                        age = 0;
                    }
                }
                if self.animate && self.movie.button_art(child.id) {
                    let glyph = usize::from(button.unwrap_or(5));
                    if glyph <= self.movie.count(child.id) {
                        selected = glyph - 1;
                        age = 0;
                    }
                }
                // f_ShowVal chooses a fixed digit and matching outline. Only
                // the surrounding authored animation follows its body clock.
                let mut local = child.matrix;
                let mut shade = child.tint;
                if let Some(code) = self.popup.checked_sub(1) {
                    let value = code % 1000;
                    if depth == 2 && matches!(child.name, "one" | "ten" | "hundred") {
                        let place = match child.name {
                            "one" => 1,
                            "ten" => 10,
                            _ => 100,
                        };
                        if value < place && place != 1 {
                            continue;
                        }
                        selected = usize::from((value / place % 10 + 9) % 10);
                        age = 0;
                        if value < 100 {
                            let mut matrix = local.as_coeffs();
                            matrix[4] = if value < 10 {
                                0.
                            } else if place == 1 {
                                160.
                            } else {
                                -160.
                            };
                            local = Affine::new(matrix);
                        }
                    } else if depth == 3 && child.name == "outline" {
                        selected = frame;
                        shade = Tint::colour(match code / 2000 {
                            1 => [-150., -50., -138.],
                            2 => [0., -15., -255.],
                            crate::animation::CUSTOM_POPUP => [0.; 3],
                            _ => [0., -255., -255.],
                        });
                    }
                }
                let flip = self.button_flip && child.button.is_some_and(|(_, mirror)| mirror);
                let start = self.draws.len();
                self.walk(
                    Instance {
                        id: child.id,
                        button: child.button.map(|(n, _)| n).or(if child.name == "body" {
                            button
                        } else {
                            None
                        }),
                        tx: if flip {
                            tx * local * Affine::scale_non_uniform(-1., 1.)
                        } else {
                            tx * local
                        },
                        tint: tint.compose(shade),
                    },
                    selected,
                    depth + 1,
                    age,
                )?;
                if child.mask_to > slot {
                    let clips = self
                        .draws
                        .drain(start..)
                        .filter_map(|c| {
                            if let Command::Shape(s) = c {
                                Some(s)
                            } else {
                                None
                            }
                        })
                        .collect::<Vec<_>>();
                    if !clips.is_empty() {
                        ensure!(masks.len() < 8, "Too many masks");
                        self.draws.push(Command::Mask(clips));
                        masks.push(child.mask_to);
                    }
                }
            }
            for _ in masks {
                self.draws.push(Command::End);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
pub(super) fn render(movie: &Movie<'_>, view: View, pixels: usize) -> Result<Image> {
    draw(movie, view, pixels, 3072, None, None)
}

pub(super) fn sprite(movie: &Movie<'_>, id: u16, frame: usize, side: u32) -> Result<Image> {
    ensure!((32..=384).contains(&side), "Invalid sprite size");
    draw(
        movie,
        View {
            id,
            frame,
            map: false,
        },
        (side * side) as usize,
        side,
        None,
        None,
    )
}
// The orb type selector lives inside the floating body. Its faint ground
// shadow is a separate, static sibling at the actor origin in animals.pak.
// Only copy it on root frames where that same background instance exists.
pub(super) fn orb_shadow(
    movie: &Movie<'_>,
    follow: usize,
    index: u16,
    total: u16,
) -> Result<Image> {
    ensure!(
        index > 0 && index <= total && movie.count(0) == usize::from(total),
        "No matching orb pose"
    );
    let base = movie.frame(0, follow).context("No follow pose")?;
    let (&slot, mark) = base.first_key_value().context("No background")?;
    ensure!(
        mark.name.is_empty() && !mark.scripted && movie.count(mark.id) == 1,
        "No static marker"
    );
    let inner = movie.frame(mark.id, 0).context("No marker clip")?;
    ensure!(
        inner.len() == 1 && inner.values().all(|p| movie.shapes.contains_key(&p.id)),
        "Not a ground shape"
    );
    let frame = usize::from(index - 1);
    let p = movie
        .frame(0, frame)
        .and_then(|f| f.get(&slot))
        .context("No ground placement")?;
    ensure!(
        p.id == mark.id && p.name.is_empty() && !p.scripted,
        "Ground placement changed"
    );
    raster(
        movie,
        View {
            id: 0,
            frame,
            map: false,
        },
        128 * 128,
        128,
        None,
        Playback {
            range: Some((slot, slot)),
            ..Default::default()
        },
        false,
    )?
    .encode()
}
pub(super) fn world_sprite(
    movie: &Movie<'_>,
    id: u16,
    frame: usize,
    variant: Option<(u16, usize)>,
) -> Result<Image> {
    if let Some((child, index)) = variant {
        ensure!(movie.frame(child, index).is_some(), "Unavailable variant");
    }
    draw(
        movie,
        View {
            id,
            frame,
            map: false,
        },
        112 * 112,
        112,
        None,
        variant,
    )
}
pub(super) fn dressed(movie: &Movie<'_>, outfit: Outfit, side: u32) -> Result<Image> {
    ensure!((32..=384).contains(&side), "Invalid sprite size");
    let pose = if outfit.beefy { "beefy_stand" } else { "stand" };
    let frame = movie.pose(pose).context("No named standing pose")?;
    let mut bodies = movie
        .frame(0, frame)
        .unwrap()
        .values()
        .filter(|p| p.name == "body");
    let id = bodies.next().context("No body in standing pose")?.id;
    ensure!(bodies.next().is_none(), "Ambiguous standing body");
    draw(
        movie,
        View {
            id,
            frame: 0,
            map: false,
        },
        (side * side) as usize,
        side,
        Some(outfit),
        None,
    )
}
fn draw(
    movie: &Movie<'_>,
    view: View,
    pixels: usize,
    longest: u32,
    outfit: Option<Outfit>,
    variant: Option<(u16, usize)>,
) -> Result<Image> {
    let rendered = raster(
        movie,
        view,
        pixels,
        longest,
        outfit,
        Playback {
            child: variant,
            ..Default::default()
        },
        false,
    )?;
    rendered.encode()
}
impl Raster {
    pub fn encode(self) -> Result<Image> {
        let size = [self.pixels.width().into(), self.pixels.height().into()];
        Ok(Image {
            png: self.pixels.into_png()?,
            rect: self.rect,
            size,
            warnings: self.warnings,
        })
    }
}
pub(super) fn animated(
    movie: &Movie<'_>,
    id: u16,
    frame: usize,
    side: u32,
    outfit: Option<Outfit>,
    playback: Playback,
) -> Result<Raster> {
    ensure!((32..=384).contains(&side), "Invalid animation size");
    raster(
        movie,
        View {
            id,
            frame,
            map: false,
        },
        (side * side) as usize,
        side,
        outfit,
        playback,
        true,
    )
}
pub(super) fn level_bounds(movie: &Movie<'_>, view: View) -> Result<[f64; 4]> {
    let plan = make_plan(movie, view, None, Playback::default(), false, false)?;
    let b = plan.bounds.context("No visible shapes")?;
    Ok([b.x0, b.y0, b.x1, b.y1].map(|x| x / 20.))
}

// The only supported bitmap fallback is the observed three-place
// f_ShowVal layout. Unknown layouts are left for the live display tree
// or the measured-value text readout. An empty body is a valid blank.
fn digit_layout(movie: &Movie<'_>, view: View) -> Option<()> {
    if movie.frame(view.id, view.frame)?.is_empty() {
        return Some(());
    }
    let wrapper = movie.placed(view.id, view.frame, "body")?;
    let digits = movie.placed(wrapper, 0, "body")?;
    if movie.count(wrapper) != 1 || movie.count(digits) != 1 || movie.frame(digits, 0)?.len() != 3 {
        return None;
    }
    for name in ["one", "ten", "hundred"] {
        let strip = movie.placed(digits, 0, name)?;
        if movie.count(strip) != 11 || !movie.frame(strip, 10)?.is_empty() {
            return None;
        }
        let outline = movie.placed(strip, 0, "outline")?;
        if movie.count(outline) != 10 {
            return None;
        }
    }
    Some(())
}
fn make_plan<'a>(
    movie: &'a Movie<'a>,
    view: View,
    outfit: Option<Outfit>,
    playback: Playback,
    actor: bool,
    animate: bool,
) -> Result<Plan<'a>> {
    if playback.popup != 0 {
        digit_layout(movie, view).context("No compatible measured digit layout")?;
    }
    let mut plan = Plan {
        popup: playback.popup,
        face: playback.face,
        movie,
        outfit,
        variant: playback.child,
        range: playback.range,
        direct_frame: playback.direct_frame,
        prompt: playback.prompt,
        button_flip: playback.button_flip,
        laser_frame: playback.laser,
        spin: playback.spin,
        actor,
        animate,
        has_helmet: false,
        has_weapon: false,
        shapes: BTreeMap::new(),
        draws: Vec::new(),
        bounds: None,
        visits: 0,
        records: 1_000_000,
        segments: 0,
        warnings: vec![],
    };
    plan.walk(
        Instance {
            id: view.id,
            button: None,
            tx: if playback.mirror {
                Affine::scale_non_uniform(-1., 1.)
            } else {
                Affine::IDENTITY
            },
            tint: Tint::IDENTITY,
        },
        view.frame,
        0,
        if animate { view.frame } else { 0 },
    )?;
    Ok(plan)
}
// A transformation or a large attack can cover several standing poses.
// Give it more pixels without changing its world-space extent. Keep the
// existing size floor for small frames and the atlas gutter for big ones.
fn outfit_side(minimum: u32, extent_twips: f64) -> u32 {
    let desired = ((extent_twips / 20. * 1.75).ceil() as u32).saturating_add(2);
    desired.clamp(minimum.max(160), super::motion::SIDE as u32 - 2)
}

// Retain the full raster's pixel grid. A moving stencil can extend far
// beyond the image that it clips. Nested masks intersect and each mask
// contains a union of parts. Never apply this to an arbitrary display list.
fn masked_window(plan: &Plan<'_>, canvas: Affine, w: u16, h: u16) -> Option<[u16; 4]> {
    let bounds = |part: &Instance| {
        let source = plan.movie.shapes.get(&part.id)?.bounds;
        let r = (canvas * part.tx).transform_rect_bbox(source);
        (r.is_finite() && r.width() > 0. && r.height() > 0.).then_some(r)
    };
    let count = plan.draws.len() / 2;
    if count == 0 || plan.draws.len() != count * 2 + 1 || !plan.warnings.is_empty() {
        return None;
    }
    let Command::Shape(leaf) = &plan.draws[count] else {
        return None;
    };
    let mut r = bounds(leaf)?;
    for i in 0..count {
        let Command::Mask(parts) = &plan.draws[i] else {
            return None;
        };
        if !matches!(plan.draws[count + 1 + i], Command::End) {
            return None;
        }
        let (first, rest) = parts.split_first()?;
        let mut mask = bounds(first)?;
        for part in rest {
            mask = mask.union(bounds(part)?);
        }
        r = r.intersect(mask);
    }
    if r.width() <= 0. || r.height() <= 0. {
        return None;
    }
    // Reserve the filter fringe and align to the renderer's 4x4 pixel
    // tiles. An integer offset moves only the texture origin. Fractional
    // movement of either the leaf or the stencil remains unchanged.
    let lo = |x: f64| ((x - 3.).floor() as u16) & !3;
    let hi = |x: f64| (((x + 3.).ceil() as u16).saturating_add(3)) & !3;
    let (x, y) = (lo(r.x0), lo(r.y0));
    let (right, bottom) = (hi(r.x1).min(w), hi(r.y1).min(h));
    (x < right && y < bottom).then_some([x, y, right, bottom])
}

pub(super) fn raster(
    movie: &Movie<'_>,
    view: View,
    pixels: usize,
    longest: u32,
    outfit: Option<Outfit>,
    playback: Playback,
    animate: bool,
) -> Result<Raster> {
    let actor = longest <= 384;
    let scale_cap: f64 = if actor { 4. } else { 1. / 20. };
    let detail = playback.actor_detail || outfit.is_some();
    let crop = playback.crop_masked_leaf && !animate && !detail && !actor;
    let plan = make_plan(movie, view, outfit, playback, actor, animate)?;
    // Attack, recovery and death frames can deliberately hide equipment.
    if !animate && let Some(o) = outfit {
        ensure!(plan.has_helmet, "No verified helmet selector");
        ensure!(
            o.beefy || o.weapon == 0 || plan.has_weapon,
            "No verified weapon selector"
        );
    }
    // Some death timelines intentionally remove the body between flashes.
    // Preserve the empty frame instead of falling back to the standing pose.
    // A decode failure is never a verified blank.
    if animate
        && plan.bounds.is_none()
        && plan.warnings.is_empty()
        && movie.frame(view.id, view.frame).is_some()
    {
        return Ok(Raster {
            pixels: Pixmap::new(2, 2),
            rect: [-0.5, -1., 0.5, 0.],
            warnings: vec![],
        });
    }
    let b = plan
        .bounds
        .context("No visible vector artwork in this frame")?;
    ensure!(
        b.is_finite()
            && b.width() > 0.
            && b.height() > 0.
            && b.width().max(b.height()) <= 100_000_000.,
        "Invalid scene extent"
    );
    let (longest, pixels) = if animate && detail {
        let side = outfit_side(longest, b.width().max(b.height()));
        (side, (side * side) as usize)
    } else {
        (longest, pixels)
    };
    // Leave one pixel around the vector edges. Units are local to game.game
    // (map for world maps), so no stage offset or camera translation is baked in.
    let scale = scale_cap
        .min(f64::from(longest - 2) / b.width().max(b.height()))
        .min(((pixels as f64 * 0.96) / b.area()).sqrt());
    // Avoid a phantom pixel when e.g. 94.0 becomes 94.00000000000001.
    let w = ((b.width() * scale).ceil() as u16 + 2).min(longest as u16);
    let h = ((b.height() * scale).ceil() as u16 + 2).min(longest as u16);
    ensure!(
        w as usize * h as usize <= pixels,
        "Level exceeds remaining texture budget"
    );
    let origin = (b.x0 - 1. / scale, b.y0 - 1. / scale);
    let to_canvas = Affine::scale(scale) * Affine::translate((-origin.0, -origin.1));
    let (origin, to_canvas, w, h) =
        if crop && let Some([x, y, right, bottom]) = masked_window(&plan, to_canvas, w, h) {
            let (dx, dy) = (f64::from(x), f64::from(y));
            (
                (origin.0 + dx / scale, origin.1 + dy / scale),
                Affine::translate((-dx, -dy)) * to_canvas,
                right - x,
                bottom - y,
            )
        } else {
            (origin, to_canvas, w, h)
        };
    let mut renderer = RenderContext::new(w, h);
    renderer.set_fill_rule(Fill::EvenOdd);
    let mut painted = false;
    for cmd in plan.draws {
        match cmd {
            Command::Shape(s) => {
                renderer.set_transform(to_canvas * s.tx);
                for path in plan.shapes[&s.id].iter() {
                    if let Some(g) = &path.gradient {
                        use vello_cpu::peniko::{Extend, Gradient, color::ColorSpaceTag};
                        let mut gradient = if g.radial {
                            Gradient::new_radial((0., 0.), 16384.)
                        } else {
                            Gradient::new_linear((-16384., 0.), (16384., 0.))
                        }
                        .with_extend(match g.spread {
                            1 => Extend::Reflect,
                            2 => Extend::Repeat,
                            _ => Extend::Pad,
                        });
                        if g.linear_rgb {
                            gradient = gradient.with_interpolation_cs(ColorSpaceTag::LinearSrgb);
                        }
                        let mut visible = false;
                        for &(offset, color) in &g.stops {
                            let [r, g, b, a] = s.tint.apply(color);
                            visible |= a != 0;
                            gradient.stops.push(
                                (f32::from(offset) / 255., Color::from_rgba8(r, g, b, a)).into(),
                            );
                        }
                        if !visible {
                            continue;
                        }
                        renderer.set_paint_transform(g.matrix);
                        renderer.set_paint(gradient);
                    } else {
                        let [r, g, b, a] = s.tint.apply(path.color);
                        if a == 0 {
                            continue;
                        }
                        renderer.set_paint_transform(Affine::IDENTITY);
                        renderer.set_paint(Color::from_rgba8(r, g, b, a));
                    }
                    painted = true;
                    if let Some(width) = path.width {
                        renderer.set_stroke(Stroke::new(width));
                        renderer.stroke_path(&path.path);
                    } else {
                        renderer.fill_path(&path.path);
                    }
                }
            }
            Command::Mask(items) => {
                renderer.set_transform(Affine::IDENTITY);
                let mut mask = BezPath::new();
                for s in items {
                    for p in plan.shapes[&s.id].iter() {
                        mask.extend((to_canvas * s.tx * &p.path).elements().iter().copied());
                    }
                }
                renderer.push_clip_layer(&mask);
            }
            Command::End => renderer.pop_layer(),
        }
    }
    // A fading clip can still have vector bounds on an all-transparent frame.
    if animate && !painted && plan.warnings.is_empty() && movie.frame(view.id, view.frame).is_some()
    {
        return Ok(Raster {
            pixels: Pixmap::new(2, 2),
            rect: [-0.5, -1., 0.5, 0.],
            warnings: vec![],
        });
    }
    renderer.flush();
    let mut target = Pixmap::new(w, h);
    renderer.render(&mut target, &mut Resources::new());
    if !target.data().iter().any(|p| p.a > 0) {
        // A valid stencil can hide the whole leaf even when its bounding
        // rectangle overlaps. A failed decode still needs a fallback.
        if crop && painted && plan.warnings.is_empty() {
            return Ok(Raster {
                pixels: Pixmap::new(2, 2),
                rect: [-0.5, -1., 0.5, 0.],
                warnings: vec![],
            });
        }
        anyhow::bail!("Rendered frame is empty");
    }
    let rect = [
        origin.0,
        origin.1,
        origin.0 + f64::from(w) / scale,
        origin.1 + f64::from(h) / scale,
    ]
    .map(|x| x / 20.);
    Ok(Raster {
        pixels: target,
        rect,
        warnings: plan.warnings,
    })
}

#[test]
#[ignore = "Set CT_PACK_DIR to the official resource_packs directory"]
fn medusa_face_respects_style_layers_in_static_and_animated_views() -> Result<()> {
    let packs = std::path::PathBuf::from(std::env::var_os("CT_PACK_DIR").context("Missing CT_PACK_DIR")?);
    crate::mod_pack::use_helper_installation(packs.parent().context("Invalid pack folder")?.into())?;
    let (_, bytes) = crate::playback_pages::Pages::installed().find(
        "9c121f217e7c4d16470e0933dd67d01e50ea4056f517b6daa024e586913497d4", 32 * 1024 * 1024,
    )?;
    let swf = super::pak::decode(&bytes)?;
    let movie = Movie::for_actors(&swf)?;
    // The face under the eyelids contains a green stroke. It lies completely
    // inside a later opaque grey fill, so none of its four sides should show.
    let face = movie.shapes.get(&36).context("Missing face")?;
    let paths = shapes::paths(face, &mut 100_000)?;
    let line = paths.iter().position(|p| p.width == Some(20.) && p.color == [56, 171, 56, 255])
        .context("Missing test outline")?;
    assert!(paths[line + 1..].iter().any(|p| p.width.is_none() && p.color == [91, 83, 83, 255]));
    for animate in [false, true] {
        let image = raster(&movie, View { id: 36, frame: 0, map: false }, 256 * 256, 256,
            None, Playback::default(), animate)?;
        assert!(image.warnings.is_empty());
        let w = image.pixels.width() as usize;
        let h = image.pixels.height() as usize;
        for y in h / 4..3 * h / 4 {
            for x in w / 4..3 * w / 4 {
                let p = &image.pixels.data()[y * w + x];
                assert!(p.a > 0 && p.g <= p.r, "Exposed outline at {x},{y}");
            }
        }
    }
    Ok(())
}

#[test]
#[ignore = "Set CT_POPUP_PAK to the local Vanilla or Troll Mod fx.pak"]
fn popup_plan_only_uses_measured_digits_and_outlines() {
    let path = std::env::var_os("CT_POPUP_PAK").unwrap();
    let swf = super::pak::decode(&std::fs::read(path).unwrap()).unwrap();
    let movie = Movie::for_actors(&swf).unwrap();
    let root = movie.pose("damage_val").unwrap();
    let id = movie.placed(movie.root, root, "body").unwrap();
    for (step, value, expected) in [(9, 112, 6), (6, 10, 4), (2, 0, 2), (21, 112, 0)] {
        for palette in [0, 1, 2, crate::animation::CUSTOM_POPUP] {
            for critical in [true, false] {
                let popup = crate::animation::popup_code(value, critical, palette).unwrap();
                let plan = make_plan(
                    &movie,
                    View {
                        id,
                        frame: step - 1,
                        map: false,
                    },
                    None,
                    Playback {
                        popup,
                        ..Default::default()
                    },
                    true,
                    true,
                )
                .unwrap();
                assert_eq!(
                    plan.draws.len(),
                    expected,
                    "body frame {step}, value {value}"
                );
                assert!(plan.warnings.is_empty());
            }
        }
    }
}

#[test]
fn outfit_resolution_tracks_the_pose_extent() {
    assert_eq!(outfit_side(144, 80. * 20.), 160);
    assert_eq!(outfit_side(144, 200. * 20.), 352);
    assert_eq!(outfit_side(144, 560. * 20.), 510);
    assert_eq!(
        outfit_side(128, 560. * 20.) as usize + 2,
        super::motion::SIDE
    );
}
