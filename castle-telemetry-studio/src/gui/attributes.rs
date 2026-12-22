//! Per-tick entity views. Keep recorded properties, appearance and button
//! assignments separate even when two sources use the same property name.
use castle_telemetry_studio::{
    artwork::World,
    attributes::VANILLA,
    session::{Detail, Info},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Allow a signed, full-precision mantissa and exponent, or a 64-bit ID.
/// This is a layout budget only. Longer strings can still expand or scroll.
pub(super) fn numeric_width(ui: &eframe::egui::Ui, font: eframe::egui::FontId) -> f32 {
    ui.painter().layout_no_wrap(
        "-1.2345678901234567e-308".into(), font, ui.visuals().text_color(),
    ).size().x.ceil()
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub(super) enum Field {
    Property(String),
    Appearance(String),
    Binding(String),
    Record(String),
}

pub(super) fn matches_words(query: &str, label: &str) -> bool {
    if query.trim().is_empty() {
        return true;
    }
    let normal = |s: &str| {
        s.to_lowercase()
            .replace("defence", "defense")
            .replace(['_', '-'], " ")
    };
    let text = normal(label);
    normal(query)
        .split_whitespace()
        .all(|word| text.contains(word))
}
pub(super) fn health_fields() -> BTreeSet<Field> {
    [
        Field::Property("health".into()),
        Field::Property("health_max".into()),
    ]
    .into()
}

impl Field {
    pub fn discover(info: &Info) -> Vec<Self> {
        let mut fields = BTreeSet::new();
        for path in &info.fields {
            let Some((event, key)) = path.split_once('.') else {
                continue;
            };
            if let Some(prop) = key.strip_prefix("properties.") {
                // Paths end in the captured cell's status, value, type, etc.
                // Splitting at the last dot keeps custom names such as "ai.mode".
                let Some((name, _)) = prop.rsplit_once('.') else {
                    continue;
                };
                let field = match event {
                    "entity" => {
                        if info.counts.contains_key("entity")
                            && !info.attributes.observed.contains(name)
                        {
                            continue;
                        }
                        if info.attributes.samples > 0
                            && info
                                .fields
                                .contains(&format!("appearance.properties.{name}.status"))
                            && matches!(
                                name,
                                "helmet"
                                    | "weapon"
                                    | "shield"
                                    | "emblem"
                                    | "e_type"
                                    | "p_type"
                                    | "charcolor"
                                    | "npc"
                                    | "human"
                                    | "player_num"
                                    | "beefy"
                                    | "port"
                                    | "boss"
                            )
                        {
                            continue;
                        }
                        Self::Property(name.into())
                    }
                    "appearance" => Self::Appearance(name.into()),
                    "input_mapping" => Self::Binding(name.into()),
                    _ => continue,
                };
                fields.insert(field);
            } else if event == "entity" && !key.contains('.') {
                fields.insert(Self::Record(key.into()));
            }
        }
        let mut fields: Vec<_> = fields.into_iter().collect();
        // A group must stay contiguous in both Display and Inspect.
        fields.sort_by_key(|f| match f.group() {
            "Targeting" => match f {
                Self::Property(k) if k == "priority" => 0,
                Self::Record(k) if k == "ai_role" => 1,
                Self::Record(k) if k == "prey_target" => 2,
                Self::Property(k) if k == "prey" => 3,
                _ => 4,
            },
            "Vitals and position" => match f.name() {
                "health" | "health_max" => 5,
                "x" => 6,
                "y" => 7,
                _ => 8,
            },
            "Character stats" => 9,
            "Weapon stats" => 10,
            "Weapon observations" => 11,
            "Animation" => 12,
            "Walking and wandering" => 13,
            "Dash and jump" => 14,
            "Hits and damage" => 15,
            "Combat and resistances" => 16,
            "Additional fields in this log" => 17,
            "Vanilla properties" => 18,
            "Appearance" => 19,
            "Button codes" => 20,
            _ => 21,
        });
        fields
    }

    pub fn reference(fields: &[Self]) -> Vec<Field> {
        let observed: BTreeSet<_> = fields
            .iter()
            .filter(|f| !matches!(f, Self::Record(_)))
            .map(|f| match f {
                Self::Binding(s) => format!("button_{s}"),
                _ => f.name().to_string(),
            })
            .collect();
        VANILLA
            .iter()
            .filter(|n| !observed.contains(**n))
            .map(|n| Self::Property((*n).into()))
            .collect()
    }
    pub fn matches_search(&self, search: &str) -> bool {
        if search.is_empty() {
            return true;
        }
        let alias = match self.name() {
            "weapon_critical" => "crit chance critical chance",
            "health" | "health_max" => "HP hit points",
            "ai_role" => "chaser assist strafer",
            "prey_target" => "current prey target resolved player name slot",
            "priority" => "priority number",
            _ => "",
        };
        matches_words(
            search,
            &format!(
                "{} {} {} {} {} {}",
                self.name(),
                self.caption(),
                self.pin_name(),
                self.group(),
                super::i18n::tr(self.group()),
                alias
            ),
        )
    }
    pub fn name(&self) -> &str {
        match self {
            Self::Property(k) | Self::Appearance(k) | Self::Binding(k) | Self::Record(k) => k,
        }
    }

    pub fn group(&self) -> &'static str {
        match self {
            Self::Property(s) => match s.as_str() {
                "priority" | "chases" | "skiptarget" | "prey" | "target_x" | "target_y"
                | "u_mod" => "Targeting",
                "wander" | "wander_timer" | "temp_speed_x" | "temp_speed_y" | "prev_x"
                | "prev_y" | "walking" | "standing" | "walkto_x" | "walkto_y" => {
                    "Walking and wandering"
                }
                "dashing" | "dash_timer" | "dash_length" | "dash_speed_x" | "dash_speed_y"
                | "jumping" | "random_dash_jump" => "Dash and jump",
                "hitby" | "hit" | "face_hit1" | "face_hit2" | "knockback" | "damageDealt"
                | "damageTaken" => "Hits and damage",
                "health" | "health_max" | "x" | "y" | "body_y" => "Vitals and position",
                "agility" | "strength" | "defense" | "magic" | "level" | "exp" | "exp_next"
                | "magic_current" | "magic_max" | "magic_regen" => "Character stats",
                "weapon_agility"
                | "weapon_strength"
                | "weapon_defense"
                | "weapon_magic"
                | "weapon_critical"
                | "weapon_magic_type"
                | "weapon_magic_chance"
                | "weapon_level" => "Weapon stats",
                "attack_pow" | "punch_pow_low" | "punch_pow_medium" | "punch_pow_high"
                | "punch_pow_max" | "arrow_pow" | "magic_pow" | "magic_sustain_pow"
                | "recovery" | "speed_x" | "speed_y" => "Combat and resistances",
                k if k.starts_with("resists")
                    && castle_telemetry_studio::attributes::vanilla_path(k) =>
                {
                    "Combat and resistances"
                }
                k if castle_telemetry_studio::attributes::vanilla_path(k) => "Vanilla properties",
                _ => "Additional fields in this log",
            },
            Self::Appearance(_) => "Appearance",
            Self::Binding(_) => "Button codes",
            Self::Record(s) if matches!(s.as_str(), "ai_role" | "prey_target") => "Targeting",
            Self::Record(s) if matches!(s.as_str(), "wander_cleared" | "walk_priority") => {
                "Walking and wandering"
            }
            Self::Record(s) if s.starts_with("weapon_") => "Weapon observations",
            Self::Record(s)
                if matches!(
                    s.as_str(),
                    "frame"
                        | "frames"
                        | "body_frame"
                        | "body_frames"
                        | "body_rotation"
                        | "facing"
                        | "fx_label"
                        | "spin_frame"
                        | "spin_frames"
                        | "inner_frame"
                        | "inner_frames"
                ) || s.ends_with("_scale")
                    || s.contains("_offset_") =>
            {
                "Animation"
            }
            Self::Record(_) => "Record",
        }
    }

    pub fn pin_name(&self) -> &str {
        match self {
            Self::Property(k) if k == "health" => "HP",
            Self::Property(k) if k == "health_max" => "Max HP",
            Self::Property(k) if k == "priority" => "Priority number",
            Self::Property(k) if k == "prey" => "Prey reference (raw)",
            Self::Record(k) if k == "prey_target" => "Current prey",
            Self::Record(k) if k == "ai_role" => "AI role (derived)",
            _ => self.name(),
        }
    }

    pub fn pin_hint(&self) -> Option<&'static str> {
        match self {
            Self::Property(k) if k == "prey" => Some(
                "The game's recorded prey reference. Choose Current prey to see which actor it points to.",
            ),
            Self::Record(k) if k == "prey_target" => Some(
                "Studio matches the recorded prey reference to an actor on this tick. Player names and slots help identify the target.",
            ),
            Self::Record(k) if k == "ai_role" => Some(
                "Studio interprets recorded targeting fields using Vanilla rules. Mods can assign different roles.",
            ),
            _ => None,
        }
    }

    pub fn caption(&self) -> String {
        match self {
            Self::Property(k) if k == "priority" => super::i18n::tr("Priority").into(),
            Self::Property(k) if self.pin_name() != k => super::i18n::tr(self.pin_name()).into(),
            Self::Property(_) => self.pin_name().into(),
            Self::Binding(k) => format!("button_{k}"),
            Self::Appearance(k) => format!("appearance.{k}"),
            Self::Record(k) if k == "wander_cleared" => super::i18n::tr("Wander false seen").into(),
            Self::Record(k) if self.pin_name() != k => super::i18n::tr(self.pin_name()).into(),
            Self::Record(_) if self.group() != "Record" => self.pin_name().into(),
            Self::Record(k) => format!("record.{k}"),
        }
    }

    pub fn is_health(&self) -> bool {
        matches!(self, Self::Property(k) if k == "health" || k == "health_max")
    }
}

