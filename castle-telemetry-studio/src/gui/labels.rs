use super::attributes::{Actor, Field, Identity, hp_text, value_text};
use super::inspect::color;
use eframe::egui::{self, Color32, FontId, Painter, Pos2, Rect, Stroke, Vec2};
use std::sync::Arc;
use std::collections::HashMap;

pub(super) const MIN_SCALE: u16 = 50;
pub(super) const MAX_SCALE: u16 = 200;

pub(super) fn resize(percent: &mut u16, step: i16) {
    *percent = percent.saturating_add_signed(step).clamp(MIN_SCALE, MAX_SCALE);
}

#[derive(Default)]
pub(super) struct Wheel {
    resizing: bool,
    remainder: f32,
}

impl Wheel {
    // Consume raw Alt-wheel input once. Do not let egui's remaining smoothed
    // scroll zoom the scene when Alt is released before the wheel settles.
    pub(super) fn route(&mut self, events: &[egui::Event], scroll: f32, scale: &mut u16) -> f32 {
        for event in events {
            let egui::Event::MouseWheel { unit, delta, modifiers, .. } = event else { continue };
            let lines = if *unit == egui::MouseWheelUnit::Point { delta.y / 40. } else { delta.y };
            self.turn(*modifiers, lines, scale);
        }
        if self.resizing { 0. } else { scroll }
    }

    fn turn(&mut self, modifiers: egui::Modifiers, lines: f32, scale: &mut u16) {
        self.resizing = modifiers.alt && !modifiers.ctrl && !modifiers.command && !modifiers.shift;
        if !self.resizing {
            self.remainder = 0.;
            return;
        }
        self.remainder += lines * 5.;
        let whole = self.remainder.trunc();
        resize(scale, whole as i16);
        self.remainder -= whole;
    }
}

// Only screen geometry carries over. Text, leader endpoints and hit testing
// always come from the displayed tick, including when stepping backwards.
#[derive(Default)]
pub(super) struct Layout {
    frame: Option<(u32, u64, u16)>,
    scene: String,
    steps: u64,
    last: HashMap<Identity, (usize, Rect)>,
}

impl Layout {
    pub(super) fn begin(&mut self, enabled: bool, context: u32, tick: u64, scene: &str, scale: u16)
        -> Option<&mut Self>
    {
        if !enabled {
            self.frame = None;
            self.last.clear();
            return None;
        }
        self.steps = self.frame.map_or(0, |(_, old, _)| tick.abs_diff(old));
        if self.frame.is_none_or(|(c, _, s)| c != context || s != scale)
            || self.steps > 6 || self.scene != scene
        {
            self.last.clear();
            scene.clone_into(&mut self.scene);
        }
        self.frame = Some((context, tick, scale));
        Some(self)
    }
}

fn steady_position(old: Rect, anchor: Pos2, steps: u64) -> Option<Pos2> {
    // Keep the text anchored on screen until the leader starts stretching.
    // Ease only the excess distance. Repainting a paused tick never creeps.
    let delta = anchor - old.clamp(anchor);
    let gap = delta.length();
    if gap > 165. { return None; }
    let follow = (gap - 52.).max(0.) * (1. - 0.75_f32.powi(steps as i32));
    Some(old.min + delta.normalized() * follow)
}


pub(super) struct Marker<'a> {
    pub actor: Actor<'a>,
    pub anchor: Pos2,
    pub body: Rect,
    pub on_screen: bool,
    pub label: bool,
}

struct Card {
    rect: Rect,
    lines: Vec<Arc<egui::Galley>>,
    color: Color32,
    selected: bool,
    id: Identity,
}

