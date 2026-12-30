mod index;
mod parallel;
mod selection;
mod visuals;
pub use visuals::{VisualTypes, visual_group, visual_type};
use crate::{
    container::{Container, u32le, u64le},
    rng::{Model, Record},
};
use anyhow::{Context, Result, ensure};
use index::Builder;
pub use index::{Locations, Snapshot, Span};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Location {
    pub offset: u64,
    pub length: u32,
}
#[derive(Clone, Debug, Default)]
pub struct Tick {
    pub context: u32,
    pub tick: u64,
    pub qpc: u64,
    pub entities: u32,
    pub snapshot: Option<Arc<Snapshot>>,
    pub locations: Locations,
}
impl Tick {
    pub fn scene(&self) -> &str {
        self.snapshot.as_ref().map_or("", |s| s.scene.as_str())
    }
    pub fn scene_id(&self) -> u64 {
        self.snapshot.as_ref().map_or(0, |s| s.scene_id)
    }
    /// The selected tick's recorded difficulty. The timeline can update
    /// independently of the asynchronously loaded entity details.
    pub fn insane_mode(&self) -> Option<bool> {
        self.snapshot.as_ref().and_then(|s| s.insane_mode)
    }
    pub fn flags(&self) -> u64 {
        self.snapshot.as_ref().map_or(0, |s| s.flags)
    }
}
#[derive(Clone, Debug, Default)]
pub struct Info {
    /// First incomplete actor scan, in file order (context, tick).
    pub first_actor_timeout: Option<(u64, u64)>,
    pub references: crate::reference::Choices,
    pub analysis: crate::analysis::Index,
    pub attack_ticks: BTreeMap<u32, Vec<u64>>,
    pub audio: BTreeMap<(u32, u64), Vec<crate::audio::Cue>>,
    pub coherence: crate::rng::coherence::Coherence,
    pub context_details: BTreeMap<u32, ContextDetail>,
    pub slots: crate::slots::History,
    pub attributes: crate::attributes::Index,
    pub entity_metadata: BTreeMap<(u32, u64, u8), Vec<(u64, Location)>>,
    /// Original script bytes stay available when artwork is absent or replaced by a preview.
    pub recorded_scripts: Arc<crate::artwork::scripts::Recorded>,
    pub assets: Option<Arc<crate::assets::Catalog>>,
    pub preview_offer: Option<crate::artwork::PackPreview>,
    pub path: PathBuf,
    pub ticks: Vec<Tick>,
    pub extra_ranges: Vec<Span>,
    pub contexts: Vec<u32>,
    pub fields: BTreeSet<String>,
    pub metadata: Vec<Value>,
    pub no_ticks_reason: Option<String>,
    pub warnings: Vec<String>,
    pub counts: BTreeMap<String, u64>,
    pub frequency: u64,
    pub json_bytes: u64,
    pub rng_bytes: u64,
    pub artwork_bytes: u64,
    pub projectile_samples: u64,
    pub effect_samples: BTreeMap<String, u64>,
    pub visual_types: VisualTypes,
    pub verified_draws: u64,
    pub verified_ticks: u64,
    pub verified_checkpoints: u64,
    pub rng_clean: bool,
    /// Set from the structural end marker, independently of the game exit reason.
    pub incomplete_container: bool,
    pub closed: bool,
    pub normal_exit: bool,
    pub anchors: Vec<u64>,
    pub unscoped_rng: Vec<u64>,
    pub random_ticks: BTreeMap<u32, Vec<u64>>,
    pub unscoped_json: Vec<Location>,
}
#[derive(Clone, Debug)]
pub struct Detail {
    pub context: u32,
    pub tick: u64,
    pub records: Vec<Value>,
    pub rng: Vec<Value>,
    pub state: Option<Value>,
    pub state_phase: String,
}
pub struct Session {
    pub container: Container,
    pub info: Arc<Info>,
}
// Reuse a single path buffer during discovery. Long runs revisit the
// same fields millions of times, including the same nested property names.
#[derive(Default)]
struct Fields {
    skip_discovery: bool,
    fx_seen: std::collections::HashSet<u32>,
    numeric_writes_seen: bool,
    path: String,
    names: std::collections::HashSet<String>,
}
impl Fields {
    fn observe(&mut self, event: &str, record: &Value) {
        if self.skip_discovery {
            return;
        }
        self.path.clear();
        self.path.push_str(event);
        self.visit(record, event == "entity");
    }
    fn visit(&mut self, value: &Value, actor: bool) {
        let n = self.path.len();
        match value {
            Value::Object(map) => {
                for (key, child) in map {
                    if actor && key == "attrs" {
                        continue; // the actor dictionary supplies these fields
                    }
                    self.path.push('.');
                    self.path.push_str(key);
                    self.visit(child, false);
                    self.path.truncate(n);
                }
            }
            Value::Array(items) if !items.is_empty() => {
                self.path.push_str("[]");
                for child in items.iter().take(16) {
                    self.visit(child, false);
                }
                self.path.truncate(n);
            }
            _ => {
                if !self.names.contains(self.path.as_str()) {
                    self.names.insert(self.path.clone());
                }
            }
        }
    }
}
fn visit_rng(
    container: &mut Container,
    start: u64,
    count: u64,
    mut visit: impl FnMut(u64, Record) -> Result<()>,
) -> Result<()> {
    const BLOCK: u64 = crate::container::CHUNK as u64 / 128;
    let mut bytes = Vec::new();
    for batch in (0..count).step_by(BLOCK as usize) {
        container.load.check()?;
        let offset = start + batch * 128;
        let len = (count - batch).min(BLOCK) as usize * 128;
        bytes.clear();
        container.append_stream(1, offset, len, &mut bytes)?;
        for (i, raw) in bytes.as_chunks::<128>().0.iter().enumerate() {
            visit(offset + i as u64 * 128, Record::parse(raw)?)?;
        }
    }
    Ok(())
}

