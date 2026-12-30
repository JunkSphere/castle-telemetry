use super::{
    actors::Index,
    locate::{self, Target},
    movie::Movie,
    pak, playback::{Inputs, Playback}, render,
};
use crate::{
    assets::{self, Image, Manifest, Sprite},
    container::{Container, hex},
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Debug, Default, Serialize, serde::Deserialize)]
pub struct Report {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack_preview: Option<String>,
    pub scenes: usize,
    pub images: usize,
    pub sprite_rules: usize,
    pub lines: usize,
    pub waypoints: usize,
    pub skipped: Vec<String>,
    pub details: Vec<String>,
}
impl Report {
    pub fn summary(&self) -> String {
        format!(
            "{} scenes, {} images, {} character rules, {} BSP lines, {} waypoints, {} skipped",
            self.scenes,
            self.images,
            self.sprite_rules,
            self.lines,
            self.waypoints,
            self.skipped.len()
        )
    }
}
pub fn default_data(input: &Path) -> Option<PathBuf> {
    let mut dir = input.parent()?;
    if dir.file_name()?.eq_ignore_ascii_case("with-artwork")
        || dir.file_name()?.eq_ignore_ascii_case("ready")
    {
        dir = dir.parent()?;
    }
    if !dir.file_name()?.eq_ignore_ascii_case("telemetry-logs") {
        return None;
    }
    let path = dir.parent()?.join("data");
    path.is_dir().then_some(path)
}
pub fn ready_path(input: &Path) -> Result<PathBuf> {
    let mut stem = input
        .file_stem()
        .context("Missing recording name")?
        .to_owned();
    stem.push("-art.");
    stem.push(crate::demo::extension(input));
    Ok(input
        .parent()
        .context("Missing logs folder")?
        .join("with-artwork")
        .join(stem))
}

