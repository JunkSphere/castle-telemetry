//! Decode SWF 1–4 shape records into reusable, untransformed vector paths.
//! Opposite sides of an edge can use different fills. Assemble contours by
//! integer endpoints before applying the instance's matrix.
use super::{bits::Reader, movie::Shape};
use anyhow::{Context, Result, bail, ensure};
use std::collections::BTreeMap;
use vello_cpu::kurbo::{BezPath, Point};

pub(super) struct Ramp {
    pub matrix: vello_cpu::kurbo::Affine,
    pub radial: bool,
    pub spread: u8,
    pub linear_rgb: bool,
    pub stops: Vec<(u8, [u8; 4])>,
}
pub(super) struct Path {
    pub gradient: Option<Ramp>,
    pub path: BezPath,
    pub color: [u8; 4],
    pub width: Option<f64>,
}
type Coord = (i32, i32);
#[derive(Clone, Copy)]
struct Edge {
    a: Coord,
    control: Option<Coord>,
    b: Coord,
}
#[derive(Default)]
struct Style {
    gradient: Option<Ramp>,
    color: [u8; 4],
    width: Option<f64>,
    edges: Vec<Edge>,
}

fn point(p: Coord) -> Point {
    Point::new(f64::from(p.0), f64::from(p.1))
}
impl Style {
    fn path(self) -> Path {
        let mut path = BezPath::new();
        let mut next = BTreeMap::<Coord, Vec<usize>>::new();
        for (i, e) in self.edges.iter().enumerate().rev() {
            next.entry(e.a).or_default().push(i);
        }
        let mut used = vec![false; self.edges.len()];
        for start in 0..self.edges.len() {
            if used[start] {
                continue;
            }
            let mut i = start;
            let first = self.edges[i].a;
            path.move_to(point(first));
            loop {
                used[i] = true;
                let edge = self.edges[i];
                if let Some(c) = edge.control {
                    path.quad_to(point(c), point(edge.b));
                } else {
                    path.line_to(point(edge.b));
                }
                if edge.b == first {
                    path.close_path();
                    break;
                }
                let Some(list) = next.get_mut(&edge.b) else {
                    break;
                };
                while list.last().is_some_and(|&n| used[n]) {
                    list.pop();
                }
                let Some(n) = list.pop() else { break };
                i = n;
            }
        }
        Path {
            path,
            gradient: self.gradient,
            color: self.color,
            width: self.width,
        }
    }
}

