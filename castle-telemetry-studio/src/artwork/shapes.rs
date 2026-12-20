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
pub(super) fn paths(shape: &Shape<'_>, budget: &mut usize) -> Result<Vec<Path>> {
    match shape.tag {
        37 | 11 | 33 => return super::text::outlines(&shape.bytes, budget),
        148 => return super::text::pixels(shape, budget),
        _ => {}
    }
    let mut r = Reader::new(&shape.bytes);
    let mut fills = Vec::new();
    let mut lines = Vec::new();
    let (mut nf, mut nl) = styles(&mut r, shape.tag, &mut fills, &mut lines)?;
    let (mut fb, mut lb) = (0, 0);
    let (mut left, mut right, mut stroke): (Option<usize>, Option<usize>, Option<usize>) =
        (None, None, None);
    let mut p = (0, 0);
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
    Ok(fills
        .into_iter()
        .chain(lines)
        .filter(|s| !s.edges.is_empty())
        .map(Style::path)
        .collect())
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