/// Keep incomplete calls navigable. Missing hazard fields prevent drawing
/// a rectangle, but the call itself is still a recorded attack check.
pub fn is_attack_check(v: &Value) -> bool {
    v["event"] == "call_enter" && (v.get("hazard").is_some() ||
        matches!(v["name"].as_str(), Some("f_MeleeCheckHit" | "f_ProjectileHit"
            | "f_MagicExplosionCheckHit" | "f_ExplosionCheckHit"
            | "f_StompCheckHit" | "f_FireBurnHit")))
}

#[test]
fn incomplete_hazards_still_index_only_the_start_of_a_check() {
    for (event, name, expected) in [
        ("call_enter", "f_MagicExplosionCheckHit", true),
        ("call_exit", "f_MagicExplosionCheckHit", false),
        ("call_enter", "f_ProjectileHit", true),
        ("call_enter", "f_Damage", false),
    ] {
        assert_eq!(is_attack_check(&serde_json::json!({"event":event,"name":name})), expected);
    }
}

pub fn is_effect(role: &str) -> bool {
    matches!(
        role,
        "splash"
            | "aura"
            | "dust"
            | "boomerang_trail"
            | "explosion"
            | "magic_jump"
            | "impact"
            | "fx"
    )
}
fn difficulty(cell: &Value) -> Option<bool> {
    if cell.get("status").is_some_and(|status| status != "ok") {
        return None;
    }
    let value = &cell["value"];
    value.as_bool().or_else(|| match value.as_f64()? {
        0.0 => Some(false),
        1.0 => Some(true),
        _ => None,
    })
}

#[test]
fn difficulty_only_accepts_known_tick_values() {
    use serde_json::json;
    for (v, expected) in [
        (json!(true), true),
        (json!(1.0), true),
        (json!(0), false),
        (json!(false), false),
    ] {
        assert_eq!(difficulty(&json!({"value":v})), Some(expected));
    }
    for cell in [
        json!(null),
        json!({"value":-1}),
        json!({"status":"missing","value":false}),
        json!({"value":"true"}),
    ] {
        assert_eq!(difficulty(&cell), None);
    }
}

#[cfg(test)]
#[test]
fn cancelling_mid_index_stops_before_the_rng_pass() -> Result<()> {
    use crate::container::{LoadControl, Writer};
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("cancel.cctlog");
    let mut output = Writer::new(std::fs::File::create(&path)?)?;
    let records = b"{\"event\":\"stopped\"}\n".repeat(10_000);
    for _ in 0..11 {
        output.frame(1, &records)?;
    }
    drop(output.finish()?);
    let load = LoadControl::default();
    assert!(load.begin());
    let result = Session::open_for_load(&path, &load, |stage| {
        assert!(!stage.contains("RNG"));
        if stage.starts_with("Indexed ") {
            assert!(load.cancel());
        }
    });
    assert_eq!(result.err().unwrap().to_string(), "Loading cancelled");
    assert!(!load.finish());
    assert!(!load.active());
    assert!(load.begin() && load.finish());
    assert!(!load.cancel());
    Ok(())
}

impl Session {
    pub fn open(path: &Path, progress: impl FnMut(&str)) -> Result<Self> {
        Self::open_for_load(path, &crate::container::LoadControl::default(), progress)
    }
    pub fn open_for_load(
        path: &Path,
        load: &crate::container::LoadControl,
        mut progress: impl FnMut(&str),
    ) -> Result<Self> {
        progress("Checking container and split parts…");
        let container = Container::open_with_load(path, load)?;
        Self::from_container(path, container, progress)
    }
    /// Continue indexing a recording after checking its frame directory.
    pub fn from_container(
        path: &Path,
        container: Container,
        progress: impl FnMut(&str),
    ) -> Result<Self> {
        Self::index_container(path, container, None, progress)
    }

    /// Build an export-only index for an inclusive range, without preparing playback.
    /// Attribute dictionaries, recorded scripts and the RNG stream are shared across
    /// contexts, so the scan must still see records outside the selected ticks.
    pub fn open_for_selection(
        path: &Path,
        context: u32,
        first: u64,
        last: u64,
        load: &crate::container::LoadControl,
        mut progress: impl FnMut(&str),
    ) -> Result<Self> {
        ensure!(first <= last, "Left endpoint must precede or equal the right endpoint");
        progress("Checking container and split parts…");
        let container = Container::open_with_load(path, load)?;
        ensure!(container.clean, "Wait for the recording to close or recover the unfinished file first.");
        Self::index_container(path, container, Some((context, first, last)), progress)
    }

