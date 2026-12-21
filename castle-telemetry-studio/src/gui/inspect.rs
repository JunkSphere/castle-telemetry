use super::attributes::{Actor, Field, Identity, actors, health_fields, value_text};
use super::{App, Settings, Work, defaults, list_focus, visibility_filter::Filter};
use castle_telemetry_studio::slots::{Role, Slot};
use eframe::egui::{self, Color32, FontId, Rect, RichText, Vec2};
use serde_json::Value;
use std::collections::BTreeSet;

// Size the edit field around the translated button, including its padding
// and the edit frame. A fixed English allowance can push Clear off the edge.
pub(super) fn search_width(ui: &egui::Ui) -> f32 {
    let clear = ui.painter().layout_no_wrap(
        super::i18n::tr("Clear").into(),
        egui::TextStyle::Button.resolve(ui.style()),
        ui.visuals().text_color(),
    );
    (ui.available_width() - clear.size().x - ui.spacing().item_spacing.x
        - 2. * ui.spacing().button_padding.x - 12.).max(32.)
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Sidebar {
    Display,
    Inspect,
    Raw,
}

pub(super) fn color(actor: Actor<'_>) -> Color32 {
    if actor.boss_name().is_some() {
        return Color32::from_rgb(255, 185, 79);
    }
    match actor.role() {
        "player" => Color32::from_rgb(87, 203, 237),
        "animal" => Color32::from_rgb(193, 161, 255),
        "projectile" => Color32::from_rgb(92, 236, 190),
        "splash" => Color32::from_rgb(130, 201, 255),
        "magic_jump" => Color32::from_rgb(119, 239, 248),
        "aura" => Color32::from_rgb(207, 152, 255),
        "boomerang_trail" => Color32::from_rgb(104, 204, 180),
        "impact" | "fx" => Color32::from_rgb(255, 193, 107),
        "explosion" => Color32::from_rgb(255, 155, 72),
        "dust" => Color32::from_rgb(199, 174, 131),
        "drop" => Color32::from_rgb(253, 217, 101),
        "ally" => Color32::from_rgb(140, 220, 145),
        _ => Color32::from_rgb(245, 144, 101),
    }
}

impl Settings {
    pub(super) fn visible(&self, actor: Actor<'_>) -> bool {
        let show = match actor.role() {
            "player" => self.players,
            "ally" => self.allies,
            "animal" => self.animals,
            "drop" => self.drops,
            "projectile" => self.projectiles,
            "splash" => self.splash,
            "magic_jump" => self.magic_jump,
            "aura" => self.aura,
            "boomerang_trail" => self.boomerang_trails,
            "impact" => self.impacts,
            "fx" if castle_telemetry_studio::animation::is_popup(actor.record) => {
                self.damage_numbers
            }
            "fx" => self.other_fx,
            "explosion" => self.explosions,
            "dust" => self.dust,
            _ if actor.boss_name().is_some() => self.bosses,
            _ => self.enemies,
        };
        if !show || self.inactive || actor.active() {
            return show;
        }
        let v = actor.record;
        let int = |k: &str| v[k].as_u64().unwrap_or_default();
        if actor.frost_king() && super::session::frost_teleport(
            v["display_visible"].as_bool(),
            [int("frame"), int("frames")],
            [int("child_frame"), int("child_frames")],
        ) {
            return true;
        }
        matches!(actor.role(), "player" | "enemy" | "ally")
            && super::session::finishing_pose(
                v["display_visible"].as_bool(),
                super::session::property(v, "health"),
                [int("child_frame"), int("child_frames")],
                [int("body_frame"), int("body_frames")],
            )
    }
}

// Rows with no underlying model selection (e.g. checkboxes) retain a
// keyboard cursor independently of the value being displayed or changed.
pub(super) fn pick(ctx: &egui::Context, list: &str, row: egui::Id) {
    list_focus::claim(ctx, list);
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(("row-cursor", list)), row));
}

pub(super) fn row_selection<T>(
    ctx: &egui::Context,
    list: &str,
    rows: &[T],
    key: impl Fn(&T) -> egui::Id,
) -> (Option<usize>, Option<usize>) {
    let selected = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::unique(("row-cursor", list))));
    let current = selected.and_then(|id| rows.iter().position(|r| key(r) == id));
    let moved = list_focus::moved(ctx, list, current, rows.len());
    if let Some(i) = moved {
        pick(ctx, list, key(&rows[i]));
    }
    (current, moved)
}

#[derive(Default)]
pub(super) struct CheckRows(Vec<(egui::Id, egui::Response)>);

impl CheckRows {
    pub(super) fn add(&mut self, key: impl std::hash::Hash + std::fmt::Debug, r: &egui::Response) {
        self.0.push((egui::Id::unique(key), r.clone()));
    }

    // Collect in render order so collapsed groups and search misses are skipped.
    pub(super) fn finish(self, ui: &egui::Ui, list: &str) {
        for (key, r) in &self.0 {
            if r.clicked() || r.changed() {
                pick(ui.ctx(), list, *key);
            }
        }
        let (previous, moved) = row_selection(ui.ctx(), list, &self.0, |row| row.0);
        if let Some(i) = moved.or(previous) {
            mark_checkbox(ui, &self.0[i].1, moved.is_some());
        }
    }
}

pub(super) fn mark_checkbox(ui: &egui::Ui, r: &egui::Response, moved: bool) {
    if moved {
        r.scroll_to_me(None);
        r.request_focus();
    }
    ui.painter().rect_stroke(
        r.rect.expand(1.), 2, ui.visuals().selection.stroke, egui::StrokeKind::Inside,
    );
}

// Inline Inspect rows also need room for the comparison value and Graph.
// Draw the return arrow ourselves so it works with every UI font.
const RESET_WIDTH: f32 = 22.;