fn label_lines(
    painter: &Painter,
    actor: Actor<'_>,
    fields: &[&Field],
    (ids, motion, height): (bool, bool, bool),
    scale: f32,
) -> (Vec<Arc<egui::Galley>>, f32) {
    const LIMIT: usize = 38;
    let mut lines = Vec::new();
    let mut reserve = 0f32;
    let mut add = |text: String, size: f32, ink, min_chars: usize| {
        let font = FontId::monospace(size * scale);
        let text = if min_chars == 0 && text.chars().count() > LIMIT {
            format!("{}…", text.chars().take(LIMIT - 1).collect::<String>())
        } else {
            text
        };
        if min_chars > 0 && min_chars > text.chars().count() {
            // Measure the budget separately so the visible value has no padding.
            let sample = painter.layout_no_wrap("0".repeat(min_chars), font.clone(), ink);
            reserve = reserve.max(sample.size().x);
        }
        lines.push(painter.layout_no_wrap(text, font, ink));
    };
    if ids {
        add(actor.name(), 12., color(actor), 0);
    }
    if motion {
        let line = actor.motion();
        if !line.is_empty() {
            add(line, 11., Color32::from_rgb(186, 218, 244), 0);
        }
    }
    if height
        && let Some(h) = actor.height()
        && h != 0.
    {
        let mut value = h.to_string();
        if value.len() > 24 {
            value = format!("{h:e}");
        }
        add(format!("Height {value}"), 12., Color32::from_rgb(97, 234, 215), 7 + 20);
    }
    if !actor.world_object()
        && let Some(health) = hp_text(actor, fields)
    {
        // Budget the current HP up to the visible maximum, including at 0 HP.
        let budget = health.split_once(" / ").map_or(10, |(_, max)| {
            6 + 2 * max.chars().count().min(12)
        });
        add(health, 15., Color32::WHITE, budget);
    }
    let mut extra = 0;
    for field in fields.iter().filter(|field| !field.is_health()) {
        if let Some(cell) = actor.readout(field).as_deref() {
            extra += 1;
            if extra <= 4 {
                let mut caption = field.caption();
                let value = value_text(cell);
                let raw = cell.get("value").unwrap_or(cell);
                let mut budget = 0;
                if raw.is_number() {
                    // Coordinates can alternate between integers and long fractional values.
                    let key = field.name();
                    let digits = if raw.is_f64() || matches!(key, "x" | "y")
                        || key.ends_with("_x") || key.ends_with("_y")
                    {
                        20
                    } else {
                        8
                    };
                    budget = (caption.chars().count() + 2 + digits).min(LIMIT);
                    // Shorten the heading, never the last digits of a numeric reading.
                    let room = LIMIT.saturating_sub(2 + value.len());
                    if caption.chars().count() > room {
                        let prefix: String = caption.chars().take(room.saturating_sub(1)).collect();
                        caption = format!("{prefix}…");
                    }
                }
                add(format!("{caption}  {value}"), 13., Color32::from_rgb(208, 228, 243), budget);
            }
        }
    }
    if extra > 4 {
        add(
            format!("+{} in Entities", extra - 4),
            12.,
            Color32::LIGHT_GRAY,
            0,
        );
    }
    (lines, reserve)
}

/// Test whole horizontal gaps instead of jumping from a handful of offsets
/// straight to the left edge. Keep the common clear, above-sprite case cheap.
#[cfg(test)]
fn place(bounds: Rect, size: Vec2, a: Pos2, body: Rect, occupied: &[Rect]) -> Option<Rect> {
    fit_label(bounds, size, a, body, occupied, None)
}

