//! A saved selection keeps original tick numbers. It is a derived recording,
//! never a replacement for the raw capture. Only the selected gameplay spans
//! are read. Stateful fields are rebased against the already verified index.
use super::{Container, Info, Model, Record, Session, Tick, visit_rng};
use crate::{
    compact::Blocks,
    container::{MAX_FRAME, Writer},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{BufWriter, Write},
    path::Path,
};

#[derive(Default)]
struct Used {
    scenes: BTreeSet<String>,
    roles: BTreeSet<String>,
    actors: BTreeSet<u64>,
    roots: BTreeMap<(u64, u64), BTreeSet<u64>>,
    names: BTreeSet<u32>,
    rebased: BTreeSet<u64>,
    // Only exact duplicate script archives can be omitted from the artwork.
    linked: BTreeSet<(String, String, String, String)>,
}

// Both paths use the same rebasing logic. A Log can copy entire indexed
// ranges. The direct Demo projector consumes owned rows without a JSON
// encode/decode cycle or an intermediate recording.
enum Selected<'a> {
    Original(&'a [u8]),
    Row(Value),
}

#[derive(Clone, Copy, PartialEq)]
enum Target {
    Log,
    LinkedLog(crate::reference::Select),
    StagedDemo,
    Demo,
}

#[derive(serde::Deserialize)]
struct Entity<'a> {
    event: &'a str,
    uid: Option<u64>,
    role: Option<&'a str>,
    frame: Option<u64>,
    frames: Option<u64>,
    body_frame: Option<u64>,
    child_frame: Option<u64>,
    attrs: Option<Delta>,
}

#[derive(serde::Deserialize)]
struct Delta {
    names: Option<serde::de::IgnoredAny>,
    #[serde(default)]
    changes: Vec<ChangeId>,
}

// Only the first element of an indexed attribute tuple is its dictionary ID.
// Removal, numeric and string/reference changes have 1, 4 and 6 elements.
#[derive(serde::Deserialize)]
struct ChangeId(
    u32,
    #[serde(default)] serde::de::IgnoredAny,
    #[serde(default)] serde::de::IgnoredAny,
    #[serde(default)] serde::de::IgnoredAny,
    #[serde(default)] serde::de::IgnoredAny,
    #[serde(default)] serde::de::IgnoredAny,
);

impl Used {
    fn pose(&mut self, role: Option<&str>, root: Option<(u64, u64)>, step: Option<u64>) {
        if let Some(role) = role && !self.roles.contains(role) {
            self.roles.insert(role.into());
        }
        if let Some(pair) = root {
            self.roots.entry(pair).or_default().insert(step.unwrap_or(1));
        }
    }

    // Location spans contain only complete lines accepted during indexing.
    // Native rows keep event first. Converted rows, escaped keys and unusual
    // field types still work via serde or the full-value path below.
    fn unchanged(&mut self, line: &[u8], artwork: bool, metadata: bool) -> bool {
        if let Some(rest) = line.strip_prefix(b"{\"event\":\"")
            && let Some(end) = memchr::memchr(b'"', rest)
            && !rest[..end].contains(&b'\\')
            && &rest[..end] != b"entity"
            // Converted input may repeat the event key, even with escapes.
            // Match the indexer's last-key semantics on ambiguous records.
            && memchr::memchr(b'\\', &rest[end + 1..]).is_none()
            && memchr::memmem::find(&rest[end + 1..], b"\"event\"").is_none()
        {
            return true;
        }
        let Ok(e) = serde_json::from_slice::<Entity<'_>>(line) else { return false };
        if e.event != "entity" { return true; }
        let uid = e.uid.unwrap_or_default();
        if metadata && uid != 0 && !self.actors.contains(&uid) {
            return false;
        }
        if let Some(a) = e.attrs {
            // The first sample needs a baseline. A later change may still
            // reference an ID named before the cut and unused until now.
            if !self.rebased.contains(&uid) || a.names.is_some()
                || a.changes.iter().any(|id| !self.names.contains(&id.0))
            {
                return false;
            }
        }
        if artwork {
            if uid != 0 { self.actors.insert(uid); }
            self.pose(e.role, e.frames.zip(e.frame), e.body_frame.or(e.child_frame));
        }
        true
    }
}