/// A missing UID permits inspecting just that sample. A reused slot cannot
/// inherit a selection, appearance or mapping from a different actor.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum Identity {
    Tracked {
        context: u32,
        uid: u64,
    },
    Sample {
        context: u32,
        tick: u64,
        index: usize,
    },
}

#[derive(Clone, Copy, Default)]
struct Metadata<'a> {
    appearance: Option<&'a Value>,
    bindings: [Option<&'a Value>; 2],
}

#[derive(Clone, Copy)]
pub(super) struct Actor<'a> {
    pub record: &'a Value,
    rows: &'a [Value],
    pub id: Identity,
    metadata: Metadata<'a>,
    pub sprite: Option<&'a castle_telemetry_studio::assets::Sprite>,
    pub animation: Option<castle_telemetry_studio::animation::Selected<'a>>,
}

// The old recorder wrote an uncached appearance directly after an
// anonymous entity. Only accept that exact pair. Never give UID zero
// a history or join by slot across ticks.
fn paired_appearance<'a>(v: &Value, next: Option<&'a Value>) -> Option<&'a Value> {
    let a = next?;
    (v["uid"] == 0
        && a["uid"] == 0
        && a["event"] == "appearance"
        && v["flags"].as_u64()? & 2 != 0
        && v["seq"].as_u64()?.checked_add(1)? == a["seq"].as_u64()?
        && ["flags", "context", "tick", "slot", "qpc"]
            .iter()
            .all(|&key| v[key].is_u64() && v[key] == a[key]))
    .then_some(a)
}