#[derive(Default)]
pub(super) struct Builder {
    pub(super) load: crate::container::LoadControl,
    pub(super) manifest: Manifest,
    pub(super) blobs: assets::Blobs,
    hashes: BTreeMap<String, String>,
    pub(super) report: Report,
    pub(super) installed: Option<assets::Linked>,
    // Only an exact installed-pack rebuild may replace embedded artwork.
    pub(super) installed_recipe: Option<Playback>,
    pub(super) needs_stage_scan: bool,
    // A pack recipe compares the complete regenerated manifest. Revisions
    // 1 and 2 used one dictionary per thumbnail and a narrower movie set.
    pub(super) legacy_actor_movies: bool,
    pub(super) needs_actor_movies: bool,
    pub(super) needs_frost_poses: bool,
    // Source mapping is independent of identical thumbnail pixels.
    pub(super) movies: BTreeMap<(u32, u64), (String, u16)>,
    pub(super) dynamic: BTreeMap<String, std::collections::BTreeSet<String>>,
}
impl Builder {
    fn restore(&mut self, catalog: assets::Catalog, input: &mut Container) -> Result<()> {
        // Keep existing backgrounds, geometry and static rules. Rebuild the
        // animation pages from verified PAKs in a NEW output only.
        let keep: std::collections::BTreeSet<_> = catalog
            .manifest
            .scenes
            .iter()
            .flat_map(|s| s.layers.iter().map(|l| l.image.as_str()))
            .chain(
                catalog
                    .manifest
                    .sprites
                    .iter()
                    // An animated FX rule references a page as its placeholder.
                    // Its sheet will be regenerated with the other animations.
                    .filter(|s| !(crate::session::is_effect(&s.role) && s.animation.is_some()))
                    .map(|s| s.image.as_str()),
            )
            .collect();
        let mut images = Vec::new();
        let mut seen = BTreeMap::new();
        for img in catalog
            .manifest
            .images
            .iter()
            .filter(|i| keep.contains(i.id.as_str()))
        {
            let mut i = img.clone();
            if let Some(&offset) = seen.get(&i.sha256) {
                i.offset = offset;
            } else {
                let data = catalog.load(input, &i.sha256)?;
                i.offset = self.blobs.push(&data)?;
                seen.insert(i.sha256.clone(), i.offset);
                self.hashes.insert(i.sha256.clone(), i.id.clone());
            }
            images.push(i);
        }
        let mut manifest = catalog.manifest;
        manifest.images = images;
        self.report.scenes = manifest.scenes.len();
        self.report.lines = manifest.scenes.iter().map(|s| s.lines.len()).sum();
        self.report.waypoints = manifest.scenes.iter().map(|s| s.points.len()).sum();
        self.report.details.push(format!(
            "Kept {} previously embedded scenes",
            self.report.scenes
        ));
        self.manifest = manifest;
        Ok(())
    }
    pub(super) fn character(
        &mut self,
        image: render::Image,
        source: &str,
        portrait: bool,
    ) -> Result<Sprite> {
        ensure!(!image.size.contains(&0), "Empty character image");
        if !image.warnings.is_empty() && self.report.details.len() < 100 {
            self.report
                .details
                .push(format!("{source}   {}", image.warnings.join(", ")));
        }
        let digest = hex(&Sha256::digest(&image.png));
        let key = if let Some(id) = self.hashes.get(&digest) {
            id.clone()
        } else {
            let id = format!("actor-{source}-{}", &digest[..16]);
            ensure!(
                !self.manifest.images.iter().any(|i| i.id == id),
                "Character ID conflict"
            );
            let offset = self.blobs.push(&image.png)?;
            self.hashes.insert(digest.clone(), id.clone());
            self.manifest.images.push(Image {
                id: id.clone(),
                sha256: digest,
                offset,
                length: image.png.len() as u64,
                file: String::new(),
            });
            id
        };
        let [l, t, r, b] = image.rect;
        let w = r - l;
        let h = b - t;
        let scale = if portrait {
            54. / h
        } else {
            1.0 // already converted from twips to world units in render::draw
        };
        let pivot = if portrait {
            [0.5, 1.]
        } else {
            [(-l / w).clamp(0., 1.), (-t / h).clamp(0., 1.)]
        };
        Ok(Sprite {
            animation: None,
            image: key,
            role: String::new(),
            scene: String::new(),
            properties: BTreeMap::new(),
            size: [w * scale, h * scale],
            pivot,
        })
    }
    // 017, 020, 021. Two movies can have identical idle pixels but different
    // symbol tables and animation frames. Share only the PNG's byte range.
    pub(super) fn external_character(&mut self, image: render::Image, stem: &str) -> Result<Sprite> {
        let mut sprite = self.character(image, stem, false)?;
        if self.legacy_actor_movies {
            return Ok(sprite);
        }
        let mut entry = self.manifest.images.iter().find(|i| i.id == sprite.image)
            .context("Missing external character thumbnail")?.clone();
        let key = format!("actor-{stem}-{}", &entry.sha256[..16]);
        if key != sprite.image {
            if let Some(existing) = self.manifest.images.iter().find(|i| i.id == key) {
                ensure!(existing.sha256 == entry.sha256, "Character ID conflict");
            } else {
                entry.id = key.clone();
                self.manifest.images.push(entry);
            }
            sprite.image = key;
            self.needs_actor_movies = true;
        }
        Ok(sprite)
    }
    pub fn sheet(&mut self, id: String, png: Vec<u8>) -> Result<()> {
        ensure!(
            !self.manifest.images.iter().any(|i| i.id == id),
            "Animation page ID conflict"
        );
        let digest = hex(&Sha256::digest(&png));
        self.manifest.images.push(Image {
            id,
            sha256: digest,
            file: String::new(),
            offset: self.blobs.push(&png)?,
            length: png.len() as u64,
        });
        Ok(())
    }
    fn add(
        &mut self,
        bytes: &[u8],
        hash: &str,
        target: &Target,
        strings: &BTreeMap<u16, String>,
    ) -> Result<()> {
        let body = pak::decode(bytes)?;
        let mut movie = Movie::localised(&body, strings)?;
        let view = movie.view()?;
        let name = target.names.first().context("No scene name")?;
        let mut scene = if target.substitute {
            // The artwork can still be drawn. BSP lines and waypoints in an
            // edited level may no longer describe the recorded game.
            assets::Scene { name: name.clone(), substitute: true, ..Default::default() }
        } else {
            movie.geometry(view, name)?
        };
        if let Some(names) = self.dynamic.get(&name.to_ascii_lowercase()) {
            movie.omit_actors(view, names);
        }
        // Do not bake a failed scene into one unfilterable first-frame image.
        let dimensions = match movie.world(view) {
            Ok(world) => {
                let details = format!(
                    "{} placements, {} shapes, {} sprites, {} omitted",
                    world.items.len(),
                    world.shapes.len(),
                    world.clips.len(),
                    world.omitted
                );
                scene.world = Some(world);
                details
            }
            Err(e) if !scene.lines.is_empty() || !scene.points.is_empty() => {
                format!("geometry only ({e})")
            }
            Err(e) => return Err(e),
        };
        let symbol = if view.map { "map" } else { "game" };
        let matched = if target.substitute {
            "artwork preview, different PAK"
        } else if target.hashes.contains(hash) {
            "matched capture fingerprint"
        } else {
            "unverified local PAK (no recorded fingerprint)"
        };
        scene.source = format!(
            "Local PAK SHA-256 {hash}, {matched}, {symbol} {} frame {}",
            view.id,
            view.frame + 1
        );
        // Isolate bad geometry and invalid transforms to one scene.
        let mut probe = Manifest {
            version: 1,
            scenes: vec![scene],
            ..Default::default()
        };
        probe.validate()?;
        let mut scene = probe.scenes.pop().unwrap();
        self.report.lines += scene.lines.len();
        self.report.waypoints += scene.points.len();
        self.report.scenes += 1;
        self.report.details.push(format!(
            "{name}  {dimensions}  {} lines, {} waypoints, {matched}",
            scene.lines.len(),
            scene.points.len()
        ));
        for alias in target.names.iter().skip(1) {
            let mut entry = scene.clone();
            entry.name = alias.clone();
            self.manifest.scenes.push(entry);
        }
        scene.name.clone_from(name);
        self.manifest.scenes.push(scene);
        Ok(())
    }
}

