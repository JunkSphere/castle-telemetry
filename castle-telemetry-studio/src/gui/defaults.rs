//! Per-setting resets use the same defaults as a fresh Studio profile.
use super::*;

#[derive(Clone, PartialEq, Eq)]
enum Target {
    Leaf(String),
    Shortcut(String),
    Label(String),
    Pin(Field),
    Raw(String),
}

struct Row {
    target: Target,
    title: String,
    current: String,
    default: String,
    changed: bool,
}

fn toggle(enabled: bool) -> &'static str {
    if enabled { "On" } else { "Off" }
}

fn overlay(i: usize) -> &'static str {
    overlays::NAMES.get(i).copied().unwrap_or("Guide")
}

fn title(path: &str) -> String {
    let (area, key) = match path
        .trim_start_matches('/')
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["styles", "items", n, key] => (overlay(n.parse().unwrap_or_default()), *key),
        ["styles", "enabled", n] => (
            overlay(overlays::MELEE + n.parse::<usize>().unwrap_or_default()),
            "Include attack type",
        ),
        ["styles", "custom", n] => (
            overlay(overlays::BSP + n.parse::<usize>().unwrap_or_default()),
            "Use custom style",
        ),
        ["styles", "selected"] => ("Overlays", "Selected category"),
        ["ui", key] => ("Interface", *key),
        ["limit"] => ("Sharing", "Part limit (bytes)"),
        ["match_sound_speed"] => ("Audio", "Match speed and pitch"),
        ["play_sounds"] => ("Audio", "Play sounds"),
        ["muted_sounds"] => ("Audio", "Muted sounds"),
        ["sound_key_preview"] => ("Audio", "Preview sounds with arrow keys"),
        ["audio_gain"] => ("Audio", "Volume"),
        ["show_artwork_notice"] => ("Files", "Missing artwork reminder"),
        [key] => ("Display", *key),
        _ => ("Other", path),
    };
    let label = match path {
        "/ui/zoom" => "UI scale",
        "/ui/sidebar" => "Checklist panel",
        "/ui/art" => "Art and sound library",
        "/ui/art_width" => "Art library width",
        "/ui/sound_tab" => "Sounds tab",
        "/ui/art_click" => "Select artwork in Positions",
        "/ui/values" => "Live values",
        "/ui/swap" => "Checklist on the right",
        "/ui/speed" => "Playback speed",
        "/ui/delay_ms" => "Hold delay (ms)",
        "/ui/file_tools" => "Quick actions",
        "/ui/status" => "Status bar",
        "/ui/light" => "Light theme",
        "/ui/custom" => "Custom colours",
        "/ui/compact" => "Compact spacing",
        "/ui/canvas" => "World canvas colour",
        "/ui/grid" => "World grid colour",
        "/ui/plot" => "Timeline colour",
        "/ui/inactive" => "Inactive segment colour",
        "/ui/panel" => "Panel colour",
        "/ui/window" => "Window colour",
        "/ui/text" => "Text colour",
        "/ui/accent" => "Accent colour",
        "/labels" => "Entity IDs",
        "/health" => "Health bars",
        "/animals" => "Animal orbs",
        "/orb_shadows" => "Animal orb shadows",
        "/allies" => "NPC allies",
        "/drops" => "Item drops",
        "/motion" => "Facing and frames",
        "/animations" => "Character animations",
        "/characters" => "Character sprites",
        "/height_values" => "Height numbers",
        "/elevated_sprites" => "Apply body height",
        "/geometry" => "BSP lines",
        "/frame2_other" => "Other frame 2 guides",
        "/hud" => "HUD",
        "/hud_values" => "HP telemetry overlay",
        "/menus" => "Lobby and menus",
        "/camera" => "Camera bounds",
        "/origin" => "World origin",
        "/inactive" => "Inactive objects",
        "/artwork" => "Level artwork",
        "/splash" => "Splash magic",
        "/magic_jump" => "Magic jumps",
        "/dust" => "Footstep dust",
        "/aura" => "Magic auras",
        "/impacts" => "Projectile impacts",
        "/explosions" => "Bomb explosions",
        "/other_fx" => "Other FX",
        "/hitboxes" => "Attack hitboxes",
        "/by_slot" => "Follow by slot",
        "/compare_slot" => "Compare by slot",
        _ => match key {
            "stroke" => "Line colour and opacity",
            "inside" => "Fill colour and opacity",
            "weight" => "Line width",
            "gap" => "Line spacing",
            "dash" => "Dash length",
            "label" => "Show name",
            _ => key,
        },
    };
    let mut label = label.replace('_', " ");
    if let Some(first) = label.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    format!("{area}  /  {label}")
}