fn inline_reset(ui: &mut egui::Ui, changed: bool, hint: &str) -> bool {
    if !changed {
        return false;
    }
    let response = ui.add_sized([RESET_WIDTH, 18.], egui::Button::new("").small())
        .on_hover_text(hint);
    let center = response.rect.center();
    let point = |x, y| center + egui::vec2(x, y);
    let stroke = egui::Stroke::new(1.5, ui.visuals().text_color());
    ui.painter().add(egui::Shape::line(vec![
        point(-2., -5.), point(-5., -2.), point(-2., 1.),
    ], stroke));
    ui.painter().add(egui::Shape::line(vec![
        point(-5., -2.), point(2., -2.), point(4., 0.),
        point(4., 2.), point(2., 4.), point(-2., 4.),
    ], stroke));
    response.clicked()
}

fn pin_field(
    ui: &mut egui::Ui, field: &Field, pins: &mut BTreeSet<Field>, nav: &mut CheckRows,
) -> bool {
    let text = if field.pin_name() == field.name() { field.name() } else { crate::gui::i18n::tr(field.pin_name()) };
    let mut enabled = pins.contains(field);
    let default = defaults::settings().attributes.contains(field);
    let toggle = if ui.layout().main_dir == egui::Direction::LeftToRight {
        // A short pin can share its row with the graph button and its value.
        let mut toggle = ui.checkbox(&mut enabled, text);
        if inline_reset(ui, enabled != default, "Restore this field’s default pin setting") {
            enabled = default;
            toggle.mark_changed();
        }
        toggle
    } else {
        defaults::compact_checkbox(ui, &mut enabled, default, text)
    };
    let toggle = toggle.on_hover_ui(|ui| {
        ui.label(format!("Show {} on the map and in the table", field.caption()));
        if let Some(hint) = field.pin_hint() {
            ui.small(crate::gui::i18n::tr(hint));
        }
    });
    nav.add(("pin", field), &toggle);
    if !toggle.changed() {
        return false;
    }
    if enabled {
        pins.insert(field.clone());
    } else {
        pins.remove(field);
    }
    true
}

fn weapon_details(
    ui: &mut egui::Ui,
    a: Actor<'_>,
    row: Option<&castle_telemetry_studio::analysis::equipment::Row>,
    baseline: &str,
) {
    if a.world_object() {
        return;
    }
    let rec = a.record;
    let app = &a.appearance()["properties"];
    let p = &rec["properties"];
    let visual = if app["weapon"]["status"] == "ok" {
        &app["weapon"]
    } else {
        &p["weapon"]
    };
    let shown = visual["value"].as_f64();
    let applied = match row {
        Some(r) => r.span.sample.assignment.applied.map(i64::from),
        None => rec["weapon_stats_id"].as_i64(),
    };
    let draw = rec["weapon_draw_frame"].as_u64();
    let beefy =
        app["beefy"]["value"] == true || app["beefy"]["value"].as_f64().is_some_and(|f| f != 0.);
    if shown.is_some() || applied.is_some() || draw.is_some() {
        let visual = if beefy {
            "hidden".into()
        } else if shown.is_some() {
            value_text(visual)
        } else {
            "—".into()
        };
        let stat = applied.map_or_else(|| "—".to_string(), |n| n.to_string());
        let line = format!("Display {visual}   Applied {stat}");
        egui::ScrollArea::horizontal().id_salt("inspect-equipment").show(ui, |ui| {
            ui.add(egui::Label::new(line).extend())
                .on_hover_text(crate::gui::i18n::tr("Display is the appearance field. Applied is the observed f_WeaponStats argument. A later bonus can change individual values."));
            if let Some(frame) = draw && !beefy {
                let text = format!("Last draw frame {frame} · tick {}", rec["weapon_draw_tick"]);
                ui.add(egui::Label::new(text).extend())
                    .on_hover_text(crate::gui::i18n::tr("Selector frame observed after f_Weapon. A repaint or mod may use a different numbering scheme."));
            }
        });
    }
    if let Some(row) = row {
        ui.collapsing(format!("Weapon stats · {}", row.verdict.label()), |ui| {
            ui.small(format!("Reference · {baseline}"));
            super::equipment::details(ui, row);
        });
    }
}

// Keep these pins available for older recordings and before a file opens.
// Match complete field keys so a mod's property named ai_role remains distinct.
static TARGET_PINS: std::sync::LazyLock<[Field; 3]> = std::sync::LazyLock::new(|| [
    Field::Property("priority".into()),
    Field::Record("ai_role".into()),
    Field::Record("prey_target".into()),
]);