fn fit_label(bounds: Rect, size: Vec2, a: Pos2, body: Rect, occupied: &[Rect], previous: Option<Pos2>) -> Option<Rect> {
    if size.x > bounds.width() || size.y > bounds.height() {
        return None;
    }
    let anchor = a - Vec2::new(0., 12.);
    let above = body.top().min(a.y - 23.) - size.y - 6.;
    let below = a.y + 18.;
    let left = bounds.left();
    let right = (bounds.right() - size.x).max(left);
    let centre = (a.x - size.x * 0.5).clamp(left, right);
    let ideal = Rect::from_min_size(Pos2::new(centre, above), size);
    let bottom = (bounds.bottom() - size.y).max(bounds.top());
    if let Some(p) = previous {
        let candidate = Rect::from_min_size(Pos2::new(p.x.clamp(left, right), p.y.clamp(bounds.top(), bottom)), size);
        if !occupied.iter().any(|r| r.intersects(candidate.expand(2.))) {
            return Some(candidate);
        }
    }
    if previous.is_none() && bounds.contains_rect(ideal)
        && anchor.y - ideal.bottom() <= 60.
        && !occupied.iter().any(|r| r.intersects(ideal.expand(2.)))
    {
        return Some(ideal);
    }

    let mut barriers: Vec<_> = occupied.iter().map(|r| r.expand(3.)).collect();
    barriers.sort_unstable_by(|a, b| a.left().total_cmp(&b.left()));
    let mut best = None;
    let mut score = f32::INFINITY;
    let middle = anchor.y - size.y * 0.5;
    // If the old slot is blocked, try the nearest clear edge of the
    // obstruction before switching sides or sending a neighbour elsewhere.
    let mut nearby = Vec::new();
    if let Some(p) = previous {
        nearby.push(p.y);
        let wanted = Rect::from_min_size(p, size);
        if let Some(r) = barriers.iter().find(|r| r.intersects(wanted)) {
            nearby.extend([r.top() - size.y, r.bottom()]);
        }
    }
    // Search above and below the crowd as well as beside it. The number
    // of scans stays bounded even for very detailed multipart bosses.
    let rows = nearby.into_iter().chain([above, below, middle, bounds.top(), bottom])
        .chain((1..=4).flat_map(|i| {
            let offset = i as f32 * (size.y + 6.);
            [
                above - offset,
                below + offset,
                middle - offset,
                middle + offset,
            ]
        }));
    for y in rows {
        let y = y.clamp(bounds.top(), bottom);
        let vertical = (anchor.y - y - size.y).max(y - anchor.y).max(0.);
        if vertical >= score {
            continue;
        }
        let mut consider = |lo: f32, hi: f32| {
            if lo > hi {
                return;
            }
            let x = previous.map_or(centre, |p| p.x);
            let r = Rect::from_min_size(Pos2::new(x.clamp(lo, hi), y), size);
            // Prefer above for comparable leaders, but never take a long
            // detour merely to stay on one side of the actor.
            let penalty = if r.bottom() <= anchor.y { 0. } else { 26. };
            let cost = anchor.distance(r.clamp(anchor)) + penalty
                + previous.map_or(0., |p| p.distance(r.min) * 2.);
            if cost < score {
                best = Some(r);
                score = cost;
            }
        };
        let mut lo = left;
        for r in &barriers {
            if y >= r.bottom() || y + size.y <= r.top() || r.right() <= lo {
                continue;
            }
            consider(lo, right.min(r.left() - size.x));
            lo = lo.max(r.right());
            if lo > right {
                break;
            }
        }
        consider(lo, right);
    }
    best
}