fn preserves_poses(
    rules: &[Sprite],
    previous: &[crate::animation::Animation],
    next: &Manifest,
) -> bool {
    use crate::animation::{Pose, popup_key, popup_label};
    // FX rules share one atlas. Only a matching numeric FX rule licenses
    // a selector migration, even when another rule checks that same atlas.
    let popup_root = |s: &Sprite| -> Option<(usize, u16)> {
        if !matches!(s.role.as_str(), "fx" | "impact") {
            return None;
        }
        let id = s.animation?;
        let old = previous.get(id)?;
        let root = u16::try_from(s.properties.get("@frame")?.as_u64()?).ok()?;
        (s.properties.get("@frames")?.as_u64()? == u64::from(old.total)
            && popup_label(&old.poses.get(&root)?.label))
        .then_some((id, root))
    };
    let popups: std::collections::BTreeSet<_> = rules.iter().filter_map(popup_root).collect();
    // Old, unmeasured digit strips show arbitrary numbers. Only bare frame
    // indices can be discarded. Value selectors must survive regeneration.
    let strip = |pose: &Pose| {
        !pose.tiles.is_empty()
            && pose
                .tiles
                .keys()
                .all(|k| (1..=u64::from(u16::MAX)).contains(k))
    };
    let key = |s: &Sprite| {
        (
            s.role.clone(),
            s.scene.clone(),
            serde_json::to_string(&s.properties).unwrap_or_default(),
        )
    };
    let indexes: BTreeMap<_, _> = next
        .sprites
        .iter()
        .filter_map(|s| Some((key(s), s.animation?)))
        .collect();
    rules.iter().all(|s| {
        let Some(id) = s.animation else {
            return true;
        };
        let Some(old) = previous.get(id) else {
            return false;
        };
        let Some(new) = indexes.get(&key(s)).and_then(|&n| next.animations.get(n)) else {
            return popup_root(s).is_some_and(|(_, root)| strip(&old.poses[&root]));
        };
        new.total == old.total
            && old.poses.iter().all(|(root, pose)| {
                let popup = popups.contains(&(id, *root));
                let Some(p) = new.poses.get(root) else {
                    return popup && strip(pose);
                };
                p.period == pose.period
                    && p.body_total == pose.body_total
                    && pose.tiles.keys().all(|&k| {
                        if p.tiles.contains_key(&k) {
                            return true;
                        }
                        if !popup || p.label != pose.label || k >> 32 != 6000 {
                            return false;
                        }
                        let step = k as u16;
                        let code = (k >> 16) as u16;
                        // Early atlases treated a custom-colour request as
                        // standard damage or healing. Require the exact same
                        // frame, number and critical flag under its new key.
                        p.tiles.contains_key(&popup_key(step, code))
                            || ((1..=4000).contains(&code)
                                && p.popup_palette
                                    .values()
                                    .any(|&v| v == crate::animation::CUSTOM_POPUP)
                                && p.tiles
                                    .contains_key(&popup_key(step, 6001 + (code - 1) % 2000)))
                    })
            })
    })
}

pub fn embed(
    input: &Path,
    root: &Path,
    output: &Path,
    automatic: bool,
    progress: impl FnMut(&str),
) -> Result<Report> {
    embed_impl(input, root, output, automatic, false, progress)
}

fn embed_impl(
    input: &Path,
    root: &Path,
    output: &Path,
    automatic: bool,
    first_open: bool,
    mut progress: impl FnMut(&str),
) -> Result<Report> {
    ensure!(
        !output.exists(),
        "An artwork copy with this name already exists"
    );
    let mut c = Container::open(input)?;
    let mut builder = prepare(&mut c, Inputs::Folder(root), automatic, first_open, &mut progress)?;
    progress(if builder.manifest.playback.is_some() {
        "Saving recording with pack references…"
    } else {
        "Saving recording and retained artwork…"
    });
    let saving = std::time::Instant::now();
    assets::write_embedded(&mut c, &builder.manifest, &mut builder.blobs, output)?;
    builder.report.details.push(format!("Save {:.2} s", saving.elapsed().as_secs_f32()));
    Ok(builder.report)
}

// Bossr's le*.pak names don't use the vanilla e* prefix. Include verified
// actor targets in the local file search, without adding them as script
// candidates or extending the scan to every level in the installation.
fn folder_library(
    root: &Path,
    candidates: &BTreeMap<String, Target>,
    actors: &Index,
) -> Result<locate::Library> {
    if !actors.needs_actor_movies {
        return locate::Library::open(root, candidates);
    }
    let mut files = candidates.clone();
    for (stem, source) in &actors.sources {
        if stem.starts_with("le") && source.hashes.len() == 1 {
            files.entry(stem.clone()).or_default();
        }
    }
    locate::Library::open(root, &files)
}

