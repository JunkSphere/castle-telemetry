//! Choose the expected rules independently of the recorded state. An edition
//! is an analysis hypothesis. It never grants permission to substitute art.
use crate::{
    artwork::rules::{self, Rules},
    container::hex,
    playback_pages::{OLD_TROLL_MAP, TROLL_MAP},
    session::Info,
    vanilla::{Edition, Pack},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
type Sources = BTreeMap<String, BTreeSet<String>>;
const PREFIX: &[u8] = b"CTREF001";
const DAMAGE: [&str; 2] = [
    "c3e5ee7ea04018b5d666dd2b8cee37f991af9ea6d690db0862e92ec00b447456",
    "ceb5adb6a7697ab0f0b4dc12e78c2098361540e682fe692eaa62eb0ab3c2e26c",
];
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub(crate) struct Profile {
    sources: Sources,
    mains: BTreeMap<String, Rules>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    level_writes: rules::level::Library,
}
impl Profile {
    pub(crate) fn add(&mut self, stem: &str, b: &[u8]) {
        let k = stem.to_ascii_lowercase();
        let sha = hex(&Sha256::digest(b));
        if k == "main"
            && let Ok(rules) = rules::from_pak(b)
        {
            self.mains.insert(sha.clone(), rules);
        }
        if is_level(&k)
            && let Ok(writes) = rules::level::from_pak(b)
            && !writes.is_empty()
        {
            self.level_writes.insert(sha.clone(), writes);
        }
        self.sources.entry(k).or_default().insert(sha);
    }
    pub(crate) fn page(&self) -> anyhow::Result<Vec<u8>> {
        let mut b = PREFIX.to_vec();
        serde_json::to_writer(&mut b, self)?;
        Ok(b)
    }
    pub(crate) fn has_sources(&self) -> bool {
        !self.sources.is_empty()
    }
    fn matches(&self, id: Edition, k: &str, hash: &str) -> bool {
        // The pinned regular pack predates the corrected playback map.
        // Analysis may recognize either version, without changing evidence.
        self.sources.get(k).is_some_and(|s| {
            s.contains(hash) || (id == Edition::Troll512v0614 && k == "map"
                && hash == TROLL_MAP && s.contains(OLD_TROLL_MAP))
        })
    }
    fn rules(&self, seen: &Sources) -> Option<&Rules> {
        let mut it = self.mains.values();
        let first = it.next()?;
        if it.all(|r| r == first) {
            return Some(first);
        }
        let ids = seen.get("main")?;
        if ids.len() != 1 {
            return None;
        }
        self.mains.get(ids.first()?)
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Copy)]
pub enum Select {
    #[default]
    Auto,
    Recorded,
    Embedded,
    Installed(Edition),
}
#[derive(Debug, Clone)]
pub struct Candidate {
    pub id: Edition,
    pub label: String,
    pub levels: usize,
    pub other: usize,
    pub unique: usize,
    pub changed: Vec<String>,
    pub linked: bool,
    pub has_profile: bool,
    profile: std::sync::Arc<Profile>,
}
#[derive(Debug, Clone, Default)]
pub struct Choices {
    pub packs: Vec<Candidate>,
    pub guessed: Option<Edition>,
    pub reason: String,
    pub levels: usize,
    pub embedded: Option<Rules>,
    pub archive_issue: bool,
    seen: Sources,
    embedded_writes: rules::level::Library,
}
#[derive(Clone, Copy, Default)]
pub struct Baseline<'a> {
    pub pack: Option<&'a Candidate>,
    pub rules: Option<&'a Rules>,
    pub embedded: bool,
    vanilla: Option<&'a Rules>,
    choices: Option<&'a Choices>,
    automatic: bool,
}
impl<'a> Baseline<'a> {
    pub fn label(self) -> &'a str {
        if self.embedded {
            "Embedded MAIN"
        } else {
            self.pack.map_or("Recorded only", |p| p.label.as_str())
        }
    }
    /// In automatic mode, resolve geometry using the recorded MAIN digest.
    /// A level match alone does not prove which collision script ran. Keep
    /// the selected analysis reference and its eligibility verdicts separate.
    pub fn for_geometry(mut self) -> Self {
        if !self.automatic || self.embedded {
            return self;
        }
        let Some(c) = self.choices else { return self };
        let Some(hashes) = c.seen.get("main") else { return self };
        self.rules = None;
        if hashes.len() == 1 && let Some(hash) = hashes.first() {
            let mut matches = c.packs.iter().filter_map(|p| p.profile.mains.get(hash));
            if let Some(first) = matches.next()
                && matches.all(|r| r.functions == first.functions)
            {
                self.rules = Some(first);
            }
        }
        self
    }
    pub fn vanilla(self) -> bool {
        self.pack.is_some_and(|p| p.id == Edition::Vanilla0614)
    }
    pub fn known_gate(self, name: &str) -> bool {
        let Some(hash) = self.rules.and_then(|r| r.functions.get(name)) else {
            return false;
        };
        self.vanilla.and_then(|r| r.functions.get(name)) == Some(hash)
    }
    pub fn level_writes(self, scene: &str) -> &'a [rules::level::Write] {
        let name = scene.to_ascii_lowercase();
        if let Some(pack) = self.pack {
            let profile = &pack.profile;
            let Some(files) = profile.sources.get(&name) else {
                return &[];
            };
            let hash = if files.len() == 1 {
                files.first()
            } else {
                self.choices
                    .and_then(|c| c.seen.get(&name))
                    .filter(|v| v.len() == 1)
                    .and_then(|v| v.first())
                    .filter(|s| files.contains(*s))
            };
            if let Some(h) = hash {
                return profile
                    .level_writes
                    .get(h)
                    .or_else(|| rules::level::BUNDLED.get(h))
                    .map_or(&[], Vec::as_slice);
            }
        } else if self.embedded
            && let Some(writes) = self.choices.and_then(|c| c.embedded_writes.get(&name))
        {
            return writes;
        }
        &[]
    }
    pub fn stats(self) -> Option<&'a rules::Table> {
        self.rules?.table()
    }
    pub fn critical(self) -> Option<&'a BTreeMap<u32, u32>> {
        let r = self.rules?;
        (DAMAGE.contains(&r.functions.get("f_Damage")?.as_str()) && !r.weapons.is_empty())
            .then_some(&r.weapons)
    }
}
fn is_level(k: &str) -> bool {
    !matches!(
        k,
        "lobby" | "main" | "amenu" | "menu" | "map" | "pause" | "loading"
    ) && !k.starts_with("map")
}
impl Choices {
    /// Raw recorded SHA-256 values, independent of the reference selection.
    pub(crate) fn recorded_sources(&self) -> &Sources {
        &self.seen
    }

