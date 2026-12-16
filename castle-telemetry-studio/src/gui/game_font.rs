//! The game's native text fields use a bitmap font, even when an edit field
//! has embedded authoring outlines. Only use the recording's own atlas.
use eframe::egui::{self, Align2, Color32, Mesh, Pos2, Rect, Vec2};
use std::{collections::HashMap, sync::Arc};

struct Glyph {
    uv: Rect,
    offset: Vec2,
    size: Vec2,
    advance: f32,
}

struct Metrics {
    line: f32,
    page: [usize; 2],
    glyphs: HashMap<char, Glyph>,
    pairs: HashMap<(char, char), f32>,
}

pub(super) struct Atlas {
    metrics: Metrics,
    texture: egui::TextureHandle,
    alpha: Box<[u8]>,
}

fn word(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn dword(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

// Consume only complete BMFont v3 blocks. The page name is metadata, never
// a file path to follow when opening a recording.
fn block<'a>(bytes: &mut &'a [u8], kind: u8) -> Option<&'a [u8]> {
    let (header, body) = bytes.split_at_checked(5)?;
    if header[0] != kind {
        return None;
    }
    let (payload, next) = body.split_at_checked(dword(header, 1) as usize)?;
    *bytes = next;
    Some(payload)
}

impl Metrics {
    fn parse(bytes: &[u8]) -> Option<Self> {
        let mut rest = bytes.strip_prefix(b"BMF\x03")?;
        let info = block(&mut rest, 1)?;
        let common = block(&mut rest, 2)?;
        let page = block(&mut rest, 3)?;
        if info.len() < 15
            || info.last() != Some(&0)
            || common.len() != 15
            || word(common, 8) != 1
            || common[10] & 0x80 != 0
            || page.len() < 2
            || page.last() != Some(&0)
            || page[..page.len() - 1].contains(&0)
        {
            return None;
        }
        let line = word(common, 0);
        let w = word(common, 4);
        let h = word(common, 6);
        if line == 0 || w == 0 || h == 0 {
            return None;
        }
        let mut glyphs = HashMap::new();
        let (rows, tail) = block(&mut rest, 4)?.as_chunks::<20>();
        if rows.is_empty() || !tail.is_empty() {
            return None;
        }
        for r in rows {
            let ch = char::from_u32(dword(r, 0))?;
            let (x, y, width, height) = (word(r, 4), word(r, 6), word(r, 8), word(r, 10));
            if r[18] != 0 || x.checked_add(width)? > w || y.checked_add(height)? > h {
                return None;
            }
            let uv = |u: u16, v: u16| Pos2::new(u as f32 / w as f32, v as f32 / h as f32);
            let signed = |i| word(r, i) as i16 as f32;
            let glyph = Glyph {
                uv: Rect::from_min_max(uv(x, y), uv(x + width, y + height)),
                offset: Vec2::new(signed(12), signed(14)),
                size: Vec2::new(width as f32, height as f32),
                advance: signed(16),
            };
            if glyphs.insert(ch, glyph).is_some() {
                return None;
            }
        }
        let mut pairs = HashMap::new();
        if !rest.is_empty() {
            let (rows, tail) = block(&mut rest, 5)?.as_chunks::<10>();
            if !tail.is_empty() || !rest.is_empty() {
                return None;
            }
            for r in rows {
                let pair = (char::from_u32(dword(r, 0))?, char::from_u32(dword(r, 4))?);
                if pairs.insert(pair, word(r, 8) as i16 as f32).is_some() {
                    return None;
                }
            }
        }
        Some(Self {
            line: line as f32,
            page: [w as usize, h as usize],
            glyphs,
            pairs,
        })
    }

