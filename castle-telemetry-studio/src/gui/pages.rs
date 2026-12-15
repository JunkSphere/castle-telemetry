//! The reader thread loads only the textures referenced by a selected tick.
//! A reply carries the detail and its handles together. On a seek, the last
//! frame stays intact until its replacement has all of its textures.
use super::{Detail, Session, attributes};
use anyhow::{Context, Result, ensure};
use eframe::egui;
use std::collections::{BTreeMap, BTreeSet};

pub(super) type Textures = BTreeMap<String, egui::TextureHandle>;
const CACHE_BYTES: usize = 96 * 1024 * 1024;

struct Entry {
    touched: u64,
    bytes: usize,
    texture: egui::TextureHandle,
}

pub(super) struct Cache {
    page: BTreeMap<String, Entry>,
    epoch: u64,
    used: usize,
    target: usize,
}
impl Default for Cache {
    fn default() -> Self {
        Self {
            page: BTreeMap::new(),
            epoch: 0,
            used: 0,
            target: CACHE_BYTES,
        }
    }
}
pub(super) fn decode(bytes: &[u8], max_side: usize) -> Result<egui::ColorImage> {
    if let Some((w, h, bytes)) = castle_telemetry_studio::assets::unpack_sheet(bytes)? {
        let max = max_side.clamp(1, 8192) as u32;
        if w.max(h) <= max {
            return Ok(egui::ColorImage::from_rgba_unmultiplied(
                [w as usize, h as usize],
                &bytes,
            ));
        }
        let img = image::RgbaImage::from_raw(w, h, bytes).context("Invalid sheet dimensions")?;
        let img = image::DynamicImage::ImageRgba8(img)
            .thumbnail(max, max)
            .into_rgba8();
        return Ok(egui::ColorImage::from_rgba_unmultiplied(
            [img.width() as usize, img.height() as usize],
            &img,
        ));
    }
    let (w, h) =
        image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Png)
            .into_dimensions()?;
    ensure!(
        w > 0 && h > 0 && w <= 8192 && h <= 8192 && u64::from(w) * u64::from(h) <= 32 * 1024 * 1024,
        "Invalid or oversized individual artwork image"
    );
    let max_side = max_side.clamp(1, 8192) as u32;
    let source = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)?;
    let rgba = if w.max(h) > max_side {
        source.thumbnail(max_side, max_side).into_rgba8()
    } else {
        source.into_rgba8()
    };
    let (w, h) = rgba.dimensions();
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        rgba.as_raw(),
    ))
}
impl Cache {
    fn trim(&mut self) {
        while self.used > self.target {
            let Some(key) = self
                .page
                .iter()
                .filter(|(_, p)| p.touched != self.epoch)
                .min_by_key(|(_, p)| p.touched)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            if let Some(old) = self.page.remove(&key) {
                self.used -= old.bytes;
            }
        }
    }
    pub(super) fn for_tick(
        &mut self,
        ctx: &egui::Context,
        session: &mut Session,
        idx: usize,
        d: &Detail,
    ) -> Result<Textures> {
        let mut active = Textures::new();
        let Some(art) = &session.info.assets else {
            return Ok(active);
        };
        let mut ids = BTreeSet::new();
        let current = session.info.ticks[idx].scene();
        if let Some(scene) = art.manifest.scenes.iter().find(|s| s.name == current) {
            for l in &scene.layers {
                ids.insert(l.image.as_str());
            }
        }
        // Include the standing sprite as well as the timeline page so
        // toggling playback never needs a second seek.
        for a in attributes::styled(d, Some(&session.info)) {
            if a.role() == "animal"
                && let Some(rule) = art.manifest.sprites.iter().find(|s| s.orb_shadow(a.record))
            {
                ids.insert(rule.image.as_str());
            }
            if let Some(rule) = a.sprite
                && !a.effect()
            {
                ids.insert(rule.image.as_str());
            }
            if a.sprite.is_some()
                && let Some(frame) = a.animation
            {
                ids.insert(frame.tile.sheet.as_str());
                if let Some(layers) = frame.layers(a.record) {
                    for (tile, _) in layers {
                        ids.insert(tile.sheet.as_str());
                    }
                }
            }
        }
        self.epoch += 1;
        let max_side = ctx.input(|i| i.max_texture_side);

        for id in ids {
            let hash = &art.image(id).context("Unresolved image ID")?.sha256;
            if active.contains_key(hash) {
                continue;
            }
            let page = match self.page.entry(hash.clone()) {
                std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::btree_map::Entry::Vacant(e) => {
                    let data = art.load(&mut session.container, hash)?;
                    let image = decode(&data, max_side)?;
                    let [w, h] = image.resolution();
                    let bytes = w * h * 4;
                    self.used += bytes;
                    e.insert(Entry {
                        texture: ctx.load_texture(hash, image, egui::TextureOptions::LINEAR),
                        touched: self.epoch,
                        bytes,
                    })
                }
            };
            page.touched = self.epoch;
            active.insert(hash.clone(), page.texture.clone());
        }
        self.trim();
        Ok(active)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn eviction_skips_the_current_page_and_preserves_in_flight_frames() {
        let ctx = egui::Context::default();
        let mut cache = Cache {
            target: 8,
            epoch: 3,
            ..Default::default()
        };
        for age in 1..=3 {
            let name = age.to_string();
            let image = egui::ColorImage::from_rgba_unmultiplied([1, 1], &[1, 2, 3, 4]);
            let texture = ctx.load_texture(&name, image, egui::TextureOptions::LINEAR);
            cache.page.insert(
                name,
                Entry {
                    touched: age,
                    bytes: 4,
                    texture,
                },
            );
            cache.used += 4;
        }
        let prior = cache.page["1"].texture.clone();
        cache.trim();
        assert!(!cache.page.contains_key("1"));
        assert_eq!(cache.used, 8);
        cache.target = 1;
        cache.trim();
        assert_eq!(cache.used, 4);
        assert!(cache.page.contains_key("3"));
        assert_eq!(prior.resolution(), [1, 1]);
    }
}