pub(super) fn actors(detail: &Detail) -> Vec<Actor<'_>> {
    // Session::detail has already resolved historical metadata at this tick.
    let mut metadata: BTreeMap<u64, Metadata<'_>> = BTreeMap::new();
    for v in &detail.records {
        let Some(uid) = v["uid"].as_u64().filter(|u| *u != 0) else {
            continue;
        };
        match v["event"].as_str() {
            Some("appearance") => metadata.entry(uid).or_default().appearance = Some(v),
            Some("input_mapping") => {
                let part = usize::from(v["properties"].get("start").is_none());
                metadata.entry(uid).or_default().bindings[part] = Some(v);
            }
            _ => {}
        }
    }
    detail
        .records
        .iter()
        .enumerate()
        .filter(|(_, v)| v["event"] == "entity")
        .map(|(index, record)| {
            let context = detail.context;
            let uid = record["uid"].as_u64().unwrap_or(0);
            let id = if uid == 0 {
                Identity::Sample {
                    context,
                    tick: detail.tick,
                    index,
                }
            } else {
                Identity::Tracked { context, uid }
            };
            Actor {
                record,
                rows: &detail.records,
                id,
                sprite: None,
                animation: None,
                metadata: if uid == 0 {
                    Metadata {
                        appearance: paired_appearance(record, detail.records.get(index + 1)),
                        ..Default::default()
                    }
                } else {
                    metadata.get(&uid).copied().unwrap_or_default()
                },
            }
        })
        .collect()
}

// A pooled root can stay on the same frame for hundreds of ticks after
// its children have finished. Only classify a parent with *no* lasting
// content of its own. A static layer, a held child or missing art keeps
// the ordinary fallback. Never advance a child from elapsed time.
fn transient_parent(movie: &World, record: &Value) -> bool {
    if record["frames"].as_u64() != Some(movie.stage.len() as u64)
        || ["body_frame", "child_frame", "inner_frame"]
            .iter()
            .any(|k| !record[*k].is_null())
    {
        return false;
    }
    let Some(page) = record["frame"]
        .as_u64()
        .and_then(|f| usize::try_from(f).ok()?.checked_sub(1))
        .and_then(|i| movie.stage.get(i))
    else {
        return false;
    };
    page.len() > 1
        && page.iter().all(|part| {
            movie
                .clips
                .get(&part.id)
                .is_some_and(|frames| frames.len() > 1 && frames.last().is_some_and(Vec::is_empty))
        })
}

// An observed parent cannot establish the playheads or transforms
// of independently animated children, even at the first observed tick.
fn unobserved_fx_children(actor: Actor<'_>, movie: Option<&World>) -> bool {
    let Some(frame) = actor.animation else {
        return false;
    };
    let label = frame.pose.label.as_str();
    frame.pose.period == 1
        && (label == "Root only" || label.ends_with(" (root only)"))
        && movie.is_some_and(|w| transient_parent(w, actor.record))
}