fn events(
    c: &mut Container,
    info: &Info,
    ticks: &[Tick],
    target: Target,
    artwork: bool,
    progress: &mut impl FnMut(&str),
    mut emit: impl FnMut(Selected<'_>) -> Result<()>,
) -> Result<Used> {
    let mut used = Used::default();
    let ctx = ticks[0].context;
    let mut header = info
        .metadata
        .iter()
        .find(|m| m["event"] == "session")
        .context("Missing recording header")?
        .clone();
    if let Some(obj) = header.as_object_mut() {
        obj.remove("compact_copy");
    }
    header["selection"] = json!({"version":1,"context":ctx,"first":ticks[0].tick,"last":ticks.last().unwrap().tick,
    "first_qpc":ticks[0].qpc,"last_qpc":ticks.last().unwrap().qpc,
    "ticks":ticks.len(),"source_closed":info.closed,"source_rng_clean":info.rng_clean,
    "attribute_baselines":"at_first_sample","metadata":"carried_on_first_use","rng_checkpoint":"indexed_state_at_cut"});
    let equipment = info.analysis.equipment.baseline(ctx, ticks[0].tick);
    if !equipment.is_empty() {
        header["selection"]["equipment"] = Value::Array(equipment);
    }
    emit(Selected::Row(header))?;
    let metadata = !info.entity_metadata.is_empty();
    let plain = !artwork && !metadata && info.attributes.samples == 0;
    let mut spans = Vec::new();
    let mut bytes = Vec::new();
    for (i, t) in ticks.iter().enumerate() {
        if i.is_multiple_of(300) {
            progress(&format!("Exporting tick {} of {}…", i + 1, ticks.len()));
            c.load.check()?;
        }
        if !used.scenes.contains(t.scene()) {
            used.scenes.insert(t.scene().to_string());
        }
        let mut budget = usize::MAX;
        t.locations.json.runs_into(&info.extra_ranges, &mut budget, &mut spans)?;
        for span in &spans {
            bytes.clear();
            c.append_stream(0, span.offset, span.length as usize, &mut bytes)?;
            if target != Target::Demo && (plain || t.entities == 0) {
                emit(Selected::Original(&bytes))?;
                continue;
            }
            let mut start = 0;
            let mut pending = 0;
            for end in memchr::memchr_iter(b'\n', &bytes) {
                let line = &bytes[start..=end];
                let at = start;
                start = end + 1;
                if target != Target::Demo && used.unchanged(line, artwork, metadata) {
                    continue;
                }
                // Coalesce adjacent original rows, but always emit them
                // before the baseline or rewritten row that follows.
                if pending < at { emit(Selected::Original(&bytes[pending..at]))?; }
                pending = start;
                let mut v: Value = serde_json::from_slice(line)?;
                if v["event"] != "entity" {
                    if target == Target::Demo { emit(Selected::Row(v))?; }
                    else { emit(Selected::Original(line))?; }
                    continue;
                }
                let uid = v["uid"].as_u64().unwrap_or_default();
                if artwork {
                    used.pose(v["role"].as_str(), v["frames"].as_u64().zip(v["frame"].as_u64()),
                        v["body_frame"].as_u64().or_else(|| v["child_frame"].as_u64()));
                }
                let first_actor = (metadata || artwork) && uid != 0 && used.actors.insert(uid);
                if first_actor && metadata {
                    // The game sends appearance and input mappings on change only.
                    // Carry exactly the current value, never an earlier timeline.
                    for part in 0..3 {
                        let Some(history) = info.entity_metadata.get(&(ctx, uid, part)) else {
                            continue;
                        };
                        let pos = history.partition_point(|(tick, _)| *tick <= t.tick);
                        if let Some(&(source, loc)) = pos.checked_sub(1).map(|j| &history[j])
                            && source < t.tick
                        {
                            let mut seed: Value = serde_json::from_slice(
                                c.metadata(loc.offset, loc.length as usize)?)?;
                            seed["selection_baseline"] = true.into();
                            seed["tick"] = t.tick.into();
                            seed["qpc"] = v["qpc"].clone();
                            if let Some(map) = seed.as_object_mut() {
                                map.remove("seq");
                            }
                            emit(Selected::Row(seed))?;
                        }
                    }
                }
                if !v["attrs"].is_null() {
                    info.attributes.selection_attrs(
                        &mut v,
                        &mut used.names,
                        used.rebased.insert(uid),
                    )?;
                } else if target != Target::Demo {
                    emit(Selected::Original(line))?;
                    continue;
                }
                emit(Selected::Row(v))?;
            }
            ensure!(start == bytes.len(), "Incomplete selected gameplay row");
            if pending < start { emit(Selected::Original(&bytes[pending..]))?; }
        }
    }
    // Retain only source identifiers needed by this selection. Never attach
    // scripts for scenes outside the selected range.
    let scenes: BTreeSet<_> = used.scenes.iter().map(|v| v.to_ascii_lowercase()).collect();
    for item in &info.metadata {
        let (event, key) = match item["event"].as_str() {
            Some("art_source")
                if item["scene"]
                    .as_str()
                    .is_some_and(|n| scenes.contains(&n.to_ascii_lowercase())) =>
            {
                ("art_source", "scene")
            }
            Some("actor_source")
                if matches!(
                    item["pak"].as_str(),
                    Some("main" | "player" | "player_new" | "fx")
                ) =>
            {
                ("actor_source", "pak")
            }
            _ => continue,
        };
        if let Some(hash) = item["sha256"]
            .as_str()
            .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            let mut source = json!({"event":event,"sha256":hash});
            source[key] = item[key].clone();
            emit(Selected::Row(source))?;
        }
    }
    // Both Demo formats omit recorded script events. Never materialize
    // megabytes of hex only to discard them in the Demo filter.
    if matches!(target, Target::Log | Target::LinkedLog(_)) {
        ensure!(!info.recorded_scripts.missing_selection_code(&scenes),
            "This range includes unavailable linked code. Install the matching playback packs and reopen the Log.");
        let mut linker = match target {
            Target::LinkedLog(choice) if !info.recorded_scripts.scripts.is_empty() =>
                Some(crate::artwork::scripts::Linker::for_choice(info, choice)),
            _ => None,
        };
        for (key, archive) in &info.recorded_scripts.scripts {
            let stem = key.strip_suffix(&format!("@{}", archive.pak_sha256)).unwrap_or(key);
            if stem == "main" || scenes.contains(stem) {
                let linked;
                let archive = if let Some(packed) = linker.as_mut().and_then(|l| l.pack(stem, archive)) {
                    used.linked.insert(script_id(stem, archive));
                    linked = crate::artwork::scripts::Archive { packed, ..archive.clone() };
                    &linked
                } else { archive };
                for part in crate::artwork::scripts::rows(key, archive) {
                    emit(Selected::Row(part))?;
                }
            }
        }
        for gap in info.recorded_scripts.gap_rows(&scenes) {
            emit(Selected::Row(gap))?;
        }
        if matches!(target, Target::LinkedLog(_)) {
            if used.linked.is_empty() {
                progress("No smaller verified script links available. Kept the original script data.");
            } else {
                progress(&format!("Linked {} gameplay blocks. Reading them requires the matching playback packs.", used.linked.len()));
            }
        }
    }
    emit(Selected::Row(json!({
        "event":"stopped", "stop_reason":"selection_export", "selection_ticks":ticks.len()
    })))?;
    Ok(used)
}