fn display(path: &str, value: &Value) -> String {
    match value {
        Value::Null => "Auto".into(),
        Value::Bool(b) => toggle(*b).into(),
        Value::String(text) => text.clone(),
        Value::Array(parts) if path == "/muted_sounds" => parts.len().to_string(),
        Value::Array(parts) => {
            let mut text = String::from("#");
            for part in parts {
                text.push_str(&format!("{:02X}", part.as_u64().unwrap_or_default()));
            }
            text
        }
        Value::Number(n) if path == "/styles/selected" => {
            overlay(n.as_u64().unwrap_or_default() as usize).into()
        }
        Value::Number(n) if path == "/audio_gain" => {
            format!("{:.1}%", n.as_f64().unwrap_or_default() * 100.)
        }
        Value::Number(n) if n.is_f64() => (n.as_f64().unwrap_or_default() as f32).to_string(),
        _ => value.to_string(),
    }
}

// Every typed profile field becomes a row. RGB and RGBA values are a
// single setting. Sets and key bindings have stable identities, not indices.
fn collect(rows: &mut Vec<Row>, path: &str, now: &Value, default: &Value) {
    if matches!(
        path,
        "/ui/bindings" | "/attributes" | "/hidden" | "/hidden_labels"
    ) {
        return;
    }
    match default {
        Value::Object(fields) => {
            for (name, v) in fields {
                collect(rows, &format!("{path}/{name}"), &now[name], v);
            }
        }
        Value::Array(parts)
            if !path.starts_with("/ui/")
                && path != "/muted_sounds"
                && !path.ends_with("/stroke")
                && !path.ends_with("/inside") =>
        {
            for (i, v) in parts.iter().enumerate() {
                collect(rows, &format!("{path}/{i}"), &now[i], v);
            }
        }
        _ => rows.push(Row {
            target: Target::Leaf(path.to_owned()),
            title: title(path),
            current: display(path, now),
            default: display(path, default),
            changed: now != default,
        }),
    }
}

fn rows(s: &Settings, d: &Settings, fields: &[Field]) -> Vec<Row> {
    let mut rows = Vec::new();
    collect(&mut rows, "", &serde_json::json!(s), &serde_json::json!(d));
    let mut add = |target, title, current: bool, default: bool| {
        rows.push(Row {
            target,
            title,
            current: toggle(current).into(),
            default: toggle(default).into(),
            changed: current != default,
        })
    };
    let mut labels: BTreeMap<_, _> = label_options::TYPES.into_iter().collect();
    for key in &s.hidden_labels {
        labels.entry(key.as_str()).or_insert(key);
    }
    for (key, name) in labels {
        add(
            Target::Label(key.into()),
            format!("Labels  /  {name}"),
            !s.hidden_labels.contains(key),
            !d.hidden_labels.contains(key),
        );
    }
    for name in s.hidden.union(&d.hidden) {
        add(
            Target::Raw(name.clone()),
            format!("Raw fields  /  {name}"),
            !s.hidden.contains(name),
            !d.hidden.contains(name),
        );
    }
    for f in s.attributes.union(&d.attributes) {
        add(
            Target::Pin(f.clone()),
            format!("Pinned  /  {}  /  {}", f.group(), f.caption()),
            s.attributes.contains(f),
            d.attributes.contains(f),
        );
    }
    let mut commands: BTreeMap<_, _> = preferences::commands(fields).into_iter().collect();
    for id in s.ui.bindings.keys().chain(d.ui.bindings.keys()) {
        if !commands.contains_key(id) {
            commands.insert(id.clone(), id.clone());
        }
    }
    for (key, name) in commands {
        let a = s.ui.bindings.get(&key);
        let b = d.ui.bindings.get(&key);
        let name = key
            .strip_prefix("toggle.")
            .map(|k| title(&format!("/{k}")))
            .unwrap_or(name);
        rows.push(Row {
            target: Target::Shortcut(key),
            title: format!("Shortcut  /  {name}"),
            current: a.cloned().unwrap_or_else(|| "Unbound".into()),
            default: b.cloned().unwrap_or_else(|| "Unbound".into()),
            changed: a != b,
        });
    }
    rows.sort_unstable_by(|a, b| a.title.cmp(&b.title));
    rows
}