    fn index_container(
        path: &Path,
        mut container: Container,
        selection: Option<(u32, u64, u64)>,
        mut progress: impl FnMut(&str),
    ) -> Result<Self> {
        let playback = selection.is_none();
        let include = |context, tick| selection.is_none_or(|(ctx, first, last)| {
            context == ctx && (first..=last).contains(&tick)
        });
        let load = container.load.clone();
        let mut info = Info {
            path: path.into(),
            incomplete_container: !container.clean,
            json_bytes: container.lengths[0],
            rng_bytes: container.lengths[1],
            artwork_bytes: container.lengths[2],
            frequency: 10_000_000,
            ..Default::default()
        };
        let mut index = Builder::default();
        let mut fields = Fields { skip_discovery: !playback, ..Fields::default() };
        if container.lengths[2] > 0 {
            progress("Reading embedded artwork…");
        }
        info.assets = crate::assets::catalog(&mut container)?.map(Arc::new);
        let mut total = 0u64;

        progress("Indexing gameplay records…");
        load.check()?;
        let mut collector = crate::analysis::Collector::default();
        let mut visual_types = visuals::Collector::default();
        let mut scripts = crate::artwork::scripts::Collector::default();
        parallel::scan(&mut container, &mut fields, |offset, length, v| {
            if total.is_multiple_of(1024) { load.check()?; }
            total += 1;
            if total.is_multiple_of(100_000) {
                progress(&format!("Indexed {total} gameplay records…"));
            }
            let event = v["event"].as_str().unwrap_or("unknown");
            ensure!(event.len() <= 128, "Invalid length of event name");
            if matches!(event, "session" | "script_archive" | "script_gap" | "art_source" | "actor_source") {
                scripts.push(v);
                // Script chunks have their own Session view. Keep large binary
                // payloads out of the tick index and generic diagnostics list.
                if matches!(event, "script_archive" | "script_gap") {
                    return Ok(());
                }
            }
            if playback && event == "tick_end" && info.first_actor_timeout.is_none()
                && v["flags"].as_u64().is_some_and(|flags| flags & 16 != 0)
            {
                info.first_actor_timeout = v["context"].as_u64().zip(v["tick"].as_u64());
            }
            if playback {
                if let Some(n) = info.counts.get_mut(event) {
                    *n += 1;
                } else {
                    info.counts.insert(event.into(), 1);
                }
                if event == "entity" {
                    if v["role"] == "projectile" {
                        info.projectile_samples += 1;
                    } else if let Some(role) = v["role"].as_str().filter(|r| is_effect(r)) {
                        *info.effect_samples.entry(role.to_owned()).or_default() += 1;
                    }
                }
            }
            if event == "entity" && (playback || v.get("attrs").is_some()) {
                info.attributes.ingest(v)?;
            }
            let position = v["context"].as_u64().zip(v["tick"].as_u64());
            // The selection header carries the equipment assignment at the cut.
            if playback || event == "session" || selection.is_some_and(|(ctx, first, _)| {
                position.is_some_and(|(c, t)| c == u64::from(ctx) && t <= first)
            }) {
                collector.ingest(&mut info.analysis, &info.attributes, event, v);
            }
            if event == "session" {
                ensure!(v["schema"] == 1, "Unsupported gameplay schema");
                info.frequency = v["qpc_frequency"]
                    .as_u64()
                    .filter(|f| *f > 0)
                    .context("Invalid QPC frequency")?;
            }
            if event == "recovery"
                && let Some(msg) = v["summary"].as_str()
            {
                info.warnings.push(msg.to_owned())
            }
            if event == "stopped" {
                info.closed = true;
                info.normal_exit = v["stop_reason"] == "normal_process_exit";
            }
            if let Some((c, t)) = position {
                ensure!(c <= u32::MAX as u64, "Invalid context id");
                if selection.is_some_and(|(ctx, _, last)| c != u64::from(ctx) || t > last) {
                    return Ok(());
                }
                if playback && event == "call_enter" && is_attack_check(v) {
                    let ticks = info.attack_ticks.entry(c as u32).or_default();
                    if ticks.last() != Some(&t) {
                        ticks.push(t);
                    }
                }
                if playback && event == "sound" {
                    info.audio
                        .entry((c as u32, t))
                        .or_default()
                        .push(crate::audio::Cue::parse(v));
                }
                if playback && matches!(event, "entity" | "appearance") {
                    visual_types.observe(event, c as u32, t, v);
                }
                let loc = Location { offset, length };
                // Keep appearance and input baselines even when they predate the cut.
                if event == "appearance" || event == "input_mapping" {
                    let part = if event == "appearance" {
                        0
                    } else if v["properties"].get("start").is_some() {
                        1
                    } else {
                        2
                    };
                    if let Some(uid) = v["uid"].as_u64().filter(|v| *v != 0) {
                        let history = info
                            .entity_metadata
                            .entry((c as u32, uid, part))
                            .or_default();
                        index.push_global(history, (t, loc))?;
                    }
                }
                if !include(c as u32, t) {
                    return Ok(());
                }
                let snapshot = (event == "tick_end").then(|| {
                    (
                        v["scene"].as_str().unwrap_or(""),
                        v["scene_id"].as_u64().unwrap_or(0),
                        v["flags"].as_u64().unwrap_or(0),
                        difficulty(&v["insane_mode"]),
                    )
                });
                let tick = index.json(c as u32, t, loc, snapshot)?;
                if tick.qpc == 0 || event == "tick_end" {
                    tick.qpc = v["qpc"].as_u64().unwrap_or(0);
                }
                if event == "entity" {
                    tick.entities = tick
                        .entities
                        .checked_add(1)
                        .context("Too many entities in one tick")?;
                    if playback {
                        info.slots.observe(c as u32, t, v, loc);
                    }
                }
            } else if matches!(
                event,
                "session"
                    | "stopped"
                    | "recovery"
                    | "disabled"
                    | "hooks_installed"
                    | "startup"
                    | "diagnostic_complete"
                    | "art_source"
                    | "actor_source"
            ) {
                index.push_global(&mut info.metadata, v.take())?;
            } else if playback {
                index.push_global(&mut info.unscoped_json, Location { offset, length })?;
            }
            Ok(())
        })?;
        load.check()?;
        if !playback {
            ensure!(info.closed, "Wait for the recording to close or recover the unfinished file first.");
            ensure!(info.metadata.iter().any(|v| v["event"] == "session"), "Missing recording header");
        }
        info.recorded_scripts = Arc::new(scripts.finish());
        info.visual_types = visual_types.finish();
        for ticks in info.attack_ticks.values_mut() {
            ticks.sort_unstable();
            ticks.dedup();
        }
        progress("Checking and indexing RNG stream…");
        load.check()?;
        let mut model = Model::default();
        if info.rng_bytes > 0 {
            ensure!(info.rng_bytes >= 64, "Incomplete RNG header");
            let h = container.read_stream(1, 0, 64)?;
            ensure!(
                &h[..8] == b"CCTRNG01"
                    && u32le(&h, 8) == 1
                    && u32le(&h, 12) == 128
                    && u64le(&h, 16) == info.frequency,
                "Invalid or mismatched RNG stream header"
            );
            if let Some(meta) = info.metadata.iter().find(|m| m["event"] == "session") {
                ensure!(
                    meta["pid"].as_u64() == Some(u32le(&h, 24) as u64),
                    "RNG process identity mismatch"
                );
            }
            let count = (info.rng_bytes - 64) / 128;
            // Read complete records in blocks, including records crossing a
            // compressed frame boundary. The RNG sequence is never reordered.
            let mut kinds = [0u64; 10];
            let mut verifier = crate::rng::coherence::Verifier::new(
                info.metadata.iter().any(|v| v["selection"].is_object()),
            );
            visit_rng(&mut container, 64, count, |offset, r| {
                if (offset - 64).is_multiple_of(128 * 1024) { load.check()?; }
                if offset == 64 && r.seq != 1 {
                    model.warn("RNG stream does not begin at sequence 1");
                }
                verifier.consume(&mut info.coherence, &mut model, &r, offset);
                if playback {
                    info.analysis.observe_roll(&r);
                }
                if let Some(anchor) = model.anchor {
                    index.push_global(&mut info.anchors, anchor)?;
                }
                let kind = match r.kind {
                    1..=9 => r.kind as usize,
                    _ => 0,
                };
                if playback && kinds[kind] == 0 {
                    fields.observe(&format!("rng_{}", r.name()), &r.json());
                }
                kinds[kind] += 1;
                if r.flags & 1 != 0 {
                    if playback && r.kind == 5 {
                        let keys = info.random_ticks.entry(r.context).or_default();
                        if keys.last() != Some(&r.tick) {
                            keys.push(r.tick);
                        }
                    }
                    if include(r.context, r.tick) {
                        index.rng(r.context, r.tick, r.qpc, offset)?;
                    }
                } else if playback {
                    index.push_global(&mut info.unscoped_rng, offset)?;
                }
                let n = (offset - 64) / 128 + 1;
                if n.is_multiple_of(100_000) {
                    progress(&format!("Checked {n} RNG records…"));
                }
                Ok(())
            })?;
            for (kind, n) in kinds.into_iter().enumerate() {
                if n != 0 {
                    *info
                        .counts
                        .entry(format!("rng_{}", Record::kind_name(kind as u32)))
                        .or_default() += n;
                }
            }
            verifier.finish(&mut info.coherence, &model, info.rng_bytes);
            if !(info.rng_bytes - 64).is_multiple_of(128) {
                info.warnings
                    .push("Partial final RNG record discarded".into());
            }
            if !model.ended {
                info.warnings.push("RNG stream has no end marker".into());
            }
        }
        progress("Comparing level hashes with installed packs…");
        load.check()?;
        info.references = crate::reference::Choices::inspect(&info);
        info.fields = fields.names.into_iter().collect();
        info.verified_draws = model.checked_draws;
        info.verified_ticks = model.checked_ticks;
        info.verified_checkpoints = model.checked_states;
        for keys in info.random_ticks.values_mut() {
            keys.sort_unstable();
            keys.dedup();
        }
        info.rng_clean =
            model.clean && model.warnings.is_empty() && info.coherence.issues.is_empty();
        if !info.coherence.issues.is_empty() {
            info.warnings.push(format!(
                "RNG coherence found {} issues. See Analysis → RNG coherence.",
                info.coherence.issues.len()
            ));
        }
        info.warnings.extend(model.warnings);
        info.anchors.sort_unstable();
        info.anchors.dedup();
        progress("Ordering indexed ticks…");
        load.check()?;
        (info.ticks, info.extra_ranges, info.contexts) = index.finish();
        for history in info.entity_metadata.values_mut() {
            history.sort_by_key(|r| r.0);
        }
        if let Some((ctx, first, last)) = selection {
            load.check()?;
            selection::selected_ticks(&info, ctx, first, last)?;
            return Ok(Self { container, info: Arc::new(info) });
        }
        if info.counts.contains_key("input_mapping") {
            for name in [
                "start",
                "accept",
                "back",
                "select",
                "left",
                "up",
                "right",
                "down",
                "walk_left",
                "walk_up",
                "walk_right",
                "walk_down",
                "punch1",
                "punch2",
                "jump",
                "projectile",
                "shield",
                "magic",
                "l2",
                "r2",
            ] {
                for field in [
                    "code",
                    "before_tick",
                    "after_tick",
                    "queried_true",
                    "queried_false",
                ] {
                    info.fields
                        .insert(format!("player_inputs.buttons.{name}.{field}"));
                }
            }
            for field in ["event", "uid", "slot"] {
                info.fields.insert(format!("player_inputs.{field}"));
            }
        }
        if ["prey", "priority", "chases", "skiptarget"]
            .iter()
            .any(|k| info.attributes.observed.contains(*k))
        {
            info.fields.insert("entity.ai_role".into());
            info.fields.insert("entity.prey_target".into());
        }
        for key in info.attributes.names() {
            info.fields.insert(format!("entity.properties.{key}.value"));
        }
        if info.attributes.samples > 0 {
            info.fields.insert("entity.attribute_flags".into());
            info.fields.insert("entity.attribute_count".into());
        }
        if info.attributes.partial > 0 {
            info.warnings.push(format!(
                "{} of {} actor attribute scans were partial ({})",
                info.attributes.partial,
                info.attributes.samples,
                crate::attributes::issue_text(info.attributes.issues)
            ));
        }
        info.fields.insert("rng_state.mt_index".into());
        info.fields.insert("rng_state.words[]".into());
        for t in &info.ticks {
            load.check()?;
            let ctx = info.context_details.entry(t.context).or_default();
            ctx.indexed += 1;
            if t.entities > 0 {
                ctx.entity_ticks += 1;
            }
            if t.snapshot.is_some() {
                ctx.snapshots += 1;
            }
            if !matches!(t.scene(), "" | "lobby" | "unknown") && !ctx.levels.contains(t.scene()) {
                ctx.levels.insert(t.scene().to_owned());
            }
        }
        let incomplete_world = info.ticks.iter().filter(|t| t.flags() & 512 != 0).count();
        if incomplete_world > 0 {
            info.warnings.push(format!(
                "Animal, item, projectile or effect scan incomplete on {incomplete_world} ticks"
            ));
        }
        info.warnings.extend(container.warnings.clone());
        if info
            .metadata
            .iter()
            .any(|v| v["stop_reason"] == "low_disk_space")
        {
            info.warnings.push("Capture stopped because free disk space was low or unavailable. Later gameplay was not recorded.".into());
        }
        if !info.closed {
            info.warnings
                .push("Gameplay stream has no stopped marker".into());
        }
        if info.ticks.is_empty() {
            info.no_ticks_reason = Some(info.describe_empty_recording());
        } else if !info.counts.contains_key("camera_state") {
            info.warnings
                .push("Camera was not recorded in this session".into());
        }
        load.check()?;
        progress("Ready");
        Ok(Self {
            container,
            info: Arc::new(info),
        })
    }
    pub fn preferred_context(&self) -> u32 {
        self.info.preferred_context()
    }
    pub fn detail(&mut self, index: usize) -> Result<Detail> {
        self.sample(index, None)
    }
    /// A chart scans in a separate reader. Keep ordinary metadata expansion and
    /// targeting but avoid unrelated display trees, calls and RNG reconstruction.
    pub fn chart_detail(&mut self, index: usize, kind: &str) -> Result<Detail> {
        self.sample(index, Some(kind))
    }
    fn sample(&mut self, index: usize, filter: Option<&str>) -> Result<Detail> {
        let t = self.info.ticks.get(index).context("Tick outside session")?;
        let mut remaining = usize::MAX;
        let json_runs = t
            .locations
            .json
            .runs(&self.info.extra_ranges, &mut remaining)?;
        let rng_runs = if filter.is_some_and(|k| k != "rng") {
            Vec::new()
        } else {
            t.locations
                .rng
                .runs(&self.info.extra_ranges, &mut remaining)?
        };
        let rng_count = rng_runs
            .iter()
            .map(|s| s.length as usize / 128)
            .sum::<usize>();
        let mut records: Vec<Value> = vec![];
        let mut rng = vec![];
        rng.try_reserve_exact(rng_count)
            .context("Insufficient memory for tick RNG")?;
        let mut boundary = None;
        let mut phase = String::new();
        // A range only joins whole adjacent lines accepted by visit_json.
        // Gaps (including unscoped events) always start a separate run.
        let mut lines = Vec::new();
        lines
            .try_reserve_exact(usize::MAX - remaining - rng_count * 128)
            .context("Not enough memory to decode this tick")?;
        for run in &json_runs {
            self.container
                .append_stream(0, run.offset, run.length as usize, &mut lines)?;
        }
        let mut from = 0;
        for at in memchr::memchr_iter(b'\n', &lines) {
            records
                .try_reserve(1)
                .context("Insufficient memory for tick records")?;
            let line = &lines[from..at];
            from = at + 1;
            if let Some(key) = filter
                && let Some(raw) = line.strip_prefix(br#"{"event":""#)
                && let Some(end) = memchr::memchr(b'"', raw)
                && !match &raw[..end] {
                    b"appearance" | b"input_mapping" | b"player_name" | b"entity" => {
                        key == "entity" || key == "input"
                    }
                    b"key_queries" | b"input_state" | b"tick_end" | b"camera_state" => {
                        key == "input" || &raw[..end] == key.as_bytes()
                    }
                    event => event == key.as_bytes(),
                }
            {
                continue;
            }
            records.push(serde_json::from_slice(line)?);
        }
        drop(lines);
        let mut attribute_budget = usize::MAX;
        for record in &mut records {
            self.info.attributes.expand(record, &mut attribute_budget)?;
        }
        let entities: BTreeSet<_> = records
            .iter()
            .filter(|v| v["event"] == "entity")
            .filter_map(|v| v["uid"].as_u64())
            .collect();
        for uid in entities {
            for part in 0..3 {
                if let Some(history) = self.info.entity_metadata.get(&(t.context, uid, part)) {
                    let end = history.partition_point(|(tick, _)| *tick <= t.tick);
                    if let Some((_, loc)) = end.checked_sub(1).map(|i| history[i])
                        && !json_runs.iter().any(|run| run.contains(loc))
                    {
                        remaining = remaining
                            .checked_sub(loc.length as usize)
                            .context("Entity metadata size overflow")?;
                        records
                            .try_reserve(1)
                            .context("Insufficient memory for entity metadata")?;
                        records.push(serde_json::from_slice(self.container.metadata(
                            loc.offset,
                            loc.length as usize,
                        )?)?);
                    }
                }
            }
        }
        crate::targeting::resolve(&mut records);
        for run in rng_runs {
            visit_rng(
                &mut self.container,
                run.offset,
                u64::from(run.length) / 128,
                |offset, r| {
                    if r.kind == 7 {
                        boundary = Some(offset);
                        phase = "end of tick".into();
                    } else if r.kind == 6 && boundary.is_none() {
                        boundary = Some(offset);
                        phase = "beginning of tick (no end marker)".into();
                    }
                    rng.push(r.json());
                    Ok(())
                },
            )?;
        }
        let context = t.context;
        let tick = t.tick;
        let state = if let Some(end) = boundary
            && filter.is_none()
        {
            self.recover(end)?
        } else {
            None
        };
        Ok(Detail {
            context,
            tick,
            records,
            rng,
            state,
            state_phase: phase,
        })
    }
    pub fn recover(&mut self, end: u64) -> Result<Option<Value>> {
        let pos = self.info.anchors.partition_point(|x| *x <= end);
        if pos == 0 {
            return Ok(None);
        }
        let mut model = Model::default();
        let start = self.info.anchors[pos - 1];
        ensure!(
            (end - start) / 128 <= 1_000_000,
            "RNG seek segment too large"
        );
        visit_rng(
            &mut self.container,
            start,
            (end - start) / 128 + 1,
            |off, r| {
                model.consume(&r, off);
                Ok(())
            },
        )?;
        Ok(model.state.map(|s| s.json()))
    }
    pub fn unscoped(&mut self, start: usize) -> Result<Vec<Value>> {
        let mut out = vec![];
        for loc in self.info.unscoped_json.iter().skip(start).take(100) {
            out.push(serde_json::from_slice(&self.container.read_stream(
                0,
                loc.offset,
                loc.length as usize,
            )?)?);
        }
        Ok(out)
    }
}
#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct ContextDetail {
    pub indexed: usize,
    pub snapshots: usize,
    pub entity_ticks: usize,
    pub levels: BTreeSet<String>,
}
impl ContextDetail {
    pub fn gameplay(&self) -> bool {
        self.snapshots != 0 || self.entity_ticks != 0
    }
}
impl Info {
    pub fn demo(&self) -> bool {
        self.metadata.iter().find(|m| m["event"] == "session")
            .is_some_and(crate::demo::is_demo_header)
    }
    /// Both Demo presets use .cctdemo. Split sets also carry the original header.
    pub fn reduced_demo(&self) -> bool {
        self.metadata.iter().find(|m| m["event"] == "session")
            .and_then(|m| m["demo_conversion"]["event_timing_omitted"].as_array())
            .is_some_and(|events| !events.is_empty())
    }
    pub fn recording_extension(&self) -> &'static str {
        if self.demo() { crate::demo::EXTENSION } else { "cctlog" }
    }
    pub fn demo_without_rng(&self) -> bool {
        self.rng_bytes == 0 && self.demo()
    }
    pub fn can_compact(&self) -> bool {
        self.closed && (!self.demo() || self.artwork_bytes > 0)
            && !self.metadata.iter().any(|v| v.get("compact_copy").is_some())
    }

    pub fn gameplay_contexts(&self) -> impl Iterator<Item = u32> + '_ {
        self.contexts.iter().copied().filter(|id| {
            self.context_details
                .get(id)
                .is_some_and(ContextDetail::gameplay)
        })
    }
    fn describe_empty_recording(&self) -> String {
        let last = |kind: &str| self.metadata.iter().rev().find(|v| v["event"] == kind);
        let build = last("session").and_then(|v| v["build"].as_str());
        let startup = last("startup");
        let stage = startup.and_then(|v| v["stage"].as_str());
        let disabled = last("disabled");
        let reason = disabled.and_then(|v| v["reason"].as_str());
        let block = disabled.or(startup).and_then(|v| v["block"].as_str());

        if reason == Some("runtime_profile_timeout_or_stop")
            || (disabled.is_none()
                && !self.counts.contains_key("hooks_installed")
                && !self.counts.contains_key("diagnostic_complete")
                && matches!(
                    stage,
                    Some("runtime_profile_wait" | "runtime_profile_waiting")
                ))
        {
            let mut message = String::from(
                "No simulation ticks were recorded. At the last saved startup check, the DLL was still waiting for the game code to match.",
            );
            if let Some(block) = block {
                message.push_str(&format!(" The unmatched region was {block}."));
            }
            if build == Some("entities-input-1") {
                message.push_str(" This DLL has a known startup bug. Install the 0.2.1 or newer telemetry plugin and record a new session.");
            }
            return message;
        }
        if reason == Some("executable_sha256_mismatch_or_unreadable") {
            return "No simulation ticks were recorded. The DLL could not verify castle.exe against the supported game build.".into();
        }
        if let Some(reason) = reason {
            return format!(
                "No simulation ticks were recorded. The DLL disabled capture ({reason})."
            );
        }
        if self.counts.contains_key("diagnostic_complete")
            || last("session").is_some_and(|v| v["diagnostic_only"] == true)
        {
            return "The DLL was set to diagnostics only. Set diagnostic_only=0 in the plugin INI and record a new session to capture gameplay.".into();
        }
        if self.counts.contains_key("hooks_installed") {
            return "The DLL installed its observers. This file contains no simulation ticks."
                .into();
        }
        if let Some(stage) = stage {
            return format!(
                "No simulation ticks were recorded. The DLL's last saved startup step was {stage}."
            );
        }
        "No simulation ticks in this recording.".into()
    }

    pub fn preferred_context(&self) -> u32 {
        self.ticks
            .chunk_by(|a, b| a.context == b.context)
            .max_by_key(|rows| {
                (
                    self.context_details
                        .get(&rows[0].context)
                        .is_some_and(ContextDetail::gameplay),
                    rows.iter().map(|t| u64::from(t.entities)).sum::<u64>(),
                    self.context_details
                        .get(&rows[0].context)
                        .map_or(0, |d| d.snapshots),
                    rows.len(),
                )
            })
            .map_or(0, |rows| rows[0].context)
    }
    pub fn summary(&self) -> Value {
        serde_json::json!({"recording":{"kind":if self.demo() { "demo" } else { "log" }, "first_actor_timeout":self.first_actor_timeout},"analysis_reference":self.references.resolve(crate::reference::Select::Auto).label(),"reference_reason":self.references.reason,"script_archives":self.recorded_scripts.combined(self.assets.as_ref().map(|a| &a.manifest)).len(),"projectile_samples":self.projectile_samples,"effect_samples":self.effect_samples,"actor_attributes":self.attributes.summary(),"ticks":self.ticks.len(),"no_ticks_reason":self.no_ticks_reason,"contexts":self.contexts,"context_details":self.context_details,"preferred_context":self.preferred_context(),"counts":self.counts,"embedded_art":self.assets.as_ref().map(|b|serde_json::json!({"images":b.manifest.images.len(),"unique_images":b.sources.len(),"scenes":b.manifest.scenes.len(),"sprite_rules":b.manifest.sprites.len(),"animation_sets":b.manifest.animations.len(),"animation_frames":b.manifest.animations.iter().flat_map(|a|a.poses.values()).map(|p|p.tiles.len()).sum::<usize>()})),"json_bytes":self.json_bytes,"rng_bytes":self.rng_bytes,"qpc_frequency":self.frequency,"capture_stopped":self.closed,"normal_close":self.normal_exit,"rng_clean":self.rng_clean,"rng_coherence":self.coherence.report(None),"verified_rng_draws":self.verified_draws,"verified_rng_tick_indices":self.verified_ticks,"verified_rng_checkpoints":self.verified_checkpoints,"warnings":self.warnings})
    }
}
pub fn property(record: &Value, key: &str) -> Option<f64> {
    let p = &record["properties"][key];
    if p["status"] != "ok" {
        return None;
    }
    p["value"]
        .as_f64()
        .filter(|v| v.is_finite() && v.abs() <= 1e12)
}
/// A script can turn AI off while the parent still plays a death timeline.
pub fn finishing_pose(
    visible: Option<bool>,
    hp: Option<f64>,
    child: [u64; 2],
    body: [u64; 2],
) -> bool {
    visible == Some(true)
        && hp.is_some_and(|h| h <= 0.)
        && [child, body]
            .iter()
            .any(|&[at, len]| len > 1 && (1..=len).contains(&at))
}
/// Frost King switches off AI before his teleport finishes. The actor
/// identity must also match. A stopped root or a missing playhead is not
/// evidence of a teleport, and the animation itself can include blank frames.
pub fn frost_teleport(visible: Option<bool>, root: [u64; 2], child: [u64; 2]) -> bool {
    visible == Some(true) && matches!(root, [2, 7 | 8]) && matches!(child, [1..=130, 130])
}