struct RngOut<'a, W: Write> {
    dest: Blocks<'a, W>,
    seq: u64,
    counts: [u64; 3],
}
impl<W: Write> RngOut<'_, W> {
    fn put(&mut self, r: &Record) -> Result<()> {
        let mut raw = [0u8; 128];
        self.seq += 1;
        match r.kind {
            3 => self.counts[0] += 1,
            5 => self.counts[1] += 1,
            4 => self.counts[2] += 1,
            _ => (),
        }
        for (chunk, v) in raw[..32]
            .as_chunks_mut::<8>()
            .0
            .iter_mut()
            .zip([self.seq, r.qpc, r.tick, r.call])
        {
            chunk.copy_from_slice(&v.to_le_bytes());
        }
        for (chunk, v) in raw[32..].as_chunks_mut::<4>().0.iter_mut().zip(
            [r.kind, r.flags, r.context, r.thread]
                .into_iter()
                .chain(r.d),
        ) {
            chunk.copy_from_slice(&v.to_le_bytes());
        }
        self.dest.append(&raw)
    }
    fn checkpoint(&mut self, s: &crate::rng::State, qpc: u64) -> Result<()> {
        let mut r = Record::parse(&[0; 128])?;
        r.qpc = qpc;
        r.kind = 1;
        r.d[0] = s.index as u32;
        r.d[6] = 624;
        self.put(&r)?;
        r.kind = 2;
        for (i, words) in s.words.chunks(19).enumerate() {
            r.d = [0; 20];
            r.d[0] = (i * 19) as u32;
            r.d[1..=words.len()].copy_from_slice(words);
            self.put(&r)?;
        }
        Ok(())
    }
    fn end(&mut self, qpc: u64, clean: bool) -> Result<()> {
        let mut r = Record::parse(&[0; 128])?;
        r.kind = 8;
        r.qpc = qpc;
        if !clean {
            r.flags = 256;
        }
        for (i, n) in self.counts.iter().enumerate() {
            r.d[i * 2] = *n as u32;
            r.d[i * 2 + 1] = (*n >> 32) as u32;
        }
        self.put(&r)?;
        self.dest.flush()
    }
}
fn rng(
    c: &mut Container,
    info: &Info,
    ticks: &[Tick],
    writer: &mut Writer<impl Write>,
) -> Result<()> {
    if info.rng_bytes < 64 {
        return Ok(());
    }
    let mut start = u64::MAX;
    let mut end = 0;
    let mut spans = Vec::new();
    for t in ticks {
        let mut budget = usize::MAX;
        t.locations.rng.runs_into(&info.extra_ranges, &mut budget, &mut spans)?;
        for span in &spans {
            start = start.min(span.offset);
            end = end.max(span.offset + u64::from(span.length));
        }
    }
    let mut out = RngOut {
        dest: Blocks::new(writer, 2),
        seq: 0,
        counts: [0; 3],
    };
    out.dest.append(&c.read_stream(1, 0, 64)?)?;
    if start >= end {
        return out.end(ticks[0].qpc, info.rng_clean);
    }
    // Only include the state at the cut. Do not copy earlier rolls into the clip.
    let i = info.anchors.partition_point(|o| *o < start);
    let mut model = Model::default();
    if i > 0 {
        let pos = info.anchors[i - 1];
        visit_rng(c, pos, (start - pos) / 128, |off, r| {
            model.consume(&r, off);
            Ok(())
        })?;
    }
    let first = ticks[0].tick;
    let last = ticks.last().unwrap().tick;
    let mut qpc = 0;
    visit_rng(c, start, (end - start) / 128, |off, mut r| {
        if off == start
            && let Some(s) = &model.state
            && model
                .last_seq
                .is_some_and(|v| v.checked_add(1) == Some(r.seq))
        {
            out.checkpoint(s, r.qpc)?;
        }
        model.consume(&r, off);
        qpc = r.qpc;
        if r.kind == 8 {
            return Ok(());
        }
        if r.flags & 1 == 0 || r.context != ticks[0].context || !(first..=last).contains(&r.tick) {
            // The MT state is global. Intervening seeds, state chunks and
            // raw draws are needed for continuity. Keep them unscoped.
            if !(1..=4).contains(&r.kind) {
                return Ok(());
            }
            r.flags &= !1;
            r.context = 0;
            r.tick = 0;
        }
        out.put(&r)
    })?;
    out.end(qpc, info.rng_clean && model.warnings.is_empty())
}