fn count(r: &mut Reader<'_>, tag: u16) -> Result<usize> {
    let n = r.byte()?;
    Ok(if n == 255 && tag != 2 {
        r.word()? as usize
    } else {
        n as usize
    })
}
fn color(r: &mut Reader<'_>, tag: u16) -> Result<[u8; 4]> {
    Ok([
        r.byte()?,
        r.byte()?,
        r.byte()?,
        if tag >= 32 { r.byte()? } else { 255 },
    ])
}
fn fill(r: &mut Reader<'_>, tag: u16) -> Result<Style> {
    let kind = r.byte()?;
    if kind == 0 {
        return Ok(Style {
            color: color(r, tag)?,
            ..Default::default()
        });
    }
    ensure!(
        matches!(kind, 0x10 | 0x12),
        "Unsupported focal or bitmap fill"
    );
    let matrix = r.matrix()?;
    ensure!(
        matrix.is_finite() && matrix.determinant() != 0.,
        "Invalid gradient matrix"
    );
    let flags = r.byte()?;
    let n = flags & 15;
    let spread = flags >> 6;
    let mode = flags >> 4 & 3;
    ensure!(
        n > 0 && spread <= 2 && mode <= 1,
        "Invalid gradient settings"
    );
    let mut stops = Vec::new();
    for _ in 0..n {
        stops.push((r.byte()?, color(r, tag)?));
    }
    ensure!(
        stops.windows(2).all(|s| s[0].0 <= s[1].0),
        "Disordered gradient stops"
    );
    Ok(Style {
        gradient: Some(Ramp {
            matrix,
            radial: kind == 0x12,
            spread,
            linear_rgb: mode == 1,
            stops,
        }),
        ..Default::default()
    })
}
fn styles(
    r: &mut Reader<'_>,
    tag: u16,
    fills: &mut Vec<Style>,
    lines: &mut Vec<Style>,
) -> Result<(u32, u32)> {
    let n = count(r, tag)?;
    ensure!(fills.len() + n <= 65536, "Too many fills");
    for _ in 0..n {
        fills.push(fill(r, tag)?);
    }
    let n = count(r, tag)?;
    ensure!(lines.len() + n <= 65536, "Too many strokes");
    for _ in 0..n {
        let width = Some(f64::from(r.word()?).max(1.));
        let mut filled = false;
        if tag == 83 {
            let f = r.bits(16)?;
            filled = f & 0x800 != 0;
            if (f >> 12) & 3 == 2 {
                r.word()?;
            }
        }
        let mut style = if filled {
            fill(r, tag)?
        } else {
            Style {
                color: color(r, tag)?,
                ..Default::default()
            }
        };
        style.width = width;
        lines.push(style);
    }
    Ok((r.bits(4)?, r.bits(4)?))
}
fn index(r: &mut Reader<'_>, bits: u32, base: usize) -> Result<Option<usize>> {
    let i = r.bits(bits)? as usize;
    Ok(i.checked_sub(1).map(|v| v + base))
}
fn delta(r: &mut Reader<'_>, n: u32, point: Coord, x: bool, y: bool) -> Result<Coord> {
    let dx = if x { r.signed(n)? } else { 0 };
    let dy = if y { r.signed(n)? } else { 0 };
    Ok((
        point.0.checked_add(dx).context("Invalid edge X")?,
        point.1.checked_add(dy).context("Invalid edge Y")?,
    ))
}
// In two Level 85 scissor poses the fourth MoveTo starts the blade and
// handle with blue on both sides, cancelling most of the blue boundary.
// Match the exact vector data so other movies and modded poses are unchanged.
fn broken_scissor_outline(shape: &Shape<'_>) -> bool {
    use sha2::{Digest, Sha256};
    shape.tag == 2
        && matches!(shape.bytes.len(), 1690 | 1728)
        && matches!(
            crate::container::hex(&Sha256::digest(shape.bytes.as_ref())).as_str(),
            "a5733aa9e0839dbeed7b8343b52e85adb3db8df5a77e4441e126d342cdfe871f"
                | "fed7648d17d802af4d62f02a82c6d51ed44834541d9f36509f82f8f19b181ad5"
        )
}

pub(super) fn paths(shape: &Shape<'_>, budget: &mut usize) -> Result<Vec<Path>> {
    match shape.tag {
        37 | 11 | 33 => super::text::outlines(&shape.bytes, budget),
        148 => super::text::pixels(shape, budget),
        _ => vector_paths(shape, budget, broken_scissor_outline(shape)),
    }
}

// A linked recording checks the bytes of every rasterised pose. An older
// recipe may need the 1.0.6 order to reproduce those bytes. Rebuilding
// is synchronous. Scope the override to that call, even on panic, so it
// cannot affect a different playback worker or a later recording.
#[derive(Clone, Copy, PartialEq)]
enum PaintOrder {
    Grouped,
    Checking,
    Changed,
    Legacy,
}
thread_local! {
    static ORDER: std::cell::Cell<PaintOrder> = const { std::cell::Cell::new(PaintOrder::Grouped) };
}

pub(super) fn rebuild_order<T>(legacy: bool, draw: impl FnOnce() -> T) -> (T, bool) {
    struct Restore(PaintOrder);
    impl Drop for Restore {
        fn drop(&mut self) {
            ORDER.set(self.0);
        }
    }
    let mode = if legacy {
        PaintOrder::Legacy
    } else {
        PaintOrder::Checking
    };
    let _restore = Restore(ORDER.replace(mode));
    let result = draw();
    (result, ORDER.get() == PaintOrder::Changed)
}