    // Walk once for measurement and once for the mesh. Unknown characters
    // use the native question-mark substitution, including its advance.
    fn layout(&self, text: &str, mut emit: impl FnMut(Vec2, &Glyph)) -> Option<Vec2> {
        let mut pen = Vec2::ZERO;
        let mut width = 0.0_f32;
        let mut previous = None;
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '\n' || ch == '\r' {
                if ch == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                width = width.max(pen.x);
                pen.x = 0.;
                pen.y += self.line;
                previous = None;
                continue;
            }
            let (ch, glyph) = self
                .glyphs
                .get_key_value(&ch)
                .or_else(|| self.glyphs.get_key_value(&'?'))?;
            if let Some(left) = previous
                && let Some(amount) = self.pairs.get(&(left, *ch))
            {
                pen.x += *amount;
            }
            if *ch != ' ' && glyph.size.x > 0. && glyph.size.y > 0. {
                emit(pen + glyph.offset, glyph);
            }
            pen.x += glyph.advance;
            previous = Some(*ch);
        }
        Some(Vec2::new(width.max(pen.x), pen.y + self.line))
    }
}

fn image(dds: &[u8], [width, height]: [usize; 2]) -> Option<egui::ColorImage> {
    let (header, pixels) = dds.split_at_checked(128)?;
    let pitch = width.checked_mul(4)?;
    // One uncompressed BGRA8 page, with a coverage mask in the alpha plane.
    if &header[..4] != b"DDS "
        || dword(header, 4) != 124
        || dword(header, 12) as usize != height
        || dword(header, 16) as usize != width
        || (dword(header, 8) & 8 != 0 && dword(header, 20) as usize != pitch)
        || dword(header, 76) != 32
        || dword(header, 80) != 0x41
        || dword(header, 84) != 0
        || dword(header, 88) != 32
        || dword(header, 92) != 0x00ff_0000
        || dword(header, 96) != 0x0000_ff00
        || dword(header, 100) != 0x0000_00ff
        || dword(header, 104) != 0xff00_0000
        || pixels.len() != pitch.checked_mul(height)?
    {
        return None;
    }
    let pixels = pixels
        .chunks_exact(4)
        .map(|p| Color32::from_white_alpha(p[3]))
        .collect();
    Some(egui::ColorImage::new([width, height], pixels))
}

fn id() -> egui::Id {
    egui::Id::unique("recording-screen-font")
}

pub(super) fn current(ctx:&egui::Context) -> Option<Arc<Atlas>> {
    ctx.data(|d|d.get_temp::<Arc<Atlas>>(id()))
}
pub(super) fn restore(ctx:&egui::Context, font:Option<Arc<Atlas>>) {
    if let Some(font)=font {ctx.data_mut(|d| d.insert_temp(id(),font));} else {clear(ctx)}
}
pub(super) fn clear(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove::<Arc<Atlas>>(id()));
}

fn build_atlas(ctx: &egui::Context, metrics: &[u8], dds: &[u8]) -> Option<Arc<Atlas>> {
    let metrics = Metrics::parse(metrics)?;
    let max = ctx.input(|i| i.max_texture_side);
    if metrics.page.iter().any(|&n| n > max) {
        return None;
    }
    let page = image(dds, metrics.page)?;
    let alpha = page.pixels().iter().map(|p| p.a()).collect();
    let texture = ctx.load_texture("screen-font", page, egui::TextureOptions::LINEAR);
    Some(Arc::new(Atlas { metrics, texture, alpha }))
}

#[cfg(test)]
pub(super) fn install(ctx: &egui::Context, metrics: &[u8], dds: &[u8]) -> bool {
    let font = build_atlas(ctx, metrics, dds);
    let valid = font.is_some();
    restore(ctx, font);
    valid
}

fn layout(
    p: &egui::Painter,
    pos: Pos2,
    align: Align2,
    text: &str,
    em: Vec2,
) -> Option<(Arc<Atlas>, Pos2, Vec2)> {
    let atlas = current(p.ctx())?;
    let metrics = &atlas.metrics;
    // Apply both the field's and viewport's measured scales to glyph
    // bearings, alignment and advances, not just the final texture quad.
    let scale = em / metrics.line;
    if !pos.is_finite() || !scale.is_finite() || scale.x <= 0. || scale.y <= 0. {
        return None;
    }
    let mut size = metrics.layout(text, |_, _| {})?;
    // ScreenFont measures a half-scale line plus one pixel before centring,
    // then uses the atlas's line height between successive lines.
    size.y += 2. * (size.y / metrics.line);
    let offset = Vec2::new(
        -size.x * align.x().to_factor(),
        -size.y * align.y().to_factor(),
    )
    .floor();
    let origin = pos + offset * scale;
    origin.is_finite().then_some((atlas, origin, scale))
}