pub(super) fn draw(
    painter: &Painter,
    bounds: Rect,
    markers: &mut [Marker<'_>],
    mut occupied: Vec<Rect>,
    fields: &[&Field],
    labels: (bool, bool, bool),
    selected: Option<Identity>,
    click: Option<Pos2>,
    percent: u16,
    layout: Option<&mut Layout>,
) -> (Option<Identity>, usize, Option<Rect>) {
    // The DLL samples up to 512 enemies and 16 player/ally slots. Bound
    // collision checks even if a third-party file contains more than that.
    const MAX_LABELS: usize = 528;
    // Equal-priority actors retain the scene's depth order. Selecting an
    // enemy changes its outline, never its place in the layout queue.
    let scale = f32::from(percent) / 100.;
    markers.sort_by_key(|m| {
        let rank = layout.as_ref().and_then(|l| l.last.get(&m.actor.id)).map_or(usize::MAX, |p| p.0);
        (!m.label, m.actor.effect(), !m.on_screen, !m.actor.active(), rank)
    });
    let eligible = if labels.0 || labels.1 || labels.2 || !fields.is_empty() {
        markers.partition_point(|m| m.label)
    } else {
        0
    };
    let obstacles = |m: &Marker<'_>| {
        [
            m.body,
            Rect::from_min_max(
                m.anchor - Vec2::new(15., 25.),
                m.anchor + Vec2::new(15., 12.),
            ),
        ]
        .into_iter()
        .filter(move |r| r.is_finite() && bounds.intersects(*r))
    };
    if eligible > 0 {
        // Reserve all visible actors, even those with their labels hidden.
        occupied.extend(markers.iter().filter(|m| !m.actor.effect()).flat_map(obstacles));
    }
    let mut cards = Vec::new();
    let mut skipped = 0;
    let mut remaining = MAX_LABELS;
    for marker in &markers[..eligible] {
        // Add the selected particle only after all persistent labels have
        // been placed. Unselected particles use no label slots.
        if marker.actor.effect() {
            if Some(marker.actor.id) != selected {
                continue;
            }
            occupied.extend(obstacles(marker));
        }
        if remaining == 0 {
            skipped += 1;
            continue;
        }
        remaining -= 1;
        let (lines, reserve) = label_lines(painter, marker.actor, fields, labels, scale);
        if lines.is_empty() {
            continue;
        }
        let width = lines.iter().map(|g| g.size().x).fold(0f32, f32::max);
        let height: f32 = lines.iter().map(|g| g.size().y).sum();
        let previous = layout.as_ref().and_then(|state| {
            let (_, old) = state.last.get(&marker.actor.id)?;
            steady_position(*old, marker.anchor - Vec2::new(0., 12.), state.steps)
        });
        let fit = |width: f32| {
            let size = Vec2::new(width.ceil() + 18. * scale, height.ceil() + 10. * scale);
            fit_label(bounds, size, marker.anchor, marker.body, &occupied, previous)
        };
        // A crowded canvas may only have room for the actual text.
        let mut rect = fit(width.max(reserve));
        if rect.is_none() && reserve > width {
            rect = fit(width);
        }
        let Some(rect) = rect else {
            skipped += 1;
            continue;
        };
        occupied.push(rect.expand(2.));
        let color = color(marker.actor);
        let anchor = marker.anchor - Vec2::new(0., 12.);
        let end = rect.clamp(anchor);
        let start = anchor + (end - anchor).normalized() * 10.;
        painter.line_segment([start, end], Stroke::new(1., color.gamma_multiply(0.8)));
        cards.push(Card {
            rect,
            lines,
            color,
            selected: Some(marker.actor.id) == selected,
            id: marker.actor.id,
        });
    }
    if let Some(state) = layout {
        state.last.clear();
        state.last.extend(cards.iter().enumerate().map(|(rank, c)| (c.id, (rank, c.rect))));
    }
    let mut hit = None;
    let mut anchor = None;
    for card in cards {
        let (edge, width) = if card.selected {
            (Color32::WHITE, 1.8)
        } else {
            (card.color.gamma_multiply(0.8), 1.)
        };
        painter.rect_filled(card.rect, 5, Color32::from_rgb(13, 23, 36));
        painter.rect_stroke(
            card.rect,
            5,
            Stroke::new(width, edge),
            egui::StrokeKind::Inside,
        );
        let mut pos = card.rect.min + Vec2::new(9., 5.) * scale;
        for line in card.lines {
            let height = line.size().y;
            painter.galley(pos, line, Color32::WHITE);
            pos.y += height;
        }
        if click.is_some_and(|pos| card.rect.contains(pos)) {
            hit = Some(card.id);
            anchor = Some(card.rect);
        } else if click.is_none() && card.selected {
            anchor = Some(card.rect);
        }
    }
    if let Some(pos) = click
        && hit.is_none()
    {
        hit = markers
            .iter()
            .filter_map(|m| {
                let floor = (m.anchor - Vec2::new(0., 9.)).distance(pos);
                let body = m.body.center().distance(pos);
                (floor < 22. || m.body.expand(3.).contains(pos))
                    .then_some((m.actor.id, floor.min(body)))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id);
    }
    (hit, skipped, anchor)
}

#[test]
fn moving_actor_values_keep_space_without_truncating_their_digits() {
    use super::attributes::actors;
    use castle_telemetry_studio::session::Detail;
    use serde_json::json;

    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let render = |key: &str, value: f64| {
            let field = Field::Property(key.into());
            let detail = Detail {
                context: 10, tick: 1,
                records: vec![json!({
                    "event":"entity","role":"enemy","slot":1,"uid":8,
                    "properties":{(key):{"value":value}, "body_y":{"status":"ok","value":value}}
                })],
                rng: vec![], state: None, state_phase: String::new(),
            };
            let (lines, width) = label_lines(
                ui.painter(), actors(&detail)[0], &[&field], (false, false, true), 1.,
            );
            assert_eq!(lines[0].text(), format!("Height {}", -value));
            assert!(lines[1].text().ends_with(&format!("  {value}")));
            lines.iter().map(|g| g.size().x).fold(width, f32::max).ceil()
        };
        assert_eq!(render("target_x", -1.), render("target_x", -3135.073486328125));
        render("unusually_long_recorded_target_x", -3135.073486328125);
    });
    out.textures_delta.clear();
}