// Both capture and playback use the same selectors, animation renderer and
// recorded events. Rebuilding from verified pack pages never enters catalog().
pub(super) fn prepare(
    c: &mut Container,
    inputs: Inputs<'_>,
    automatic: bool,
    first_open: bool,
    mut progress: impl FnMut(&str),
) -> Result<Builder> {
    let clock = std::time::Instant::now();
    let rebuilding = !matches!(&inputs, Inputs::Folder(_));
    progress("Finding recorded scene visits…");
    let mut actors = Index::default();
    actors.legacy_actor_movies = matches!(&inputs, Inputs::Packed { revision: 1 | 2, .. });
    // Pack-linked copies verify every tile. Keep older recipes byte-exact.
    actors.legacy_frost_poses = matches!(&inputs, Inputs::Packed { revision: 1..=3, .. });
    if let Inputs::Installed(Some(offer)) = &inputs {
        actors.preview_differences.extend(offer.differing.iter().cloned());
    }
    let mut targets = locate::scan_with_actors(c, automatic && !rebuilding, &mut actors)?;
    // Linked recordings verify the entire generated manifest. Reproduce
    // the old movie selection exactly for existing revision 1 recipes.
    if matches!(&inputs, Inputs::Packed { revision: 1, .. }) {
        actors.sky_lengths.clone_from(&actors.first_sky_lengths);
    }
    let scan = clock.elapsed();
    // Retain the scene set before the artwork path prunes reused scenes.
    let mut candidates = targets.clone();
    let mut evidence = BTreeMap::<String, String>::new();
    for k in targets.keys() {
        evidence.insert(k.clone(), "recorded scene".into());
    }
    for (k, t) in &actors.sources {
        if k == "main" || actors.paranoid && !t.hashes.is_empty() {
            evidence.insert(k.clone(), "recorded source".into());
            if !t.hashes.is_empty() || !candidates.contains_key(k) {
                candidates.insert(k.clone(), t.clone());
            }
        }
    }
    candidates.entry("main".into()).or_default();
    evidence
        .entry("main".into())
        .or_insert_with(|| "local MAIN candidate".into());
    if actors.paranoid {
        for k in &actors.recorded_movies {
            candidates.entry(k.clone()).or_default();
            evidence
                .entry(k.clone())
                .or_insert_with(|| "SWF argument".into());
        }
    }
    c.load.check()?;
    let mut builder = Builder {
        load: c.load.clone(),
        legacy_actor_movies: actors.legacy_actor_movies,
        needs_actor_movies: actors.needs_actor_movies,
        needs_frost_poses: actors.needs_frost_poses,
        ..Default::default()
    };
    let mut differing: &[String] = &[];
    let inputs = if let Inputs::Installed(approved) = &inputs {
        progress("Checking installed packs against recorded SHA-256 hashes…");
        let (resolved, links, summary, recipe) = super::installed::resolve(&targets, &actors.sources, *approved)?;
        if let Some(offer) = *approved {
            builder.report.pack_preview = Some(offer.to_string());
            differing = &offer.differing;
            // A level can also be the source of a placed actor. Preserve both
            // sets of original fingerprints and keep script candidates strict.
            for stem in differing {
                for target in [targets.get_mut(stem), actors.sources.get_mut(stem)].into_iter().flatten() {
                    target.substitute = true;
                }
            }
        }
        if approved.is_none() {
            builder.installed_recipe = Some(recipe);
        }
        builder.installed = Some(links);
        builder.report.details.push(summary);
        resolved
    } else {
        inputs
    };
    let (data, strings, font) = match inputs {
        Inputs::Installed(_) => unreachable!(),
        Inputs::Folder(root) => (
            folder_library(root, &candidates, &actors)?,
            super::locale::english(root).unwrap_or_default(),
            super::ScreenFont::load(root),
        ),
        Inputs::Packed { movies, strings, font, .. } => (
            locate::Library::from_pack(movies), strings, font,
        ),
    };
    if first_open {
        progress("Checking recorded game and mod fingerprints…");
        // A mod estimate alone is insufficient for automatic reconstruction.
        // Verify all captured hashes, including MAIN and actor libraries.
        let mut matched = false;
        for (stem, t) in targets.iter().chain(actors.sources.iter()) {
            if t.hashes.is_empty() {
                ensure!(!t.unavailable && !t.ambiguous,
                    "Could not verify {stem}. Choose the game files used for this recording.");
                continue;
            }
            data.read(stem, t, true).with_context(|| format!(
                "The current {stem} files could not be matched. Choose the original game or mod folder."
            ))?;
            matched = true;
        }
        ensure!(matched, "This recording has no game file fingerprints. Choose the data folder used when you recorded it.");
    }
    builder.manifest.version = 1;
    builder.report.details.push(if rebuilding && !strings.is_empty() {
        "English labels from installed playback resources".to_owned()
    } else if strings.is_empty() {
        "English ntext table unavailable for this folder or executable".into()
    } else {
        "English ntext labels from the matching local executable".into()
    });
    let mut refreshed = 0;
    if !rebuilding && let Some(mut bundle) = assets::catalog(c)? {
        // Existing embedded worlds may contain only the inner game list or a
        // single raster. Upgrade only a verified match, retaining prior data
        // when the mod, version or source of a custom layer is uncertain.
        for (stem, target) in &targets {
            let Some(hash) = target.hashes.first().filter(|_| target.hashes.len() == 1) else {
                continue;
            };
            let prefix = format!("Local PAK SHA-256 {hash},");
            let needs_symbols = |s: &assets::Scene| {
                target.names.contains(&s.name)
                    && s.source.starts_with(&prefix)
                    && s.world
                        .as_ref()
                        .is_none_or(|w| w.stage.is_empty() || w.art_revision < 5)
            };
            if !bundle.manifest.scenes.iter().any(needs_symbols) {
                continue;
            }
            progress(&format!("Reading level symbols for {stem}…"));
            let replacement = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || -> Result<super::World> {
                    let (bytes, actual) = data.read(stem, target, true)?;
                    ensure!(actual == *hash, "Different PAK");
                    let body = pak::decode(&bytes)?;
                    let movie = Movie::localised(&body, &strings)?;
                    movie.world(movie.view()?)
                },
            ))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("Unable to decode the level library")));
            match replacement {
                Ok(w) => {
                    for scene in bundle
                        .manifest
                        .scenes
                        .iter_mut()
                        .filter(|s| needs_symbols(s))
                    {
                        scene.world = Some(w.clone());
                        scene.layers.clear();
                        refreshed += 1;
                        builder.report.details.push(format!(
                            "{}   {} shapes, {} sprites from matching PAK",
                            scene.name,
                            w.shapes.len(),
                            w.clips.len()
                        ));
                    }
                }
                Err(e) => builder
                    .report
                    .skipped
                    .push(format!("{stem}   Kept existing scene ({e})")),
            }
        }
        builder.restore(bundle, c)?;
        targets.retain(|_, t| {
            t.names
                .retain(|n| !builder.manifest.scenes.iter().any(|s| s.name == *n));
            !t.names.is_empty()
        });
    }
    if builder.manifest.screen_font.is_none()
        && let Some(font) = font
    {
        builder.manifest.screen_font = Some(font);
        builder
            .report
            .details
            .push("Embedded synjUnicode_20 text metrics and glyph coverage".into());
    }
    for id in &actors.field_ids {
        if let Some(label) = strings.get(id) {
            builder
                .manifest
                .field_strings
                .entry(*id)
                .or_insert_with(|| label.clone());
        }
    }
    let mut movies_added = 0;
    for stem in data.screens() {
        c.load.check()?;
        let sky = stem.starts_with("sky");
        let mount = locate::MOUNTS.contains(&stem);
        if if sky {
            actors.sky_lengths.is_empty()
        } else if mount {
            actors.sky_lengths.is_empty() && !actors.visual_trees
        } else {
            !actors.screens
        } {
            continue;
        }
        // Keep off-stage loaders out of generic HUD movie matching.
        let key = if mount { format!("@mount-{stem}") } else { stem.to_owned() };
        if builder.manifest.movies.contains_key(&key) {
            continue;
        }
        progress(&format!("Checking {stem} display symbols…"));
        let stage = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || -> Result<Option<super::World>> {
                let (bytes, _) = data.read(stem, &Target::default(), false)?;
                let raw = pak::decode(&bytes)?;
                let movie = Movie::localised(&raw, &strings)?;
                if sky
                    && !actors.sky_lengths.iter().any(|&n| {
                        n > 0
                            && movie.frame(0, n as usize - 1).is_some()
                            && movie.frame(0, n as usize).is_none()
                    })
                {
                    return Ok(None);
                }
                Ok(Some(movie.world(super::movie::View {
                    id: 0,
                    frame: 0,
                    map: false,
                })?))
            },
        ))
        .unwrap_or_else(|_| Err(anyhow::anyhow!("Stage decode failed")));
        match stage {
            Ok(Some(w)) => {
                if sky && !actors.first_sky_lengths.contains(&(w.stage.len() as u16)) {
                    builder.needs_stage_scan = true;
                }
                builder.report.details.push(format!(
                    "{stem}   {} stage frames, {} shapes, {} clips",
                    w.stage.len(),
                    w.shapes.len(),
                    w.clips.len()
                ));
                builder.manifest.movies.insert(key, w);
                movies_added += 1;
            }
            Err(e) => builder.report.skipped.push(format!("{stem}   {e}")),
            Ok(None) => {}
        }
    }
    let before = builder.report.scenes;
    let prior = std::mem::take(&mut builder.manifest.sprites);
    let films = std::mem::take(&mut builder.manifest.animations);
    actors.level_sprites(&mut builder, &data, automatic, &mut progress);
    let count = targets.len();
    for (i, (stem, target)) in targets.into_iter().enumerate() {
        c.load.check()?;
        progress(&format!("Preparing {stem} ({}/{count})…", i + 1));
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<()> {
            let (bytes, hash) = data.visual(&stem, &target, automatic)?;
            builder.add(&bytes, &hash, &target, &strings)
        }))
        .unwrap_or_else(|_| Err(anyhow::anyhow!("Could not extract the level symbols")));
        if let Err(e) = result {
            builder.report.skipped.push(format!("{stem}  {e:#}"));
        }
    }
    c.load.check()?;
    actors.add(&mut builder, &data, automatic, &mut progress);
    let new_sprites = builder.manifest.sprites.len();
    // Keep earlier poses whose source is no longer available. Prefer a
    // regenerated rule where we could verify the current movie.
    if !prior.is_empty() {
        let mut known = std::collections::BTreeSet::new();
        let key = |s: &Sprite| {
            (
                s.role.clone(),
                s.scene.clone(),
                serde_json::to_string(&s.properties).unwrap_or_default(),
            )
        };
        for s in &builder.manifest.sprites {
            known.insert(key(s));
        }
        for s in &prior {
            // Animated FX get their new rules when their sheets are ready.
            if crate::session::is_effect(&s.role) && s.animation.is_some() {
                continue;
            }
            if known.insert(key(s)) {
                let mut copy = s.clone();
                copy.animation = None;
                builder.manifest.sprites.push(copy);
            }
        }
    }
    // Rendering failures of individual frames are reported in motion.rs.
    // An I/O failure while writing whole sheets must never silently publish a
    // static-only file, or overwrite a user's earlier animated recording.
    let prepared = clock.elapsed();
    c.load.check()?;
    actors.animate(&mut builder, &data, automatic, &mut progress)?;
    c.load.check()?;
    let animated = clock.elapsed();
    if !films.is_empty() {
        ensure!(
            preserves_poses(&prior, &films, &builder.manifest),
            "Regeneration would lose existing animation frames. Use the original data folder. Your previous recording is unchanged."
        );
    }
    if actors.paranoid {
        progress("Archiving SWF action tags for paranoid recording…");
        for (stem, _) in builder.movies.values() {
            if data.has(stem) {
                evidence
                    .entry(stem.clone())
                    .or_insert_with(|| "actor binding".into());
            }
        }
        for k in builder
            .manifest
            .movies
            .keys()
            .filter(|k| !k.starts_with('@'))
        {
            evidence
                .entry(k.clone())
                .or_insert_with(|| "matching stage candidate".into());
        }
    } else {
        progress("Archiving matching MAIN and visited level DoAction blocks…");
    }
    {
        builder.manifest.script_gaps.clear();
        super::scripts::collect(
            actors.paranoid,
            actors.gameplay_scripts,
            &data,
            &candidates,
            &evidence,
            differing,
            &mut builder.report,
            &mut builder.manifest,
        );
    }
    builder.report.sprite_rules = builder.manifest.sprites.len();
    ensure!(
        !builder.manifest.scripts.is_empty()
            || movies_added > 0
            || refreshed > 0
            || builder.report.scenes > before
            || new_sprites > 0
            || !builder.manifest.animations.is_empty(),
        "No matching level artwork or geometry. No new character sprites. {}",
        builder.report.skipped.join(" | ")
    );
    builder.report.images = builder.manifest.images.len();
    builder.report.details.push(format!(
        "Scan {:.2} s, prepare {:.2} s, render {:.2} s",
        scan.as_secs_f32(),
        (prepared - scan).as_secs_f32(),
        (animated - prepared).as_secs_f32(),
    ));
    if !rebuilding && c.lengths[2] == 0 {
        progress("Checking installed resource packs…");
        Playback::compact(&mut builder, &data, &strings, automatic)?;
    }
    Ok(builder)
}