    /// The profile page has been checked against this exact pack's index.
    /// A manual choice never falls back to the guessed analysis reference.
    pub(crate) fn installed_sources(&self, id: Edition) -> Option<&Sources> {
        self.packs.iter().find(|p| p.id == id).map(|p| &p.profile.sources)
    }

    pub fn resolve(&self, select: Select) -> Baseline<'_> {
        let embedded = select == Select::Embedded
            || (select == Select::Auto && self.guessed.is_none() && self.embedded.is_some());
        let lookup = |id| self.packs.iter().find(|p| p.id == id);
        let pack = match select {
            Select::Auto => self.guessed.and_then(lookup),
            Select::Installed(id) => lookup(id),
            _ => None,
        };
        let rules = if embedded {
            self.embedded.as_ref()
        } else {
            pack.and_then(|p| p.profile.rules(&self.seen))
        };
        Baseline {
            choices: Some(self),
            automatic: select == Select::Auto,
            pack,
            rules,
            embedded,
            vanilla: lookup(Edition::Vanilla0614).and_then(|p| p.profile.rules(&self.seen)),
        }
    }
    fn sources(rows: &[serde_json::Value]) -> (Self, BTreeSet<String>) {
        let mut x = Self::default();
        let mut levels = BTreeSet::new();
        for row in rows {
            let art = row["event"] == "art_source";
            if !art && row["event"] != "actor_source" {
                continue;
            }
            let Some(key) = row[if art { "scene" } else { "pak" }].as_str() else {
                continue;
            };
            let Some(hash) = row["sha256"]
                .as_str()
                .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
            else {
                continue;
            };
            let key = key.to_ascii_lowercase();
            if art && is_level(&key) {
                levels.insert(key.clone());
            }
            x.seen
                .entry(key)
                .or_default()
                .insert(hash.to_ascii_lowercase());
        }
        (x, levels)
    }
    // Single-block captures omit sprite actions. Keep static equipment hints
    // from the built-in tables only for the exact, unambiguous recorded PAK.
    // These are analysis hints only and never enter a recording or code export.
    fn supplement_level(&self, scene: &str, hash: &str, writes: &mut Vec<rules::level::Write>) {
        if self.seen.get(scene).is_some_and(|files| files.len() == 1 && files.contains(hash))
            && let Some(known) = rules::level::BUNDLED.get(hash)
        {
            writes.extend(known.iter().filter(|w| w.symbol != 0).cloned());
        }
    }
    // Compression Auto needs only the recorded fingerprints. Skip opening
    // every analysis profile and parsing unrelated rules in large scripts.
    pub(crate) fn for_linking(info: &Info, choice: Select) -> Self {
        if matches!(choice, Select::Installed(_)) { Self::inspect(info) }
        else { Self::sources(&info.metadata).0 }
    }

    pub fn inspect(info: &Info) -> Self {
        let (mut x, levels) = Self::sources(&info.metadata);
        let scripts = info.recorded_scripts.combined(info.assets.as_ref().map(|a| &a.manifest));
        for (&scene, &doc) in &scripts {
            let k = scene.to_ascii_lowercase();
            if !k.contains('@') && is_level(&k)
                && let Ok(mut writes) = rules::level::from_archive(doc)
            {
                if doc.scope.as_deref() == Some("Gameplay DoAction") {
                    x.supplement_level(&k, &doc.pak_sha256, &mut writes);
                }
                if !writes.is_empty() {
                    x.embedded_writes.insert(k, writes);
                }
            }
        }
        let linked = info.assets.as_deref().map(|a| &a.linked.packs);
        if let Some(&doc) = scripts.get("main") {
            x.embedded = rules::from_archive(doc)
                .ok()
                .filter(|r| !r.functions.is_empty() || !r.weapons.is_empty());
            x.archive_issue = x.embedded.is_none();
        }
        let mut ids = vec![Edition::Vanilla0614, Edition::Troll512v0614];
        ids.extend(crate::mod_pack::available().into_iter().map(|x| x.0));
        for id in ids {
            let Ok(pack) = Pack::installed(id) else {
                continue;
            };
            let profile = pack
                .first_page(PREFIX)
                .ok()
                .flatten()
                .and_then(|b| serde_json::from_slice::<Profile>(&b[PREFIX.len()..]).ok())
                .unwrap_or_default();
            x.packs.push(Candidate {
                id,
                label: id.display_name(),
                levels: 0,
                other: 0,
                unique: 0,
                changed: vec![],
                linked: linked.is_some_and(|s| s.contains(&id)),
                has_profile: profile.has_sources(),
                profile: profile.into(),
            });
        }
        x.score(&levels);
        x
    }
    fn score(&mut self, levels: &BTreeSet<String>) {
        self.levels = levels.len();
        let mut uncertain = 0;
        let mut contradictory = false;
        let mut strong = BTreeSet::new();
        let mut weak = BTreeSet::new();
        for (key, hashes) in &self.seen {
            let level = levels.contains(key);
            let mut exact = vec![];
            for (i, p) in self.packs.iter_mut().enumerate() {
                if hashes.len() == 1 && p.profile.matches(p.id, key, hashes.first().unwrap()) {
                    exact.push(i);
                    if level {
                        p.levels += 1;
                    } else {
                        p.other += 1;
                    }
                } else if p.profile.sources.contains_key(key)
                    || level && p.id == Edition::Vanilla0614
                {
                    p.changed.push(key.clone())
                }
            }
            if hashes.len() > 1 && level {
                contradictory = true;
            }
            if level && exact.is_empty() {
                uncertain += 1;
            }
            if let [i] = exact.as_slice() {
                let c = &mut self.packs[*i];
                if level {
                    c.unique += 1;
                    if c.id != Edition::Vanilla0614 {
                        strong.insert(c.id);
                    }
                } else if c.id != Edition::Vanilla0614
                    && !matches!(key.as_str(), "main" | "map" | "lobby")
                {
                    weak.insert(c.id);
                }
            }
        }
        // A mod pack normally omits all inherited levels. Distinctive mod
        // levels outweigh an arbitrary number of untouched base levels.
        let linked: Vec<_> = self
            .packs
            .iter()
            .filter(|p| p.linked && p.id != Edition::Vanilla0614)
            .map(|p| p.id)
            .collect();
        if contradictory || strong.len() > 1 {
            self.reason =
                "Conflicting level hashes. Choose a reference if you know the mod.".into();
            return;
        }
        if let Some(&id) = strong.first() {
            self.guessed = Some(id);
            self.reason = "Unique level match. Base levels can be inherited by a mod.".into();
            return;
        }
        if weak.len() == 1
            && self
                .packs
                .iter()
                .any(|p| weak.contains(&p.id) && p.other >= 2)
        {
            self.guessed = weak.first().copied();
            self.reason = "Several matching mod files. No distinctive level match.".into();
            return;
        }
        if let [id] = linked.as_slice() {
            self.guessed = Some(*id);
            self.reason =
                "Linked artwork suggests this pack. Confirm if its art was reused.".into();
            return;
        }
        if let Some(v) = self.packs.iter().find(|p| p.id == Edition::Vanilla0614)
            && v.levels > 0
            && v.unique > 0
            && uncertain == 0
            && weak.is_empty()
        {
            self.guessed = Some(v.id);
            self.reason="The visited levels match Vanilla. MAIN, characters and the map can have practice edits.".into();
            return;
        }
        self.reason = if self.levels == 0 {
            "No recorded level hashes."
        } else if uncertain > 0 {
            "Some levels have no matching installed pack."
        } else {
            "Shared levels or too little evidence to identify a pack."
        }
        .into();
    }
}
/// Reuse the installed pack profiles across a folder scan. Estimates are only
/// for the recording picker. Opening a recording still checks the full log.
pub struct SourceIndex(Vec<Candidate>);
impl SourceIndex {
    pub fn installed() -> Self {
        Self(Choices::inspect(&Info::default()).packs)
    }
    pub fn estimate(&self, rows: &[serde_json::Value]) -> Option<String> {
        let (mut sample, levels) = Choices::sources(rows);
        sample.packs = self.0.clone();
        sample.score(&levels);
        let id = sample.guessed?;
        self.0.iter().find(|p| p.id == id).map(|p| p.label.clone())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn pack(id: Edition, s: &[(&str, &str)]) -> Candidate {
        let mut profile = Profile::default();
        for (k, h) in s {
            profile
                .sources
                .entry(k.to_string())
                .or_default()
                .insert(h.to_string());
        }
        Candidate {
            id,
            profile: profile.into(),
            label: id.display_name(),
            has_profile: true,
            linked: false,
            levels: 0,
            other: 0,
            unique: 0,
            changed: vec![],
        }
    }
    fn sample(s: &[(&str, &str)]) -> Choices {
        let mut c = Choices {
            packs: vec![
                pack(
                    Edition::Vanilla0614,
                    &[
                        ("level1", "a"),
                        ("level2", "b"),
                        ("level3", "c"),
                        ("map", "d"),
                        ("main", "e"),
                    ],
                ),
                pack(Edition::Troll512v0614, &[("level3", "c"), ("level4", "q")]),
            ],
            ..Default::default()
        };
        let mut levels = BTreeSet::new();
        for (k, v) in s {
            c.seen
                .entry(k.to_string())
                .or_default()
                .insert(v.to_string());
            if k.starts_with("level") {
                levels.insert(k.to_string());
            }
        }
        c.score(&levels);
        c
    }
    #[test]
    fn troll_profile_recognizes_only_the_two_map_revisions() {
        for (recorded, exact) in [
            (vec![TROLL_MAP], true),
            (vec![OLD_TROLL_MAP], true),
            (vec!["unknown"], false),
            (vec![TROLL_MAP, OLD_TROLL_MAP], false),
        ] {
            let mut c = Choices {
                packs: vec![
                    pack(Edition::Troll512v0614, &[("map", OLD_TROLL_MAP)]),
                    pack(Edition::Vanilla0614, &[("map", OLD_TROLL_MAP)]),
                ],
                seen: BTreeMap::from([("map".into(), recorded.iter().map(|h| h.to_string()).collect())]),
                ..Default::default()
            };
            c.score(&BTreeSet::new());
            assert_eq!(c.packs[0].other, usize::from(exact));
            assert_eq!(c.packs[0].changed.is_empty(), exact);
            assert_eq!(c.packs[1].other, usize::from(recorded == [OLD_TROLL_MAP]));
            assert!(c.guessed.is_none());
        }
    }
    #[test]
    fn nested_equipment_hints_require_an_exact_recorded_movie() {
        let original = "cf4b07f9d514615ce2ac30da5befadf80e66057109822786761ca46a372988ee";
        let changed = "0".repeat(64);
        let mut writes = Vec::new();
        let mut choices = sample(&[("level20", original)]);
        choices.supplement_level("level20", &changed, &mut writes);
        assert!(writes.is_empty());
        choices.supplement_level("level20", original, &mut writes);
        assert!(writes.iter().any(|w| w.symbol == 374 && w.frame == 2 && w.field == "weapon_magic_chance"));
        writes.clear();
        choices.seen.get_mut("level20").unwrap().insert(changed.clone());
        choices.supplement_level("level20", original, &mut writes);
        assert!(writes.is_empty());
        let modified = sample(&[("level20", &changed)]);
        modified.supplement_level("level20", &changed, &mut writes);
        assert!(writes.is_empty());
    }
    #[test]
    fn automatic_geometry_requires_unambiguous_main_and_respects_recorded_only() {
        let mut x = sample(&[("level3", "c"), ("main", "e")]);
        assert!(x.guessed.is_none());
        let mut rules = Rules::default();
        rules.functions.insert("f_StompCheckHit".into(), "same".into());
        std::sync::Arc::make_mut(&mut x.packs[0].profile).mains.insert("e".into(), rules);
        assert!(x.resolve(Select::Auto).rules.is_none());
        assert!(x.resolve(Select::Auto).for_geometry().known_gate("f_StompCheckHit"));
        assert!(x.resolve(Select::Recorded).for_geometry().rules.is_none());
        std::sync::Arc::make_mut(&mut x.packs[1].profile).mains.insert("e".into(), Rules::default());
        assert!(x.resolve(Select::Auto).for_geometry().rules.is_none());
        x.packs.pop();
        x.guessed = Some(Edition::Vanilla0614);
        x.seen.get_mut("main").unwrap().insert("other".into());
        assert!(x.resolve(Select::Auto).for_geometry().rules.is_none());
        assert!(x.resolve(Select::Installed(Edition::Vanilla0614)).for_geometry().rules.is_some());
    }
    #[test]
    fn browser_estimates_do_not_share_evidence() {
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let index = SourceIndex(vec![
            pack(Edition::Vanilla0614, &[("level1", &a)]),
            pack(Edition::Troll512v0614, &[("level1", &b)]),
        ]);
        let row = |h: &str| serde_json::json!({"event":"art_source","scene":"level1","sha256":h});
        assert_eq!(index.estimate(&[row(&b)]), Some(index.0[1].label.clone()));
        assert_eq!(index.estimate(&[row(&a)]), Some(index.0[0].label.clone()));
        assert_eq!(index.estimate(&[row(&a), row(&b)]), None);
        assert_eq!(index.estimate(&[]), None);
    }
    #[test]
    fn practice_changes_do_not_outvote_matching_levels() {
        let c = sample(&[
            ("level1", "a"),
            ("level2", "b"),
            ("main", "kill"),
            ("map", "restock"),
            ("player", "revert"),
        ]);
        assert_eq!(c.guessed, Some(Edition::Vanilla0614));
        assert_eq!(c.resolve(Select::Recorded).label(), "Recorded only");
        assert_eq!(
            c.resolve(Select::Installed(Edition::Troll512v0614)).label(),
            "Troll Mod 5.1.2"
        );
    }
    #[test]
    fn known_mod_level_beats_inherited_vanilla_without_counting_visits() {
        let x = sample(&[
            ("level1", "a"),
            ("level1", "a"),
            ("level2", "b"),
            ("level4", "q"),
        ]);
        assert_eq!(x.levels, 3);
        assert_eq!(x.guessed, Some(Edition::Troll512v0614));
    }
    #[test]
    fn no_guess_on_ambiguous_or_unknown_levels() {
        for s in [
            &[("level3", "c")][..],
            &[("level1", "a"), ("level2", "x")],
            &[("level1", "a"), ("level1", "b")],
        ] {
            assert!(sample(s).guessed.is_none());
        }
    }
    #[test]
    #[ignore = "Requires the nine published packs and CT_PACK_DATA with mod checksums"]
    fn published_mods() {
        let root = std::path::PathBuf::from(std::env::var_os("CT_PACK_DATA").unwrap());
        let bank = crate::audio::Bank::installed().unwrap();
        for (folder, name, count, pcm, levels) in [
            ("troll", "Troll Mod 5.1.2", 95, 0, 145),
            ("crusades", "Crusades 2.1", 30, 0, 45),
            ("bossr", "BossR 2.0", 74, 2, 41),
        ] {
            let hashes: std::collections::BTreeMap<String, String> = serde_json::from_slice(
                &std::fs::read(root.join(format!("{folder}.json"))).unwrap(),
            )
            .unwrap();
            let mut info = Info::default();
            let (mut sounds, mut waves) = (0, 0);
            for (k, h) in &hashes {
                if k.ends_with(".xma") {
                    let clip = bank.load(h).unwrap();
                    if clip.packets.is_empty() {
                        waves += 1
                    }
                    sounds += 1;
                } else if k.starts_with("levels/") && k.ends_with(".pak") {
                    let scene = std::path::Path::new(k)
                        .file_stem()
                        .unwrap()
                        .to_str()
                        .unwrap();
                    info.metadata
                        .push(serde_json::json!({"event":"art_source","scene":scene,"sha256":h}));
                }
            }
            assert_eq!((sounds, waves, info.metadata.len()), (count, pcm, levels));
            let x = Choices::inspect(&info);
            println!(
                "{name}  {sounds} sound files ({waves} PCM), {levels} levels, detected {}. {}",
                x.resolve(Select::Auto).label(),
                x.reason
            );
            assert_eq!(x.packs.len(), 9);
            assert_eq!(x.resolve(Select::Auto).label(), name);
        }
    }
    #[test]
    #[ignore = "Local audit"]
    fn campaign_profiles() {
        let w = std::path::PathBuf::from(std::env::var_os("CT_BASELINES").unwrap());
        let mut info = Info::default();
        for l in std::fs::read_to_string(w.join("report/source-check.csv"))
            .unwrap()
            .lines()
            .skip(1)
        {
            let r: Vec<_> = l.split(',').collect();
            info.metadata
                .push(serde_json::json!({"event":r[1],"pak":r[0],"scene":r[0],"sha256":r[2]}));
        }
        let x = Choices::inspect(&info);
        for p in &x.packs {
            println!("{}   {} levels / {} files", p.label, p.levels, p.other);
        }
        assert_eq!(x.guessed, Some(Edition::Vanilla0614));
        assert_eq!(x.resolve(Select::Auto).critical().unwrap().len(), 85);
        assert!(x.resolve(Select::Auto).known_gate("f_MeleeCheckHit"));
        assert!(x.packs.iter().any(|p| p.label.contains("Crusades")
            && x.resolve(Select::Installed(p.id)).critical().unwrap().len() == 89));
        for r in &mut info.metadata {
            if r["pak"] == "main" || r["pak"] == "map" || r["pak"] == "player" {
                r["sha256"] = "1".repeat(64).into();
            }
        }
        let v = Choices::inspect(&info);
        assert_eq!(v.guessed, Some(Edition::Vanilla0614));
        assert!(
            v.resolve(Select::Auto)
                .pack
                .unwrap()
                .changed
                .contains(&"main".into())
        );
    }
}
