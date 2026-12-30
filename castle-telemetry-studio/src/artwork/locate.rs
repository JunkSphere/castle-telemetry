//! A scene is a lookup key, never a path. Only enumerate a caller-selected
//! data tree. In particular, never resolve ".." components from script paths.
use super::{actors::Index, pak::LIMIT};
use crate::{
    assets::read_limited,
    container::{Container, hex},
};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Default, Clone)]
pub(super) struct Target {
    pub names: BTreeSet<String>,
    pub hashes: BTreeSet<String>,
    /// The expected movie digest comes solely from a verified script binding.
    pub alias_only: bool,
    // Menu sources without a loaded scene can also appear in the actor index.
    pub scene_source: bool,
    // Only set on the transient visual targets after approving a pack preview.
    pub substitute: bool,
    pub folders: BTreeSet<String>,
    pub direct_level: bool,
    pub ambiguous: bool,
    pub unavailable: bool,
}
#[derive(Deserialize)]
struct LevelPath {
    value: Option<serde_json::Value>,
    status: Option<String>,
    string_status: Option<u32>,
}
#[derive(Deserialize)]
struct Event {
    event: String,
    context: Option<u32>,
    tick: Option<u64>,
    pak: Option<String>,
    scene: Option<String>,
    scene_status: Option<String>,
    level_path: Option<LevelPath>,
    sha256: Option<String>,
    status: Option<String>,
    stop_reason: Option<String>,
}
pub(super) fn key(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && name != "."
        && name != ".."
        && !name
            .chars()
            .any(|c| c.is_control() || r#"\/:"*?<>|"#.contains(c))
}

// Decode independent frames and parse the high-volume entity rows in
// parallel. Fold results in input order so cross-frame records, aliases,
// actor lifetimes and call nesting all see the exact original sequence.
fn scan_lines(
    c: &mut Container,
    mut visit: impl FnMut(&[u8], Option<super::actors::Parsed>) -> Result<()>,
) -> Result<()> {
    use crate::container::MAX_FRAME;
    let mut pending = Vec::new();
    let mut sequence = c
        .stream_frames(0)
        .iter()
        .map(|&k| (k, true))
        .chain(c.stream_frames(1).iter().map(|&k| (k, false)))
        .collect::<Vec<_>>();
    sequence.sort_unstable_by_key(|a| a.0);
    super::work::ordered(
        sequence.len(),
        |i| {
            let (id, json) = sequence[i];
            Ok((c.packet(id)?, json))
        },
        |(packet, json)| {
            let bytes = packet.decode()?;
            let mut rows = Vec::new();
            if !json {
                return Ok((Vec::new(), rows));
            }
            let mut start = 0;
            for last in memchr::memchr_iter(b'\n', &bytes) {
                let end = last + 1;
                let line = &bytes[start..end];
                ensure!(
                    line.len() <= MAX_FRAME,
                    "JSON row is larger than the frame format"
                );
                // The first line can be a continuation. It is always parsed by
                // the ordered consumer. No row is ever parsed speculatively.
                if start > 0 && line.starts_with(br#"{"event":"entity","#) {
                    if let Some(record) = super::actors::Parsed::read(line) {
                        rows.push((end, record));
                    }
                }
                start = end;
            }
            Ok((bytes, rows))
        },
        |(bytes, rows)| {
            let mut start = 0;
            let mut rows = rows.into_iter().peekable();
            for last in memchr::memchr_iter(b'\n', &bytes) {
                let end = last + 1;
                let line = &bytes[start..end];
                ensure!(pending.len() + line.len() <= MAX_FRAME, "Oversize JSON row");
                if !pending.is_empty() {
                    pending.extend_from_slice(line);
                    visit(&pending, None)?;
                    pending.clear();
                } else if line.len() > 1 {
                    let prepared = rows.next_if(|(at, _)| *at == end).map(|(_, record)| record);
                    visit(line, prepared)?;
                }
                start = end;
            }
            ensure!(
                pending.len() + bytes.len() - start <= MAX_FRAME,
                "Oversize JSON row"
            );
            pending.extend_from_slice(&bytes[start..]);
            Ok(())
        },
    )?;
    if !pending.is_empty() {
        c.warnings
            .push("Incomplete final JSON record discarded".into());
    }
    Ok(())
}
#[cfg(test)]
fn scan(c: &mut Container, automatic: bool) -> Result<BTreeMap<String, Target>> {
    scan_with_actors(c, automatic, &mut Index::default())
}

// Nodes are 44-byte records encoded as hex. A parent index of one means
// the level root, even on later pages. A sky loader can follow a mask or
// a placeholder with the same symbol. Placement matching at draw time
// still has to identify the actual movie.
fn stage_lengths(line: &[u8], actors: &mut Index) -> Result<()> {
    const NODES: &[u8] = b"\"nodes\":\"";
    let row;
    let (first, data) = if line.starts_with(b"{\"event\":\"display_tree\",\"seq\":")
        && let Some(pos) = memchr::memmem::find(line, NODES)
        && let Some(prefix) = line[..pos].strip_suffix(b",")
        && let Some(field) = prefix.rsplit(|&b| b == b',').next()
        && let Some(index) = field.strip_prefix(b"\"first\":")
        && index.iter().all(u8::is_ascii_digit)
    {
        let data = &line[pos + NODES.len()..];
        let end = memchr::memchr(b'"', data).unwrap_or(data.len());
        (index == b"0", &data[..end])
    } else {
        row = serde_json::from_slice::<serde_json::Value>(line)?;
        let nodes = row["nodes"].as_str().unwrap_or_default().as_bytes();
        (row["first"] == 0, nodes)
    };
    for (i, node) in data.chunks_exact(88).take(28).enumerate() {
        let legacy = first && i == 1;
        if !legacy && &node[..4] != b"0100" {
            continue;
        }
        if let Ok(text) = std::str::from_utf8(&node[20..24])
            && let Ok(total) = u16::from_str_radix(text, 16)
        {
            let total = total.swap_bytes();
            if legacy {
                actors.first_sky_lengths.insert(total);
            }
            actors.sky_lengths.insert(total);
        }
    }
    Ok(())
}

pub(super) fn scan_with_actors(
    c: &mut Container,
    automatic: bool,
    actors: &mut Index,
) -> Result<BTreeMap<String, Target>> {
    ensure!(
        c.clean,
        "Recording has no clean end. Wait until Castle Crashers exits normally."
    );
    ensure!(
        !automatic || c.lengths[2] == 0,
        "This file already includes assets. Open the original recording to regenerate them."
    );
    let mut scenes = BTreeMap::<String, Target>::new();
    let mut closed = false;
    let mut ticks = 0;
    scan_lines(c, |line, preparsed| {
        if let Some(e) = preparsed {
            actors.prepared(e);
            return Ok(());
        }
        // Native pages keep event first. Selection exports and converted
        // JSON can reorder keys or add whitespace. Keep the native path
        // allocation-free without requiring that layout from other writers.
        let parsed;
        let canonical = line
            .strip_prefix(b"{\"event\":\"")
            .and_then(|s| s.get(..memchr::memchr(b'"', s)?))
            .filter(|s| !s.contains(&b'\\'));
        let event = match canonical {
            Some(kind) => std::str::from_utf8(kind)?,
            None => {
                parsed = serde_json::from_slice::<Event>(line)?;
                &parsed.event
            }
        };
        if event == "display_text" {
            let row = serde_json::from_slice::<serde_json::Value>(line)?;
            if let Some(id) = crate::assets::field_id(&row) {
                actors.field_ids.insert(id);
            }
            return Ok(());
        }
        if event == "session" {
            let header: serde_json::Value = serde_json::from_slice(line)?;
            actors.paranoid = header["paranoid"] == true;
            // Older playback recipes verify a manifest with the original script scope.
            actors.gameplay_scripts = header["script_scope"] == "gameplay";
            return Ok(());
        }
        if actors.paranoid
            && matches!(event, "call_enter" | "vm_args")
            && memchr::memchr_iter(b'.', line).any(|i| {
                line.get(i..i + 4)
                    .is_some_and(|s| s.eq_ignore_ascii_case(b".swf"))
            })
        {
            let v = serde_json::from_slice::<serde_json::Value>(line)?;
            for cell in v["args"].as_array().into_iter().flatten() {
                if cell["status"] == "ok"
                    && cell["string_status"] == 1
                    && let Some(file) = cell["value"].as_str()
                    && let Some(stem) = file
                        .rsplit(['\\', '/'])
                        .next()
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .strip_suffix(".swf")
                    && key(stem)
                {
                    actors.recorded_movies.insert(stem.to_owned());
                }
            }
        }
        if event == "visual_tree" {
            actors.visual_trees = true;
            return Ok(());
        }
        if event == "attack_tree" {
            actors.attack_trees = true;
            return Ok(());
        }
        if event == "screen_tree" {
            actors.screens = true;
            return Ok(());
        }
        if event == "display_tree" {
            return stage_lengths(line, actors);
        }
        match event {
            "entity" | "appearance" | "identity" | "call_enter" | "call_exit" => {
                actors.observe(line);
                return Ok(());
            }
            "tick_end" | "scene_state" | "art_source" | "actor_source" | "stopped" => {}
            _ => return Ok(()),
        }
        let ev: Event = serde_json::from_slice(line)?;
        match ev.event.as_str() {
            "stopped" => {
                closed = ev.stop_reason.as_deref() == Some("normal_process_exit");
                return Ok(());
            }
            "tick_end" => {
                ticks += 1;
                actors.tick(
                    ev.context.unwrap_or_default(),
                    ev.tick.unwrap_or_default(),
                    ev.scene.as_deref(),
                );
            }
            "actor_source" => {
                if let Some(pak) = ev.pak.filter(|p| key(p)) {
                    let source = actors.sources.entry(pak.to_ascii_lowercase()).or_default();
                    if let Some(hash) = ev.sha256 {
                        ensure!(
                            hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
                            "Invalid character PAK fingerprint"
                        );
                        source.hashes.insert(hash.to_ascii_lowercase());
                    }
                    source.ambiguous |= ev.status.as_deref() == Some("ambiguous");
                    source.unavailable |=
                        matches!(ev.status.as_deref(), Some("missing" | "unreadable"));
                }
                return Ok(());
            }
            "scene_state" | "art_source" => {}
            _ => return Ok(()),
        }
        if ev.scene_status.as_deref().is_some_and(|s| s != "loaded") {
            return Ok(());
        }
        let Some(name) = ev.scene.filter(|n| key(n)) else {
            return Ok(());
        };
        let stem = name.to_ascii_lowercase();
        let target = scenes.entry(stem.clone()).or_default();
        if ev.event == "art_source" {
            if let Some(hash) = ev.sha256 {
                ensure!(
                    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
                    "Invalid asset fingerprint"
                );
                target.hashes.insert(hash.to_ascii_lowercase());
            }
            target.ambiguous |= ev.status.as_deref() == Some("ambiguous");
            target.unavailable |= matches!(ev.status.as_deref(), Some("missing" | "unreadable"));
        } else {
            target.names.insert(name);
            if let Some(path) = ev
                .level_path
                .filter(|p| {
                    p.status.as_deref().is_none_or(|s| s == "ok")
                        && p.string_status.is_none_or(|s| s == 1)
                })
                .and_then(|p| p.value)
                .and_then(|v| v.as_str().map(str::to_owned))
            {
                // Mirror Artwork::observe. Only the conventional movie path
                // indicates the loader's direct levels/{name}.pak route.
                target.direct_level |= stem.contains("level")
                    && path
                        .replace('\\', "/")
                        .eq_ignore_ascii_case(&format!("../{stem}/{stem}.swf"));
                let mut parts = path.rsplit(['/', '\\']).skip(1);
                if let Some(folder) = parts.find(|s| key(s) && !s.eq_ignore_ascii_case(&stem)) {
                    target.folders.insert(folder.to_ascii_lowercase());
                }
            }
        }
        Ok(())
    })?;
    ensure!(!automatic || closed, "Session did not close normally");
    ensure!(ticks > 0, "No gameplay ticks in this recording");
    actors.complete(&scenes);
    // Some source records belong to menu movies without a loaded scene.
    // Their fingerprints must still constrain pack selection and folder checks.
    for (name, source) in &scenes {
        if source.names.is_empty() && !source.hashes.is_empty() {
            let actor = actors.sources.entry(name.clone()).or_default();
            actor.alias_only = false;
            actor.hashes.extend(source.hashes.iter().cloned());
        }
        if let Some(actor) = actors.sources.get_mut(name) {
            actor.scene_source = true;
        }
    }
    scenes.retain(|_, s| !s.names.is_empty());
    ensure!(
        !scenes.is_empty() || actors.needed() || actors.screens,
        "No loaded scene names in this recording"
    );
    Ok(scenes)
}

// Loaded by MAIN outside the level dictionary. These have their own
// display-list playheads, even after their riders dismount.
pub(super) const MOUNTS: [&str; 4] = ["horse", "mount2", "mount3", "mount4"];

pub(super) struct Library {
    root: PathBuf,
    paths: BTreeMap<String, Vec<PathBuf>>,
    packed: Option<BTreeMap<String, Vec<u8>>>,
    // Captures successful movie reads, including optional stage and actor inputs.
    used: std::sync::Mutex<BTreeMap<String, String>>,
}
fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}
impl Library {
    pub fn open(root: &Path, targets: &BTreeMap<String, Target>) -> Result<Self> {
        ensure!(
            !linked(
                &root
                    .symlink_metadata()
                    .context("Select the active CastleCrashers data folder")?
            ),
            "Choose the real data folder instead of a link"
        );
        let root = root
            .canonicalize()
            .context("Select the active CastleCrashers data folder")?;
        ensure!(root.is_dir(), "The selected data path is not a directory");
        let mut files = Self {
            root: root.clone(),
            paths: BTreeMap::new(),
            packed: None,
            used: Default::default(),
        };
        let mut dirs = vec![(root.clone(), 0)];
        while let Some((dir, depth)) = dirs.pop() {
            for item in fs::read_dir(&dir).context("Cannot read the level folder")? {
                let file = item?;
                let path = file.path();
                let meta = path.symlink_metadata()?;
                if linked(&meta) {
                    continue;
                }
                if meta.is_dir() {
                    let name = file.file_name().to_string_lossy().to_ascii_lowercase();
                    if depth > 0
                        || matches!(name.as_str(), "levels" | "game" | "maps")
                        || !root
                            .file_name()
                            .is_some_and(|s| s.eq_ignore_ascii_case("data"))
                    {
                        dirs.push((path, depth + 1));
                    }
                } else if meta.is_file()
                    && path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("pak"))
                {
                    let Some(name) = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .map(str::to_ascii_lowercase)
                    else {
                        continue;
                    };
                    if targets.contains_key(&name)
                        || MOUNTS.contains(&name.as_str())
                        || matches!(
                            name.as_str(),
                            "player" | "player_new" | "main" | "animals" | "fx" | "ufo"
                        )
                        || name.starts_with('e')
                        || name.starts_with("sky")
                        || matches!(
                            name.as_str(),
                            "lobby"
                                | "menu"
                                | "menu_vignettes"
                                | "select"
                                | "pause"
                                | "results"
                                | "amenu"
                        )
                    {
                        let paths = files.paths.entry(name).or_default();
                        paths.push(path);
                    }
                }
            }
        }
        Ok(files)
    }
    pub(super) fn from_pack(movies: BTreeMap<String, Vec<u8>>) -> Self {
        Self {
            root: PathBuf::new(),
            paths: movies.keys().map(|s| (s.clone(), Vec::new())).collect(),
            packed: Some(movies),
            used: Default::default(),
        }
    }
    pub(super) fn inputs(&self) -> Result<BTreeMap<String, String>> {
        let used = self.used.lock().map_err(|_| anyhow::anyhow!("Movie list unavailable"))?;
        ensure!(used.values().all(|v| !v.is_empty()), "Multiple versions of the same movie");
        Ok(used.clone())
    }
    pub fn has(&self, stem: &str) -> bool {
        self.paths.contains_key(stem)
    }
    pub fn screens(&self) -> impl Iterator<Item = &str> {
        self.paths.keys().map(String::as_str).filter(|k| {
            k.starts_with("sky")
                || MOUNTS.contains(k)
                || matches!(
                    *k,
                    "main"
                        | "lobby"
                        | "menu"
                        | "menu_vignettes"
                        | "select"
                        | "pause"
                        | "results"
                        | "amenu"
                )
        })
    }
    pub fn visual(&self, stem: &str, target: &Target, automatic: bool) -> Result<(Vec<u8>, String)> {
        if target.substitute {
            ensure!(self.packed.is_some(), "Artwork previews require installed packs");
            self.read(stem, &Target::default(), automatic)
        } else {
            self.read(stem, target, automatic)
        }
    }
    pub fn read(&self, stem: &str, target: &Target, automatic: bool) -> Result<(Vec<u8>, String)> {
        ensure!(
            target.hashes.len() <= 1,
            "Different PAK fingerprints were captured for this scene"
        );
        ensure!(
            !automatic || !target.unavailable || !target.hashes.is_empty(),
            "The active PAK could not be verified during gameplay"
        );
        if let Some(movies) = &self.packed {
            // No filesystem fallback. Names from a recording are lookup keys only.
            let data = movies.get(stem).context("Movie not used in this recording")?;
            let hash = hex(&Sha256::digest(data));
            ensure!(target.hashes.is_empty() || target.hashes.contains(&hash),
                "Packed movie does not match the recording");
            return Ok((data.clone(), hash));
        }
        let (bytes, hash) = self.local(stem, target, automatic)?;
        let mut used = self.used.lock().map_err(|_| anyhow::anyhow!("Movie list unavailable"))?;
        let digest = used.entry(stem.to_owned()).or_insert_with(|| hash.clone());
        if *digest != hash {
            digest.clear();
        }
        Ok((bytes, hash))
    }
    fn local(&self, stem: &str, target: &Target, automatic: bool) -> Result<(Vec<u8>, String)> {
        let mut paths = self
            .paths
            .get(stem)
            .context("PAK not found under data")?
            .clone();
        let expected = target.hashes.first();
        if automatic && target.ambiguous && expected.is_none() && paths.len() == 1 {
            bail!("Several versions existed during capture. Choose a matching folder in Studio")
        }
        if paths.len() > 1 && expected.is_none() && target.direct_level {
            ensure!(
                target.folders.is_empty(),
                "Different level paths were captured for this scene"
            );
            // Do not follow the recorded relative path. Match a direct child
            // of levels in the already enumerated tree, excluding backups.
            let direct: Vec<_> = paths
                .iter()
                .filter(|p| {
                    p.strip_prefix(&self.root)
                        .ok()
                        .and_then(Path::parent)
                        .is_some_and(|dir| dir.as_os_str().eq_ignore_ascii_case("levels"))
                })
                .cloned()
                .collect();
            if !direct.is_empty() {
                paths = direct;
            }
        } else if paths.len() > 1 && expected.is_none() && !target.folders.is_empty() {
            let matched: Vec<_> = paths
                .iter()
                .filter(|p| {
                    p.strip_prefix(&self.root).ok().is_some_and(|rel| {
                        rel.parent().is_some_and(|parent| {
                            parent.iter().any(|c| {
                                target
                                    .folders
                                    .contains(&c.to_string_lossy().to_ascii_lowercase())
                            })
                        })
                    })
                })
                .cloned()
                .collect();
            if !matched.is_empty() {
                paths = matched;
            }
        }
        let mut choice: Option<(Vec<u8>, String)> = None;
        for path in paths {
            let real = path.canonicalize()?;
            ensure!(
                real.starts_with(&self.root),
                "PAK outside the selected folder"
            );
            let bytes = read_limited(&real, LIMIT as u64)?;
            let hash = hex(&Sha256::digest(&bytes));
            if let Some(needed) = expected {
                if needed == &hash {
                    return Ok((bytes, hash));
                }
            } else {
                if let Some((_, old)) = &choice {
                    ensure!(
                        old == &hash,
                        "Multiple different PAKs match. Select the active mod subfolder in Studio"
                    );
                }
                choice = Some((bytes, hash));
            }
        }
        choice.context("PAK changed since recording. Restore the matching mod and retry")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container::Writer;
    use std::io::Cursor;

    fn capture(json: &str) -> Container {
        let mut w = Writer::new(Vec::new()).unwrap();
        w.frame(1, json.as_bytes()).unwrap();
        Container::from_source(Box::new(Cursor::new(w.finish().unwrap()))).unwrap()
    }
    #[test]
    fn sky_can_follow_a_same_symbol_placeholder_or_start_on_a_later_page() {
        let node = |parent: u16, symbol: u16, total: u16| {
            let mut bytes = [0u8; 44];
            bytes[..2].copy_from_slice(&parent.to_le_bytes());
            bytes[2..4].copy_from_slice(&symbol.to_le_bytes());
            bytes[8..10].copy_from_slice(&total.to_le_bytes());
            bytes[10..12].copy_from_slice(&total.to_le_bytes());
            bytes[14] = if parent == 0 { 11 } else if total == 0 { 2 } else { 3 };
            hex(&bytes)
        };
        // Recorded order in s_level4. The first #14 has a single shape.
        // The second #14 has a five-frame movie in a different dictionary.
        let first = node(0, 0, 3) + &node(1, 14, 1) + &node(2, 13, 0) + &node(1, 14, 5);
        let next = node(4, 2, 516) + &node(1, 17, 11);
        let mut input = capture(&format!(
            "{{\"event\":\"display_tree\",\"seq\":1,\"first\":0,\"nodes\":\"{first}\"}}\n\
             {{\"event\":\"display_tree\",\"seq\":2,\"first\":4,\"nodes\":\"{next}\"}}\n\
             {{\"first\":6, \"nodes\":\"{}\", \"event\":\"display_tree\"}}\n\
             {{\"event\":\"tick_end\",\"scene\":\"s_level4\"}}\n",
            node(1, 20, 300),
        ));
        let mut actors = Index::default();
        scan_with_actors(&mut input, false, &mut actors).unwrap();
        assert_eq!(actors.first_sky_lengths, BTreeSet::from([1]));
        assert_eq!(actors.sky_lengths, BTreeSet::from([1, 5, 11, 300]));
    }

    #[test]
    fn mount_libraries_are_optional_in_older_packed_recordings() {
        let legacy = Library::from_pack(BTreeMap::from([("main".into(), vec![1])]));
        assert_eq!(legacy.screens().collect::<Vec<_>>(), ["main"]);
        let current = Library::from_pack(BTreeMap::from([
            ("mount2".into(), vec![1]), ("horse".into(), vec![2]), ("mountain".into(), vec![3]),
        ]));
        assert_eq!(current.screens().collect::<Vec<_>>(), ["horse", "mount2"]);
    }
    #[test]
    fn artwork_script_scope_follows_the_header_in_logs_and_converted_demos() {
        for (header, gameplay) in [
            (r#"{"event":"session","script_capture":true,"script_scope":"gameplay"}"#, true),
            (r#"{"demo":true,"script_scope":"gameplay","event":"session"}"#, true),
            (r#"{"event":"session","script_capture":true}"#, false),
            (r#"{"event":"session"}"#, false),
        ] {
            let mut input = capture(&format!("{header}\n{{\"event\":\"tick_end\",\"scene\":\"map\"}}\n"));
            let mut actors = Index::default();
            scan_with_actors(&mut input, false, &mut actors).unwrap();
            assert_eq!(actors.gameplay_scripts, gameplay, "{header}");
        }
    }

    #[test]
    fn exported_and_spaced_rows_preserve_visual_streams_and_script_evidence() {
        let mut input = capture(concat!(
            "{\"paranoid\":true,\"event\":\"session\"}\n",
            "{\"event\":\"display_text\",\"ntext\":{\"status\":\"ok\",\"value\":155.0}}\n",
            "{\"ntext\":{\"status\":\"missing\",\"value\":77},\"event\":\"display_text\"}\n",
            "{\"event\": \"visual_tree\", \"uid\":5}\n",
            "{\"call_id\":6,\"event\":\"attack_tree\"}\n",
            "{\"context\":1,\"event\":\"screen_tree\"}\n",
            "{\"args\":[{\"status\":\"ok\",\"string_status\":1,\"value\":\"test.SwF\"}],\"event\":\"vm_args\"}\n",
            "{\"event\":\"tick_end\",\"scene\":\"map\"}\n",
            "{\"event\":\"stopped\"}\n"
        ));
        let mut index = Index::default();
        scan_with_actors(&mut input, false, &mut index).unwrap();
        assert!(index.paranoid && index.visual_trees && index.attack_trees && index.screens);
        assert!(index.recorded_movies.contains("test"));
        assert_eq!(index.field_ids, BTreeSet::from([155u16]));
    }
    #[test]
    fn actor_probe_cannot_hide_an_unloaded_scene_source() {
        let hash = "ab".repeat(32);
        for source in [serde_json::json!({"sha256":hash}), serde_json::json!({"status":"missing"})] {
            let mut menu = source;
            menu["event"] = "art_source".into();
            menu["scene"] = "EFISH2".into();
            let mut input = capture(&format!(
                r#"{{"event":"actor_source","pak":"efish2","sha256":"{hash}"}}
{{"event":"actor_source","pak":"efish","sha256":"{hash}"}}
{menu}
{{"event":"tick_end","scene":"map"}}
"#
            ));
            let mut actors = Index::default();
            let scenes = scan_with_actors(&mut input, false, &mut actors).unwrap();
            assert!(!scenes.contains_key("efish2"));
            assert!(actors.sources["efish2"].scene_source);
            assert!(!actors.sources["efish"].scene_source);
        }
    }

    #[test]
    fn events_filter_unloaded_and_unsafe_names_and_merge_revisits() {
        let mut log = capture(concat!(
            "{\"event\":\"tick_end\",\"scene\":\"../private\"}\n",
            "{\"event\":\"tick_end\",\"scene\":\"map\",\"scene_status\":\"loading\"}\n",
            "{\"event\":\"scene_state\",\"scene\":\"Level5\",\"level_path\":{\"value\":\"../Mod X/level5/level5.swf\"}}\n",
            "{\"scene\":\"level5\",\"event\":\"tick_end\"}\n",
            "{\"event\":\"tick_end\",\"scene\":\"level5\"}\n",
            "{\"event\":\"stopped\",\"stop_reason\":\"normal_process_exit\"}\n"
        ));
        let targets = scan(&mut log, true).unwrap();
        assert_eq!(targets.len(), 1);
        assert_eq!(targets["level5"].names.len(), 2);
        assert!(targets["level5"].folders.contains("mod x"));
    }
    #[test]
    fn cannot_auto_process_manual_or_empty_sessions() {
        let mut manual =
            capture("{\"event\":\"tick_end\",\"scene\":\"map\"}\n{\"event\":\"stopped\"}\n");
        assert!(scan(&mut manual, true).is_err());
        assert!(scan(&mut manual, false).is_ok());
        let mut empty =
            capture("{\"event\":\"stopped\",\"stop_reason\":\"normal_process_exit\"}\n");
        assert!(scan(&mut empty, true).is_err());
    }
    #[test]
    fn recorded_level_movie_distinguishes_direct_pak_from_nested_backups() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("data");
        for (dir, contents) in [
            ("LeVeLs", "active"),
            ("LeVeLs/Backup", "backup"),
            ("game", "different"),
        ] {
            fs::create_dir_all(root.join(dir)).unwrap();
            fs::write(root.join(dir).join("Level86.PAK"), contents).unwrap();
        }
        let scene = |path: &str| {
            let mut log = capture(&format!(
                "{}\n{}\n{}\n{}\n",
                serde_json::json!({"event":"scene_state","scene":"level86","scene_status":"loaded",
                    "level_path":{"status":"ok","string_status":1,"value":path}}),
                r#"{"event":"art_source","scene":"level86","status":"ambiguous"}"#,
                r#"{"event":"tick_end","scene":"level86"}"#,
                r#"{"event":"stopped","stop_reason":"normal_process_exit"}"#,
            ));
            scan(&mut log, true).unwrap()
        };
        let targets = scene("../level86/level86.swf");
        let lib = Library::open(&root, &targets).unwrap();
        let target = &targets["level86"];
        assert!(target.ambiguous && target.hashes.is_empty());
        for automatic in [true, false] {
            assert_eq!(lib.read("level86", target, automatic).unwrap().0, b"active");
        }
        let mut verified = target.clone();
        verified.hashes.insert(hex(&Sha256::digest(b"backup")));
        assert_eq!(lib.read("level86", &verified, true).unwrap().0, b"backup");
        let nested = &scene(r"..\backup\level86\level86.swf")["level86"];
        assert_eq!(lib.read("level86", nested, true).unwrap().0, b"backup");
        let mut conflict = target.clone();
        conflict.folders.clone_from(&nested.folders);
        assert!(lib.read("level86", &conflict, true).is_err());
        for invalid in ["../level86/other.swf", "../../level86/level86.swf", ""] {
            assert!(
                lib.read("level86", &scene(invalid)["level86"], true)
                    .is_err()
            );
        }
    }
    #[test]
    fn nested_mod_version_chosen_by_path_or_matching_fingerprint() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("data");
        let mod_dir = root.join("LeVeLs/Mod X/levels");
        fs::create_dir_all(&mod_dir).unwrap();
        fs::write(root.join("LeVeLs/level5.pak"), b"first").unwrap();
        let other = mod_dir.join("Level5.PAK");
        fs::write(&other, b"second").unwrap();
        let mut targets = BTreeMap::from([("level5".to_owned(), Target::default())]);
        let lib = Library::open(&root, &targets).unwrap();
        let target = targets.get_mut("level5").unwrap();
        assert!(lib.read("level5", target, true).is_err());
        target.folders.insert("mod x".into());
        assert_eq!(lib.read("level5", target, true).unwrap().0, b"second");
        target.hashes.insert(hex(&Sha256::digest(b"first")));
        assert_eq!(lib.read("level5", target, true).unwrap().0, b"first");
        fs::write(root.join("LeVeLs/level5.pak"), b"changed").unwrap();
        assert!(lib.read("level5", target, true).is_err());
        assert!(lib.read("level5", target, false).is_err());
        target.hashes.insert(hex(&Sha256::digest(b"second")));
        assert!(lib.read("level5", target, true).is_err());
    }
    #[test]
    fn preview_can_substitute_packed_visuals_without_weakening_source_checks() {
        let original = hex(&Sha256::digest(b"edited"));
        let pack = Library::from_pack(BTreeMap::from([
            ("map".into(), b"stock".to_vec()),
            ("main".into(), b"edited".to_vec()),
        ]));
        let mut target = Target { hashes: [original.clone()].into(), ..Default::default() };
        assert!(pack.visual("map", &target, true).is_err());
        assert_eq!(pack.read("main", &target, true).unwrap().1, original);
        target.substitute = true;
        assert_eq!(pack.visual("map", &target, true).unwrap().0, b"stock");
        assert!(pack.visual("absent", &target, true).is_err());
        assert!(pack.read("map", &target, true).is_err());
        assert!(target.hashes.contains(&original));
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("map.pak"), b"stock").unwrap();
        let files = Library::open(root.path(), &BTreeMap::from([("map".into(), target.clone())])).unwrap();
        assert!(files.visual("map", &target, false).is_err());
    }
    #[test]
    fn byte_identical_duplicates_are_safe_and_missing_is_explicit() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("data");
        for dir in ["game", "levels/modpack"] {
            fs::create_dir_all(root.join(dir)).unwrap();
            fs::write(root.join(dir).join("map.pak"), b"same").unwrap();
        }
        let targets = BTreeMap::from([("map".to_owned(), Target::default())]);
        let lib = Library::open(&root, &targets).unwrap();
        let mut target = Target {
            ambiguous: true,
            ..Default::default()
        };
        assert_eq!(lib.read("map", &target, true).unwrap().0, b"same");
        target.unavailable = true;
        assert!(lib.read("map", &target, true).is_err());
        assert!(lib.read("map", &target, false).is_ok());
        assert!(lib.read("unknown", &target, false).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn symlinks_outside_tree_are_not_candidates() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("data");
        fs::create_dir_all(root.join("levels")).unwrap();
        let outside = temp.path().join("private.pak");
        fs::write(&outside, b"outside").unwrap();
        std::os::unix::fs::symlink(&outside, root.join("levels/level1.pak")).unwrap();
        let targets = BTreeMap::from([("level1".to_owned(), Target::default())]);
        let lib = Library::open(&root, &targets).unwrap();
        assert!(lib.read("level1", &targets["level1"], false).is_err());
    }
}