pub(super) fn hit(
    p: &egui::Painter,
    pos: Pos2,
    align: Align2,
    text: &str,
    em: Vec2,
    point: Pos2,
    opacity: u8,
) -> Option<bool> {
    let (atlas, origin, scale) = layout(p, pos, align, text, em)?;
    let [width, height] = atlas.metrics.page;
    let mut found = false;
    atlas.metrics.layout(text, |at, glyph| {
        let local = point - (origin + at * scale);
        if found || !(0.0..glyph.size.x * scale.x).contains(&local.x)
            || !(0.0..glyph.size.y * scale.y).contains(&local.y)
        {
            return;
        }
        let x = (glyph.uv.min.x * width as f32).round() as usize + (local.x / scale.x) as usize;
        let y = (glyph.uv.min.y * height as f32).round() as usize + (local.y / scale.y) as usize;
        found = atlas.alpha.get(y * width + x)
            .is_some_and(|&a| u16::from(a) * u16::from(opacity) > 8 * 255);
    })?;
    Some(found)
}

pub(super) fn draw(
    p: &egui::Painter,
    pos: Pos2,
    align: Align2,
    text: &str,
    em: Vec2,
    colour: Color32,
) -> bool {
    let Some((atlas, origin, scale)) = layout(p, pos, align, text, em) else {
        return false;
    };
    let metrics = &atlas.metrics;
    let clip = p.clip_rect();
    let mut mesh = Mesh::with_texture(atlas.texture.id());
    let _ = metrics.layout(text, |at, glyph| {
        let rect = Rect::from_min_size(origin + at * scale, glyph.size * scale);
        if rect.is_finite() && rect.intersects(clip) {
            mesh.add_rect_with_uv(rect, glyph.uv, colour);
        }
    });
    if !mesh.vertices.is_empty() {
        p.add(mesh);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (Vec<u8>, Vec<u8>) {
        let mut fnt = b"BMF\x03".to_vec();
        let mut push = |kind: u8, data: &[u8]| {
            fnt.push(kind);
            fnt.extend((data.len() as u32).to_le_bytes());
            fnt.extend(data);
        };
        push(1, &[0; 15]);
        push(2, &[8, 0, 6, 0, 2, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0]);
        push(3, b"a.dds\0");
        let mut glyph = [0; 20];
        glyph[0] = b'A';
        glyph[8] = 2;
        glyph[10] = 1;
        glyph[12..14].copy_from_slice(&(-1i16).to_le_bytes());
        glyph[14] = 3;
        glyph[16] = 4;
        glyph[19] = 15;
        push(4, &glyph);
        push(5, &[b'A', 0, 0, 0, b'A', 0, 0, 0, 0xff, 0xff]);
        let mut dds = vec![0; 128];
        dds[..4].copy_from_slice(b"DDS ");
        for (i, v) in [
            (4, 124u32),
            (8, 0x100f),
            (12, 1),
            (16, 2),
            (20, 8),
            (76, 32),
            (80, 0x41),
            (88, 32),
            (92, 0xff0000),
            (96, 0xff00),
            (100, 0xff),
            (104, 0xff000000),
        ] {
            dds[i..i + 4].copy_from_slice(&v.to_le_bytes());
        }
        dds.extend([0, 0, 0, 0, 100, 100, 100, 100]);
        (fnt, dds)
    }

    #[test]
    fn horizontal_scale_applies_to_advance_alignment_and_glyphs() {
        let (fnt, dds) = fixture();
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            assert!(install(ui.ctx(), &fnt, &dds));
            assert!(draw(
                ui.painter(), Pos2::new(50., 50.), Align2::CENTER_CENTER,
                "AA", Vec2::new(4., 8.), Color32::WHITE,
            ));
            let pick = |x, opacity| hit(
                ui.painter(), Pos2::new(50., 50.), Align2::CENTER_CENTER,
                "AA", Vec2::new(4., 8.), Pos2::new(x, 48.5), opacity,
            );
            assert_eq!(pick(47.75, 255), Some(false)); // transparent half
            assert_eq!(pick(48.25, 255), Some(true));
            assert_eq!(pick(48.25, 10), Some(false));
            assert_eq!(pick(48.75, 255), Some(false)); // between glyphs
        });
        out.textures_delta.clear();
        let mesh = out.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Mesh(m) if m.vertices.len() == 8 => Some(m),
            _ => None,
        }).unwrap();
        let bounds = mesh.calc_bounds();
        assert_eq!(bounds.min, Pos2::new(47.5, 48.));
        assert_eq!(bounds.size(), Vec2::new(2.5, 1.));
    }

    #[test]
    fn signed_spacing_alpha_and_reset() {
        let (fnt, dds) = fixture();
        let font = Metrics::parse(&fnt).unwrap();
        let mut at = Vec::new();
        let bounds = font.layout("AA\r\nA", |xy, _| at.push(xy)).unwrap();
        assert_eq!(bounds, Vec2::new(7., 16.));
        assert_eq!(
            at,
            [Vec2::new(-1., 3.), Vec2::new(2., 3.), Vec2::new(-1., 11.)]
        );
        assert!(font.layout("B", |_, _| {}).is_none());
        let img = image(&dds, font.page).unwrap();
        let pixels = img.pixels();
        assert_eq!(
            pixels,
            [Color32::TRANSPARENT, Color32::from_white_alpha(100)]
        );
        let ctx = egui::Context::default();
        assert!(install(&ctx, &fnt, &dds));
        assert!(ctx.data(|d| d.get_temp::<Arc<Atlas>>(id()).is_some()));
        assert!(!install(&ctx, &fnt, &dds[..130]));
        assert!(ctx.data(|d| d.get_temp::<Arc<Atlas>>(id()).is_none()));
    }

    #[test]
    fn invalid_tables_and_atlas_are_rejected() {
        let (mut fnt, mut dds) = fixture();
        for n in 0..dds.len() {
            assert!(image(&dds[..n], [2, 1]).is_none());
        }
        assert!(image(&dds, [1, 2]).is_none());
        dds[80] |= 4;
        assert!(image(&dds, [2, 1]).is_none());
        for n in 0..fnt.len() {
            // Ending before the optional kerning block is a valid font.
            if n != fnt.len() - 15 {
                assert!(Metrics::parse(&fnt[..n]).is_none());
            }
        }
        let row = fnt.len() - 15 - 20;
        fnt[row + 4] = 1;
        assert!(Metrics::parse(&fnt).is_none());
        fnt[row + 4] = 0;
        fnt[row + 18] = 1;
        assert!(Metrics::parse(&fnt).is_none());
        fnt[5..9].fill(0xff);
        assert!(Metrics::parse(&fnt).is_none());
    }

    #[test]
    #[ignore = "Set CT_MAP_SESSION to the 204427 artwork recording"]
    fn recorded_map_title_uses_the_recorded_placement() {
        use castle_telemetry_studio::{assets, container};
        let path = std::path::PathBuf::from(std::env::var_os("CT_MAP_SESSION").unwrap());
        let mut file = container::Container::open(&path).unwrap();
        let mut m = assets::catalog(&mut file).unwrap().unwrap().manifest;
        let map = m.scenes.iter().position(|s| s.name == "map").unwrap();
        let source = std::mem::take(&mut m.scenes[map].source);
        restore_map_layout(&mut m);
        assert!(
            !m.scenes[map]
                .world
                .as_ref()
                .unwrap()
                .captions
                .contains_key(&218)
        );
        m.scenes[map].source = source;
        restore_map_layout(&mut m);
        let labels = &m.scenes[map].world.as_ref().unwrap().captions;
        let title = &labels[&218];
        assert_eq!(title.align, 2);
        assert_eq!(459.5 - 160.75 + title.origin[0], 423.);
        assert!(title.text.is_empty());
        assert_eq!(labels[&213].align, 1);
    }

    #[test]
    #[ignore = "Set CT_FONT_DIR to the vanilla data/fonts folder"]
    fn vanilla_bitmap_and_level6_labels() {
        let folder = std::path::PathBuf::from(std::env::var_os("CT_FONT_DIR").unwrap());
        let fnt = std::fs::read(folder.join("synjUnicode_20.fnt")).unwrap();
        let dds = std::fs::read(folder.join("synjUnicode_20_0.dds")).unwrap();
        let ctx = egui::Context::default();
        assert!(install(&ctx, &fnt, &dds));
        let font = ctx.data(|data| data.get_temp::<Arc<Atlas>>(id())).unwrap();
        assert_eq!(font.metrics.page, [2048, 2048]);
        assert_eq!(font.metrics.line, 60.);
        assert_eq!(font.metrics.glyphs.len(), 2416);
        assert_eq!(font.metrics.pairs.get(&('t', '!')), Some(&6.));
        for (s, w) in [
            ("You aren't beefy enough", 640.),
            ("to break this door!", 500.),
        ] {
            assert_eq!(font.metrics.layout(s, |_, _| {}).unwrap().x, w);
            let p = ctx.debug_painter();
            assert!(draw(
                &p,
                Pos2::new(240., 160.),
                Align2::CENTER_CENTER,
                s,
                Vec2::splat(22.),
                Color32::BLACK
            ));
        }
        clear(&ctx);
        assert!(!draw(
            &ctx.debug_painter(),
            Pos2::ZERO,
            Align2::LEFT_TOP,
            "A",
            Vec2::splat(20.),
            Color32::WHITE
        ));
    }
}

