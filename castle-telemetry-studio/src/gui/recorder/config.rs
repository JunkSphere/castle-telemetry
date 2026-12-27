//! The shipped example is the single source of defaults and the read-only reference.
//! An existing file may have only one key. Never expand it just by opening/saving.
use super::{
    document::Document,
    schema::{self, FIELDS},
};
use anyhow::{Context, Result, ensure};
use castle_telemetry_studio::demo::DEFAULT_PROPERTIES;
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::LazyLock,
};

type Values = BTreeMap<String, String>;
pub(super) const NAME: &str = "castle-telemetry.ini";
pub(super) const TEMPLATE: &str = include_str!("../../../../castle-telemetry/castle-telemetry.ini");
pub(super) static DEFAULTS: LazyLock<Values> = LazyLock::new(|| {
    Document::parse(TEMPLATE.as_bytes())
        .expect("built-in INI")
        .values()
        .clone()
});

// Setup and the editor use exactly the same presets. Start with the distributed
// plugin defaults so changes to an unrelated channel cannot diverge silently.
static DEMO: LazyLock<Values> = LazyLock::new(|| {
    let mut values = DEFAULTS.clone();
    for (key, value) in [
        ("demo", "1"),
        ("rng_enabled", "0"),
        ("all_attributes", "0"),
        ("intra_tick", "0"),
        ("stat_arrays", "0"),
        ("resistances", "1"),
        ("properties", DEFAULT_PROPERTIES),
    ] {
        *values.get_mut(key).expect("missing recorder setting") = value.to_owned();
    }
    values
});

static REDUCED_DEMO: LazyLock<Values> = LazyLock::new(|| {
    let mut values = DEMO.clone();
    *values.get_mut("compact_timing").expect("missing recorder setting") = "1".into();
    values
});

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Preset {
    Log,
    Demo,
    ReducedDemo,
}

impl Preset {
    pub(super) const ALL: [Self; 3] = [Self::Log, Self::Demo, Self::ReducedDemo];

    pub(super) fn values(self) -> &'static Values {
        match self {
            Self::Log => &DEFAULTS,
            Self::Demo => &DEMO,
            Self::ReducedDemo => &REDUCED_DEMO,
        }
    }
}

#[derive(Debug)]
pub(super) struct Draft {
    pub path: Option<PathBuf>,
    original: Option<Vec<u8>>,
    doc: Document,
    starting: Values,
    pub values: Values,
}

fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    ensure!(
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("ini")),
        "Choose an .ini file."
    );
    match fs::symlink_metadata(path) {
        Ok(m) => ensure!(
            m.is_file(),
            "Select a regular INI file, not a folder or link."
        ),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    Ok(Some(fs::read(path)?))
}

impl Draft {
    pub fn new(path: Option<PathBuf>) -> Result<Self> {
        let original = path.as_deref().map(read).transpose()?.flatten();
        let example = TEMPLATE.replace("\r\n", "\n").replace('\n', "\r\n");
        let doc = Document::parse(original.as_deref().unwrap_or(example.as_bytes()))?;
        let mut starting = DEFAULTS.clone();
        for (k, v) in doc.values() {
            if starting.contains_key(k) {
                starting.insert(k.clone(), v.clone());
            }
        }
        Ok(Self {
            path,
            original,
            doc,
            values: starting.clone(),
            starting,
        })
    }

