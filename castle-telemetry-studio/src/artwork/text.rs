//! Flatten actual SWF text records to positioned glyph outlines. Only glyphs
//! used by a field are retained. No font installation or script execution.
use super::{
    bits::Reader,
    movie::Shape,
    shapes::{self, Path},
};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;
use vello_cpu::kurbo::{Affine, Rect, Shape as _};

pub(super) struct Font<'a> {
    glyphs: Vec<&'a [u8]>,
    codes: BTreeMap<u16, usize>,
    widths: Vec<i16>,
    ascent: i16,
    em: f64,
}
impl<'a> Font<'a> {
    pub fn parse(tag: u16, bytes: &'a [u8]) -> Result<(u16, Self)> {
        let mut r = Reader::new(bytes);
        let key = r.word()?;
        let flags = r.byte()?;
        r.byte()?;
        let name_len = r.byte()?;
        r.take(name_len.into())?;
        let n = r.word()? as usize;
        ensure!(n != 0, "Empty font");
        let table = &bytes[bytes.len() - r.remaining()..];
        let mut offsets = Vec::with_capacity(n + 1);
        for _ in 0..=n {
            offsets.push(if flags & 8 != 0 {
                u32::from_le_bytes(r.take(4)?.try_into()?) as usize
            } else {
                r.word()? as usize
            });
        }
        let mut glyphs = Vec::with_capacity(n);
        for pair in offsets.windows(2) {
            glyphs.push(table.get(pair[0]..pair[1]).context("Bad font offsets")?);
        }
        let mut r = Reader::new(&table[offsets[n]..]);
        let mut codes = BTreeMap::new();
        for i in 0..n {
            let code = if flags & 4 != 0 {
                r.word()?
            } else {
                u16::from(r.byte()?)
            };
            codes.insert(code, i);
        }
        let mut ascent = 0;
        let mut widths = Vec::new();
        if flags & 128 != 0 {
            ascent = r.word()? as i16;
            r.take(4)?;
            for _ in 0..n {
                widths.push(r.word()? as i16);
            }
        }
        Ok((
            key,
            Self {
                glyphs,
                codes,
                widths,
                ascent,
                em: if tag == 75 { 20480. } else { 1024. },
            },
        ))
    }
}
// Internal shape payload for tags 11/33/37. Each record is a colour,
// affine transform and one length-prefixed glyph in SWF SHAPE format.
struct Run<'a> {
    data: Vec<u8>,
    left: &'a mut usize,
}
impl Run<'_> {
    fn glyph(&mut self, glyph: &[u8], color: [u8; 4], matrix: Affine) -> Result<()> {
        let size = u32::try_from(glyph.len())?;
        *self.left = self
            .left
            .checked_sub(glyph.len() + 32)
            .context("Too many text outlines")?;
        self.data.extend_from_slice(&color);
        for x in matrix.as_coeffs() {
            self.data.extend_from_slice(&(x as f32).to_le_bytes());
        }
        self.data.extend_from_slice(&size.to_le_bytes());
        self.data.extend_from_slice(glyph);
        Ok(())
    }
}
// A font subset can have only the letters of the placeholder. Preserve
// the verified ntext string and field placement even when outlines are absent.
pub(super) fn literal_field(
    bytes: &[u8],
    label: Option<&str>,
    outlined: bool,
) -> Result<super::movie::world::FieldLabel> {
    let mut r = Reader::new(bytes);
    r.word()?;
    let bounds = r.rect()?;
    let flags = r.byte()?;
    let extra = r.byte()?;
    ensure!(
        flags & 1 != 0 && flags & 16 == 0 && extra & 0x82 == 0,
        "Unsupported text"
    );
    r.word()?;
    let height = f64::from(r.word()?) / 20.;
    let colour = if flags & 8 != 0 {
        r.take(4)?.try_into()?
    } else {
        [0, 0, 0, 255]
    };
    if flags & 2 != 0 {
        r.word()?;
    }
    let (mut left, mut right) = (bounds.x0 + 40., bounds.x1 - 40.);
    let mut align = 0;
    if extra & 32 != 0 {
        align = r.byte()?;
        left += f64::from(r.word()?);
        right -= f64::from(r.word()?);
        left += f64::from(r.word()?);
        r.word()?;
    }
    ensure!(
        r.name()?.is_empty() && height > 0. && align <= 3,
        "Unresolved field"
    );
    let initial = if flags & 0x80 != 0 { r.name()? } else { "" };
    // Numeric placeholders are layout evidence only. Never promote them
    // to a value when the player or counter was not actually recorded.
    let text = if let Some(label) = label {
        label
    } else if initial.chars().all(|c| c == 'M')
        || initial
            .trim()
            .chars()
            .all(|c| c.is_ascii_digit() || "+-%.,: /".contains(c))
    {
        ""
    } else if outlined {
        initial
    } else {
        // Dynamic edit fields often contain a dummy authoring string
        // (e.g. level100 or fixme). Keep the authored alignment and bounds
        // for recorded text, even when no printable outline was exported.
        ""
    };
    let x = match align {
        1 => right,
        2 => (left + right) / 2.,
        _ => left,
    };
    Ok(super::movie::world::FieldLabel {
        text: text.replace("\r\n", "\n").replace('\r', "\n"),
        origin: [x / 20., (bounds.y0 + bounds.y1) / 40. - height * 0.5],
        height,
        align,
        colour,
    })
}
fn edit(
    r: &mut Reader<'_>,
    bounds: Rect,
    fonts: &BTreeMap<u16, Font<'_>>,
    out: &mut Run<'_>,
    label: Option<&str>,
) -> Result<()> {
    let flags = r.byte()?;
    let extra = r.byte()?;
    ensure!(
        flags & 0x81 == 0x81 && flags & 16 == 0 && extra & 0x82 == 0,
        "Unbound or rich text"
    );
    let font = fonts.get(&r.word()?).context("No embedded font")?;
    let height = f64::from(r.word()?);
    ensure!(
        height > 0. && !font.widths.is_empty(),
        "Missing text metrics"
    );
    let color = if flags & 8 != 0 {
        r.take(4)?.try_into()?
    } else {
        [0, 0, 0, 255]
    };
    if flags & 2 != 0 {
        r.word()?;
    }
    let mut align = 0;
    let (mut left, mut right) = (bounds.x0 + 40., bounds.x1 - 40.);
    let mut leading = 0.;
    if extra & 32 != 0 {
        align = r.byte()?;
        left += f64::from(r.word()?);
        right -= f64::from(r.word()?);
        left += f64::from(r.word()?);
        leading = f64::from(r.word()? as i16);
    }
    let binding = r.name()?;
    let initial = r.name()?;
    let text = label.unwrap_or(initial);
    // A dynamic assignment cannot be recovered from a default numeric score,
    // localisation placeholder or bound variable in the authoring file.
    let word = text.trim().to_ascii_lowercase();
    let compact = word.split_whitespace().collect::<String>();
    ensure!(!compact.starts_with("fixme"), "Placeholder");
    ensure!(
        binding.is_empty()
            && !word.is_empty()
            && !matches!(
                word.as_str(),
                "fixme" | "fix" | "gamertag" | "level100" | "level" | "text" | "dynamic text"
            )
            && !word
                .chars()
                .all(|c| c.is_ascii_digit() || "+-%.,: /".contains(c)),
        "Dynamic text placeholder"
    );
    let scale = height / font.em;
    let mut y = bounds.y0 + 40. + scale * f64::from(font.ascent);
    for line in text.replace("\r\n", "\n").split(['\r', '\n']) {
        let ids = line
            .encode_utf16()
            .map(|c| font.codes.get(&c).copied())
            .collect::<Option<Vec<_>>>()
            .context("Missing glyph")?;
        let width = |id: usize| f64::from(font.widths[id]) * scale;
        let len = ids.iter().map(|i| width(*i)).sum::<f64>();
        let mut x = match align {
            1 => right - len,
            2 => (left + right - len) * 0.5,
            _ => left,
        };
        for id in ids {
            out.glyph(
                font.glyphs[id],
                color,
                Affine::translate((x, y)) * Affine::scale(scale),
            )?;
            x += width(id);
        }
        y += height + leading;
    }
    Ok(())
}
fn fixed(
    r: &mut Reader<'_>,
    tag: u16,
    fonts: &BTreeMap<u16, Font<'_>>,
    out: &mut Run<'_>,
) -> Result<()> {
    let m = r.matrix()?;
    let gb = u32::from(r.byte()?);
    let ab = u32::from(r.byte()?);
    let (mut id, mut height, mut x, mut y, mut color) = (0, 0., 0., 0., [0, 0, 0, 255]);
    loop {
        let flags = r.byte()?;
        if flags == 0 {
            break;
        }
        ensure!(flags & 0xf0 == 0x80, "Invalid text run");
        if flags & 8 != 0 {
            id = r.word()?;
        }
        if flags & 4 != 0 {
            let n = if tag == 33 { 4 } else { 3 };
            color[..n].copy_from_slice(r.take(n)?);
        }
        if flags & 1 != 0 {
            x = f64::from(r.word()? as i16);
        }
        if flags & 2 != 0 {
            y = f64::from(r.word()? as i16);
        }
        if flags & 8 != 0 {
            height = f64::from(r.word()?);
        }
        let font = fonts.get(&id).context("Missing text font")?;
        for _ in 0..r.byte()? {
            let glyph = font
                .glyphs
                .get(r.bits(gb)? as usize)
                .context("Bad glyph index")?;
            out.glyph(
                glyph,
                color,
                m * Affine::translate((x, y)) * Affine::scale(height / font.em),
            )?;
            x += f64::from(r.signed(ab)?);
        }
        r.align();
    }
    Ok(())
}
pub(super) fn field(
    tag: u16,
    bytes: &[u8],
    fonts: &BTreeMap<u16, Font<'_>>,
    left: &mut usize,
    label: Option<&str>,
) -> Result<(u16, Shape<'static>)> {
    let mut r = Reader::new(bytes);
    let key = r.word()?;
    let bounds = r.rect()?;
    let mut out = Run {
        data: Vec::new(),
        left,
    };
    if tag == 37 {
        edit(&mut r, bounds, fonts, &mut out, label)?;
    } else {
        fixed(&mut r, tag, fonts, &mut out)?;
    }
    ensure!(!out.data.is_empty(), "Empty text");
    Ok((
        key,
        Shape {
            tag,
            bounds,
            bytes: out.data.into(),
        },
    ))
}
pub(super) fn outlines(bytes: &[u8], budget: &mut usize) -> Result<Vec<Path>> {
    let mut r = Reader::new(bytes);
    let mut out = Vec::new();
    while r.remaining() > 0 {
        let color = r.take(4)?;
        let mut m = [0.; 6];
        for x in &mut m {
            *x = f64::from(f32::from_le_bytes(r.take(4)?.try_into()?));
            ensure!(x.is_finite() && x.abs() < 1e8, "Invalid text transform");
        }
        let n = u32::from_le_bytes(r.take(4)?.try_into()?) as usize;
        let mut data = vec![1, 0];
        data.extend_from_slice(color);
        data.push(0);
        data.extend_from_slice(r.take(n)?);
        let shape = Shape {
            tag: 32,
            bounds: Rect::ZERO,
            bytes: data.into(),
        };
        for mut ink in shapes::paths(&shape, budget)? {
            ink.path.apply_affine(Affine::new(m));
            ensure!(ink.path.bounding_box().is_finite(), "Bad outline");
            if !ink.path.is_empty() {
                out.push(ink);
            }
        }
    }
    Ok(out)
}
// Castle's tag 148. Accept only a complete, identified single-plane
// 64x64 monochrome RGBA block. Some other shapes use different encodings.
pub(super) fn bitmap(bytes: &[u8]) -> Option<(u16, Shape<'_>)> {
    let get = |i| Some(i32::from_le_bytes(bytes.get(i..i + 4)?.try_into().ok()?));
    let key = u16::try_from(get(0)?).ok()?;
    let bounds = Rect::new(
        get(4)?.into(),
        get(12)?.into(),
        get(8)?.into(),
        get(16)?.into(),
    );
    let h = bytes.windows(4).position(|v| v == b"LXIP")?;
    if get(h + 16)? != 64
        || get(h + 20)? != 64
        || get(h + 48)? != 16480
        || get(h + 80)? != i32::from(key)
        || bounds.width() <= 0.
        || bounds.height() <= 0.
    {
        return None;
    }
    let rgba = bytes.get(h + 96..h + 96 + 64 * 64 * 4)?;
    if !rgba
        .as_chunks::<4>()
        .0
        .iter()
        .all(|p| p[0] == p[1] && p[1] == p[2])
    {
        return None;
    }
    Some((
        key,
        Shape {
            tag: 148,
            bounds,
            bytes: rgba.into(),
        },
    ))
}
// The PC stage also uses single-plane LXIP images larger than the
// monochrome button symbols. Keep their full native BGRA plane. Some
// panoramas scale the texture to a different logical width.
pub(super) fn colour_plane(bytes: &[u8]) -> Option<(u16, Shape<'_>)> {
    let int = |i| Some(i32::from_le_bytes(bytes.get(i..i + 4)?.try_into().ok()?));
    let key = u16::try_from(int(0)?).ok()?;
    let h = memchr::memmem::find(bytes, b"LXIP")?;
    let (w, t) = (int(h + 16)?, int(h + 20)?);
    if !(1..=4096).contains(&w)
        || !(1..=4096).contains(&t)
        || w * t > 4_194_300
        || int(h + 48)? != 96 + w * t * 4
        || int(h + 80)? != i32::from(key)
    {
        return None;
    }
    let rect = Rect::new(
        int(4)?.into(),
        int(12)?.into(),
        int(8)?.into(),
        int(16)?.into(),
    );
    if rect.width() <= 0. || rect.height() <= 0. {
        return None;
    }
    let raw = bytes.get(h + 96..h + 96 + (w * t * 4) as usize)?;
    let mut data = Vec::with_capacity(4 + raw.len());
    data.extend((w as u16).to_le_bytes());
    data.extend((t as u16).to_le_bytes());
    for &[b, g, r, a] in raw.as_chunks::<4>().0 {
        data.extend([r, g, b, a]);
    }
    Some((
        key,
        Shape {
            tag: 149,
            bounds: rect,
            bytes: data.into(),
        },
    ))
}
pub(super) fn pixels(shape: &Shape<'_>, budget: &mut usize) -> Result<Vec<Path>> {
    ensure!(shape.bytes.len() == 64 * 64 * 4, "Invalid bitmap");
    *budget = budget.checked_sub(4096).context("Too many bitmap pixels")?;
    let mut ink = BTreeMap::<[u8; 4], vello_cpu::kurbo::BezPath>::new();
    let b = shape.bounds;
    for (y, row) in shape.bytes.as_chunks::<256>().0.iter().enumerate() {
        let mut start = 0;
        while start < 64 {
            let px: &[u8] = &row[4 * start..4 * start + 4];
            let mut end = start + 1;
            while end < 64 && &row[4 * end..4 * end + 4] == px {
                end += 1;
            }
            if px[3] != 0 {
                let x = |v: usize| b.x0 + v as f64 * b.width() / 64.;
                let y0 = b.y0 + y as f64 * b.height() / 64.;
                let rect = Rect::new(x(start), y0, x(end), y0 + b.height() / 64.);
                ink.entry(px.try_into()?)
                    .or_default()
                    .extend(rect.path_elements(0.1));
            }
            start = end;
        }
    }
    Ok(ink
        .into_iter()
        .map(|(color, path)| Path {
            gradient: None,
            color,
            path,
            width: None,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn map_placeholder_keeps_geometry_without_supplying_a_value() {
        // Centred 20 px DefineEditText with a -40..5010 twip x range.
        let mut field = vec![
            1, 0, 0x77, 0xfb, 0x09, 0xc9, 0x7f, 0xb0, 0x11, 0x80, 0x8d, 0x21, 1, 0, 0x90, 1, 255,
            255, 255, 255, 2, 0, 0, 0, 0, 0, 0, 40, 0, 0,
        ];
        field.extend_from_slice(b"level100\0");
        let layout = literal_field(&field, None, false).unwrap();
        assert!(layout.text.is_empty());
        assert_eq!(
            (layout.align, layout.height, layout.origin),
            (2, 20., [124.25, 3.])
        );
        let live = literal_field(&field, Some("Localised name"), false).unwrap();
        assert_eq!(live.text, "Localised name");
        assert_eq!(live.origin, layout.origin);
    }

    #[test]
    fn rejects_invalid_records() {
        assert!(bitmap(&[0; 12]).is_none());
        assert!(outlines(&[1; 17], &mut 500).is_err());
        assert!(field(37, &[0; 18], &BTreeMap::new(), &mut 1024, None).is_err());
    }
    #[test]
    #[ignore = "Requires a local level6.pak"]
    fn local_font_and_bitmap() {
        let raw = std::fs::read(std::env::var_os("CT_LEVEL_PAK").unwrap()).unwrap();
        let swf = crate::artwork::pak::decode(&raw).unwrap();
        let m = super::super::movie::Movie::parse(&swf).unwrap();
        let w = m.world(m.view().unwrap()).unwrap();
        for key in [79, 80, 81, 82, 83, 158] {
            let s = &m.shapes[&key];
            let v = shapes::paths(s, &mut 500_000).unwrap();
            let p = w.render(key, None, 0, &Default::default()).unwrap();
            let count = p
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] > 0)
                .count();
            println!("shape {key}, {} paths, ink {count}", v.len());
            assert!(count > 100);
        }
    }
}