pub fn display_position(record: &Value) -> Option<(f64, f64)> {
    if record["role"] == "drop"
        && let (Some(x), Some(y)) = (record["display_x"].as_f64(), record["display_y"].as_f64())
        && x.is_finite()
        && y.is_finite()
        && x.abs() <= 1e12
        && y.abs() <= 1e12
    {
        return Some((x, y));
    }
    Some((property(record, "x")?, property(record, "y")?))
}
pub fn camera(record: &Value) -> Option<[f64; 4]> {
    if record["event"] != "camera_state" || record["frame_valid"] != true {
        return None;
    }
    let b = [
        property(record, "left")?,
        property(record, "right")?,
        property(record, "top")?,
        property(record, "bottom")?,
    ];
    (b[0] < b[1] && b[2] < b[3]).then_some(b)
}
pub fn filter(value: &Value, prefix: &str, hidden: &BTreeSet<String>) -> Option<Value> {
    match value {
        Value::Object(o) => {
            let map = o
                .iter()
                .filter_map(|(k, v)| {
                    filter(v, &format!("{prefix}.{k}"), hidden).map(|v| (k.clone(), v))
                })
                .collect::<serde_json::Map<_, _>>();
            (!map.is_empty()).then_some(Value::Object(map))
        }
        Value::Array(a) => {
            if hidden.contains(prefix) {
                return None;
            }
            let arr = a
                .iter()
                .filter_map(|v| filter(v, &format!("{prefix}[]"), hidden))
                .collect::<Vec<_>>();
            (!arr.is_empty()).then_some(Value::Array(arr))
        }
        _ => {
            if hidden.contains(prefix) {
                None
            } else {
                Some(value.clone())
            }
        }
    }
}