#[test]
fn selecting_a_neighbour_or_an_effect_preserves_crowded_enemy_label_rectangles() {
    use super::attributes::actors;
    use castle_telemetry_studio::session::Detail;
    use serde_json::json;

    let detail = Detail {
        context: 1,
        tick: 1,
        records: (1..=4).map(|id| {
            let role = if id == 4 { "fx" } else { "enemy" };
            json!({"event":"entity", "slot":id, "uid":id, "role":role})
        }).collect(),
        rng: vec![],
        state: None,
        state_phase: String::new(),
    };
    let actors = actors(&detail);
    let view = Rect::from_min_size(Pos2::ZERO, Vec2::new(640., 400.));
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let render = |selected, click| {
            let mut markers: Vec<_> = actors.iter().map(|&actor| {
                // The effect sits over the first enemy's preferred card.
                let anchor = if actor.effect() {
                    view.center() - Vec2::new(0., 40.)
                } else {
                    view.center()
                };
                Marker {
                    actor,
                    anchor,
                    body: Rect::from_center_size(anchor, Vec2::splat(24.)),
                    on_screen: true,
                    label: true,
                }
            }).collect();
            draw(ui.painter(), view, &mut markers, vec![], &[], (true, false, false), selected, click, 100, None)
        };
        for enemy in &actors[..3] {
            let (_, _, rect) = render(Some(enemy.id), None);
            let rect = rect.expect("selected enemy card");
            for selected in std::iter::once(None).chain(actors.iter().map(|a| Some(a.id))) {
                let (hit, _, anchor) = render(selected, Some(rect.center()));
                assert_eq!(hit, Some(enemy.id));
                assert_eq!(anchor, Some(rect));
            }
        }
        assert!(render(Some(actors[3].id), None).2.is_some());
    });
    out.textures_delta.clear();
}

#[cfg(test)]
#[test]
fn large_boss_and_painting_keep_label_space_even_at_screen_edges() {
    let view = Rect::from_min_size(Pos2::ZERO, Vec2::new(1050., 480.));
    let card = Vec2::new(114., 58.);
    let boss = Rect::from_center_size(view.center(), Vec2::new(710., 470.));
    let painting = Rect::from_min_size(Pos2::ZERO, Vec2::new(160., 480.));
    let placed = place(view, card, view.center(), boss, &[boss, painting]).unwrap();
    assert!(placed.left() > boss.right());
    assert!(!placed.intersects(painting));
    assert!(place(view, card, view.center(), boss, &[view]).is_none());
}

#[test]
fn crowded_labels_search_above_instead_of_snapping_to_the_left_edge() {
    let view = Rect::from_min_size(Pos2::ZERO, Vec2::new(1400., 640.));
    let anchor = Pos2::new(700., 422.);
    let body = Rect::from_center_size(anchor, Vec2::splat(30.));
    let crowd = Rect::from_min_max(Pos2::new(400., 219.), Pos2::new(1000., 640.));
    let card = place(view, Vec2::new(126., 54.), anchor, body, &[crowd, body]).unwrap();
    assert_eq!(card.center().x, anchor.x);
    assert!(card.bottom() < crowd.top() && card.bottom() > 160.);
    assert!(!card.expand(2.).intersects(crowd));
}

#[test]
fn label_uses_the_nearest_side_of_a_wide_obstruction() {
    let view = Rect::from_min_size(Pos2::ZERO, Vec2::new(1400., 640.));
    let actor = Pos2::new(812., 350.);
    let boss = Rect::from_min_max(Pos2::new(240., 0.), Pos2::new(900., 640.));
    let card = place(view, Vec2::new(120., 52.), actor, boss, &[boss]).unwrap();
    assert!(card.left() > boss.right() && card.left() < boss.right() + 8.);
    assert!(view.contains_rect(card));
}