fn display_pins(
    ui: &mut egui::Ui,
    search: &str,
    fields: &[Field],
    reference: &[Field],
    pins: &mut BTreeSet<Field>,
    filter: &mut Filter<Field>,
    has_log: bool,
    nav: &mut CheckRows,
) -> bool {
    let search = search.trim();
    let include = |f: &&Field| !TARGET_PINS.contains(f) && f.matches_search(search);
    let mut visible: Vec<_> = TARGET_PINS.iter().filter(|f| f.matches_search(search))
        .chain(fields.iter().filter(include))
        .collect();
    let mut absent: Vec<_> = reference.iter().filter(include).collect();
    if visible.is_empty() && absent.is_empty() {
        return false;
    }
    ui.separator();
    ui.strong(crate::gui::i18n::tr("Label and table values")).on_hover_text(crate::gui::i18n::tr("Enabled fields are pinned to labels and the entity table."));
    // Capture every field, including ones outside the current search and
    // collapsed groups. Identically named properties and records stay distinct.
    filter.show(
        ui,
        TARGET_PINS.iter().chain(fields).chain(reference)
            .filter(|field| !pins.contains(*field)).cloned(),
    );
    if filter.active() {
        visible.retain(|field| filter.includes(field));
        absent.retain(|field| filter.includes(field));
        if visible.is_empty() && absent.is_empty() {
            ui.weak(crate::gui::i18n::tr("No matching fields."));
        }
    }
    let mut changed = false;
    let searching = !search.is_empty();
    if !searching {
        ui.horizontal_wrapped(|ui| {
            if ui.small_button(crate::gui::i18n::tr("HP only")).clicked() {
                *pins = health_fields();
                changed = true;
            }
            if ui.small_button(crate::gui::i18n::tr("Clear pins")).clicked() {
                pins.clear();
                changed = true;
            }
        });
        if !has_log {
            ui.weak(crate::gui::i18n::tr("Open a recording for measured values."));
        }
    }
    let mut section = |group: &str, title: &str, rows: &[&Field]| {
        let mut header = egui::CollapsingHeader::new(RichText::new(crate::gui::i18n::tr(title)).strong())
            .id_salt(("pin-group", group, searching))
            .default_open(matches!(group, "Targeting" | "Vitals and position"));
        if searching {
            header = header.open(Some(true));
        }
        header.show(ui, |ui| {
            match group {
                "Vanilla reference" => {
                    ui.weak(crate::gui::i18n::tr("These fields are absent from this recording. Pin them for a future run."));
                }
                "Additional fields in this log" => {
                    ui.weak(crate::gui::i18n::tr("These fields come from the recording and are outside the Vanilla reference."));
                }
                _ => {}
            }
            for &field in rows {
                changed |= ui.push_id(field, |ui| pin_field(ui, field, pins, nav)).inner;
            }
        });
    };
    for rows in visible.chunk_by(|a, b| a.group() == b.group()) {
        let group = rows[0].group();
        section(group, group, rows);
    }
    if !absent.is_empty() {
        section("Vanilla reference", &format!("Vanilla reference · {} absent", absent.len()), &absent);
    }
    changed
}

fn height_readout(actor: Actor<'_>, separate: bool) -> Option<String> {
    if actor.role() == "projectile" {
        return actor.height().map(|h| format!("Flight height {h}"));
    }
    if actor.world_object() {
        return None;
    }
    let v = actor.record;
    let raw = v["properties"].get("body_y")
        .filter(|cell| !cell.is_null())
        .map_or_else(|| "—".to_owned(), value_text);
    let height = if actor.height().is_some() || v["body_offset_y"].as_f64().is_some() {
        let dy = super::lift(v, true)[1];
        if dy == 0. { "0".into() } else { (-dy).to_string() }
    } else {
        "—".into()
    };
    let gap = if separate { "\n" } else { "   " };
    Some(format!("Visual height {height}{gap}body_y {raw}"))
}

fn display_value(
    current: Option<&Value>,
    previous: Option<&Value>,
    compare: bool,
) -> (String, bool) {
    let text = |v: Option<&Value>| v.map(value_text).unwrap_or_else(|| "—".into());
    let after = text(current);
    if !compare {
        return (after, false);
    }
    let before = text(previous);
    let comparable = |cell: &Value| {
        !cell.is_null()
            && (!cell.is_object()
                || (cell["status"] == "ok"
                    && !cell["value"].is_null()
                    && !matches!(cell["string_status"].as_u64(), Some(0 | 2))))
    };
    if let (Some(a), Some(b)) = (current, previous)
        && comparable(a)
        && comparable(b)
        && before == after
    {
        return (format!("= {after}"), true);
    }
    (format!("{before} → {after}"), false)
}