/// Interpret captured script button mappings without assuming player number == controller port.
pub fn player_inputs(detail: &Detail) -> Vec<Value> {
    let state = |phase: &str| {
        detail
            .records
            .iter()
            .find(|v| v["event"] == "input_state" && v["phase"] == phase)
    };
    let begin = state("begin");
    let end = state("end");
    let queries = detail.records.iter().find(|v| v["event"] == "key_queries");
    let contains = |v: Option<&Value>, name: &str, code: i64| {
        v.and_then(|v| v[name].as_array())
            .is_some_and(|a| a.iter().any(|v| v.as_i64() == Some(code)))
    };
    let bit = |v: Option<&Value>, code: i64| {
        if contains(v, "known_codes", code) {
            Value::Bool(contains(v, "down_codes", code))
        } else {
            Value::Null
        }
    };
    let mut players: BTreeMap<u64, Value> = BTreeMap::new();
    for m in detail
        .records
        .iter()
        .filter(|v| v["event"] == "input_mapping")
    {
        let Some(uid) = m["uid"].as_u64().filter(|uid| *uid != 0) else {
            continue;
        };
        let p = players.entry(uid).or_insert_with(
            || serde_json::json!({"event":"player_inputs","uid":uid,"slot":m["slot"],"buttons":{}}),
        );
        if let Some(props) = m["properties"].as_object() {
            for (name, raw) in props {
                if raw["status"] != "ok" {
                    p["buttons"][name] = Value::Null;
                    continue;
                }
                let Some(code) = raw["value"]
                    .as_f64()
                    .filter(|v| v.is_finite() && *v >= 1. && *v <= 150.)
                    .map(|n| n as i64)
                else {
                    p["buttons"][name] = Value::Null;
                    continue;
                };
                p["buttons"][name] = serde_json::json!({"code":code,"before_tick":bit(begin,code),"after_tick":bit(end,code),"queried_true":contains(queries,"returned_true",code),"queried_false":contains(queries,"returned_false",code)});
            }
        }
    }
    players.into_values().collect()
}