/// Run only for the recording named by the plugin. No directory polling,
/// background service, game modification or network calls.
pub fn finish(input: &Path) -> Result<Report> {
    finish_inner(input, false, |_| {})
}

pub fn on_first_open(input: &Path, progress: impl FnMut(&str)) -> Result<Report> {
    finish_inner(input, true, progress)
}

fn finish_inner(input: &Path, first_open: bool, mut progress: impl FnMut(&str)) -> Result<Report> {
    let dir = input.parent().context("Missing game folder")?;
    ensure!(
        dir.file_name()
            .is_some_and(|s| s.eq_ignore_ascii_case("telemetry-logs"))
            && crate::demo::is_recording(input)
            && input.file_stem().and_then(|s| s.to_str()).is_some_and(|stem|
                stem.starts_with("telemetry-") || crate::recording_name::is_capture_stem(stem)),
        "Expected a native telemetry capture"
    );
    let output = ready_path(input)?;
    let ready = output.parent().context("Missing artwork directory")?;
    fs::create_dir_all(ready)?;
    ensure!(!output.exists(), "Artwork copy already exists");
    // Both the helper and Studio can reach this path. Only the owner of the
    // reservation can remove it. No lock is held on the gameplay recording.
    let reservation = output.with_extension("working");
    let guard = tempfile::NamedTempFile::new_in(ready)?
        .persist_noclobber(&reservation)
        .context("Artwork may already be in progress. Wait for the helper to finish or use Auto artwork to choose another destination.")?;
    drop(guard);
    struct Reservation(PathBuf);
    impl Drop for Reservation {
        fn drop(&mut self) { let _ = fs::remove_file(&self.0); }
    }
    let _guard = Reservation(reservation);
    ensure!(!output.exists(), "Artwork copy already exists");
    let data = dir
        .parent()
        .context("Missing Castle Crashers folder")?
        .join("data");
    assets::room(ready, input.metadata()?.len())?;
    let start = std::time::Instant::now();
    let mut last = String::new();
    let result = embed_impl(input, &data, &output, true, first_open, |s| {
        progress(s);
        last = s.to_owned();
    });
    if first_open && result.is_err() {
        return result;
    }
    let timing = format!(
        "Auto artwork v{} • {:.2} s • {} workers • {last}",
        env!("CARGO_PKG_VERSION"),
        start.elapsed().as_secs_f64(),
        super::work::workers()
    );
    let message = match &result {
        Ok(report) => format!(
            "{}\n{}\n{}",
            report.summary(),
            report.details.join("\n"),
            report.skipped.join("\n")
        ),
        Err(e) => format!(
            "Artwork could not be embedded. {e:#}\nThe original recording is unchanged. Select the original in Studio and use Auto artwork to try again."
        ),
    };
    if let Ok(mut f) = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output.with_extension("txt"))
    {
        let _ = writeln!(f, "{message}\n{timing}");
    }
    result
}