impl App {
    pub(super) fn resolve_actor<'a>(&self, samples: &[Actor<'a>]) -> Option<Actor<'a>> {
        if self.settings.by_slot
            && let Some(slot) = self.selected_slot
        {
            return samples
                .iter()
                .copied()
                .find(|a| Slot::from_record(self.context, a.record) == Some(slot));
        }
        samples
            .iter()
            .copied()
            .find(|a| Some(a.id) == self.selected)
    }

    pub(super) fn select_actor(&mut self, id: Option<Identity>) {
        self.selected = id;
        self.selected_slot = id.and_then(|id| {
            let detail = self.detail.as_ref()?;
            let actor = actors(detail).into_iter().find(|a| a.id == id)?;
            Slot::from_record(detail.context, actor.record)
        });
        self.sidebar = if id.is_some() {
            Sidebar::Inspect
        } else {
            Sidebar::Display
        };
    }

    pub(super) fn checklist(&mut self, parent: &mut egui::Ui) {
        // 024: Only a drag may change PanelState. Do not feed the natural
        // width of translated tabs or long properties back into the panel.
        let area = parent.available_rect_before_wrap();
        parent.expand_to_include_rect(area);
        let mut content = parent.new_child(egui::UiBuilder::new().max_rect(area));
        content.shrink_clip_rect(area);
        let ui = &mut content;
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.sidebar, Sidebar::Display, crate::gui::i18n::tr("Display"));
            ui.selectable_value(&mut self.sidebar, Sidebar::Inspect, crate::gui::i18n::tr("Inspect"));
            ui.selectable_value(&mut self.sidebar, Sidebar::Raw, crate::gui::i18n::tr("Raw fields"));
        });
        ui.separator();
        match self.sidebar {
            Sidebar::Raw => self.raw_fields(ui),
            Sidebar::Inspect => self.inspect_actor(ui),
            Sidebar::Display => {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.attribute_search)
                            .hint_text(crate::gui::i18n::tr("Search fields and options"))
                            .desired_width(search_width(ui)),
                    );
                    if ui.small_button(crate::gui::i18n::tr("Clear")).clicked() {
                        self.attribute_search.clear();
                    }
                });
                egui::ScrollArea::vertical()
                    .id_salt("display-options")
                    .show(ui, |ui| {
                        let mut nav = CheckRows::default();
                        let mut changed = self.display_controls(ui, &mut nav);
                        changed |= display_pins(
                            ui,
                            &self.attribute_search,
                            &self.attribute_list,
                            &self.reference_fields,
                            &mut self.settings.attributes,
                            &mut self.display_pin_filter,
                            self.info.is_some(),
                            &mut nav,
                        );
                        nav.finish(ui, "display-checklist");
                        if changed {
                            self.settings.save();
                        }
                    });
            }
        }
    }

    fn inspect_actor(&mut self, ui: &mut egui::Ui) {
        let mut chart = None;
        let restore = |ui: &mut egui::Ui, settings: &mut Settings| {
            let hidden = settings.hidden_placements.len();
            if hidden > 0 && ui.small_button(format!("Restore hidden placements ({hidden})"))
            .on_hover_text(crate::gui::i18n::tr("Clear individual exclusions in this recording. Type filters stay unchanged."))
            .clicked()
            {
                settings.hidden_placements.clear();
                ui.ctx().request_repaint();
            }
        };
        let Some(mut id) = self.selected else {
            restore(ui, &mut self.settings);
            ui.label(crate::gui::i18n::tr("Click a marker, a label or a row in Entities to follow its values."));
            return;
        };
        let Some(detail) = &self.detail else { return };
        let samples = super::attributes::styled(detail, self.info.as_deref());
        let mut actor = self.resolve_actor(&samples);
        if let Some(a) = actor {
            // Switching modes binds to the actor or slot at the displayed tick.
            // Keep the last selection through a gap, but never its values.
            self.selected = Some(a.id);
            self.selected_slot = Slot::from_record(detail.context, a.record);
            id = a.id;
        }
        let mut changed = false;
        let slot = self.selected_slot;
        let follow_label = if slot.is_some_and(|s| s.role == Role::Enemy) {
            "Follow enemy"
        } else {
            "Follow ID"
        };
        let mut clear = false;
        ui.horizontal_wrapped(|ui| {
            changed |= ui
                .selectable_value(&mut self.settings.by_slot, false, crate::gui::i18n::tr(follow_label))
                .on_hover_text(crate::gui::i18n::tr("Follow the recorded UID, even if its slot changes."))
                .changed();
            ui.add_enabled_ui(slot.is_some(), |ui| {
                changed |= ui
                    .selectable_value(&mut self.settings.by_slot, true, crate::gui::i18n::tr("Follow slot"))
                    .on_hover_text(crate::gui::i18n::tr("Follow this role and slot through changes of occupant."))
                    .changed();
            });
            let default = defaults::settings().by_slot;
            if inline_reset(ui, self.settings.by_slot != default, "Restore the default follow mode") {
                self.settings.by_slot = default;
                changed = true;
            }
            clear = ui.small_button(crate::gui::i18n::tr("Clear")).clicked();
        });
        if clear {
            self.select_actor(None);
            return;
        }
        if changed {
            actor = self.resolve_actor(&samples);
            if let Some(a) = actor {
                self.selected = Some(a.id);
            }
        }
        let mut jump = None;
        let mut load = None;
        let mut comparison = None;
        if actor.is_none() {
            restore(ui, &mut self.settings);
        }
        if let Some(a) = actor {
            super::playback_row(ui, "inspected-actor", |ui| {
                let ink = if ui.visuals().dark_mode { color(a) } else { ui.visuals().hyperlink_color };
                ui.colored_label(ink, RichText::new(a.name()).strong().size(16.));
                ui.weak(format!("Tick {}", detail.tick));
                if !a.active() {
                    ui.weak(crate::gui::i18n::tr("Inactive"));
                }
            });
            let mut visibility = CheckRows::default();
            changed |= self.settings.selected_render_options(ui, a, self.info.as_deref(), &mut visibility);
            changed |= self.settings.actor_label_option(ui, a, &mut visibility);
            visibility.finish(ui, "inspect-visibility");
            restore(ui, &mut self.settings);
            let pose = a.motion();
            // Choose the layout from the width of a long sample, never
            // from the current tick. Keep the recorded values intact.
            let font = egui::TextStyle::Body.resolve(ui.style());
            let both = 2. * super::attributes::numeric_width(ui, font) + 144.;
            let height = height_readout(a, ui.available_width() < both);
            if !pose.is_empty() || height.is_some() {
                egui::ScrollArea::horizontal().id_salt("inspect-pose").show(ui, |ui| {
                    if !pose.is_empty() {
                        ui.add(egui::Label::new(RichText::new(pose).monospace()).extend());
                    }
                    if let Some(text) = height {
                        let ink = ui.visuals().hyperlink_color;
                        ui.add(egui::Label::new(RichText::new(text).color(ink)).extend())
                            .on_hover_ui(|ui| {
                                if let Some(y) = a.record["body_offset_y"].as_f64() {
                                    ui.monospace(format!("Body clip offset {y}"));
                                }
                                if a.role() != "projectile" {
                                    ui.label(crate::gui::i18n::tr("Visual height uses the sprite offset and scale. body_y is the signed physics value from the recording. A dash means unavailable."));
                                }
                            });
                    }
                });
            }
            if a.needs_live_bar() && !detail.records.iter().any(|r| r["event"] == "visual_tree" && r["uid"] == a.record["uid"]) {
                ui.weak(crate::gui::i18n::tr("This bar’s fill was not recorded. Enable Health bars in Display to see recorded HP separately."));
            }
            let frame = if self.settings.animations || a.effect() {
                a.animation
            } else {
                None
            };
            if self.settings.characters
                && let Some(rule) = a.sprite
                && let Some(bundle) = self.info.as_ref().and_then(|i| i.assets.as_deref())
                && let Some(tex) = bundle
                    .image(frame.map_or(rule.image.as_str(), |f| f.tile.sheet.as_str()))
                    .and_then(|i| self.textures.get(&i.sha256))
            {
                let uv = super::uv(
                    frame,
                    a.record["facing"] == "left"
                        && !rule.source_id().starts_with("actor-portrait-"),
                );
                let size = tex.resolution_vec2() * uv.size().abs();
                let props = &a.appearance()["properties"];
                let beefy = rule.properties.get("@beefy").and_then(Value::as_bool) == Some(true);
                ui.horizontal(|ui| {
                    let (box_rect, _) =
                        ui.allocate_exact_size(egui::Vec2::splat(94.), egui::Sense::hover());
                    let image_rect = egui::Rect::from_center_size(
                        box_rect.center(),
                        size * (94. / size.x.max(size.y).max(1.)),
                    );
                    let painter = ui
                        .painter()
                        .with_clip_rect(box_rect.intersect(ui.clip_rect()));
                    if super::layered_sprite(
                        &painter,
                        frame,
                        a.record,
                        image_rect,
                        uv.width() < 0.,
                        (0., image_rect.center()),
                        |id| {
                            bundle
                                .image(id)
                                .and_then(|i| self.textures.get(&i.sha256))
                                .map(|t| t.id())
                        },
                    )
                    .is_none()
                    {
                        painter.image(tex.id(), image_rect, uv, Color32::WHITE);
                    }
                    ui.vertical(|ui| {
                        if let Some(name) = a.boss_name() {
                            ui.strong(name);
                        }
                        if let Some(f) = frame {
                            ui.strong(if f.pose.label.is_empty() {
                                "Animation"
                            } else {
                                &f.pose.label
                            });
                            if f.tile.blank {
                                ui.weak(crate::gui::i18n::tr("Blank frame"));
                            }
                        } else {
                            ui.strong(if rule.source_id().starts_with("actor-portrait-") {
                                "HUD portrait"
                            } else if a.role() == "projectile" {
                                "Projectile frame"
                            } else if rule.source_id().starts_with("actor-etroll-") {
                                "Troll"
                            } else if beefy {
                                "Beefy stance"
                            } else if rule.properties.contains_key("helmet") {
                                "Standing pose"
                            } else {
                                "Static sprite"
                            });
                        }
                        if rule.properties.contains_key("helmet") {
                            for k in ["helmet", "shield"] {
                                if props[k]["status"] == "ok" {
                                    ui.monospace(format!("{k}  {}", value_text(&props[k])));
                                }
                            }
                        }
                    });
                });
            }
            if let Some(info) = self.info.as_deref() {
                let model = info.references.resolve(self.mod_choice);
                let row = a.record["uid"]
                    .as_u64()
                    .and_then(|uid| info.analysis.equipment.at(detail.context, detail.tick, uid))
                    .map(|span| span.compare(model));
                weapon_details(ui, a, row.as_ref(), model.label());
            }
            if matches!(a.id, Identity::Sample { .. }) {
                ui.weak(crate::gui::i18n::tr("No stable ID for this sample"));
            }
        }
        if let Some(slot) = slot.filter(|_| self.settings.by_slot) {
            let uid = actor.map(|a| a.record["uid"].as_u64().unwrap_or_default());
            let runs = self
                .info
                .as_ref()
                .map(|info| info.slots.neighbors(slot, detail.tick, uid))
                .unwrap_or_default();
            if actor.is_none() {
                ui.label(format!(
                    "No sample for {} at tick {}.",
                    slot.label(),
                    detail.tick
                ));
            }
            ui.horizontal_wrapped(|ui| {
                for (label, run, last) in [
                    ("Previous ID", runs.previous, true),
                    ("First tick", runs.current, false),
                    ("Next ID", runs.next, false),
                ] {
                    let button = ui.add_enabled(run.is_some(), egui::Button::new(crate::gui::i18n::tr(label)).small());
                    if let Some(run) = run {
                        let tick = if last { run.last } else { run.first };
                        if button
                            .on_hover_text(format!("Go to #{} at tick {tick}", run.uid))
                            .clicked()
                        {
                            jump = Some(tick);
                        }
                    }
                }
            });
            if let Some(run) = runs.previous {
                if runs.current.is_some() {
                    changed |= defaults::compact_checkbox(
                        ui,
                        &mut self.settings.compare_slot,
                        defaults::settings().compare_slot,
                        &format!("Compare with #{} at tick {}", run.uid, run.last),
                    )
                    .changed();
                    if self.settings.compare_slot {
                        if let Some((_, _, reference)) = self
                            .reference
                            .as_ref()
                            .filter(|(s, r, _)| (*s, *r) == (slot, run))
                        {
                            comparison = actors(reference).into_iter().next();
                            ui.monospace(crate::gui::i18n::tr("Previous → now    = same"));
                            ui.checkbox(&mut self.equal_only, crate::gui::i18n::tr("Only matching values"));
                        } else if !self.busy && self.requested_reference == Some((slot, run)) {
                            ui.weak(crate::gui::i18n::tr("Previous sample unavailable."));
                        } else {
                            ui.weak(crate::gui::i18n::tr("Loading previous sample…"));
                            if !self.busy {
                                load = Some((slot, run));
                            }
                        }
                    }
                } else {
                    ui.weak(format!("Last seen #{} at tick {}", run.uid, run.last));
                }
            } else if actor.is_some() {
                ui.weak(crate::gui::i18n::tr("No prior ID available for this slot."));
            }
        } else if actor.is_none() {
            ui.label(match id {
                Identity::Tracked { uid, .. } => {
                    format!("No sample for #{uid} at tick {}.", detail.tick)
                }
                Identity::Sample { tick, .. } => {
                    format!("This object has no stable ID. Its sample is at tick {tick}.")
                }
            });
        }
        if let Some(a) = actor {
            if let Some(total) = a.record["attribute_count"].as_u64() {
                let flags = a.record["attribute_flags"].as_u64().unwrap_or_default() as u32;
                if flags != 0 {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        format!(
                            "Partial scan · {total} fields · {}",
                            castle_telemetry_studio::attributes::issue_text(flags)
                        ),
                    );
                } else {
                    ui.label(format!("{total} actor fields · check to pin"));
                }
            }
            ui.add(
                egui::TextEdit::singleline(&mut self.actor_search).hint_text(crate::gui::i18n::tr("Search this actor")),
            );
            let refreshed = self.inspect_pin_filter.show(
                ui,
                self.attribute_list.iter()
                    .filter(|field| !self.settings.attributes.contains(*field)).cloned(),
            );
            let query = self.actor_search.trim().to_lowercase();
            let scroll_id = if self.settings.by_slot && slot.is_some() {
                format!("slot-{slot:?}")
            } else {
                format!("actor-{:?}", a.id)
            };
            let name_width = (ui.available_width() * 0.32).clamp(78., 142.);
            let mut scroll = egui::ScrollArea::both().id_salt(scroll_id);
            if refreshed {
                scroll = scroll.vertical_scroll_offset(0.);
            }
            scroll.show(ui, |ui| {
                let mut nav = CheckRows::default();
                let mut group = "";
                // A long current or previous value may extend sideways. Keep all
                // field controls in view at the left, with one row per field.
                let column = super::attributes::numeric_width(ui, egui::TextStyle::Monospace.resolve(ui.style()));
                let graph_width = 45.;
                let columns = if comparison.is_some() { 2. } else { 1. };
                ui.set_min_width(name_width + graph_width + column * columns);
                for field in &self.attribute_list {
                    if !self.inspect_pin_filter.includes(field) || !field.matches_search(&query) {
                        continue;
                    }
                    let cell = a.cell(field);
                    let prior = comparison.and_then(|old| old.cell(field));
                    if cell.is_none() && prior.is_none() {
                        continue;
                    }
                    let (text, equal) = display_value(
                        a.readout(field).as_deref(),
                        comparison.and_then(|old| old.readout(field)).as_deref(),
                        comparison.is_some(),
                    );
                    if self.equal_only && comparison.is_some() && !equal {
                        continue;
                    }
                    if group != field.group() {
                        group = field.group();
                        ui.separator();
                        ui.strong(crate::gui::i18n::tr(group));
                    }
                    let mut value = RichText::new(&text).monospace();
                    if field.is_health() {
                        let ink = if ui.visuals().dark_mode { color(a) } else { ui.visuals().hyperlink_color };
                        value = value.size(16.).strong().color(ink);
                    }
                    ui.horizontal(|ui| {
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                        let left = ui.cursor().left();
                        changed |= pin_field(ui, field, &mut self.settings.attributes, &mut nav);
                        ui.add_space((left + name_width - ui.cursor().left()).max(0.));
                        let graph_left = ui.cursor().left();
                        if cell.and_then(super::graphs::numeric).is_some() {
                            if ui.small_button(crate::gui::i18n::tr("Graph"))
                                .on_hover_text(crate::gui::i18n::tr("Plot this value for the followed actor or slot"))
                                .clicked()
                            {
                                chart = super::graphs::for_actor(a, field, self.settings.by_slot);
                            }
                            ui.add_space((graph_left + graph_width - ui.cursor().left()).max(0.));
                        }
                        ui.add(egui::Label::new(value).extend().selectable(true))
                            .on_hover_ui(|ui| {
                                if let Some(v) = prior {
                                    ui.strong(crate::gui::i18n::tr("Previous"));
                                    ui.monospace(serde_json::to_string_pretty(v).unwrap_or_default());
                                }
                                if let Some(v) = cell {
                                    ui.strong(crate::gui::i18n::tr("Current"));
                                    ui.monospace(serde_json::to_string_pretty(v).unwrap_or_default());
                                }
                            });
                    });
                }
                if nav.0.is_empty() {
                    ui.weak(crate::gui::i18n::tr("No matching fields for this actor."));
                }
                nav.finish(ui, "inspect-fields");
            });
        }
        if changed {
            self.settings.save();
        }
        if let Some(src) = chart {
            self.graph_field(&src);
        }
        if let Some(tick) = jump {
            if let Some(info) = &self.info
                && let Ok(index) = self
                    .indices
                    .binary_search_by_key(&tick, |i| info.ticks[*i].tick)
            {
                self.cursor = index;
                self.playing = false;
                ui.ctx().request_repaint();
            }
        } else if let Some((slot, run)) = load {
            self.work(Work::Reference(slot, run));
            if self.busy {
                self.requested_reference = Some((slot, run));
            }
        }
    }

    pub(super) fn entity_table(&mut self, ui: &mut egui::Ui) {
        let Some(detail) = &self.detail else { return };
        super::playback_row(ui, "entity-table-controls", |ui| {
            let last = self.indices.last()
                .and_then(|&i| self.info.as_ref()?.ticks.get(i))
                .map_or(detail.tick, |t| t.tick);
            let font = egui::TextStyle::Monospace.resolve(ui.style());
            let sample = ui.painter().layout_no_wrap(
                format!("Tick {last}"), font, ui.visuals().text_color(),
            );
            let label = RichText::new(format!("Tick {}", detail.tick)).monospace();
            ui.add_sized([sample.size().x.ceil(), ui.spacing().interact_size.y], egui::Label::new(label).extend());
            ui.add(
                egui::TextEdit::singleline(&mut self.entity_search)
                    .desired_width(155.)
                    .hint_text(crate::gui::i18n::tr("Role, slot or UID")),
            );
            ui.checkbox(&mut self.all_columns, crate::gui::i18n::tr("All attributes"));
            if ui.button(crate::gui::i18n::tr("Choose values")).clicked() {
                self.sidebar = Sidebar::Display;
            }
        });
        let search = self.entity_search.trim().to_lowercase();
        let mut rows = super::attributes::styled(detail, self.info.as_deref());
        rows.retain(|a| {
            self.settings.visible(*a)
                && (search.is_empty()
                    || a.role().contains(&search)
                    || a.boss_name().is_some_and(|s| {
                        "boss".contains(&search) || s.to_lowercase().contains(&search)
                    })
                    || a.name().to_lowercase().contains(&search))
        });
        rows.sort_by_key(|a| {
            (
                match a.role() {
                    "enemy" => 0,
                    "player" => 1,
                    _ => 2,
                },
                a.record["slot"].as_u64(),
            )
        });
        if rows.is_empty() {
            ui.weak(crate::gui::i18n::tr("No matching entities at this tick. Check the role and inactive object filters in Display."));
            return;
        }
        let fields: Vec<_> = self
            .attribute_list
            .iter()
            .filter(|f| self.all_columns || self.settings.attributes.contains(*f))
            .collect();
        let selected = self.resolve_actor(&rows).map(|a| a.id);
        let selection = draw_table(ui, &rows, &fields, selected);
        if let Some(id) = selection {
            self.select_actor(Some(id));
        }
    }
}