// Older maps omitted the EditText geometry for the location title and
// Stats prompt. Both verified PAKs use the same centred title and right-
// aligned prompt. Never fill in a string, replace a stored layout, or
// apply these symbol IDs to another map.
fn restore_map_layout(manifest: &mut super::assets::Manifest) {
    let Some(archive) = manifest.scripts.get("map") else {
        return;
    };
    if !matches!(
        archive.pak_sha256.as_str(),
        "186bdac0707b851e5807e391f3cd2e93d15f5a5510d0a6bc79cd97f479f166b4"
            | "290175a897210af43f1a3ce02c0d5e2a6c58cf5c7153faf034e496930427c723"
    ) {
        return;
    }
    let source = format!(
        "Local PAK SHA-256 {}, matched capture fingerprint, map ",
        archive.pak_sha256
    );
    for scene in &mut manifest.scenes {
        if scene.name != "map" || !scene.source.starts_with(&source) {
            continue;
        }
        let Some(world) = scene.world.as_mut() else {
            continue;
        };
        for (id, align, x) in [(213, 1, 126.), (218, 2, 124.25)] {
            if !world.clips.contains_key(&id) && !world.shapes.contains_key(&id) {
                world
                    .captions
                    .entry(id)
                    .or_insert_with(|| super::artwork::FieldLabel {
                        text: String::new(),
                        origin: [x, 3.],
                        height: 20.,
                        align,
                        colour: [255; 4],
                    });
            }
        }
    }
}