fn script_id(stem: &str, doc: &crate::artwork::scripts::Archive) -> (String, String, String, String) {
    (stem.to_ascii_lowercase(), doc.pak_sha256.clone(), doc.swf_sha256.clone(), doc.action_sha256.clone())
}

// Keep entire vector libraries for visited scenes (the inspector can still
// preview every shape), but only the raster sheets needed for recorded poses.
// A shared PNG is copied exactly once and is never transcoded.
fn artwork(
    c: &mut Container,
    cat: &crate::assets::Catalog,
    used: &Used,
    ctx: u32,
    w: &mut Writer<impl Write + std::io::Seek>,
) -> Result<()> {
    let src = &cat.manifest;
    let mut m = crate::assets::Manifest {
        version: src.version,
        field_strings: src.field_strings.clone(),
        movies: src.movies.clone(),
        fx_bounds: src.fx_bounds.clone(),
        fx_frames: src.fx_frames,
        ..Default::default()
    };
    for (key, archive) in &src.scripts {
        if !used.linked.is_empty() && used.linked.contains(&script_id(key, archive)) {
            continue;
        }
        if key.eq_ignore_ascii_case("main")
            || used.scenes.iter().any(|n| n.eq_ignore_ascii_case(key))
        {
            m.scripts.insert(key.clone(), archive.clone());
        }
    }
    let mut sheets = BTreeSet::new();
    for scene in &src.scenes {
        if used.scenes.contains(&scene.name) {
            m.scenes.push(scene.clone());
            sheets.extend(scene.layers.iter().map(|layer| layer.image.clone()));
        }
    }
    let mut remap = BTreeMap::new();
    for rule in &src.sprites {
        let selector = |k: &str| rule.properties.get(k).and_then(Value::as_u64);
        if !used.roles.contains(&rule.role)
            || (!rule.scene.is_empty() && !used.scenes.contains(&rule.scene))
            || selector("@context").is_some_and(|n| n != u64::from(ctx))
            || selector("@uid").is_some_and(|n| !used.actors.contains(&n))
            || selector("@frames")
                .zip(selector("@frame"))
                .is_some_and(|pair| !used.roots.contains_key(&pair))
        {
            continue;
        }
        let mut rule = rule.clone();
        sheets.insert(rule.image.clone());
        if let Some(index) = rule.animation {
            rule.animation = *remap.entry(index).or_insert_with(|| {
                let film = &src.animations[index];
                let mut kept = crate::animation::Animation {
                    total: film.total,
                    ..Default::default()
                };
                for (&frame, pose) in &film.poses {
                    let Some(steps) = used.roots.get(&(u64::from(film.total), u64::from(frame)))
                    else {
                        continue;
                    };
                    let mut p = pose.clone();
                    let keep = |step: u16| steps.contains(&u64::from(step));
                    p.tiles.retain(|key, _| keep(*key as u16));
                    if p.tiles.is_empty() {
                        continue;
                    }
                    p.left_buttons.retain(|step, _| keep(*step));
                    p.bursts.retain(|step, _| keep(*step));
                    p.cycles.retain(|step, _| keep(*step));
                    p.layers.retain(|step, _| keep(*step));
                    p.popup_palette.retain(|id, _| {
                        id.split_once('/').is_some_and(|(ct, u)| {
                            ct.parse::<u32>() == Ok(ctx)
                                && u.parse::<u64>().is_ok_and(|u| used.actors.contains(&u))
                        })
                    });
                    for tile in p
                        .tiles
                        .values()
                        .chain(p.left_buttons.values())
                        .chain(p.bursts.values().flatten())
                        .chain(p.layers.values().flatten().flat_map(|l| l.images.values()))
                    {
                        sheets.insert(tile.sheet.clone());
                    }
                    kept.poses.insert(frame, p);
                }
                if kept.poses.is_empty() {
                    None
                } else {
                    let dest = m.animations.len();
                    m.animations.push(kept);
                    Some(dest)
                }
            });
        }
        m.sprites.push(rule);
    }
    let mut pos = 0u64;
    let mut seen = BTreeMap::new();
    let mut hashes = Vec::new();
    for img in src.images.iter().filter(|img| sheets.contains(&img.id)) {
        let mut img = img.clone();
        img.offset = *seen.entry(img.sha256.clone()).or_insert_with(|| {
            let off = pos;
            pos += img.length;
            hashes.push(img.sha256.clone());
            off
        });
        m.images.push(img);
    }
    m.validate()?;
    w.manifest(&m)?;
    let mut dest = Blocks::new(w, 3);
    for hash in hashes {
        dest.append(&cat.load(c, &hash)?)?;
    }
    dest.flush()
}