// Virtualised lists must reveal the destination before show_rows decides
// which widgets to build. Cache the measured viewport, including scroll bars.
pub(super) fn arrow_rows(
    ui: &mut egui::Ui,
    list: &'static str,
    mut scroll: egui::ScrollArea,
    height: f32,
    len: usize,
    moved: Option<usize>,
    draw: impl FnOnce(&mut egui::Ui, std::ops::Range<usize>),
) {
    let key = ui.make_persistent_id(("list-window", list));
    if let Some(index) = moved {
        let (offset, window) = ui.ctx().data(|d| d.get_temp::<(f32, f32)>(key))
            .unwrap_or((0., ui.available_height()));
        let pitch = height + ui.spacing().item_spacing.y;
        scroll = scroll.vertical_scroll_offset(list_focus::reveal(index, pitch, offset, window));
    }
    let area = scroll.id_salt(list).show_rows(ui, height, len, draw);
    let window = (area.state.clamped_offset().y, area.inner_rect.height());
    ui.ctx().data_mut(|d| d.insert_temp(key, window));
}

fn draw_table(
    ui: &mut egui::Ui,
    rows: &[Actor<'_>],
    fields: &[&Field],
    selected: Option<Identity>,
) -> Option<Identity> {
    const NAME: f32 = 165.;
    let cell_width = super::attributes::numeric_width(ui, FontId::monospace(14.)) + 18.;
    const HEIGHT: f32 = 28.;
    let width = (NAME + fields.len() as f32 * cell_width).max(ui.available_width() - 12.);
    const LIST: &str = "comparison-rows";
    let index = rows.iter().position(|a| Some(a.id) == selected);
    let moved = list_focus::moved(ui.ctx(), LIST, index, rows.len());
    let mut clicked = moved.map(|i| rows[i].id);
    let selected = clicked.or(selected);
    ui.weak(crate::gui::i18n::tr("Click a row to inspect the entity across ticks. Scroll sideways for more columns."));
    egui::ScrollArea::horizontal()
        .id_salt("comparison-columns")
        .show(ui, |ui| {
            ui.set_width(width);
            let (header, _) =
                ui.allocate_exact_size(Vec2::new(width, HEIGHT), egui::Sense::hover());
            ui.painter()
                .rect_filled(header, 3, Color32::from_rgb(32, 45, 59));
            // Keep the identity column visible while scrolling through custom fields.
            let left = header.left().max(ui.clip_rect().left() + 1.);
            let start = ((left - header.left()) / cell_width).floor() as usize;
            let count = (ui.clip_rect().width() / cell_width).ceil() as usize + 1;
            let visible = || fields.iter().enumerate().skip(start).take(count);
            let freeze_name = |ui: &egui::Ui, row: Rect, fill, text: &str, ink| {
                let pos = egui::pos2(left, row.top());
                ui.painter().rect_filled(
                    Rect::from_min_size(pos, Vec2::new(NAME, HEIGHT)),
                    2,
                    fill,
                );
                cell_text(ui, pos, NAME, text, ink, left);
            };
            for (i, f) in visible() {
                let origin = header.left_top() + Vec2::new(NAME + i as f32 * cell_width, 0.);
                cell_text(
                    ui,
                    origin,
                    cell_width,
                    &f.caption(),
                    Color32::LIGHT_GRAY,
                    left + NAME,
                );
            }
            freeze_name(
                ui,
                header,
                Color32::from_rgb(32, 45, 59),
                "Entity",
                Color32::LIGHT_GRAY,
            );
            arrow_rows(
                ui, LIST, egui::ScrollArea::vertical(), HEIGHT, rows.len(), moved, |ui, range| {
                    for i in range {
                        let actor = rows[i];
                        let (row, response) =
                            ui.allocate_exact_size(Vec2::new(width, HEIGHT), egui::Sense::click());
                        let fill = if selected == Some(actor.id) {
                            Color32::from_rgb(36, 66, 88)
                        } else if response.hovered() {
                            Color32::from_rgb(48, 54, 61)
                        } else if i % 2 == 0 {
                            Color32::from_rgb(31, 36, 43)
                        } else {
                            Color32::from_rgb(24, 28, 33)
                        };
                        ui.painter().rect_filled(row, 2, fill);
                        if response.clicked() {
                            list_focus::claim(ui.ctx(), LIST);
                            clicked = Some(actor.id);
                        }
                        for (col, field) in visible() {
                            let origin = row.left_top() + Vec2::new(NAME + col as f32 * cell_width, 0.);
                            if !ui.is_rect_visible(Rect::from_min_size(
                                origin,
                                Vec2::new(cell_width, HEIGHT),
                            )) {
                                continue;
                            }
                            let cell = actor.cell(field);
                            let text = actor.readout(field).as_deref().map(value_text).unwrap_or_else(|| "—".into());
                            let ink = if cell.is_none() {
                                Color32::GRAY
                            } else if field.is_health() {
                                color(actor)
                            } else {
                                Color32::WHITE
                            };
                            cell_text(ui, origin, cell_width, &text, ink, left + NAME);
                        }
                        freeze_name(ui, row, fill, &actor.name(), color(actor));
                    }
                },
            );
        });
    clicked
}

fn cell_text(ui: &egui::Ui, origin: egui::Pos2, width: f32, text: &str, ink: Color32, left: f32) {
    let rect = Rect::from_min_size(origin, Vec2::new(width, 28.));
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = ui.painter().with_clip_rect(rect.shrink(2.));
    let font = FontId::monospace(14.);
    // Measure the real glyphs. An estimated character count can cut off the
    // final digit even when the complete number fits the reserved column.
    let galley = p.layout_no_wrap(text.to_owned(), font.clone(), ink);
    let available = width - 13.;
    let truncated = galley.size().x > available;
    let visible = if truncated {
        let glyph = p.layout_no_wrap("0".into(), font.clone(), ink).size().x;
        let limit = (available / glyph).floor() as usize;
        let prefix = text.chars().take(limit.saturating_sub(1)).collect::<String>();
        p.layout_no_wrap(format!("{prefix}…"), font, ink)
    } else {
        galley
    };
    let pos = rect.left_center() + Vec2::new(8., -visible.size().y / 2.);
    p.galley(pos, visible, ink);
    if truncated
        && ui.rect_contains_pointer(rect)
        && ui.ctx().pointer_hover_pos().is_some_and(|p| p.x >= left)
    {
        egui::Tooltip::always_open(
            ui.ctx().clone(),
            ui.layer_id(),
            ui.scope_id().with("cell-tip"),
            rect,
        )
        .show(|ui| {
            ui.monospace(text);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use castle_telemetry_studio::session::Detail;
    use serde_json::json;

    #[test]
    fn frost_king_teleport_is_visual_even_when_ai_is_inactive() {
        let mut settings = Settings::default();
        let mut boss = castle_telemetry_studio::assets::Sprite {
            role: "enemy".into(), image: "actor-lefrost-example".into(),
            properties: Default::default(), scene: String::new(), animation: None,
            size: [1.; 2], pivot: [0.5, 1.],
        };
        let mut d = Detail {
            context: 1, tick: 1, rng: vec![], state: None, state_phase: String::new(),
            records: vec![json!({"event":"entity","role":"enemy","uid":1,
                "display_visible":true,"frame":2,"frames":8,"child_frames":130,
                "properties":{"active":{"status":"ok","value":false},
                              "health":{"status":"ok","value":2}}})],
        };
        let visible = |s: &Settings, d: &Detail, sprite: &castle_telemetry_studio::assets::Sprite| {
            let mut actor = actors(d)[0];
            actor.sprite = Some(sprite);
            assert!(!actor.active());
            s.render_actor(actor)
        };
        for step in [74, 123, 130, 1, 123, 74] {
            d.records[0]["child_frame"] = step.into();
            assert!(visible(&settings, &d, &boss));
        }
        settings.bosses = false;
        assert!(!visible(&settings, &d, &boss));
        settings.bosses = true;
        d.records[0]["display_visible"] = false.into();
        assert!(!visible(&settings, &d, &boss));
        d.records[0]["display_visible"] = true.into();
        d.records[0]["child_frame"] = 131.into();
        assert!(!visible(&settings, &d, &boss));
        d.records[0]["child_frame"] = 74.into();
        boss.image = "actor-other-example".into();
        assert!(!visible(&settings, &d, &boss));
    }

    #[test]
    fn visual_fall_height_does_not_replace_the_captured_body_y() {
        let mut d = Detail {
            context: 1, tick: 5, rng: vec![], state: None, state_phase: String::new(),
            records: vec![json!({"event":"entity","role":"enemy","child_frames":53,
                "properties":{"body_y":{"status":"ok","value":-196.5}}})],
        };
        let read = |d: &Detail| height_readout(actors(d)[0], false).unwrap();
        assert_eq!(read(&d), "Visual height 0   body_y -196.5");
        d.records[0]["properties"] = json!({});
        assert_eq!(read(&d), "Visual height 0   body_y —");
        d.records[0].as_object_mut().unwrap().remove("child_frames");
        assert_eq!(read(&d), "Visual height —   body_y —");
    }

    #[test]
    fn targeting_search_shows_each_pin_once_and_keeps_mod_properties() {
        let ctx = egui::Context::default();
        let mut fields = TARGET_PINS.to_vec();
        fields.push(Field::Property("prey".into()));
        fields.push(Field::Property("ai_role".into()));
        let mut pins = BTreeSet::new();
        let mut labels = Vec::new();
        for _ in 0..3 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.set_width(240.);
                display_pins(ui, "targeting", &fields, &[], &mut pins, &mut Filter::default(), true, &mut CheckRows::default());
            });
            out.textures_delta.clear();
            labels = out.shapes.iter().filter_map(|shape| {
                let egui::Shape::Text(t) = &shape.shape else {return None};
                Some(t.galley.text().to_owned())
            }).collect();
        }
        for name in ["Targeting", "Priority number", "Current prey", "Prey reference (raw)", "AI role (derived)"] {
            assert_eq!(labels.iter().filter(|s| s.as_str() == name).count(), 1, "{labels:?}");
        }
        assert_ne!(fields.last().unwrap().pin_name(), "AI role (derived)");
    }

    #[test]
    fn compares_only_readable_values_and_preserves_both_sides() {
        let val = json!({"status":"ok","value":0});
        let old = json!({"status":"ok","value":7.5});
        let same = json!({"status":"ok","value":0.0});
        let missing = json!({"status":"missing"});
        assert_eq!(
            display_value(Some(&val), Some(&old), true),
            ("7.5 → 0".into(), false)
        );
        assert_eq!(
            display_value(Some(&val), Some(&same), true),
            ("= 0".into(), true)
        );
        assert_eq!(
            display_value(None, Some(&old), true),
            ("7.5 → —".into(), false)
        );
        assert!(!display_value(Some(&missing), Some(&missing), true).1);
    }
}