/// Prepare a session's atlas once on the reader thread. An older recording
/// may use the local desktop font and matching level PAKs if available.
pub(super) fn prepare(ctx: &egui::Context, reader: &mut super::Session) -> Option<Arc<Atlas>> {
    let info = Arc::make_mut(&mut reader.info);
    if let Some(assets) = info.assets.as_mut() {
        let allow_local_font = assets.linked.playback_inputs == 0;
        let manifest = &mut Arc::make_mut(assets).manifest;
        restore_map_layout(manifest);
        if let Some((metrics, dds)) = manifest.screen_font.as_ref().and_then(|s| s.unpack()) {
            return build_atlas(ctx, metrics, &dds);
        } else if allow_local_font
            && let Some(data) = super::file_guide::folder_for(&info.path)
            && let Some(font) = super::artwork::ScreenFont::load(&data)
            && let Some((metrics, dds)) = font.unpack()
            && let Some(atlas) = build_atlas(ctx, metrics, &dds)
        {
            super::artwork::refresh_text(manifest, &data);
            return Some(atlas);
        }
    }
    None
}

pub(super) fn on_open(ctx: &egui::Context, reader: &mut super::Session) -> Arc<super::Info> {
    restore(ctx, prepare(ctx, reader));
    reader.info.clone()
}