fn restore_member<T: Ord + Clone>(now: &mut BTreeSet<T>, default: &BTreeSet<T>, key: &T) {
    if default.contains(key) {
        now.insert(key.clone());
    } else {
        now.remove(key);
    }
}

fn reset(s: &mut Settings, d: &Settings, target: &Target) -> Result<(), String> {
    match target {
        Target::Leaf(path) => {
            let mut current = serde_json::json!(&*s);
            let defaults = serde_json::json!(d);
            let Some((now, default)) = current.pointer_mut(path).zip(defaults.pointer(path)) else {
                return Err("This setting is unavailable.".into());
            };
            *now = default.clone();
            let mut updated: Settings =
                serde_json::from_value(current).map_err(|e| e.to_string())?;
            updated.hidden_types = std::mem::take(&mut s.hidden_types);
            *s = updated;
        }
        Target::Pin(f) => restore_member(&mut s.attributes, &d.attributes, f),
        Target::Label(key) => restore_member(&mut s.hidden_labels, &d.hidden_labels, key),
        Target::Raw(key) => restore_member(&mut s.hidden, &d.hidden, key),
        Target::Shortcut(key) => {
            if let Some(chord) = d.ui.bindings.get(key) {
                if let Some((conflict, _)) =
                    s.ui.bindings.iter().find(|(k, v)| *k != key && *v == chord)
                {
                    return Err(format!("Clear {chord} from {conflict} in Shortcuts first."));
                }
                s.ui.bindings.insert(key.clone(), chord.clone());
            } else {
                s.ui.bindings.remove(key);
            }
        }
    }
    Ok(())
}