pub(super) fn styled<'a>(detail: &'a Detail, info: Option<&'a Info>) -> Vec<Actor<'a>> {
    let mut list = actors(detail);
    if let Some(info) = info
        && let Some(bundle) = info.assets.as_ref()
    {
        let scene = info
            .ticks
            .binary_search_by_key(&(detail.context, detail.tick), |t| (t.context, t.tick))
            .map(|i| info.ticks[i].scene())
            .unwrap_or("");
        let effects = bundle.manifest.movies.get("@pooled");
        for a in &mut list {
            let source = if a.world_object() {
                a.record
            } else {
                a.appearance()
            };
            // The bar's outer animation supplies its lifetime. Its fill and
            // position come from the live display tree. An atlas thumbnail
            // always shows the first fill, even when the target is nearly dead.
            if a.needs_live_bar() {
                a.sprite = None;
                continue;
            }
            a.sprite = bundle.sprite_with_record(a.role(), scene, source, a.record);
            if let Some(film) = a
                .sprite
                .and_then(|rule| rule.animation)
                .and_then(|id| bundle.manifest.animations.get(id))
            {
                a.animation = film.select_with_effects(a.record, effects);
                if a.effect() && (a.animation.is_none() || unobserved_fx_children(*a, effects)) {
                    // Keep the root selection for inspection. A measured
                    // visual_tree, including a blank one, draws independently.
                    a.sprite = None;
                }
            }
        }
    }
    list
}
impl<'a> Actor<'a> {
    pub fn needs_live_bar(&self) -> bool {
        self.record["fx_label"] == "enemy_healthbar"
    }
    // A measured popup subtree wins, including an empty final frame. A
    // numeric value and a critical flag alone do not identify the banner's
    // playhead. Show those readings as text when the art cannot be trusted.
    pub fn popup_needs_readout<T>(&self, branch: Option<&[T]>, sprites: bool) -> bool {
        if let Some(parts) = branch {
            return !sprites && !parts.is_empty();
        }
        match self.animation {
            Some(frame) if frame.tile.blank => false,
            Some(_) => !sprites || self.record["display_critical"] == true,
            None => true,
        }
    }
    pub fn frost_king(&self) -> bool {
        self.role() == "enemy" && self.sprite.is_some_and(|sprite| {
            let id = sprite.source_id();
            ["actor-efrost2-", "actor-efrost-", "actor-lefrost-"]
                .iter().any(|prefix| id.starts_with(*prefix))
        })
    }
    pub fn frost_teleport(&self) -> bool {
        let v = self.record;
        let int = |k: &str| v[k].as_u64().unwrap_or_default();
        self.frost_king() && castle_telemetry_studio::session::frost_teleport(
            v["display_visible"].as_bool(),
            [int("frame"), int("frames")],
            [int("child_frame"), int("child_frames")],
        )
    }
    // Without a live branch, older Demos can have no matching tile for
    // an inactive teleport. A static portrait would cover the blank frames.
    pub fn missing_teleport_pose(&self) -> bool {
        self.animation.is_none() && self.frost_teleport() && !self.active()
    }
    pub fn boss_name(&self) -> Option<&'static str> {
        if self.role() != "enemy" {
            return None;
        }
        let p = &self.appearance()["properties"];
        let name = p["instance_name"]["value"].as_str().unwrap_or("");
        let id = self.sprite.map_or("", |s| s.source_id());
        if name == "e_barboss2" || id.starts_with("actor-ebarboss2-") {
            Some("Barbarian Boss")
        } else if name == "e_warmach2" || id.starts_with("actor-ewarmach2-") {
            Some("War Machine")
        } else if self.frost_king() {
            Some("Frost King")
        } else if ["boss_meter", "boss"]
            .iter()
            .any(|k| p[*k]["status"] == "ok" && p[*k]["value"] == true)
        {
            Some("Boss")
        } else {
            None
        }
    }
    pub fn appearance(&self) -> &'a Value {
        self.metadata.appearance.unwrap_or(&Value::Null)
    }

    pub fn effect(&self) -> bool {
        castle_telemetry_studio::session::is_effect(self.role())
    }
    pub fn world_object(&self) -> bool {
        self.effect() || matches!(self.role(), "animal" | "drop" | "projectile")
    }
    pub fn height(&self) -> Option<f64> {
        if self.role() == "projectile" {
            let y = self.record["body_offset_y"].as_f64()?;
            return Some(-y * self.record["y_scale"].as_f64().unwrap_or(100.) / 100.);
        }
        if self.world_object() {
            return None;
        }
        if self.record["child_frames"].as_u64().is_some_and(|n| n > 0)
            && self.record.get("body_frame").is_none()
            && self.record["body_offset_y"].as_f64().is_none()
        {
            return Some(0.);
        }
        let y = castle_telemetry_studio::session::property(self.record, "body_y")?;
        Some(if y == 0. { 0. } else { -y })
    }
    pub fn motion(&self) -> String {
        let v = self.record;
        let mut parts = Vec::new();
        if let Some(d @ ("left" | "right")) = v["facing"].as_str() {
            parts.push(if d == "left" { "← Left" } else { "Right →" }.to_owned());
        }
        for (key, total, label) in [
            ("frame", "frames", "Clip"),
            ("body_frame", "body_frames", "Body"),
            ("child_frame", "child_frames", "Child"),
            ("inner_frame", "inner_frames", "Inner"),
            ("laser_frame", "laser_frames", "Laser"),
            ("spin_frame", "spin_frames", "Spin"),
        ] {
            if let Some(n) = v[key].as_u64() {
                let mut s = format!("{label} {n}");
                if let Some(m) = v[total].as_u64() {
                    s.push_str(&format!("/{m}"));
                }
                parts.push(s);
            }
        }
        parts.join("  ")
    }
    pub fn role(&self) -> &'a str {
        self.record["role"].as_str().unwrap_or("unknown")
    }

    pub fn name(&self) -> String {
        if self.world_object() {
            let p = &self.record["properties"];
            if self.effect() {
                let id = self.record["uid"].as_u64().unwrap_or_default();
                let name = self.record["fx_label"]
                    .as_str()
                    .or_else(|| self.animation.map(|f| f.pose.label.as_str()))
                    .filter(|s| !s.is_empty())
                    .unwrap_or(self.role());
                return format!("{}  #{id}", name.replace('_', " "));
            }
            if self.role() == "projectile" {
                let id = self.record["uid"].as_u64().unwrap_or_default();
                let kind = p["projectile_type"]["value"]
                    .as_u64()
                    .filter(|n| *n > 0)
                    .map(|n| format!("Shot {n}"))
                    .or_else(|| {
                        p["item_type"]["value"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .map(|s| s.replace('_', " "))
                    })
                    .unwrap_or_else(|| "Shot".into());
                return format!("{kind}  #{id}");
            }
            let (name, key) = if self.role() == "animal" {
                ("Orb", "animal_type")
            } else {
                ("Drop", "item_type")
            };
            let kind = value_text(&p[key]);
            let id = self.record["uid"].as_u64().unwrap_or_default();
            return format!("{name} {kind}  #{id}");
        }
        let prefix = match self.role() {
            "player" => "P",
            "ally" => "A",
            "enemy" if self.boss_name().is_some() => "B",
            "enemy" => "E",
            _ => "?",
        };
        let slot = self.record["slot"]
            .as_u64()
            .map_or_else(|| "?".into(), |v| v.to_string());
        let mut label = format!("{prefix}{slot}");
        if self.role() == "player" && let Some(n) = self.record["slot"].as_u64()
            && let Some(name) = castle_telemetry_studio::targeting::player_name(self.rows, n)
        {
            label.push_str(&format!(" · {name}"));
        }
        match self.id {
            Identity::Tracked { uid, .. } => format!("{label}  #{uid}"),
            Identity::Sample { .. } => format!("{label}  #?"),
        }
    }

    pub fn active(&self) -> bool {
        if self.effect() || matches!(self.role(), "drop" | "projectile") {
            return true;
        } // Capture has already checked the live FX body and type evidence.
        let value = &self.record["properties"]["active"]["value"];
        value != false && value.as_f64() != Some(0.)
    }

    // The separate raw prey field and the inspector's JSON hover remain intact.
    pub fn readout(&self, field: &Field) -> Option<std::borrow::Cow<'a, Value>> {
        use std::borrow::Cow;
        let cell = self.cell(field)?;
        if !matches!(field, Field::Property(k) if k == "prey" && self.record.get("prey_target").is_some())
            && (cell.get("object").is_some() || cell.get("uid").is_some())
            && let Some(label) = castle_telemetry_studio::targeting::reference_label(self.rows, cell)
        {
            return Some(Cow::Owned(Value::String(label)));
        }
        Some(Cow::Borrowed(cell))
    }

    pub fn cell(&self, field: &Field) -> Option<&'a Value> {
        match field {
            Field::Property(k) => self.record["properties"].get(k),
            Field::Appearance(k) => {
                let explicit = self.appearance()["properties"].get(k);
                if explicit.is_some()
                    || self.record.get("attribute_count").is_none()
                    || self.world_object()
                {
                    explicit
                } else if matches!(
                    k.as_str(),
                    "weapon"
                        | "helmet"
                        | "shield"
                        | "emblem"
                        | "p_type"
                        | "e_type"
                        | "charcolor"
                        | "npc"
                        | "human"
                        | "player_num"
                        | "beefy"
                        | "port"
                        | "boss"
                ) {
                    self.record["properties"].get(k)
                } else {
                    None
                }
            }
            Field::Binding(k) => self
                .metadata
                .bindings
                .iter()
                .flatten()
                .find_map(|m| m["properties"].get(k)),
            Field::Record(k) => self.record.get(k),
        }
    }
}

