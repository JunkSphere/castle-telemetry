//! Headless audit of the same placements, masks, HUD dictionaries, visual
//! branches and actor selections as the Positions page. No game logic or
//! gameplay reconstruction. A resolved layer is not a pixel comparison.
use super::*;
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    path::Path,
};

#[derive(Default)]
pub(super) struct Trace {
    pub(super) raster_errors: Vec<u16>,
    pub(super) unresolved: Vec<(bool, u16, u16, u16, bool)>,
    pub(super) matches: BTreeSet<String>,
    pub(super) named_orb_shadows: BTreeSet<u64>,
}
#[derive(Default)]
struct Count {
    n: u64,
    ticks: u64,
    first: u64,
    last: u64,
    uid: u64,
}
#[derive(Default)]
struct Tally {
    scene: String,
    ctx: u32,
    tick: u64,
    rows: BTreeMap<(String, String, String), Count>,
}
impl Tally {
    fn note(&mut self, kind: &str, role: &str, label: &str, id: u64, n: usize) {
        if n == 0 {
            return;
        }
        let row = self
            .rows
            .entry((kind.into(), role.into(), label.into()))
            .or_default();
        if row.n == 0 {
            row.first = self.tick;
            row.uid = id;
        }
        if row.n == 0 || row.last != self.tick {
            row.ticks += 1;
        }
        row.n += n as u64;
        row.last = self.tick;
    }
    fn count(&mut self, kind: &str, n: usize) {
        self.note(kind, "", "", 0, n)
    }
    fn flush(&mut self, out: &mut impl Write) -> Result<()> {
        for ((k, r, d), x) in std::mem::take(&mut self.rows) {
            writeln!(
                out,
                "{}\t{}\t{k}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                self.ctx,
                clean(&self.scene),
                clean(&r),
                clean(&d),
                x.n,
                x.ticks,
                x.first,
                x.last,
                x.uid
            )?;
        }
        Ok(())
    }
}
fn clean(s: &str) -> String {
    let mut s = s.replace(['\t', '\n', '\r'], " ");
    if s.starts_with(['=', '-', '@', '+']) {
        s.insert(0, '\'');
    }
    s
}
fn describe(a: Actor<'_>) -> String {
    let v = a.record;
    let int = |k: &str| v[k].as_u64().unwrap_or(0);
    let mut label = a
        .boss_name()
        .or_else(|| v["fx_label"].as_str())
        .unwrap_or("")
        .to_string();
    for k in [
        "e_type",
        "item_type",
        "animal_type",
        "p_type",
        "helmet",
        "weapon",
        "instance_name",
        "spawn_family",
    ] {
        for p in [v, a.appearance()] {
            let value = &p["properties"][k]["value"];
            if value.is_number() || value.is_string() {
                label.push_str(&format!(" {k}={value}"));
                break;
            }
        }
    }
    format!(
        "{} root={}/{} body={}/{} inner={}/{}",
        label.trim(),
        int("frame"),
        int("frames"),
        int("body_frame"),
        int("body_frames"),
        int("inner_frame"),
        int("inner_frames")
    )
}
fn frame(
    ui: &mut egui::Ui,
    b: &mut Browser,
    s: &Settings,
    info: &Info,
    d: &Detail,
    a: &mut Tally,
) -> [usize; 15] {
    let cat = info.assets.as_deref().unwrap();
    let resolved = b.resolve_scene(info, d);
    if resolved != a.scene {
        a.note("matched_transition_dictionary", "", resolved, 0, 1);
    }
    let scene = cat
        .manifest
        .scenes
        .iter()
        .find(|scene| scene.name == resolved);
    let actors = attributes::styled(d, Some(info));
    let hidden = HiddenActors::from_samples(&actors, s);
    let mut r = scene.map_or_else(
        || Rendered::with_hidden(&hidden),
        |scene| b.view(ui, scene, d, info, s, None, &hidden),
    );
    let mut out = [0; 15];
    if let Some(sample) = b
        .sample
        .as_ref()
        .filter(|sm| sm.at == (d.context, d.tick) && scene.is_some())
    {
        let nodes = &sample.tree.nodes;
        out[0] = nodes.len();
        if !sample.status.is_empty() {
            a.note("tree_status", "", sample.status, 0, 1);
        }
        let w = scene.unwrap().world.as_ref().unwrap();
        let mut unmatched = BTreeMap::<u16, usize>::new();
        let mut fields = screens::captions(
            &d.records,
            &sample.tree,
            "display_tree",
            Some(&cat.manifest.field_strings),
        );
        let mut clip = screens::CaptionMasks::default();
        let enabled = allowed(&sample.tree, &b.hidden, &b.blocked);
        let mut uncertain = 0;
        let mut located = 0;
        for (i, n) in nodes.iter().enumerate() {
            let ink = &sample.plan.info[i];
            if !n.visible || ink.external || ink.stencil.is_some() || ink.opacity <= 0. {
                continue;
            }
            let Some(parent) = n.parent else { continue };
            if n.clip {
                if let Some(c) = w.clips.get(&n.symbol)
                    && n.total != 0
                    && n.total as usize != c.len()
                {
                    a.note(
                        "timeline_gap",
                        "",
                        &format!("#{} {}/{}", n.symbol, n.total, c.len()),
                        0,
                        1,
                    );
                }
                continue;
            }
            if let Some(line) = fields.get_mut(&i) {
                let status = if ink.masks.is_empty() {
                    "recorded_text"
                } else if clip.apply(line, w, &sample.tree, &sample.plan, &enabled, i) {
                    "rectangular_text_clip"
                } else {
                    "unsupported_text_clip"
                };
                a.note(status, "", &format!("#{}", n.symbol), 0, 1);
            } else if w.captions.contains_key(&n.symbol) && ink.masks.is_empty() {
                a.note(
                    "localized_font_fallback",
                    "",
                    &format!("#{}", n.symbol),
                    0,
                    1,
                );
            } else if !w.shapes.contains_key(&n.symbol) {
                *unmatched.entry(n.symbol).or_default() += 1;
            } else {
                let p = &nodes[parent];
                let symbol = (p.parent.is_some() || p.game).then_some(p.symbol);
                if w.paint_info(symbol, p.frame, n.depth, n.symbol).is_some() {
                    located += 1;
                } else {
                    uncertain += 1;
                }
            }
        }
        a.count("authored_leaf_placement", located);
        a.count("dynamic_or_other_depth", uncertain);
        for (id, n) in unmatched {
            a.note("unknown_local_shape", "", &format!("#{id}"), 0, n);
        }
        if w.map_id().is_some() && r.map_bounds.is_none() {
            a.count("map_no_bounds", 1);
        }
    }
    if let Some(t) = &mut b.audit {
        t.named_orb_shadows.clear();
    }
    b.draw_visuals(ui.ctx(), d, cat, s, &mut r);
    let screen = b.screen(
        ui.ctx(),
        d,
        Some(cat),
        s,
        r.map_bounds
            .or_else(|| d.records.iter().find_map(session::camera)),
        scene.is_some(),
    );
    out[1] = r.layers.len();
    out[2] = screen.layers.len();
    out[3] = r.captions.len() + screen.captions.len();
    out[4] = d
        .records
        .iter()
        .filter(|v| v["event"] == "screen_tree")
        .count();
    out[5] = d
        .records
        .iter()
        .filter(|v| v["event"] == "visual_tree" && v["first"] == 0)
        .count();
    if let Some(t) = b.audit.as_mut() {
        for k in &t.matches {
            a.note("movie_selected", "", k, 0, 1);
        }
        t.matches.clear();
        for id in t.raster_errors.drain(..) {
            a.note("raster_error", "", &format!("#{id}"), 0, 1);
        }
        for (sky, id, frame, total, has_leaves) in t.unresolved.drain(..) {
            a.note(
                if !has_leaves {
                    "no_visible_leaf_in_loader"
                } else if sky {
                    "sky_ambiguous_or_missing"
                } else {
                    "movie_ambiguous_or_missing"
                },
                "",
                &format!("#{id} {frame}/{total}"),
                0,
                1,
            );
        }
    }
    for actor in actors {
        let v = actor.record;
        let role = actor.role();
        let uid = v["uid"].as_u64().unwrap_or_default();
        if !s.render_actor(actor)
            || v["display_visible"] == false
            || session::display_position(v).is_none()
        {
            a.note("filtered", role, "", uid, 1);
            continue;
        }
        out[6] += 1;
        let readout = castle_telemetry_studio::animation::is_popup(v)
            && actor.popup_needs_readout(r.actor(v), s.characters);
        let (kind, extra) = if readout && v["display_number"].as_i64().is_none() {
            out[12] += 1;
            ("popup_no_number", true)
        } else if readout {
            out[13] += 1;
            ("popup_text", false)
        } else if let Some(branch) = r.actor(v) {
            if branch.is_empty() {
                out[9] += 1;
                ("empty_tree_branch", true)
            } else {
                out[7] += 1;
                out[14] += branch.len();
                ("tree_branch", false)
            }
        } else if actor.needs_live_bar() {
            out[12] += 1;
            ("unrecorded_healthbar_fill", true)
        } else if actor.effect() && actor.sprite.is_none() && actor.animation.is_some() {
            out[12] += 1;
            ("unrecorded_fx_children", true)
        } else if let Some(f) = actor.animation {
            if f.tile.blank {
                out[9] += 1;
                ("authored_blank", false)
            } else if f.estimated {
                out[8] += 1;
                ("estimated", true)
            } else {
                out[8] += 1;
                ("atlas", false)
            }
        } else if actor.sprite.is_some() {
            out[10] += 1;
            ("static_rule", true)
        } else if actor.effect() {
            out[12] += 1;
            ("unavailable_fx", true)
        } else {
            out[11] += 1;
            ("marker", true)
        };
        a.note(
            kind,
            role,
            &if extra {
                describe(actor)
            } else {
                String::new()
            },
            uid,
            1,
        );
        if role == "animal" {
            // An observed fake_shadow placement may be hidden or on its
            // blank frame. Atlas coverage alone says nothing about visibility.
            let kind = if b
                .audit
                .as_ref()
                .is_some_and(|t| t.named_orb_shadows.contains(&uid))
            {
                "orb_named_shadow"
            } else if cat.manifest.sprites.iter().any(|sp| sp.orb_shadow(v)) {
                "orb_shadow_atlas"
            } else {
                "orb_no_matching_shadow_atlas"
            };
            a.note(kind, role, &describe(actor), uid, 1);
        }
    }
    out
}
fn scan(
    file: &Path,
    dir: &Path,
    info: Arc<Info>,
    part: usize,
    indices: &[usize],
) -> Result<()> {
    let mut f = Session {
        container: container::Container::open(file)?,
        info: info.clone(),
    };
    let mut out = BufWriter::new(File::create_new(
        dir.join(format!("details-{part:03}.tsv")),
    )?);
    let mut ticks = BufWriter::new(File::create_new(dir.join(format!("ticks-{part:03}.tsv")))?);
    writeln!(
        out,
        "context\tscene\tcheck\trole\tdetail\tcount\tticks\tfirst\tlast\tfirst_uid"
    )?;
    writeln!(
        ticks,
        "context\ttick\tscene\tscene_id\tsnapshot\tflags\tnodes\tworld_layers\tscreen_layers\tcaptions\tscreen_pages\tvisual_trees\tactors\tbranch\tatlas\tblank\tstatic\tmarker\tmissing_fx\ttext_popup\tactor_layers"
    )?;
    let ctx = egui::Context::default();
    let mut b = Browser {
        audit: Some(Trace::default()),
        ..Default::default()
    };
    let s = Settings::default();
    let mut a = Tally::default();
    for (idx, &i) in indices.iter().enumerate() {
        let t = &info.ticks[i];
        if idx % 2500 == 0 {
            eprintln!("Reader {part}, index {i}, {} tick {}", t.scene(), t.tick);
        }
        if a.ctx != t.context || a.scene != t.scene() {
            a.flush(&mut out)?;
            a.ctx = t.context;
            a.scene = t.scene().to_owned();
        }
        a.tick = t.tick;
        let detail = f
            .detail(i)
            .with_context(|| format!("Context {} tick {}", t.context, t.tick))?;
        let mut row = None;
        let mut audit_output = ctx.run_ui(egui::RawInput::default(), |ui| {
            if row.is_none() {
                row = Some(frame(ui, &mut b, &s, &info, &detail, &mut a));
            }
        });
        audit_output.textures_delta.clear();
        write!(
            ticks,
            "{}\t{}\t{}\t{}\t{}\t{}",
            t.context,
            t.tick,
            clean(t.scene()),
            t.scene_id(),
            u8::from(t.snapshot.is_some()),
            t.flags()
        )?;
        for v in row.context("GUI did not run")? {
            write!(ticks, "\t{v}")?;
        }
        writeln!(ticks)?;
    }
    a.flush(&mut out)?;
    out.flush()?;
    ticks.flush()?;
    Ok(())
}
pub(crate) fn run(
    file: &Path, dir: &Path, jobs: usize, context: Option<u32>, ticks: &[u64],
    preview_differences: &[String],
) -> Result<()> {
    ensure!(
        jobs > 0 && !dir.exists(),
        "Choose a new audit directory and at least one reader"
    );
    let mut f = Session::open(file, |s| eprintln!("{s}"))?;
    // Preview is opt-in. Compare the requested exceptions with the offer
    // from the recording, then revalidate its full identity on the worker.
    if f.info.assets.is_none() {
        let progress = |s: &str| eprintln!("{s}");
        let (catalog, report) = if preview_differences.is_empty() {
            artwork::from_packs(&mut f.container, progress)?
        } else {
            let offer = artwork::PackPreview::for_open(&f.info)
                .context("There is no available pack preview for this recording.")?;
            eprintln!("{offer}");
            let mut expected = preview_differences.to_vec();
            expected.sort();
            ensure!(expected == offer.differing, "Requested preview differs from the installed pack");
            artwork::preview_from_packs(&mut f.container, &offer, progress)?
        };
        eprintln!("{}", report.summary());
        for line in &report.details { eprintln!("{line}"); }
        crate::gui::attach_catalog(&mut f.info, catalog, &report);
    }
    let info = f.info.clone();
    let mut indices = Vec::new();
    let matching = info.ticks.iter().enumerate().filter(|(_, t)| context.is_none_or(|c| c == t.context));
    if ticks.is_empty() {
        indices.extend(matching.map(|(i, _)| i));
    } else {
        let mut by_tick: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
        for (i, t) in matching { by_tick.entry(t.tick).or_default().push(i); }
        for number in ticks {
            let hits = by_tick.get(number).with_context(|| format!("No sample for requested tick {number}"))?;
            indices.extend_from_slice(hits);
        }
    }
    ensure!(!indices.is_empty(), "No matching samples");
    let cat = info
        .assets
        .as_deref()
        .context("Open a recording with artwork")?;
    fs::create_dir(dir)?;
    if std::env::var("CT_PERF_AUDIT").as_deref() == Ok("1") {
        drop(f);
        return perf(file, dir, info, &indices);
    }
    fs::write(
        dir.join("session.json"),
        serde_json::to_vec_pretty(&info.summary())?,
    )?;
    let mut pictures = BufWriter::new(File::create_new(dir.join("images.tsv"))?);
    writeln!(pictures, "id\twidth\theight\tbytes\tsha256")?;
    for img in &cat.manifest.images {
        let bytes = cat.load(&mut f.container, &img.sha256)?;
        let (w, h) = if let Some((w, h, _)) = assets::unpack_sheet(&bytes)? {
            (w, h)
        } else {
            let image = image::load_from_memory(&bytes)?;
            (image.width(), image.height())
        };
        writeln!(
            pictures,
            "{}\t{w}\t{h}\t{}\t{}",
            clean(&img.id),
            img.length,
            img.sha256
        )?;
    }
    pictures.flush()?;
    drop(f);
    let n = indices.len().div_ceil(jobs.min(64)).max(1);
    std::thread::scope(|scope| -> Result<()> {
        let mut workers = Vec::new();
        for (part, range) in indices.chunks(n).enumerate() {
            let state = info.clone();
            workers.push(
                std::thread::Builder::new()
                    .spawn_scoped(scope, move || scan(file, dir, state, part, range))?,
            );
        }
        for w in workers {
            w.join().map_err(|_| anyhow::anyhow!("Reader exited"))??;
        }
        Ok(())
    })?;
    fs::write(
        dir.join("complete.txt"),
        format!("{} audited ticks\n", indices.len()),
    )?;
    Ok(())
}