/// Observed input checks and held states use the mappings for the same life.
#[derive(Debug, serde::Serialize)]
pub struct PlayerButtons {
    pub slot: u64,
    pub uid: u64,
    pub read: Vec<&'static str>,
    pub held_only: Vec<&'static str>,
    pub changed: Vec<&'static str>,
    pub available: bool,
    pub partial: bool,
    pub queries: bool,
}
impl PlayerButtons {
    pub fn summary(&self) -> String {
        if !self.available {
            "Input unavailable".into()
        } else if !self.read.is_empty() {
            self.read.join(" + ")
        } else if !self.queries && !self.held_only.is_empty() {
            format!("Held · {}", self.held_only.join(" + "))
        } else if !self.held_only.is_empty() {
            format!("Held but unchecked · {}", self.held_only.join(" + "))
        } else if self.partial {
            "No confirmed input".into()
        } else {
            "No input".into()
        }
    }
}
pub fn input_summary(d: &Detail) -> Vec<PlayerButtons> {
    const NAMES: [(&str, &str); 20] = [
        ("left", "Left"),
        ("right", "Right"),
        ("up", "Up"),
        ("down", "Down"),
        ("walk_left", "Walk left"),
        ("walk_right", "Walk right"),
        ("walk_up", "Walk up"),
        ("walk_down", "Walk down"),
        ("jump", "Jump"),
        ("punch1", "Light attack"),
        ("punch2", "Heavy attack"),
        ("magic", "Magic"),
        ("shield", "Block"),
        ("projectile", "Use item"),
        ("l2", "Previous item"),
        ("r2", "Next item"),
        ("start", "Start"),
        ("select", "Select"),
        ("accept", "Accept"),
        ("back", "Back"),
    ];
    let positive = |v: &Value| v == true || v.as_f64().is_some_and(|f| f != 0.);
    let mappings = player_inputs(d);
    let queries = d.records.iter().find(|v| v["event"] == "key_queries");
    let mut result = Vec::new();
    for e in d
        .records
        .iter()
        .filter(|v| v["event"] == "entity" && v["role"] == "player")
    {
        let Some(slot) = e["slot"].as_u64().filter(|i| (1..=4).contains(i)) else {
            continue;
        };
        let active = &e["properties"]["active"]["value"];
        if !active.is_null() && !positive(active) {
            continue;
        }
        let uid = e["uid"].as_u64().unwrap_or_default();
        if d.records.iter().any(|v| {
            v["event"] == "appearance"
                && v["uid"] == uid
                && positive(&v["properties"]["npc"]["value"])
        }) {
            continue;
        }
        let binding = mappings
            .iter()
            .find(|m| m["uid"] == uid && m["slot"] == slot);
        let mut row = PlayerButtons {
            slot,
            uid,
            read: vec![],
            held_only: vec![],
            changed: vec![],
            available: false,
            partial: queries
                .is_some_and(|v| v["unrepresented_queries"].as_u64().is_some_and(|n| n > 0)),
            queries: queries.is_some(),
        };
        let mut codes = BTreeSet::new();
        for (name, label) in NAMES {
            let button = binding.map_or(&Value::Null, |b| &b["buttons"][name]);
            let Some(code) = button["code"].as_i64() else {
                if !matches!(name, "accept" | "back" | "select" | "start")
                    && !name.starts_with("walk_")
                {
                    row.partial = true;
                }
                continue;
            };
            if !codes.insert(code) {
                continue;
            }
            let yes = button["queried_true"] == true;
            let no = button["queried_false"] == true;
            let begin = button["before_tick"].as_bool();
            let end = button["after_tick"].as_bool();
            if !yes && !no && begin.is_none() && end.is_none() {
                row.partial = true;
                continue;
            }
            row.available = true;
            if yes {
                row.read.push(label);
            } else if !no && (begin == Some(true) || end == Some(true)) {
                row.held_only.push(label);
            }
            if (yes && no) || begin.zip(end).is_some_and(|(a, b)| a != b) {
                row.changed.push(label);
            }
        }
        result.push(row);
    }
    result.sort_by_key(|p| p.slot);
    result
}