pub(super) fn selected_ticks(info: &Info, ctx: u32, first: u64, last: u64) -> Result<&[Tick]> {
    ensure!(first <= last, "Left endpoint must precede or equal the right endpoint");
    let locate = |tick| {
        info.ticks.binary_search_by_key(&(ctx, tick), |t| (t.context, t.tick))
            .map_err(|_| anyhow::anyhow!("Tick {tick} is absent from context {ctx}"))
    };
    Ok(&info.ticks[locate(first)?..=locate(last)?])
}

impl Session {
    pub(crate) fn visit_demo_selection(
        &mut self, ctx: u32, first: u64, last: u64,
        progress: &mut impl FnMut(&str),
        mut emit: impl FnMut(Value) -> Result<()>,
    ) -> Result<()> {
        let ticks = selected_ticks(&self.info, ctx, first, last)?;
        events(&mut self.container, &self.info, ticks, Target::Demo, false, progress, |row| {
            match row {
                Selected::Row(v) => emit(v),
                Selected::Original(_) => unreachable!("Demo projection requires parsed rows"),
            }
        })?;
        Ok(())
    }

    pub fn export_selection(
        &mut self,
        ctx: u32,
        first: u64,
        last: u64,
        output: &Path,
        progress: impl FnMut(&str),
    ) -> Result<u64> {
        self.save_range(ctx, first, last, output, Target::Log, progress).map(|r| r.0)
    }

    /// Opt in to a dependency on matching playback packs for scripts.
    pub fn export_linked_selection(
        &mut self,
        ctx: u32,
        first: u64,
        last: u64,
        output: &Path,
        progress: impl FnMut(&str),
    ) -> Result<u64> {
        self.export_linked_selection_report(ctx, first, last, output, crate::reference::Select::Auto, progress).map(|r| r.0)
    }

    /// Return the file size and the number of linked gameplay blocks.
    pub fn export_linked_selection_report(
        &mut self, ctx: u32, first: u64, last: u64, output: &Path,
        choice: crate::reference::Select, progress: impl FnMut(&str),
    ) -> Result<(u64, usize)> {
        self.save_range(ctx, first, last, output, Target::LinkedLog(choice), progress)
    }

    pub(crate) fn stage_demo_selection(
        &mut self,
        ctx: u32,
        first: u64,
        last: u64,
        output: &Path,
        progress: impl FnMut(&str),
    ) -> Result<u64> {
        self.save_range(ctx, first, last, output, Target::StagedDemo, progress).map(|r| r.0)
    }

    fn save_range(
        &mut self,
        ctx: u32,
        first: u64,
        last: u64,
        output: &Path,
        target: Target,
        mut progress: impl FnMut(&str),
    ) -> Result<(u64, usize)> {
        ensure!(
            !output.exists(),
            "Choose a new filename. An existing recording cannot be replaced"
        );
        let info = &self.info;
        let for_demo = target == Target::StagedDemo;
        let ticks = selected_ticks(info, ctx, first, last)?;
        let folder = output
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut file = tempfile::Builder::new()
            .prefix(".cct-selection-")
            .tempfile_in(folder)?;
        let stream = BufWriter::new(file.as_file_mut());
        // The user approved a different MAIN for local viewing only. A
        // selection retains the recording's original fingerprints instead.
        // Auto-loaded pack artwork is a local cache and can be regenerated.
        let shareable = info.assets.as_deref().filter(|cat| cat.pack_preview.is_none()
            && (!for_demo || self.container.lengths[2] > 0));
        ensure!(!for_demo || self.container.lengths[2] == 0 || shareable.is_some(),
            "Load the matching artwork before saving a Demo selection.");
        let mut writer = if shareable.is_some() {
            Writer::with_assets(stream)?
        } else {
            Writer::new(stream)?
        };
        let used = {
            let mut dest = Blocks::new(&mut writer, 1);
            let mut line = Vec::new();
            let used = events(&mut self.container, info, ticks, target, shareable.is_some(),
                &mut progress, |event| match event {
                    Selected::Original(bytes) => dest.append(bytes),
                    Selected::Row(v) => {
                        line.clear();
                        serde_json::to_writer(&mut line, &v)?;
                        ensure!(line.len() < MAX_FRAME, "Selected record is too large to encode safely");
                        line.push(b'\n');
                        dest.append(&line)
                    }
                })?;
            dest.flush()?;
            used
        };
        if !for_demo {
            progress("Saving selected RNG calls and initial state…");
            rng(&mut self.container, info, ticks, &mut writer)?;
        }
        if let Some(cat) = shareable {
            progress("Packing selected scene artwork…");
            artwork(&mut self.container, cat, &used, ctx, &mut writer)?;
        }
        writer.finish()?.flush()?;
        let len = file.as_file().metadata()?.len();
        file.persist_noclobber(output)
            .context("Could not save selection")?;
        Ok((len, used.linked.len()))
    }
}