#[test]
#[ignore = "Needs CT_FLASH_SECTION set to the level19 excerpt 4455-4465 from the 113856 vanilla capture"]
fn selected_death_flashes() {
    let path = std::path::PathBuf::from(std::env::var_os("CT_FLASH_SECTION").unwrap());
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("render");
    run(&path, &out, 1, None, &[], &[]).unwrap();
    let ticks = std::fs::read_to_string(out.join("ticks-000.tsv")).unwrap();
    assert_eq!(ticks.lines().count(), 12);
    for row in ticks.lines().skip(1) {
        let fields: Vec<_> = row.split('\t').collect();
        assert_eq!(fields[17], "0");
    }
    let details = std::fs::read_to_string(out.join("details-000.tsv")).unwrap();
    let flash: Vec<_> = details
        .lines()
        .filter(|l| l.contains("\tempty_tree_branch\tenemy\t") && l.ends_with("\t1165"))
        .map(|l| l.split('\t').nth(7).unwrap())
        .collect();
    assert_eq!(flash, ["4457", "4461", "4464"]);
}


// Testing builds only. CT_PERF_AUDIT=1 audit-render FILE --output DIR --ticks ...
// A controlled CPU comparison, not a frame-drop counter. Force every sample
// through the real Positions UI in sequence, without a clock, audio or GPU.
fn perf(file: &Path, dir: &Path, info: Arc<Info>, indices: &[usize]) -> Result<()> {
    use crate::gui::pages::Cache;
    use std::time::Instant;

    // Separate contexts, sessions, texture handles and warm caches. The game
    // HUD stays enabled in both. Only the right-hand art library changes.
    let lane = |hud: bool| -> Result<_> {
        let ctx = egui::Context::default();
        let mut app = App::with_settings(ctx.clone(), None, false, Settings::default());
        app.info = Some(info.clone());
        app.world.open = hud;
        app.world.hud_tab = true;
        app.world.sound_tab = false;
        let reader = Session {
            container: container::Container::open(file)?,
            info: info.clone(),
        };
        Ok((ctx, app, reader, Cache::default()))
    };
    let mut lanes = [lane(false)?, lane(true)?];
    let probe = egui::Context::default();
    let input = || egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1360., 860.))),
        ..Default::default()
    };
    // Compare painted player controls, including changing wheel values,
    // against controls built from the completed viewport for this very tick.
    fn controls(output: &egui::FullOutput) -> Vec<&str> {
        output.shapes.iter().filter_map(|s| {
            let egui::Shape::Text(t) = &s.shape else { return None };
            let text = t.galley.text();
            (text.starts_with('P') && (text.contains(" · Item wheel #")
                || text.ends_with(" · Name tag"))).then_some(text)
        }).collect()
    }
    let mut out = BufWriter::new(File::create_new(dir.join("perf.tsv"))?);
    writeln!(out, "index\tcontext\ttick\tscene\tgap\tsource_us\thud\tdecode_us\tpages_us\tui_us\tmesh_us\ttotal_us\tpasses\tpanel\twheels\ttags\texpected_wheels\texpected_tags\trow_mismatch\tpause\tpause_list\tpause_fallback")?;
    for (n, &idx) in indices.iter().enumerate() {
        let t = &info.ticks[idx];
        // Compare to the adjacent recorded sample, never the preceding
        // requested tick, which can be a deliberate seek or repeated sample.
        let previous = idx.checked_sub(1).map(|i| &info.ticks[i]).filter(|p| {
            p.context == t.context && p.scene_id() == t.scene_id() && p.scene() == t.scene()
        });
        let gap = previous.and_then(|p| t.tick.checked_sub(p.tick)?.checked_sub(1))
            .map(|v| v.to_string()).unwrap_or_default();
        let us = previous.filter(|_| info.frequency > 0)
            .and_then(|p| t.qpc.checked_sub(p.qpc))
            .map(|v| (u128::from(v) * 1_000_000 / u128::from(info.frequency)).to_string())
            .unwrap_or_default();
        // Alternate order so neither lane always benefits from a hot file.
        for hud in [n % 2, 1 - n % 2] {
            let (ctx, app, reader, cache) = &mut lanes[hud];
            if app.context != t.context || app.indices.is_empty() {
                app.select_context(t.context);
            }
            app.cursor = app.indices.binary_search(&idx).ok().context("Missing context index")?;
            app.requested = Some(idx);
            let start = Instant::now();
            let d = reader.detail(idx)?;
            let decoded = Instant::now();
            app.textures = cache.for_tick(ctx, reader, idx, &d)?;
            app.detail = Some(d);
            let loaded = Instant::now();
            let mut passes = 0;
            let mut output = ctx.run_ui(input(), |ui| {
                passes += 1;
                app.render(ui);
            });
            let painted = Instant::now();
            // Inspect text before consuming the shapes. Do not include any
            // audit or comparison work in the frame time.
            let rows = controls(&output);
            let wheels = rows.iter().filter(|s| s.contains("Item wheel")).count();
            let tags = rows.len() - wheels;
            let mut panel = false;
            let mut pause_list = false;
            let mut fallback = false;
            for s in &output.shapes {
                if let egui::Shape::Text(text) = &s.shape {
                    let label = text.galley.text();
                    panel |= label == "HUD";
                    pause_list |= label.starts_with("Pause menu   ·");
                    fallback |= label.starts_with("Pause menu · ")
                        && label.contains("No matching screen artwork");
                }
            }
            let mut expected_wheels = String::new();
            let mut expected_tags = String::new();
            let mut mismatch = String::new();
            if hud == 1 && !app.world.pause_selected {
                let mut expected = probe.run_ui(input(), |ui| {
                    let at = (t.context, t.tick);
                    app.world.wheels.controls(ui, at, &Default::default());
                    app.world.name_tags.controls(ui, at, &Default::default());
                });
                expected.textures_delta.clear();
                let reference = controls(&expected);
                let count = reference.iter().filter(|s| s.contains("Item wheel")).count();
                expected_wheels = count.to_string();
                expected_tags = (reference.len() - count).to_string();
                mismatch = u8::from(rows != reference).to_string();
            }
            output.textures_delta.clear();
            let mesh_start = Instant::now();
            let meshes = ctx.tessellate(output.shapes, output.pixels_per_point);
            let mesh = mesh_start.elapsed();
            std::hint::black_box(&meshes);
            writeln!(out, "{idx}\t{}\t{}\t{}\t{gap}\t{us}\t{hud}\t{}\t{}\t{}\t{}\t{}\t{passes}\t{}\t{wheels}\t{tags}\t{expected_wheels}\t{expected_tags}\t{mismatch}\t{}\t{}\t{}",
                t.context, t.tick, clean(t.scene()), (decoded-start).as_micros(),
                (loaded-decoded).as_micros(), (painted-loaded).as_micros(),
                mesh.as_micros(), ((painted-start)+mesh).as_micros(),
                u8::from(panel), u8::from(t.scene() == "pause"),
                u8::from(pause_list), u8::from(fallback))?;
        }
        if n % 250 == 0 {
            out.flush()?;
            eprintln!("{} / {} paired samples", n + 1, indices.len());
        }
    }
    out.flush()?;
    fs::write(dir.join("complete.txt"), format!("{} paired samples\n", indices.len()))?;
    Ok(())
}