fn vector_paths(shape: &Shape<'_>, budget: &mut usize, repair_scissors: bool) -> Result<Vec<Path>> {
    let mut r = Reader::new(&shape.bytes);
    let mut fills = Vec::new();
    let mut lines = Vec::new();
    let mut groups = Vec::new();
    let (mut nf, mut nl) = styles(&mut r, shape.tag, &mut fills, &mut lines)?;
    let (mut fb, mut lb) = (0, 0);
    let (mut left, mut right, mut stroke): (Option<usize>, Option<usize>, Option<usize>) =
        (None, None, None);
    let mut p = (0, 0);
    let mut contour = 0usize;
    loop {
        *budget = budget
            .checked_sub(1)
            .context("Shape record budget exhausted")?;
        if !r.flag()? {
            let flags = r.bits(5)?;
            if flags == 0 {
                break;
            }
            if flags & 1 != 0 {
                contour += 1;
                let n = r.bits(5)?;
                p = (r.signed(n)?, r.signed(n)?);
            }
            if flags & 2 != 0 {
                left = index(&mut r, nf, fb)?;
            }
            if flags & 4 != 0 {
                right = index(&mut r, nf, fb)?;
            }
            if flags & 8 != 0 {
                stroke = index(&mut r, nl, lb)?;
            }
            if flags & 16 != 0 {
                if shape.tag == 2 {
                    // Some legacy level shapes end with a redundant style reset.
                    // Only accept the exact empty fill / line tables, zero bit
                    // widths and EndShapeRecord at EOF. No new styles or edges
                    // are allowed in a DefineShape extension.
                    if flags == 31 && r.remaining() == 4 && r.take(4)? == [0; 4] {
                        break;
                    }
                    bail!("Invalid extended styles")
                }
                r.align();
                // A selected style can still receive edges after NewStyles.
                // Remember the group sizes but keep assembling those paths.
                if (fb, lb) != (fills.len(), lines.len()) {
                    groups.push((fills.len() - fb, lines.len() - lb));
                }
                fb = fills.len();
                lb = lines.len();
                (nf, nl) = styles(&mut r, shape.tag, &mut fills, &mut lines)?;
            }
            continue;
        }
        let straight = r.flag()?;
        let n = r.bits(4)? + 2;
        let a = p;
        let control = if straight {
            let general = r.flag()?;
            let vertical = !general && r.flag()?;
            p = delta(&mut r, n, p, !vertical, general || vertical)?;
            None
        } else {
            let c = delta(&mut r, n, p, true, true)?;
            p = delta(&mut r, n, c, true, true)?;
            Some(c)
        };
        let e = Edge { a, control, b: p };
        // The outer side is the black outline (first style). Keep the
        // original style state for the following contour, which inherits it.
        let left = if repair_scissors && contour == 4 {
            Some(0)
        } else {
            left
        };
        if left != right {
            if let Some(i) = left {
                fills
                    .get_mut(i)
                    .context("Bad left fill index")?
                    .edges
                    .push(Edge {
                        a: p,
                        b: a,
                        control,
                    });
            }
            if let Some(i) = right {
                fills
                    .get_mut(i)
                    .context("Bad right fill index")?
                    .edges
                    .push(e);
            }
        }
        if let Some(i) = stroke {
            lines.get_mut(i).context("Bad stroke index")?.edges.push(e);
        }
    }
    // Each group's strokes sit above its fills, below the next group's fills.
    let last = if !groups.is_empty() && ORDER.get() == PaintOrder::Legacy {
        groups.clear();
        (fills.len(), lines.len())
    } else {
        (fills.len() - fb, lines.len() - lb)
    };
    let mut fills = fills.into_iter();
    let mut lines = lines.into_iter();
    let mut paths = Vec::new();
    let mut saw_stroke = false;
    for (nf, nl) in groups.into_iter().chain([last]) {
        let group = fills.by_ref().take(nf).chain(lines.by_ref().take(nl));
        for style in group.filter(|s| !s.edges.is_empty()) {
            if style.width.is_some() {
                saw_stroke = true;
            } else if saw_stroke && ORDER.get() == PaintOrder::Checking {
                ORDER.set(PaintOrder::Changed);
            }
            paths.push(style.path());
        }
    }
    Ok(paths)
}

#[cfg(test)]
pub(super) fn overlapping_styles() -> Shape<'static> {
    // Synthetic DefineShape2. Start a green line at (4, 24) and switch
    // style tables halfway through, leaving the old line style selected.
    let bytes = vec![
        0, 1, 8, 0, 0, 255, 0, 1, // no fills, one green stroke
        37, 0, 131, 29, 130, 196, 0, // move, draw to (48, 24), NewStyles
        1, 0, 255, 0, 0, 1, 8, 0, 0, 0, 255, 17, // red fill, blue stroke
        216, 44, // finish the green line at (92, 24)
        53, 4, 1, 30, 193, 6, 201, 6, 199, 6, 207, 0, 0, // box (32, 8)–(64, 40)
    ];
    Shape {
        tag: 22,
        bounds: vello_cpu::kurbo::Rect::new(0., 0., 96., 48.),
        bytes: bytes.into(),
    }
}