    pub fn on(&self, key: &str) -> bool {
        self.values[key] == "1"
    }
    pub fn changed(&self, key: &str) -> bool {
        self.values[key] != self.starting[key]
    }
    pub fn dirty(&self) -> bool {
        self.values != self.starting
    }
    pub fn exists(&self) -> bool {
        self.original.is_some()
    }
    pub fn reset_rule(&mut self, key: &str) {
        if let (Some(value), Some(default)) = (self.values.get_mut(key), DEFAULTS.get(key)) {
            value.clone_from(default);
        }
    }
    pub fn apply(&mut self, preset: Preset) {
        self.values.clone_from(preset.values());
    }
    pub fn preset(&self) -> Option<Preset> {
        Preset::ALL
            .into_iter()
            .find(|p| p.values() == &self.values)
    }
    pub fn revert(&mut self) {
        self.values = self.starting.clone();
    }
    pub fn clip_limit(&self, key: &str) -> Option<(&'static str, u32)> {
        let limit = match key {
            "clip_player" => "max_players",
            "clip_enemy" => "max_enemies",
            _ => return None,
        };
        // Paranoid expands the scan to the native bounds in the schema.
        if self.on("paranoid") {
            return None;
        }
        Some((limit, self.values[limit].trim().parse().ok()?))
    }
    pub fn validate(&self, key: &str) -> Result<(), String> {
        let v = &self.values[key];
        if self.changed(key) && !v.is_ascii() && !self.doc.supports_unicode() {
            return Err("Use a UTF-16 LE INI with a byte order mark for non-ASCII names.".into());
        }
        if self.changed(key) && v.trim_matches([' ', '\t']) != v {
            return Err("Remove spaces at the start or end of the value.".to_owned());
        }
        schema::validate(key, v)?;
        let other = match key {
            "clip_player" => "clip_enemy",
            "clip_enemy" => "clip_player",
            _ => return Ok(()),
        };
        let slot = v.trim().parse::<u32>().expect("validated slot");
        if slot == 0 {
            return Ok(());
        }
        if self.values[other].trim().parse::<u32>().is_ok_and(|n| n > 0) {
            return Err(format!("Choose one slot for clip tracing. Set {other} to 0."));
        }
        if let Some((limit, max)) = self.clip_limit(key) && slot > max {
            return Err(format!("Choose a slot up to {max} or raise {limit} under Performance."));
        }
        Ok(())
    }
    pub fn error(&self) -> Option<String> {
        FIELDS.iter().find_map(|f| {
            self.validate(f.key)
                .err()
                .map(|e| format!("{} · {e}", f.key))
        })
    }