#[cfg(test)]
mod playback_inputs {
    use super::*;
    use serde_json::json;
    #[test]
    fn held_directions_are_not_both_consumed_by_escape() {
        let mut d = Detail {
            context: 4,
            tick: 15,
            rng: vec![],
            state: None,
            state_phase: String::new(),
            records: vec![
                json!({"event":"entity","uid":7,"slot":1,"role":"player"}),
                json!({"event":"input_mapping","uid":7,"slot":1,"properties":{"left":{"status":"ok","value":1},"right":{"status":"ok","value":2}}}),
                json!({"event":"input_state","phase":"begin","known_codes":[1,2],"down_codes":[1,2]}),
                json!({"event":"key_queries","returned_true":[2]}),
                json!({"event":"entity","uid":8,"slot":2,"role":"player"}),
                json!({"event":"input_mapping","uid":8,"slot":2,"properties":{"jump":{"status":"ok","value":7}}}),
                json!({"event":"entity","uid":9,"slot":3,"role":"ally"}),
            ],
        };
        let rows = input_summary(&d);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].summary(), "Right");
        assert_eq!(rows[0].held_only, ["Left"]);
        assert!(!rows[1].available);
        d.records[3]["returned_true"] = json!([]);
        d.records[3]["returned_false"] = json!([2]);
        assert_eq!(input_summary(&d)[0].summary(), "Held but unchecked · Left");
        d.records[3]["returned_false"] = json!([]);
        d.records[3]["returned_true"] = json!([1, 7]);
        let rows = input_summary(&d);
        assert_eq!(rows[0].summary(), "Left");
        assert_eq!(rows[1].summary(), "Jump");
    }
    #[test]
    fn neutral_is_separate_from_an_unchecked_hold_and_missing_evidence() {
        let mut p = PlayerButtons {
            slot: 1,
            uid: 1,
            read: vec![],
            held_only: vec![],
            changed: vec![],
            available: true,
            partial: false,
            queries: true,
        };
        assert_eq!(p.summary(), "No input");
        p.partial = true;
        assert_eq!(p.summary(), "No confirmed input");
        p.held_only.push("Jump");
        assert_eq!(p.summary(), "Held but unchecked · Jump");
        p.queries = false;
        assert_eq!(p.summary(), "Held · Jump");
        p.available = false;
        assert_eq!(p.summary(), "Input unavailable");
    }
    #[test]
    fn auxiliary_timing_rows_do_not_outrank_world_ticks() {
        let mut info = Info::default();
        info.contexts.extend([1, 2]);
        info.ticks.extend([
            Tick {
                context: 1,
                ..Tick::default()
            },
            Tick {
                context: 1,
                ..Tick::default()
            },
            Tick {
                context: 2,
                ..Tick::default()
            },
        ]);
        info.context_details.insert(1, ContextDetail::default());
        info.context_details.insert(
            2,
            ContextDetail {
                snapshots: 1,
                ..Default::default()
            },
        );
        assert_eq!(info.preferred_context(), 2);
        assert_eq!(info.gameplay_contexts().collect::<Vec<_>>(), vec![2]);
    }
}

#[test]
fn demo_uses_only_captured_streams() {
    let mut info = Info { closed: true, ..Info::default() };
    assert!(info.can_compact() && !info.demo_without_rng());
    info.metadata.push(serde_json::json!({"event":"session","demo":true}));
    assert!(info.demo_without_rng() && !info.can_compact());
    info.artwork_bytes = 256;
    info.rng_bytes = 1024;
    assert!(info.can_compact() && !info.demo_without_rng());
}