impl App {
    pub(super) fn defaults_tab(&mut self, ui: &mut egui::Ui) {
        let id = ui.scope_id().with("changed_only");
        let mut changed_only = ui.data_mut(|data| data.get_temp::<bool>(id).unwrap_or_default());
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.default_search)
                    .desired_width(212.)
                    .hint_text("Search settings or shortcuts"),
            );
            if ui.button("Clear").clicked() {
                self.default_search.clear();
            }
            if ui.checkbox(&mut changed_only, "Changed only").changed() {
                ui.data_mut(|data| data.insert_temp(id, changed_only));
            }
        });
        let d = Settings::default();
        let mut rows = rows(&self.settings, &d, &self.reference_fields);
        let query = self.default_search.trim();
        rows.retain(|row| {
            if changed_only && !row.changed {
                return false;
            }
            if query.is_empty() {
                return true;
            }
            let key = match &row.target {
                Target::Shortcut(key) | Target::Leaf(key) => key.as_str(),
                Target::Pin(f) => f.name(),
                _ => "",
            };
            attributes::matches_words(
                query,
                &format!("{} {} {} {}", row.title, key, row.current, row.default),
            )
        });
        if rows.is_empty() {
            ui.weak("No matching settings.");
            return;
        }
        let width = ui.available_width() - ui.spacing().item_spacing.x * 3. - 18.;
        let side = (width * 0.2).clamp(54., 96.);
        let name = (width - 2. * side - 50.).max(70.);
        ui.horizontal(|ui| {
            for (w, label) in [(name, "Setting"), (side, "Current"), (side, "Default")] {
                ui.add_sized(
                    [w, 22.],
                    egui::Label::new(egui::RichText::new(label).strong()).truncate(),
                );
            }
        });
        ui.separator();
        let mut reset_request = None;
        egui::ScrollArea::vertical()
            .id_salt("defaults_list")
            .auto_shrink([false; 2])
            .show_rows(ui, 24., rows.len(), |ui, range| {
                for row in &rows[range] {
                    ui.horizontal(|ui| {
                        for (w, label) in [
                            (name, &row.title),
                            (side, &row.current),
                            (side, &row.default),
                        ] {
                            ui.add_sized(
                                [w, 24.],
                                egui::Label::new(label).truncate().halign(egui::Align::Min),
                            );
                        }
                        if ui
                            .add_enabled(row.changed, egui::Button::new("Reset"))
                            .on_hover_text(format!("Reset {} to {}", row.title, row.default))
                            .clicked()
                        {
                            reset_request = Some(row.target.clone());
                        }
                    });
                }
            });
        if let Some(target) = reset_request {
            match reset(&mut self.settings, &d, &target) {
                Ok(()) => {
                    self.prefs.notice.clear();
                    if matches!(target, Target::Leaf(path) if path.starts_with("/ui/")) {
                        self.restore_layout();
                    }
                }
                Err(message) => self.prefs.notice = message,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resetting_one_leaf_preserves_every_other_setting_and_log_filter() {
        let d = Settings::default();
        let mut s = Settings::default();
        s.ui.accent = [10, 11, 12];
        s.ui.values = Some(false);
        s.styles.items[overlays::MELEE].line = false;
        s.styles.items[overlays::CAMERA].fill = true;
        s.styles.enabled[0] = false;
        s.styles.custom[0] = true;
        s.hidden_types
            .entry("splash".into())
            .or_default()
            .insert("example".into());
        let hidden = s.hidden_types.clone();
        let mut want = serde_json::json!(&s);
        let defaults = serde_json::json!(&d);
        let entries = rows(&s, &d, &[]);
        let mut count = 0;
        for row in entries.iter().filter(|row| row.changed) {
            let Target::Leaf(path) = &row.target else {
                panic!("unexpected setting")
            };
            if path == "/ui/accent" {
                assert_eq!(row.current, "#0A0B0C");
            }
            if path == "/styles/enabled/0" {
                assert!(row.title.contains("Melee"));
            }
            if path == "/styles/custom/0" {
                assert!(row.title.contains("BSP"));
            }
            *want.pointer_mut(path).unwrap() = defaults.pointer(path).unwrap().clone();
            reset(&mut s, &d, &row.target).unwrap();
            assert_eq!(serde_json::json!(&s), want);
            assert_eq!(s.hidden_types, hidden);
            count += 1;
        }
        assert_eq!(count, 6);
        assert_eq!(want, defaults);
    }

    #[test]
    fn defaults_restore_missing_shortcuts_and_individual_set_members() {
        let d = Settings::default();
        let mut s = Settings::default();
        s.ui.bindings.remove("play");
        s.ui.bindings.insert("fit".into(), "Space".into());
        s.hidden_labels
            .extend(["animal".into(), "projectile".into()]);
        s.hidden.insert("entity.depth".into());
        s.attributes.remove(&Field::Property("health".into()));
        let play = Target::Shortcut("play".into());
        let entries = rows(&s, &d, &[]);
        let row = entries.iter().find(|r| r.target == play).unwrap();
        assert_eq!(row.current, "Unbound");
        assert_eq!(row.default, "Space");
        assert!(reset(&mut s, &d, &play).is_err());
        assert_eq!(s.ui.bindings["fit"], "Space");
        reset(&mut s, &d, &Target::Shortcut("fit".into())).unwrap();
        reset(&mut s, &d, &play).unwrap();
        assert_eq!(s.ui.bindings, d.ui.bindings);
        reset(&mut s, &d, &Target::Label("animal".into())).unwrap();
        assert_eq!(s.hidden_labels, BTreeSet::from(["projectile".to_owned()]));
        assert!(s.hidden.contains("entity.depth"));
        reset(&mut s, &d, &Target::Pin(Field::Property("health".into()))).unwrap();
        assert_eq!(s.attributes, d.attributes);
    }
}