#[cfg(test)]
mod regeneration_tests {
    use super::*;
    use crate::animation::{Animation, Pose, Tile, popup_key, tile_key};

    #[test]
    fn issue_017_folder_includes_verified_bossr_movies_outside_the_script_list() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let levels = folder.path().join("levels");
        fs::create_dir(&levels)?;
        fs::write(levels.join("LeFrost.PAK"), b"fixture")?;
        fs::write(levels.join("LeOther.PAK"), b"unrelated")?;
        let mut actors = Index::default();
        actors.needs_actor_movies = true;
        let src = actors.sources.entry("lefrost".into()).or_default();
        src.alias_only = true;
        src.hashes.insert(hex(&Sha256::digest(b"fixture")));
        let candidates = BTreeMap::new();
        let library = folder_library(folder.path(), &candidates, &actors)?;
        assert!(library.has("lefrost") && !library.has("leother"));
        assert!(candidates.is_empty());
        let target = &actors.sources["lefrost"];
        assert_eq!(library.read("lefrost", target, true)?.0, b"fixture");
        fs::write(levels.join("LeFrost.PAK"), b"changed")?;
        assert!(library.read("lefrost", target, false).is_err());
        Ok(())
    }

    #[test]
    fn issues_017_020_021_identical_idle_pixels_do_not_merge_movie_dictionaries() -> Result<()> {
        let thumbnail = || render::Image {
            png: vec![1, 2, 3],
            rect: [0., 0., 2., 2.],
            size: [2, 2],
            warnings: vec![],
        };
        let mut b = Builder::default();
        let a = b.external_character(thumbnail(), "ebarboss2")?;
        let z = b.external_character(thumbnail(), "ewarmach2")?;
        assert_ne!(a.source_id(), z.source_id());
        assert_eq!(z.image, b.external_character(thumbnail(), "ewarmach2")?.image);
        assert!(b.needs_actor_movies);
        assert_eq!(b.manifest.images.len(), 2);
        assert_eq!(b.manifest.images[0].offset, b.manifest.images[1].offset);
        let mut legacy = Builder { legacy_actor_movies: true, ..Default::default() };
        let a = legacy.external_character(thumbnail(), "ebarboss2")?;
        let z = legacy.external_character(thumbnail(), "ewarmach2")?;
        assert_eq!(a.source_id(), z.source_id());
        assert!(!legacy.needs_actor_movies);
        Ok(())
    }

    #[test]
    fn artwork_copy_keeps_the_recording_type() -> Result<()> {
        let root = Path::new("telemetry-logs");
        for (source, expected) in [
            ("19-18-55_29-12-2026-2.cctdemo", "19-18-55_29-12-2026-2-art.cctdemo"),
            ("telemetry-run.cctlog", "telemetry-run-art.cctlog"),
            ("telemetry-run.cctdemo", "telemetry-run-art.cctdemo"),
            ("telemetry-run.CCTDEMO", "telemetry-run-art.cctdemo"),
        ] {
            assert_eq!(ready_path(&root.join(source))?, root.join("with-artwork").join(expected));
        }
        Ok(())
    }

    #[test]
    #[ignore = "Set CT_PACK_DIR to the official resource_packs directory"]
    fn installed_map_preview_keeps_verified_main_and_excludes_substitute_scripts() -> Result<()> {
        use crate::{artwork, container::Writer, playback_pages::Pages};
        use std::io::Cursor;
        let packs = PathBuf::from(std::env::var_os("CT_PACK_DIR").context("Missing CT_PACK_DIR")?);
        crate::mod_pack::use_helper_installation(packs.parent().context("Invalid pack folder")?.into())?;
        let (_, _, index) = Pages::installed().indexes().into_iter()
            .find(|(_, vanilla, _)| *vanilla).context("Missing Vanilla playback index")?;
        let main = &index.movies["main"];
        let edited = hex(&Sha256::digest(b"synthetic map with item restocks"));
        let mut writer = Writer::new(Vec::new())?;
        writer.frame(1, format!(
            "{{\"event\":\"actor_source\",\"pak\":\"main\",\"sha256\":\"{main}\"}}\n\
             {{\"event\":\"art_source\",\"scene\":\"map\",\"sha256\":\"{edited}\"}}\n\
             {{\"event\":\"tick_end\",\"scene\":\"map\",\"tick\":1}}\n"
        ).as_bytes())?;
        let mut recording = Container::from_source(Box::new(Cursor::new(writer.finish()?)))?;
        let offer = artwork::from_packs(&mut recording, |_| {}).err()
            .context("Unapproved map substitution")?.downcast::<artwork::PackPreview>()?;
        assert_eq!(offer.differing, ["map"]);
        let (art, report) = artwork::installed::preview(&mut recording, &offer, |_| {})?;
        assert_eq!(report.pack_preview, Some(offer.to_string()));
        let map = art.manifest.scenes.iter().find(|s| s.name == "map").context("Map missing")?;
        assert!(map.substitute && map.world.is_some());
        assert!(!art.manifest.scripts.contains_key("map"));
        assert_eq!(&art.manifest.scripts["main"].pak_sha256, main);
        Ok(())
    }

    fn frost_king_recording(rows: Vec<serde_json::Value>) -> Result<Container> {
        let packs = PathBuf::from(std::env::var_os("CT_PACK_DIR").context("Missing CT_PACK_DIR")?);
        let dir = packs.parent().context("Invalid pack folder")?;
        // Both pack tests can run in one process, sharing the same location.
        if let Err(err) = crate::mod_pack::use_helper_installation(dir.into())
            && crate::mod_pack::studio_dir()? != dir
        {
            return Err(err);
        }
        let mut writer = crate::container::Writer::new(Vec::new())?;
        let mut lines = Vec::new();
        for row in rows {
            serde_json::to_writer(&mut lines, &row)?;
            lines.push(b'\n');
        }
        writer.frame(1, &lines)?;
        Container::from_source(Box::new(std::io::Cursor::new(writer.finish()?)))
    }

    #[test]
    #[ignore = "Set CT_PACK_DIR to the official Vanilla and Crusades playback packs"]
    fn crusades_frost_king_replays_the_recorded_child_and_blank_transition() -> Result<()> {
        use serde_json::json;
        let scene = "soulflylevel30";
        let level = "ae426275b1f8a51b25f3a63d28529e0946dc215b2ed657c49994c7bd163f9c6a";
        let mut rows = vec![
            json!({"event":"art_source","scene":scene,"sha256":level}),
            json!({"event":"actor_source","pak":"eboss","status":"missing"}),
        ];
        let mut samples = Vec::new();
        for (id, root, step, duration, blank) in [(1, 2, 124, 130, true), (2, 4, 24, 245, false)] {
            rows.push(json!({"event":"appearance","context":1,"uid":id,"tick":id,
                "properties":{"instance_name":{"status":"ok","value":"e_boss"}}}));
            let e = json!({"event":"entity","context":1,"tick":id,"uid":id,"role":"enemy","slot":1,
                "frame":root,"frames":7,"child_frame":step,"child_frames":duration,"display_visible":true,
                "properties":{"active":{"status":"ok","value":true}}});
            rows.push(e.clone());
            rows.push(json!({"event":"tick_end","context":1,"tick":id,"scene":scene}));
            samples.push((e, step, blank));
        }
        let mut recording = frost_king_recording(rows)?;
        let (art, report) = crate::artwork::from_packs(&mut recording, |_| {})?;
        let m = &art.manifest;
        for (e, step, blank) in samples {
            let sprite = m.sprite("enemy", scene, &e)
                .with_context(|| format!("Missing boss sprite. Skipped {:?}", report.skipped))?;
            assert!(sprite.source_id().starts_with("actor-efrost2-"));
            assert!(m.movies.contains_key(&format!("@{}", sprite.image)));
            let animation = &m.animations[sprite.animation.context("No boss animation")?];
            let selected = animation.select(&e, 0).context("Missing boss pose")?;
            assert_eq!(selected.index, step);
            assert!(!selected.estimated);
            assert_eq!(selected.tile.blank, blank);
        }
        Ok(())
    }

    #[test]
    #[ignore = "Set CT_PACK_DIR to the official Vanilla and BossR playback packs"]
    fn bossr_frost_king_teleport_keeps_the_inactive_fade_and_return() -> Result<()> {
        use serde_json::json;
        let scene = "level83";
        let level = "8d461d3c67a0b8192017c9bb744c11695c8603f9fc1914dc11e4c2196a425887";
        let mut rows = vec![
            json!({"event":"art_source","scene":scene,"sha256":level}),
            json!({"event":"actor_source","pak":"eboss","status":"missing"}),
        ];
        let mut samples = Vec::new();
        // AI switches off before the particles fade. The old UID still owns
        // the first frame of the return, then the slot is assigned a new UID.
        for (i, step) in (73u16..=130).chain([1, 2]).enumerate() {
            let tick = i + 1;
            let uid = if step == 2 { 12 } else { 11 };
            if i == 0 || step == 2 {
                rows.push(json!({"event":"appearance","context":1,"tick":tick,"uid":uid,
                    "properties":{"instance_name":{"status":"ok","value":"e_boss"},
                                  "boss_meter":{"status":"ok","value":true}}}));
            }
            let e = json!({"event":"entity","context":1,"tick":tick,"uid":uid,"role":"enemy","slot":1,
                "frame":2,"frames":8,"child_frame":step,"child_frames":130,"display_visible":true,
                "properties":{"active":{"status":"ok","value":matches!(step, 73 | 2)},
                              "health":{"status":"ok","value":2}}});
            rows.push(e.clone());
            rows.push(json!({"event":"tick_end","context":1,"tick":tick,"scene":scene}));
            samples.push((e, step));
        }
        let mut recording = frost_king_recording(rows)?;
        let current = prepare(&mut recording, Inputs::Installed(None), true, false, |_| {})?;
        let report = &current.report;
        let m = &current.manifest;
        for (e, step) in samples.iter().rev().chain(&samples) {
            let sprite = m.sprite("enemy", scene, e)
                .with_context(|| format!("Missing boss sprite. Skipped {:?}", report.skipped))?;
            assert!(sprite.source_id().starts_with("actor-lefrost-"));
            assert!(m.movies.contains_key(&format!("@{}", sprite.image)));
            let animation = &m.animations[sprite.animation.context("No boss animation")?];
            let selected = animation.select(e, 0)
                .with_context(|| format!("Missing teleport frame {step}"))?;
            assert_eq!(selected.index, *step);
            assert!(!selected.estimated);
            assert_eq!(selected.tile.blank, *step >= 124, "Teleport frame {step}");
        }
        // Compact both generations of embedded art, then reopen and compare
        // the entire manifest (including all image hashes) against the source.
        let (inputs, _) = current.installed_recipe.as_ref().context("Missing recipe")?
            .inputs(&mut crate::playback_pages::Pages::installed())?;
        let legacy = prepare(&mut recording, inputs, true, false, |_| {})?;
        assert!(current.needs_frost_poses && !legacy.needs_frost_poses);
        let dir = tempfile::tempdir()?;
        for (version, mut art) in [(3, legacy), (4, current)] {
            let path = dir.path().join(format!("embedded-{version}.cctlog"));
            assets::write_embedded(&mut recording, &art.manifest, &mut art.blobs, &path)?;
            let mut embedded = Container::open(&path)?;
            let (compact, extra) = Playback::compact_demo(&mut embedded, |_| {})?;
            assert!(extra.is_empty());
            assert_eq!(serde_json::to_value(&compact.playback)?["revision"], version);
            let linked = dir.path().join(format!("linked-{version}.cctlog"));
            assets::write_embedded(&mut recording, &compact, &mut assets::Blobs::default(), &linked)?;
            let mut source = Container::open(&linked)?;
            let restored = assets::catalog(&mut source)?.context("Missing linked artwork")?;
            assert!(serde_json::to_vec(&restored.manifest)? == serde_json::to_vec(&art.manifest)?);
        }
        Ok(())
    }

    fn fx(root: u16) -> Sprite {
        Sprite {
            animation: Some(0),
            image: "fx".into(),
            role: "fx".into(),
            scene: String::new(),
            properties: BTreeMap::from([
                ("@frame".into(), root.into()),
                ("@frames".into(), 249.into()),
            ]),
            size: [1.; 2],
            pivot: [0.; 2],
        }
    }

    fn pose(label: &str, keys: &[u64]) -> Pose {
        let tile = Tile {
            sheet: "fx".into(),
            blank: false,
            uv: [0., 0., 1., 1.],
            bounds: [0., 0., 1., 1.],
        };
        Pose {
            label: label.into(),
            tiles: keys.iter().map(|&k| (k, tile.clone())).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn shared_fx_atlas_migrates_measured_popups_and_removes_only_unmeasured_strips() {
        let rules = [fx(16), fx(34), fx(236)];
        let old = [Animation {
            total: 249,
            poses: BTreeMap::from([
                (16, pose("smokeblast", &[1, 2])),
                (34, pose("damage_val", &[1, tile_key(1, 112, 6000, 0)])),
                (236, pose("damage_val_big", &[1, 2])),
            ]),
        }];
        let mut next = Manifest {
            sprites: vec![fx(16), fx(34)],
            animations: vec![Animation {
                total: 249,
                poses: BTreeMap::from([
                    (16, pose("smokeblast", &[1, 2])),
                    (34, pose("damage_val", &[1, popup_key(1, 112)])),
                ]),
            }],
            ..Default::default()
        };
        assert!(preserves_poses(&rules, &old, &next));
        next.animations[0]
            .poses
            .insert(16, pose("smokeblast", &[1]));
        assert!(!preserves_poses(&rules, &old, &next));
        next.animations[0]
            .poses
            .insert(16, pose("smokeblast", &[1, 2]));
        next.animations[0]
            .poses
            .insert(34, pose("damage_val", &[1, popup_key(1, 113)]));
        assert!(!preserves_poses(&rules, &old, &next));
    }

    #[test]
    fn missing_rule_requires_the_exact_unmeasured_numeric_fx_root() {
        let old = [Animation {
            total: 249,
            poses: BTreeMap::from([
                (16, pose("smokeblast", &[1])),
                (34, pose("damage_val", &[1, tile_key(1, 10, 6000, 0)])),
                (236, pose("damage_val_big", &[1, 2])),
            ]),
        }];
        let missing = |s| preserves_poses(&[s], &old, &Manifest::default());
        assert!(!missing(fx(16)));
        assert!(!missing(fx(34)));
        assert!(!missing(fx(235)));
        let mut wrong_role = fx(236);
        wrong_role.role = "player".into();
        assert!(!missing(wrong_role));
        let mut wrong_total = fx(236);
        wrong_total.properties.insert("@frames".into(), 248.into());
        assert!(!missing(wrong_total));
    }
}