/// Preserve the number in the log. Health-bar clipping and coordinate
/// transforms must never be applied to numeric readouts.
pub(super) fn value_text(cell: &Value) -> String {
    if !cell.is_object() {
        if let Some(s) = cell.as_str() {
            return s.to_owned();
        }
        return scalar(cell);
    }
    if let Some(status) = cell["status"].as_str().filter(|s| *s != "ok") {
        return status.into();
    }
    if let Some(object) = cell["object"].as_str() {
        return object.into();
    }
    if cell["type"] == 8 {
        match cell["string_status"].as_u64() {
            Some(0) => return "unreadable".into(),
            Some(2) => return format!("{}…", scalar(&cell["value"])),
            _ => {}
        }
    }
    if cell["value"].is_null() {
        return match cell["type"].as_u64() {
            Some(0x8000_0000) => "undefined",
            Some(16) => "non-finite",
            _ => "unknown",
        }
        .into();
    }
    scalar(&cell["value"])
}

fn scalar(value: &Value) -> String {
    let text = value.to_string();
    if value.is_f64() && text.ends_with(".0") {
        return text[..text.len() - 2].to_owned();
    }
    text
}

pub(super) fn hp_text(actor: Actor<'_>, fields: &[&Field]) -> Option<String> {
    let mut current = None;
    let mut maximum = None;
    for field in fields.iter().filter(|f| f.is_health()) {
        let text = actor
            .cell(field)
            .map(value_text)
            .unwrap_or_else(|| "—".into());
        if field.name() == "health" {
            current = Some(text)
        } else {
            maximum = Some(text)
        }
    }
    match (current, maximum) {
        (Some(h), Some(m)) => Some(format!("HP {h} / {m}")),
        (Some(h), None) => Some(format!("HP {h}")),
        (None, Some(m)) => Some(format!("Max HP {m}")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_unmeasured_fully_transient_multiclip_fx_need_a_tree() {
        let place = |id, depth| {
            json!({"id":id,"depth":depth,"name":"","mask":0,
            "transform":[1,0,0,1,0,0],"tint":{"multiplier":[1,1,1,1],"offset":[0,0,0,0]}})
        };
        let mut movie: World = serde_json::from_value(json!({
            "stage":[[],[place(10,1),place(10,3)]],
            "items":[], "clips":{"10":[[place(44,1)],[]]},
            "shapes":{}, "omitted":0, "rect":[0,0,100,100]
        }))
        .unwrap();
        let mut record = json!({"frames":2,"frame":2});
        assert!(transient_parent(&movie, &record));
        for key in ["child_frame", "body_frame", "inner_frame"] {
            record[key] = 1.into();
            assert!(!transient_parent(&movie, &record));
            record[key] = Value::Null;
        }
        record["frames"] = 3.into();
        assert!(!transient_parent(&movie, &record));
        record["frames"] = 2.into();
        movie.stage[1].push(serde_json::from_value(place(44, 5)).unwrap());
        assert!(!transient_parent(&movie, &record));
        movie.stage[1].pop();
        let held = movie.clips[&10][0].clone();
        movie.clips.get_mut(&10).unwrap()[1] = held;
        assert!(!transient_parent(&movie, &record));
    }

    #[test]
    #[ignore = "Set CT_POPUP_SESSION to the 0.7.3 recording with modded popup banners"]
    fn old_popup_banner_is_never_used_for_healing() {
        use castle_telemetry_studio::session::Session;
        let path = std::env::var_os("CT_POPUP_SESSION").unwrap();
        let mut session = Session::open(std::path::Path::new(&path), |_| {}).unwrap();
        let info = session.info.clone();
        let i = info
            .ticks
            .iter()
            .position(|t| t.context == 10 && t.tick == 2443)
            .unwrap();
        let d = session.detail(i).unwrap();
        let mut values = Vec::new();
        let mut blanks = 0;
        for a in styled(&d, Some(&info))
            .into_iter()
            .filter(|a| a.record["fx_label"] == "damage_val")
        {
            assert_eq!(a.record["display_critical"], false);
            if a.popup_needs_readout::<()>(None, true) {
                assert!(a.sprite.is_none() && a.animation.is_none());
                values.push(a.record["display_number"].as_i64().unwrap());
            } else {
                assert!(a.animation.unwrap().tile.blank);
                blanks += 1;
            }
            // A verified display list (including an empty one) supersedes
            // both the annotation and the legacy atlas.
            assert!(!a.popup_needs_readout(Some(&[()]), true));
            assert!(!a.popup_needs_readout::<()>(Some(&[]), true));
        }
        assert_eq!(values, [112; 4]);
        assert_eq!(blanks, 16);
    }

    #[test]
    #[ignore = "Set CT_FX_SESSION to the 0.7.3 level58 smoke recording"]
    fn old_fade_root_is_not_parked_on_the_screen() {
        use castle_telemetry_studio::session::Session;
        let path = std::env::var_os("CT_FX_SESSION").unwrap();
        let mut session = Session::open(std::path::Path::new(&path), |_| {}).unwrap();
        let info = session.info.clone();
        // Seek out of order. Even the first parent observation cannot prove
        // child playheads or transforms. Keep the parent inspectable only.
        for (tick, expected) in [(4100, 20), (4024, 2), (4100, 20)] {
            let i = info
                .ticks
                .iter()
                .position(|t| t.context == 10 && t.tick == tick)
                .unwrap();
            let d = session.detail(i).unwrap();
            let smoke: Vec<_> = styled(&d, Some(&info))
                .into_iter()
                .filter(|a| {
                    a.record["fx_label"] == "smokefade"
                        && a.record["uid"].as_u64().is_some_and(|id| id >= 3554)
                })
                .collect();
            assert_eq!(smoke.len(), expected);
            assert!(smoke.iter().all(|a| a.animation.is_some()));
            assert!(smoke.iter().all(|a| a.sprite.is_none()));
            if tick == 4100 {
                check_measured_children(&d, smoke[0].record, &info);
            }
        }
    }

    // Inject synthetic visual pages in a test copy only. Use this recording's
    // actual FX dictionary to verify that frame 26 has zero alpha and frame
    // 27 has no shapes. A recorded branch wins even on a long-lived parent.
    fn check_measured_children(d: &Detail, actor: &Value, info: &Info) {
        use crate::gui::{
            Settings,
            world::{Browser, Rendered},
        };
        use std::fmt::Write;
        let mut browser = Browser::default();
        let ctx = eframe::egui::Context::default();
        let cat = info.assets.as_deref().unwrap();
        let mut sample = d.clone();
        for (frames, expected) in [
            ([23, 24, 25, 26], 3),
            ([26, 27, 25, 27], 1),
            ([27; 4], 0),
            ([1; 4], 4),
        ] {
            let mut nodes = String::new();
            let mut count = 0u16;
            let mut node =
                |parent: u16, symbol: u16, depth: i32, frame: u16, total: u16, life: u32| {
                    let flags: u16 = if parent == 0 {
                        15
                    } else if total > 0 {
                        3
                    } else {
                        2
                    };
                    let mut bytes = [0u8; 44];
                    for (offset, n) in [
                        (0, parent),
                        (2, symbol),
                        (8, frame),
                        (10, total),
                        (14, flags),
                    ] {
                        bytes[offset..offset + 2].copy_from_slice(&n.to_le_bytes());
                    }
                    bytes[4..8].copy_from_slice(&depth.to_le_bytes());
                    bytes[16..20].copy_from_slice(&100f32.to_le_bytes());
                    bytes[20..24].copy_from_slice(&100f32.to_le_bytes());
                    bytes[40..44].copy_from_slice(&life.to_le_bytes());
                    for b in bytes {
                        write!(nodes, "{b:02x}").unwrap();
                    }
                    count += 1;
                    count
                };
            node(
                0,
                0,
                actor["display_depth"].as_i64().unwrap() as i32,
                13,
                227,
                actor["allocation_cookie"].as_u64().unwrap() as u32,
            );
            for (i, n) in frames.into_iter().enumerate() {
                let parent = node(1, 45, 2 * i as i32 - 16383, n, 27, i as u32 + 1);
                if n < 27 {
                    node(parent, 44, -16383, 0, 0, 0);
                }
            }
            sample.records = vec![
                actor.clone(),
                json!({"event":"visual_tree","uid":actor["uid"],
                "first":0,"flags":5,"nodes":nodes}),
            ];
            let mut rendered = Rendered::default();
            browser.draw_visuals(&ctx, &sample, cat, &Settings::default(), &mut rendered);
            assert_eq!(rendered.actor(actor).unwrap().len(), expected, "{frames:?}");
        }
    }

    #[test]
    fn numeric_status_and_missing_values_are_distinct() {
        for (v, expected) in [
            (json!({"status":"ok","type":4,"value":0}), "0"),
            (json!({"status":"ok","type":16,"value":-11.125}), "-11.125"),
            (
                json!({"status":"ok","type":16,"value":1.00000012}),
                "1.00000012",
            ),
            (json!({"status":"ok","type":16,"value":null}), "non-finite"),
            (json!({"status":"ok","type":2,"value":false}), "false"),
            (json!({"status":"missing","value":0}), "missing"),
            (
                json!({"status":"ok","type":8,"string_status":2,"value":"abc"}),
                "\"abc\"…",
            ),
            (json!(18446744073709551615u64), "18446744073709551615"),
        ] {
            assert_eq!(value_text(&v), expected);
        }
    }

    #[test]
    fn custom_names_mappings_and_appearance_stay_separate() {
        let mut info = Info::default();
        for path in [
            "entity.properties.ai.mode.value",
            "entity.properties.ai.mode.raw_bits",
            "appearance.properties.ai.mode.value",
            "input_mapping.properties.ai.mode.value",
            "entity.uid",
            "call_enter.properties.ignore.status",
        ] {
            info.fields.insert(path.into());
        }
        let fields = Field::discover(&info);
        assert_eq!(fields.len(), 4);
        let data = Detail {
            context: 7,
            tick: 4,
            rng: vec![],
            state: None,
            state_phase: String::new(),
            records: vec![
                json!({"event":"entity","uid":9,"properties":{"ai.mode":{"value":5}}}),
                json!({"event":"appearance","uid":9,"properties":{"ai.mode":{"value":6}}}),
                json!({"event":"input_mapping","uid":9,"properties":{"ai.mode":{"value":7}}}),
                json!({"event":"entity","uid":0}),
                json!({"event":"appearance","uid":0,"properties":{"ai.mode":{"value":8}}}),
            ],
        };
        let samples = actors(&data);
        let read = |field: &Field| value_text(samples[0].cell(field).unwrap());
        assert_eq!(
            fields.iter().map(read).collect::<Vec<_>>(),
            ["5", "6", "7", "9"]
        );
        assert!(samples[1].cell(&fields[1]).is_none());
        assert!(matches!(samples[1].id, Identity::Sample { tick: 4, .. }));
        let hp = health_fields();
        assert_eq!(
            hp_text(samples[0], &hp.iter().collect::<Vec<_>>()).as_deref(),
            Some("HP — / —")
        );
    }
}

#[test]
fn display_search_matches_labels_codes_and_aliases() {
    assert!(Field::Property("magic_timer".into()).matches_search("magic timer"));
    assert!(Field::Record("ai_role".into()).matches_search("AI role"));
    assert!(Field::Property("weapon_critical".into()).matches_search("crit chance"));
    assert!(!matches_words("enemy", "Player inputs"));
    assert!(matches_words("Boomerang", "Boomerang trails"));
}

#[test]
fn anonymous_appearance_requires_exact_native_pair() {
    let v = serde_json::json!({"event":"entity","seq":10,"tick":99595,"slot":7,"flags":2,"uid":0,"context":10,"qpc":88});
    let mut a = v.clone();
    a["seq"] = 11.into();
    a["event"] = "appearance".into();
    assert!(paired_appearance(&v, Some(&a)).is_some());
    for key in ["slot", "tick", "seq", "uid", "qpc", "context", "flags"] {
        let mut bad = a.clone();
        bad[key] = 314.into();
        assert!(paired_appearance(&v, Some(&bad)).is_none());
    }
}
#[cfg(test)]
mod recorded_bars {
    use super::*;
    use crate::gui::{
        Settings,
        world::{Browser, Rendered},
    };
    use castle_telemetry_studio::{artwork::Placement, container, session::Session};
    use eframe::egui;

    // Construct a test page in memory from the supplied movie. Only the
    // independent health selector differs between the two test samples.
    fn page(world: &World, record: &Value, selector: u16) -> Value {
        fn children(
            w: &World,
            nodes: &mut Vec<u8>,
            parent: u16,
            page: &[Placement],
            selector: u16,
        ) {
            for p in page {
                assert!(nodes.len() < 28 * 44);
                let clips = w.clips.get(&p.id);
                let total = clips.map_or(0, Vec::len) as u16;
                let frame = if p.name == "health" {
                    assert_eq!(total, 26);
                    selector
                } else {
                    u16::from(total > 0)
                };
                let [a, b, c, d, x, y] = p.coefficients();
                nodes.extend(parent.to_le_bytes());
                nodes.extend(p.id.to_le_bytes());
                nodes.extend((i32::from(p.depth) - 16384).to_le_bytes());
                for v in [frame, total, 0, if total > 0 { 3 } else { 2 }] {
                    nodes.extend(v.to_le_bytes());
                }
                for v in [a * 100., d * 100., b, c, x / 20., y / 20.] {
                    nodes.extend((v as f32).to_le_bytes());
                }
                let index = 1 + (nodes.len() / 44) as u16;
                nodes.extend(u32::from(index).to_le_bytes());
                if let Some(pages) = clips {
                    children(w, nodes, index, &pages[usize::from(frame - 1)], selector);
                }
            }
        }
        let frame = record["frame"].as_u64().unwrap() as u16;
        let depth = record["display_depth"].as_i64().unwrap() as i32;
        let life = record["allocation_cookie"].as_u64().unwrap() as u32;
        let mut nodes = vec![0u8; 44];
        nodes[4..8].copy_from_slice(&depth.to_le_bytes());
        nodes[8..10].copy_from_slice(&frame.to_le_bytes());
        nodes[10..12].copy_from_slice(&(world.stage.len() as u16).to_le_bytes());
        nodes[14] = 15;
        nodes[16..20].copy_from_slice(&100f32.to_le_bytes());
        nodes[20..24].copy_from_slice(&100f32.to_le_bytes());
        nodes[40..44].copy_from_slice(&life.to_le_bytes());
        children(
            world,
            &mut nodes,
            1,
            &world.stage[usize::from(frame - 1)],
            selector,
        );
        serde_json::json!({"event":"visual_tree","uid":record["uid"],"first":0,"flags":5,"nodes":container::hex(&nodes)})
    }

    #[test]
    #[ignore = "requires CT_REFRACTED_SESSION with the original level30 health bar"]
    fn refracted_healthbar_uses_measured_child() {
        let path = std::env::var_os("CT_REFRACTED_SESSION").unwrap();
        let mut session = Session::open(std::path::Path::new(&path), |_| {}).unwrap();
        let info = session.info.clone();
        let index = info
            .ticks
            .iter()
            .position(|t| t.context == 11 && t.tick == 9777)
            .unwrap();
        let mut detail = session.detail(index).unwrap();
        let bar = styled(&detail, Some(&info))
            .into_iter()
            .find(|a| a.record["fx_label"] == "enemy_healthbar")
            .unwrap();
        assert!(
            bar.sprite.is_none(),
            "the atlas cannot tell which fill is visible"
        );
        let actor = bar.record.clone();
        assert!(
            !detail
                .records
                .iter()
                .any(|r| r["event"] == "visual_tree" && r["uid"] == actor["uid"])
        );
        let cat = info.assets.as_deref().unwrap();
        let mut browser = Browser::default();
        let ctx = egui::Context::default();
        let mut draw = |sample: &Detail| {
            let mut view = Rendered::default();
            browser.draw_visuals(&ctx, sample, cat, &Settings::default(), &mut view);
            view.actor(&actor).map(|parts| {
                parts
                    .iter()
                    .map(|layer| layer.bounds(&|x, y| egui::pos2(x as f32, y as f32)))
                    .collect::<Vec<_>>()
            })
        };
        detail.records = vec![actor.clone()];
        assert!(draw(&detail).is_none());
        let [full, partial] = [1, 14].map(|selector| {
            detail.records.truncate(1);
            detail
                .records
                .push(page(&cat.manifest.movies["@pooled"], &actor, selector));
            draw(&detail).expect("the measured branch must be used")
        });
        assert!(
            full.len() >= 2 && partial.len() >= 2,
            "outline and fill must both be present"
        );
        assert_eq!(full[0], partial[0], "the outline must stay fixed");
        assert_ne!(full[1], partial[1], "the fill must follow the nested frame");
    }
}