#[test]
fn direct_selection_matches_a_full_index_with_shared_history() -> Result<()> {
    use crate::container::LoadControl;

    let dir = tempfile::tempdir()?;
    let input = dir.path().join("source.cctlog");
    let mut writer = Writer::new(std::fs::File::create(&input)?)?;
    for row in [
        json!({"event":"session","schema":1,"qpc_frequency":1000,"pid":0}),
        // The global dictionary entry was defined by a different context.
        json!({"event":"entity","context":9,"tick":1,"uid":2,"attrs":{"reset":true,"count":1,
            "names":[[1,"health"]],"changes":[[1,1,4,90]]}}),
        json!({"event":"appearance","context":8,"tick":3,"uid":2,"properties":{"name":"green"}}),
        json!({"event":"entity","context":8,"tick":3,"uid":2,"attrs":{"reset":true,"count":1,"changes":[[1,1,4,50]]}}),
        json!({"event":"tick_end","context":8,"tick":3,"qpc":30}),
        json!({"event":"entity","context":8,"tick":7,"uid":2,"attrs":{"count":1,"changes":[]}}),
        json!({"event":"sound","context":8,"tick":7,"qpc":68}),
        json!({"event":"tick_end","context":9,"tick":7,"qpc":69,"scene":"foreign"}),
        json!({"event":"tick_end","context":8,"tick":7,"qpc":70,"scene":"cut","ping_ms":[0,42,null,0],"ping_local":[true,false,null,false]}),
        json!({"event":"tick_end","context":8,"tick":10,"qpc":100}),
        json!({"event":"stopped"}),
    ] {
        writer.frame(1, format!("{row}\n").as_bytes())?;
    }
    // The selected tick must inherit the state before its first RNG boundary.
    let mut rng = [0u8; 64 + 4 * 128];
    rng[..8].copy_from_slice(b"CCTRNG01");
    rng[8] = 1;
    rng[12] = 128;
    rng[16..24].copy_from_slice(&1000u64.to_le_bytes());
    for (i, kind) in [4, 6, 7, 8].into_iter().enumerate() {
        let r = &mut rng[64 + i * 128..];
        r[0] = (i + 1) as u8;
        r[32] = kind;
        match kind {
            4 => r[56..60].copy_from_slice(&624u32.to_le_bytes()),
            6 | 7 => {
                r[16] = 7;
                r[36] = 1;
                r[40] = 8;
                r[48..52].copy_from_slice(&624u32.to_le_bytes());
            }
            _ => r[64] = 1, // One seed in the original stream.
        }
    }
    writer.frame(2, &rng)?;
    drop(writer.finish()?);

    let load = LoadControl::default();
    let mut direct = Session::open_for_selection(&input, 8, 7, 7, &load, |_| {})?;
    assert_eq!(direct.info.contexts, [8]);
    assert_eq!(direct.info.ticks.len(), 1);
    assert!(direct.info.fields.is_empty() && direct.info.audio.is_empty());
    assert!(direct.info.rng_clean);
    let actual = dir.path().join("direct.cctlog");
    let expected = dir.path().join("timeline.cctlog");
    direct.export_selection(8, 7, 7, &actual, |_| {})?;
    Session::open(&input, |_| {})?.export_selection(8, 7, 7, &expected, |_| {})?;
    assert_eq!(std::fs::read(&actual)?, std::fs::read(expected)?);
    let mut clip = Session::open(&actual, |_| {})?;
    let selected = clip.detail(0)?;
    let end = selected.records.iter().find(|row| row["event"] == "tick_end").unwrap();
    assert_eq!(end["ping_ms"], json!([0, 42, null, 0]));
    assert_eq!(end["ping_local"], json!([true, false, null, false]));
    assert_eq!(clip.info.verified_ticks, 2);
    assert!(clip.info.attributes.observed.contains("health"));
    assert!(clip.info.entity_metadata.contains_key(&(8, 2, 0)));
    Ok(())
}