#[test]
fn new_styles_preserve_inherited_edges_and_paint_order() {
    let decoded = paths(&overlapping_styles(), &mut 12).unwrap();
    assert_eq!(decoded.len(), 3);
    let mut line = BezPath::new();
    line.move_to((4., 24.));
    line.line_to((48., 24.));
    line.line_to((92., 24.));
    assert_eq!(decoded[0].path, line);
    assert_eq!(decoded[0].color, [0, 255, 0, 255]);
    assert_eq!(decoded[1].color, [255, 0, 0, 255]);
    assert_eq!(decoded[2].color, [0, 0, 255, 255]);
}

#[test]
fn later_fill_covers_earlier_stroke_but_keeps_its_own_outline() {
    use super::{
        movie::{Movie, View},
        render,
    };

    let mut movie = Movie::default();
    movie.shapes.insert(1, overlapping_styles());
    movie.paths.entry(1).or_default();
    let view = View {
        id: 1,
        frame: 0,
        map: false,
    };
    // Draw at one pixel per twip plus the renderer's one-pixel margin.
    // The second draw reuses the decoded shape from the first.
    for animate in [false, true] {
        let frame = render::raster(&movie, view, 98 * 98, 98, None, Default::default(), animate)
            .unwrap();
        assert!(frame.warnings.is_empty());
        let stride = frame.pixels.width() as usize;
        let pixel = |x: usize| {
            let p = &frame.pixels.data()[25 * stride + x + 1];
            [p.r, p.g, p.b, p.a]
        };
        for x in [12, 84] {
            assert_eq!(pixel(x), [0, 255, 0, 255]);
        }
        for x in [33, 62] {
            assert_eq!(pixel(x), [0, 0, 255, 255]);
        }
        for x in 37..59 {
            assert_eq!(pixel(x), [255, 0, 0, 255]);
        }
    }
}

#[test]
fn scissor_repair_only_restores_the_affected_boundary() {
    // Synthetic black and blue fills. Two edges have blue on both sides.
    // The fifth MoveTo inherits the fourth's fill indices.
    let mut bytes: Vec<u8> = vec![
        2, 0, 0, 0, 0, 0, 0, 0, 255, 0, 32, 4, 32, 33, 1, 8, 56, 74, 192, 65, 26, 24, 8, 0,
    ];
    bytes.resize(1728, 0);
    let shape = Shape {
        tag: 2,
        bounds: vello_cpu::kurbo::Rect::new(0., 0., 3., 1.),
        bytes: bytes.into(),
    };
    // Equal length alone must never trigger the correction.
    assert!(paths(&shape, &mut 12).unwrap().is_empty());
    let repaired = vector_paths(&shape, &mut 12, true).unwrap();
    assert_eq!(repaired.len(), 2);
    assert_eq!(repaired[0].color, [0, 0, 0, 255]);
    assert_eq!(repaired[1].color, [0, 0, 255, 255]);
    let mut boundary = BezPath::new();
    boundary.move_to((0., 0.));
    boundary.line_to((1., 0.));
    assert_eq!(repaired[1].path, boundary);
    assert_eq!(repaired[0].path.elements().len(), 2);
}

#[test]
fn empty_terminal_style_reset_keeps_legacy_vector_edges() {
    let decode = |bytes: &[u8]| {
        let shape = Shape {
            tag: 2,
            bounds: vello_cpu::kurbo::Rect::new(0., 0., 1., 1.),
            bytes: bytes.into(),
        };
        paths(&shape, &mut 12)
    };
    // Synthetic red edge with a normal end record and with the legacy trailer.
    let normal = decode(&[1, 0, 255, 0, 0, 0, 16, 19, 128, 128]).unwrap();
    let mut legacy = [1, 0, 255, 0, 0, 0, 16, 19, 128, 190, 0, 0, 0, 0, 0];
    let decoded = decode(&legacy).unwrap();
    assert_eq!(decoded.len(), 1);
    assert_eq!(decoded[0].path, normal[0].path);
    assert_eq!(decoded[0].color, normal[0].color);
    assert!(decode(&legacy[..legacy.len() - 1]).is_err());
    let styles = legacy.len() - 4;
    legacy[styles] = 1;
    assert!(decode(&legacy).is_err());
}