    pub fn bytes(&self) -> Result<Vec<u8>> {
        if let Some(err) = self.error() {
            anyhow::bail!("{err}")
        }
        let changes: Values = self
            .values
            .iter()
            .filter(|(k, _)| self.changed(k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let bytes = self.doc.render(&changes);
        let verify = Document::parse(&bytes)?;
        for (key, value) in &changes {
            ensure!(
                verify.values().get(key) == Some(value),
                "Check {key} for quotes, comments or extra whitespace."
            );
        }
        Ok(bytes)
    }
    pub fn preview(&self) -> Result<String> {
        Ok(Document::parse(&self.bytes()?)?.text().to_owned())
    }

    pub fn save(&mut self, path: &Path) -> Result<()> {
        let data = self.bytes()?;
        let current = read(path)?;
        if self.path.as_deref() == Some(path) {
            ensure!(
                current == self.original,
                "This INI changed outside Studio. Reload it or save a separate copy."
            );
            if current.as_ref() == Some(&data) {
                return Ok(());
            }
        } else {
            ensure!(
                current.is_none(),
                "An INI already exists there. Open it first to keep any custom settings, or choose a new filename."
            );
        }
        let folder = path.parent().context("Choose a folder for the INI.")?;
        let mut temp = tempfile::NamedTempFile::new_in(folder).context(
            "Could not write to this folder. Use Save as and copy the INI to the plugins folder.",
        )?;
        temp.write_all(&data)?;
        temp.as_file().sync_all()?;
        if let Some(m) = current {
            ensure!(
                read(path)?.as_ref() == Some(&m),
                "The INI changed while saving. Reload it before trying again."
            );
            temp.persist(path)?;
        } else {
            temp.persist_noclobber(path)?;
        }
        *self = Self::new(Some(path.to_owned()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detailed_traces_require_explicit_opt_in_and_preserve_legacy_inis() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join(NAME);
        let legacy = "[telemetry]\r\n; existing settings\r\nmod_setting=1\r\n";
        fs::write(&path, legacy)?;
        let mut d = Draft::new(Some(path.clone()))?;
        let traces = ["ordered_inputs", "movement_trace", "rng_sites", "projectile_contacts"];
        assert!(traces.iter().all(|key| !d.on(key)));
        assert_eq!(d.bytes()?, legacy.as_bytes());
        for key in traces {
            d.values.insert(key.into(), "1".into());
        }
        d.save(&path)?;
        let mut d = Draft::new(Some(path))?;
        assert!(traces.iter().all(|key| d.on(key)));
        assert!(d.preview()?.contains("mod_setting=1"));
        assert_eq!(d.preset(), None);
        for preset in Preset::ALL {
            d.apply(preset);
            assert!(traces.iter().all(|key| !d.on(key)));
            d.revert();
            assert!(traces.iter().all(|key| d.on(key)));
        }
        Ok(())
    }

    #[test]
    fn clip_tracing_preserves_existing_inis_and_requires_one_explicit_slot() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join(NAME);
        let legacy = "[telemetry]\r\nparanoid=1\r\nmod_setting=1\r\n";
        fs::write(&path, legacy)?;
        let mut d = Draft::new(Some(path.clone()))?;
        assert_eq!(d.bytes()?, legacy.as_bytes());
        assert_eq!(d.values["clip_player"], "0");
        assert_eq!(d.values["clip_enemy"], "0");
        d.values.insert("clip_player".into(), "2".into());
        d.values.insert("clip_enemy".into(), "8".into());
        assert!(d.validate("clip_player").is_err());
        assert!(d.validate("clip_enemy").is_err());
        assert!(d.save(&path).is_err());
        assert_eq!(fs::read_to_string(&path)?, legacy);
        d.reset_rule("clip_player");
        d.save(&path)?;
        assert_eq!(d.values["clip_enemy"], "8");
        assert!(d.preview()?.contains("mod_setting=1"));
        // Temporarily changing the format retains the saved Log preference.
        d.values.insert("demo".into(), "1".into());
        d.save(&path)?;
        assert_eq!(d.values["clip_enemy"], "8");
        for preset in Preset::ALL {
            d.apply(preset);
            assert_eq!(d.values["clip_player"], "0");
            assert_eq!(d.values["clip_enemy"], "0");
        }
        Ok(())
    }

    #[test]
    fn clip_slots_respect_the_effective_scan_limits() -> Result<()> {
        for (key, limit, smaller, bound) in [
            ("clip_player", "max_players", 10, 16),
            ("clip_enemy", "max_enemies", 4, 512),
        ] {
            let mut d = Draft::new(None)?;
            d.values.insert(limit.into(), smaller.to_string());
            for slot in [0, 1, smaller] {
                d.values.insert(key.into(), slot.to_string());
                assert!(d.error().is_none());
            }
            d.values.insert(key.into(), (smaller + 1).to_string());
            assert!(d.validate(key).unwrap_err().contains(limit));
            d.values.insert("paranoid".into(), "1".into());
            d.values.insert(key.into(), bound.to_string());
            assert!(d.error().is_none());
            d.values.insert(key.into(), (bound + 1).to_string());
            assert!(d.validate(key).is_err());
            d.values.insert(key.into(), bound.to_string());
            d.values.insert("paranoid".into(), "0".into());
            assert!(d.bytes().is_err());
            d.values.insert(limit.into(), bound.to_string());
            assert!(d.error().is_none());
        }
        Ok(())
    }

    #[test]
    fn reduced_demo_round_trips_and_only_changes_demo_timing() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join(NAME);
        // Existing INIs have no compact_timing key. Opening one must not add it.
        let legacy = "[telemetry]\r\n; custom\r\nmod_setting=1\r\n";
        fs::write(&path, legacy)?;
        let mut d = Draft::new(Some(path.clone()))?;
        assert_eq!(d.bytes()?, legacy.as_bytes());
        assert_eq!(d.preset(), Some(Preset::Log));
        d.apply(Preset::Demo);
        d.save(&path)?;
        assert!(!d.on("compact_timing"));
        assert!(!fs::read_to_string(&path)?.contains("compact_timing"));
        d.apply(Preset::ReducedDemo);
        assert!(d.on("demo") && d.on("compact_timing"));
        for key in DEFAULTS.keys() {
            assert_eq!(d.changed(key), key == "compact_timing", "{key}");
        }
        d.save(&path)?;
        assert_eq!(d.preset(), Some(Preset::ReducedDemo));
        assert!(fs::read_to_string(&path)?.contains("mod_setting=1"));
        for preset in [Preset::Demo, Preset::Log] {
            d.apply(preset);
            d.save(&path)?;
            assert_eq!(d.preset(), Some(preset));
            assert!(!d.on("compact_timing"));
        }
        Ok(())
    }
    #[test]
    fn ordinary_logs_can_be_saved_and_restored_without_losing_extras() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join(NAME);
        let mut d = Draft::new(Some(path.clone()))?;
        d.values.insert("properties".into(), "x,y,health,active,alive,health_max,wander".into());
        d.values.insert("sounds".into(), "0".into());
        d.values.insert("auxiliary_ticks".into(), "1".into());
        d.save(&path)?;
        assert_eq!(d.preset(), None);
        assert!(!d.on("sounds") && d.on("auxiliary_ticks"));
        assert!(d.values["properties"].ends_with(",wander"));
        d.apply(Preset::Demo);
        d.revert();
        assert!(!d.on("demo") && d.values["properties"].ends_with(",wander"));
        Ok(())
    }
    #[test]
    fn actor_budget_preserves_existing_settings_and_resets_to_the_new_default() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join(NAME);
        fs::write(&path, "[telemetry]\r\nsnapshot_budget_us=2000\r\n")?;
        let mut d = Draft::new(Some(path))?;
        assert_eq!(d.values["snapshot_budget_us"], "2000");
        assert!(!d.dirty());
        d.reset_rule("snapshot_budget_us");
        assert_eq!(d.values["snapshot_budget_us"], "4000");
        assert!(d.dirty());
        Ok(())
    }
    #[test]
    fn presets_start_from_documented_defaults_and_allow_custom_rules_before_save() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join(NAME);
        let original = "[telemetry]\r\n; keep me\r\nmy_mod=1\r\n";
        fs::write(&path, original)?;
        let mut d = Draft::new(Some(path.clone()))?;
        assert_eq!(d.preset(), Some(Preset::Log));
        assert!(!d.on("demo") && d.on("rng_enabled") && d.on("intra_tick"));
        d.apply(Preset::Demo);
        assert_eq!(d.preset(), Some(Preset::Demo));
        assert!(d.on("demo") && d.on("resistances"));
        assert_eq!(d.values["properties"], DEFAULT_PROPERTIES);
        assert_eq!(DEFAULT_PROPERTIES.split(',').collect::<std::collections::BTreeSet<_>>().len(), 17);
        for k in ["rng_enabled", "intra_tick", "all_attributes", "stat_arrays"] {
            assert!(!d.on(k), "{k}");
        }
        for k in [
            "combat", "hitboxes", "weapon_calls", "scenery", "screens", "animation_frames",
            "enemy_parts", "unnamed_frames", "player_names", "sounds", "role_evidence",
            "animal_orbs", "projectiles", "item_drops", "splash_magic", "magic_aura",
            "magic_jump", "dust", "boomerang_trails", "explosions", "projectile_impacts", "other_fx",
        ] {
            assert!(d.on(k), "{k}");
        }
        d.values.get_mut("properties").unwrap().push_str(",agility");
        d.values.insert("intra_tick".into(), "1".into());
        assert_eq!(d.preset(), None);
        assert_eq!(fs::read_to_string(&path)?, original);
        d.save(&path)?;
        assert!(d.on("intra_tick") && d.on("demo") && d.values["properties"].ends_with(",agility"));
        d.apply(Preset::Log);
        assert_eq!(d.values, *DEFAULTS);
        d.revert();
        assert!(d.on("demo") && d.values["properties"].ends_with(",agility"));
        assert!(fs::read_to_string(&path)?.contains("; keep me\r\nmy_mod=1"));
        Ok(())
    }
    #[test]
    fn legacy_artwork_keys_are_ignored_and_preserved_verbatim() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(NAME);
        let original = "[telemetry]\r\nauto_artwork=1\r\nenabled=1\r\nauto_artwork_on_exit=1\r\n";
        fs::write(&path, original).unwrap();
        let mut draft = Draft::new(Some(path.clone())).unwrap();
        for key in ["auto_artwork", "auto_artwork_on_exit"] {
            assert!(!DEFAULTS.contains_key(key));
            assert!(!FIELDS.iter().any(|field| field.key == key));
            assert!(!draft.values.contains_key(key));
            draft.reset_rule(key);
        }
        assert!(!draft.dirty());
        assert_eq!(draft.preview().unwrap(), original);
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        draft.values.insert("enabled".into(), "0".into());
        draft.save(&path).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            original.replace("enabled=1", "enabled=0")
        );
        draft.apply(Preset::Log);
        draft.save(&path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
    }
    #[test]
    fn disable_and_reenable_with_no_collateral_edits() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(NAME);
        let before =
            "[telemetry]\r\n; custom\r\nEnAbLeD = 1\r\nmy_extra=hello\r\n[other]\r\nhello=1\r\n";
        fs::write(&path, before).unwrap();
        let mut d = Draft::new(Some(path.clone())).unwrap();
        assert!(d.on("scenery"));
        d.values.insert("enabled".into(), "0".into());
        assert_eq!(
            d.preview().unwrap(),
            before.replace("EnAbLeD = 1", "EnAbLeD = 0")
        );
        d.save(&path).unwrap();
        assert!(!d.dirty() && !d.on("enabled"));
        d.apply(Preset::Log);
        d.save(&path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
    }
    #[test]
    fn individual_resets_keep_custom_lines_and_other_edits_until_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(NAME);
        let original = "[telemetry]\r\n; keep\r\nEnabled = 0 ; test\r\nflush_ms=700\r\nproperties=x,y\r\ncustom=42\r\n[other]\r\nenabled=0\r\n";
        fs::write(&path, original).unwrap();
        let mut d = Draft::new(Some(path.clone())).unwrap();
        d.values.insert("sounds".into(), "0".into());
        d.reset_rule("enabled");
        assert!(d.on("enabled") && !d.on("sounds"));
        assert_eq!(d.values["flush_ms"], "700");
        assert_eq!(d.values["properties"], "x,y");
        d.values.insert("flush_ms".into(), "invalid".into());
        assert!(d.error().is_some());
        d.reset_rule("flush_ms");
        d.reset_rule("properties");
        d.reset_rule("sounds");
        d.reset_rule("custom");
        let expected = original
            .replace("Enabled = 0", "Enabled = 1")
            .replace("flush_ms=700", "flush_ms=500")
            .replace(
                "properties=x,y",
                &format!("properties={}", DEFAULTS["properties"]),
            );
        assert_eq!(d.preview().unwrap(), expected);
        assert!(d.dirty());
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        d.save(&path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);
    }
    #[test]
    fn invalid_drafts_external_edits_and_unrelated_files_are_safe() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(NAME);
        let mut d = Draft::new(Some(path.clone())).unwrap();
        d.values.insert("attribute_depth".into(), "5".into());
        assert!(d.save(&path).is_err() && !path.exists());
        d.revert();
        fs::write(&path, b"[telemetry]\nenabled=0").unwrap();
        assert!(d.save(&path).is_err());
        let mut d = Draft::new(Some(path.clone())).unwrap();
        fs::write(&path, b"[telemetry]\nparanoid=1").unwrap();
        assert!(d.save(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"[telemetry]\nparanoid=1");
        assert!(Draft::new(None).unwrap().save(&path).is_err());
        assert!(d.save(&folder.path().join("castle.exe")).is_err());
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    }
    #[test]
    fn fresh_ini_uses_full_documented_defaults_with_windows_endings() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(NAME);
        let mut d = Draft::new(None).unwrap();
        d.save(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text.replace("\r\n", "\n"), TEMPLATE.replace("\r\n", "\n"));
        assert!(!text.replace("\r\n", "").contains('\n'));
        assert_eq!(d.values, *DEFAULTS);
    }
}