#[test]
fn log_selection_preserves_movement_and_call_ids_across_rng_resequencing() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("source.cctlog");
    let output = dir.path().join("clip.cctlog");
    let rows = [
        json!({"event":"session","schema":1,"qpc_frequency":1000,"pid":0,
            "rng_sites":true,"movement_trace":true,"movement_limit":32,
            "projectile_contacts":true,"projectile_contact_limit":16}),
        json!({"event":"rng_site","context":2,"tick":6,"rng_call_id":19}),
        json!({"event":"tick_end","context":2,"tick":6,"qpc":60}),
        json!({"event":"rng_site","context":2,"tick":7,"qpc":65,"rng_call_id":20,
            "function":"roll","offset":13,"attribution":"actor","uid":11}),
        json!({"event":"rng_site","context":2,"tick":7,"qpc":65,"rng_call_id":21,
            "function":"roll","offset":13,"attribution":"global","uid":null,
            "actor_args":[{"index":0,"uid":12},{"index":2,"uid":11}]}),
        json!({"event":"movement_trace","context":2,"tick":7,"moves":[
            {"ordinal":1,"uid":11,"axis":"y","start_x":8,"start_y":2.00390625,"dx":0,"dy":-2,
             "end_x":8,"end_y":2,"body_y_before":-1,"body_y_after":-1,"cause":"unknown"}],
            "trace_omitted":0,"trace_truncated":false}),
        json!({"event":"call_enter","name":"f_ProjectileHit","context":2,"tick":7,"call_id":5}),
        json!({"event":"call_exit","context":2,"tick":7,"call_id":5,"return":{"value":true}}),
        json!({"event":"projectile_contact","context":2,"tick":7,"parent_call_id":5,
            "ordinal":1,"projectile_uid":22,"target_uid":12,"result":"stun"}),
        json!({"event":"tick_end","context":2,"tick":7,"qpc":70}),
        json!({"event":"stopped"}),
    ];
    let mut writer = Writer::new(std::fs::File::create(&input)?)?;
    for row in &rows {
        writer.frame(1, format!("{row}\n").as_bytes())?;
    }
    let mut rng = [0u8; 64 + 4 * 128];
    rng[..8].copy_from_slice(b"CCTRNG01");
    rng[8] = 1;
    rng[12] = 128;
    rng[16..24].copy_from_slice(&1000u64.to_le_bytes());
    for (i, r) in rng[64..].chunks_exact_mut(128).enumerate() {
        r[0] = i as u8 + 1;
        if i == 3 {
            r[32] = 8;
            r[56] = 3; // Three calls in the original.
            break;
        }
        r[8] = if i == 0 { 55 } else { 65 };
        r[16] = if i == 0 { 6 } else { 7 };
        r[24] = 19 + i as u8;
        r[32] = 5; // RandomN
        r[36] = 1 | 8 | 16 | 32;
        r[40] = 2;
        for (word, n) in [(2, 4), (3, 1), (5, 4), (7, 1), (8, 1)] {
            r[48 + 4 * word] = n;
        }
    }
    writer.frame(2, &rng)?;
    drop(writer.finish()?);
    Session::open(&input, |_| {})?.export_selection(2, 7, 7, &output, |_| {})?;
    let mut clip = Session::open(&output, |_| {})?;
    let detail = clip.detail(0)?;
    assert_eq!(detail.records, rows[3..10]);
    assert_eq!(detail.rng.len(), 2);
    for (i, r) in detail.rng.iter().enumerate() {
        assert_eq!(r["seq"], i + 1);
        assert_eq!(r["call_id"], detail.records[i]["rng_call_id"]);
        assert_eq!(r["decoded"]["draws"], 0);
        assert_eq!(r["decoded"]["result"]["value"], 0);
    }
    Ok(())
}

#[test]
fn log_selection_preserves_partial_clip_pages_and_the_selected_slot() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("source.cctlog");
    let output = dir.path().join("selection.cctlog");
    let first_page: Vec<_> = (0..12).map(|i| json!({
        "source":"advance","begin":2*i+1,"end":2*i+2,"frame":i,"after":i+1
    })).collect();
    let rows = [
        json!({"event":"session","schema":1,"qpc_frequency":1000,"demo":false,
            "clip_player":0,"clip_enemy":3,"clip_limit":128}),
        json!({"event":"clip_trace","context":2,"tick":7,"uid":12,"coverage":"partial",
            "first":0,"total":13,"trace_omitted":0,"clips":first_page}),
        json!({"event":"clip_trace","context":2,"tick":7,"uid":12,"coverage":"partial",
            "first":12,"total":13,"trace_omitted":0,"clips":[
                {"source":"receiver","begin":25,"end":26,"after":null,"actor_after":null,
                 "vm_function":111111,"vm_scope":{"clip":222222,"cookie":1,"frame":0}}
            ]}),
        json!({"event":"tick_end","context":2,"tick":7,"qpc":70}),
        json!({"event":"stopped"}),
    ];
    let mut writer = Writer::new(std::fs::File::create(&input)?)?;
    for row in &rows {
        writer.frame(1, format!("{row}\n").as_bytes())?;
    }
    drop(writer.finish()?);
    let mut source = Session::open(&input, |_| {})?;
    source.export_selection(2, 7, 7, &output, |_| {})?;
    let mut clip = Session::open(&output, |_| {})?;
    for session in [&mut source, &mut clip] {
        let header = session.info.metadata.iter().find(|v| v["event"] == "session").unwrap();
        for key in ["clip_player", "clip_enemy", "clip_limit"] {
            assert_eq!(header[key], rows[0][key]);
        }
        assert_eq!(session.detail(0)?.records, &rows[1..4]);
    }
    Ok(())
}