#[test]
fn steady_labels_hold_through_crossings_reverse_and_repaint() {
    use super::attributes::actors;
    use castle_telemetry_studio::session::Detail;
    use serde_json::json;

    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let view = Rect::from_min_size(Pos2::ZERO, Vec2::new(900., 540.));
        let mut state = Layout::default();
        let mut render = |tick: u64, dx: f32, scale, scene: &str, click| {
            let detail = Detail {
                context: 10, tick,
                records: (1..=3).map(|id| json!({
                    "event":"entity", "role":"enemy", "slot":id, "uid":id,
                    "properties":{"target_x":{"value":if tick % 2 == 0 { 10 } else { 9 }}}
                })).collect(),
                rng: vec![], state: None, state_phase: String::new(),
            };
            let samples = actors(&detail);
            let mut markers: Vec<_> = samples.iter().enumerate().map(|(i, &actor)| {
                let anchor = view.center() + Vec2::new(dx * (1. - i as f32), 0.);
                Marker { actor, anchor, body: Rect::from_center_size(anchor, Vec2::splat(24.)),
                    on_screen: true, label: true }
            }).collect();
            if dx > 0. { markers.reverse(); }
            let field = Field::Property("target_x".into());
            let (hit, skipped, _) = draw(ui.painter(), view, &mut markers, vec![], &[&field],
                (true, false, false), Some(samples[0].id), click, scale,
                state.begin(true, 10, tick, scene, scale));
            assert_eq!(skipped, 0);
            if click.is_some() { assert_eq!(hit, Some(samples[0].id)); }
            let rects: Vec<_> = samples.iter().map(|a| state.last[&a.id].1).collect();
            for (i, &r) in rects.iter().enumerate() {
                assert!(view.contains_rect(r));
                assert!(!rects[..i].iter().any(|other| other.intersects(r)));
            }
            rects
        };
        let first = render(10, -8., 100, "level14", None);
        for (tick, x) in [(11, -4.), (12, 0.), (13, 4.), (14, 8.), (14, 8.), (13, 4.)] {
            let next = render(tick, x, 100, "level14", Some(first[0].center()));
            assert_eq!(next[0], first[0]);
        }
        let fresh = render(100, 8., 100, "level14", None);
        assert_ne!(fresh[0], first[0]);
        let larger = render(101, 8., 125, "level14", None);
        assert!(larger[0].height() > fresh[0].height());
        assert_eq!(render(102, -8., 100, "level15", None), first);
    });
    out.textures_delta.clear();
}

#[test]
fn steady_labels_ease_only_between_ticks_and_clear_obstacles() {
    let old = Rect::from_min_size(Pos2::new(50., 60.), Vec2::new(90., 40.));
    let anchor = Pos2::new(240., 110.);
    let next = steady_position(old, anchor, 1).unwrap();
    assert!(next.x > old.min.x && next.x < old.min.x + 20.);
    assert_eq!(steady_position(old, anchor, 0), Some(old.min));
    assert!(steady_position(old, Pos2::new(500., 110.), 1).is_none());
    let view = Rect::from_min_size(Pos2::ZERO, Vec2::splat(400.));
    let obstruction = Rect::from_min_size(Pos2::new(52., 98.), Vec2::splat(20.));
    let result = fit_label(view, old.size(), Pos2::new(95., 140.), obstruction,
        &[obstruction], Some(old.min)).unwrap();
    assert!(!result.intersects(obstruction) && result.min.distance(old.min) < 8.);
}

#[test]
fn label_scale_alt_wheel_keeps_camera_zoom_independent() {
    let mut wheel = Wheel::default();
    let mut scale = 100;
    let alt = egui::Modifiers { alt: true, ..Default::default() };
    wheel.turn(alt, 1., &mut scale);
    assert_eq!(wheel.route(&[], 12., &mut scale), 0.);
    assert_eq!(scale, 105);
    assert_eq!(wheel.route(&[], 4., &mut scale), 0.);
    wheel.turn(egui::Modifiers::NONE, -1., &mut scale);
    assert_eq!(wheel.route(&[], -10., &mut scale), -10.);
    assert_eq!(scale, 105);
    resize(&mut scale, -100);
    assert_eq!(scale, MIN_SCALE);
    resize(&mut scale, 200);
    assert_eq!(scale, MAX_SCALE);
}