#[test]
fn log_selection_keeps_ordered_inputs_and_health_events_alongside_legacy_rows() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("source.cctlog");
    let output = dir.path().join("selection.cctlog");
    let rows = [
        json!({"event":"session","schema":1,"qpc_frequency":1000,"demo":false,
            "ordered_inputs":true,"input_query_limit":128}),
        json!({"event":"call_exit","context":2,"tick":7,"call_id":1}),
        json!({"event":"key_queries","context":2,"tick":7,"query_count":1,
            "returned_true":[8],"returned_false":[]}),
        json!({"event":"tick_end","context":2,"tick":7,"qpc":70}),
        json!({"event":"call_exit","context":2,"tick":8,"call_id":2,"health_event":{
            "kind":"heal","cause":"unknown","slot":1,"uid":11,"source_uid":null,
            "item_type":null,"hp_before":30,"hp_after":42,"potions_before":null,
            "potions_after":null,"potions_used_before":null,"potions_used_after":null}}),
        json!({"event":"key_queries","context":2,"tick":8,"query_count":3,
            "returned_true":[8],"returned_false":[8],"unrepresented_queries":1,
            "query_trace":[
                {"ordinal":1,"code":8,"returned":true,"slot":1,"uid":11},
                {"ordinal":2,"code":8,"returned":false,"slot":1,"uid":11},
                {"ordinal":3,"code":null,"returned":null}
            ],"trace_truncated":false,"trace_omitted":0}),
        json!({"event":"tick_end","context":2,"tick":8,"qpc":80}),
        json!({"event":"stopped"}),
    ];
    let mut writer = Writer::new(std::fs::File::create(&input)?)?;
    for row in &rows {
        writer.frame(1, format!("{row}\n").as_bytes())?;
    }
    drop(writer.finish()?);

    let mut source = Session::open(&input, |_| {})?;
    source.export_selection(2, 7, 8, &output, |_| {})?;
    let mut clip = Session::open(&output, |_| {})?;
    for session in [&mut source, &mut clip] {
        let header = session.info.metadata.iter().find(|v| v["event"] == "session").unwrap();
        assert_eq!(header["ordered_inputs"], true);
        assert_eq!(header["input_query_limit"], 128);
        // Compare the complete rows to catch reordered reads, missing nulls
        // and any accidental addition of optional fields to old records.
        assert_eq!(session.detail(0)?.records, &rows[1..4]);
        assert_eq!(session.detail(1)?.records, &rows[4..7]);
    }
    Ok(())
}

#[test]
fn unusual_event_keys_do_not_bypass_attribute_rebasing() {
    let mut used = Used::default();
    for line in [
        br#"{"event":"test","event":"entity","uid":12,"attrs":{"count":1}}"#.as_slice(),
        br#"{"event":"test","ev\u0065nt":"entity","uid":12,"attrs":{"count":1}}"#,
        br#"{"event":"ent\u0069ty","uid":12,"attrs":{"count":1}}"#,
    ] {
        assert!(!used.unchanged(line, false, false));
    }
}

#[test]
fn exported_selections_keep_the_original_main_fingerprint_without_preview_art() -> Result<()> {
    use crate::assets::{Catalog, Manifest};
    use std::sync::Arc;

    let dir = tempfile::tempdir()?;
    let original = dir.path().join("original.cctlog");
    let mut writer = Writer::new(std::fs::File::create(&original)?)?;
    let digest = "a".repeat(64);
    let mut rows = Vec::new();
    for value in [
        json!({"event":"session","schema":1,"qpc_frequency":1000}),
        json!({"event":"actor_source","pak":"main","sha256":digest}),
        json!({"event":"tick_end","context":2,"tick":7,"qpc":123,"scene":"map"}),
        json!({"event":"stopped"}),
    ] {
        serde_json::to_writer(&mut rows, &value)?;
        rows.push(b'\n');
    }
    writer.frame(1, &rows)?;
    drop(writer.finish()?);
    let mut session = Session::open(&original, |_| {})?;
    let mut catalog = Catalog::new(Manifest { version: 1, ..Default::default() });
    catalog.pack_preview = Some("Preview pack".into());
    Arc::make_mut(&mut session.info).assets = Some(Arc::new(catalog));
    let output = dir.path().join("selection.cctlog");
    session.export_selection(2, 7, 7, &output, |_| {})?;
    let selection = Session::open(&output, |_| {})?;
    assert_eq!(selection.container.lengths[2], 0);
    assert!(selection.info.assets.is_none());
    assert_eq!(selection.info.ticks[0].tick, 7);
    assert!(selection.info.metadata.iter().any(|v| {
        v["event"] == "actor_source" && v["pak"] == "main" && v["sha256"] == digest
    }));
    assert!(session.info.assets.as_ref().unwrap().pack_preview.is_some());
    Ok(())
}
