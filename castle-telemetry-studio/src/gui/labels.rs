use super::attributes::{Actor, Field, Identity, hp_text, value_text};
use super::inspect::color;
use eframe::egui::{self, Color32, FontId, Painter, Pos2, Rect, Stroke, Vec2};
use std::sync::Arc;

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
) -> Vec<Arc<egui::Galley>> {
    let mut lines = Vec::new();
    let mut add = |text: String, size: f32, ink| {
        let text = if size != 15. && text.chars().count() > 38 {
            format!("{}…", text.chars().take(37).collect::<String>())
        } else {
            text
        };
        lines.push(painter.layout_no_wrap(text, FontId::monospace(size), ink));
    };
    if ids {
        add(actor.name(), 12., color(actor));
    }
    if motion {
        let line = actor.motion();
        if !line.is_empty() {
            add(line, 11., Color32::from_rgb(186, 218, 244));
        }
    }
    if height
        && let Some(h) = actor.height()
        && h != 0.
    {
        add(format!("Height {h}"), 12., Color32::from_rgb(97, 234, 215));
    }
    if !actor.world_object()
        && let Some(health) = hp_text(actor, fields)
    {
        add(health, 15., Color32::WHITE);
    }
    let mut extra = 0;
    for field in fields.iter().filter(|field| !field.is_health()) {
        if let Some(cell) = actor.readout(field).as_deref() {
            extra += 1;
            if extra <= 4 {
                add(
                    format!("{}  {}", field.caption(), value_text(cell)),
                    13.,
                    Color32::from_rgb(208, 228, 243),
                );
            }
        }
    }
    if extra > 4 {
        add(
            format!("+{} in Entities", extra - 4),
            12.,
            Color32::LIGHT_GRAY,
        );
    }
    lines
}

/// Test whole horizontal gaps instead of jumping from a handful of offsets
/// straight to the left edge. Keep the common clear, above-sprite case cheap.
fn place(bounds: Rect, size: Vec2, a: Pos2, body: Rect, occupied: &[Rect]) -> Option<Rect> {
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
    if bounds.contains_rect(ideal)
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
    let bottom = (bounds.bottom() - size.y).max(bounds.top());
    // Search above and below the crowd as well as beside it. The number
    // of scans stays bounded even for very detailed multipart bosses.
    let rows = [above, below, middle, bounds.top(), bottom]
        .into_iter()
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
            let r = Rect::from_min_size(Pos2::new(centre.clamp(lo, hi), y), size);
            // Prefer above for comparable leaders, but never take a long
            // detour merely to stay on one side of the actor.
            let penalty = if r.bottom() <= anchor.y { 0. } else { 26. };
            let cost = anchor.distance(r.clamp(anchor)) + penalty;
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
) -> (Option<Identity>, usize, Option<Rect>) {
    // The DLL samples up to 512 enemies and 16 player/ally slots. Bound
    // collision checks even if a third-party file contains more than that.
    const MAX_LABELS: usize = 528;
    markers.sort_by_key(|m| {
        (
            !m.label,
            Some(m.actor.id) != selected,
            !m.on_screen,
            !m.actor.active(),
        )
    });
    let eligible = markers.partition_point(|m| m.label);
    let limit = if labels.0 || labels.1 || labels.2 || !fields.is_empty() {
        eligible.min(MAX_LABELS)
    } else {
        0
    };
    if limit > 0 {
        // The text filter only controls which cards are drawn. All visible
        // subjects still occupy space, even if their own labels are disabled.
        occupied.extend(
            markers
                .iter()
                .filter(|m| !m.actor.effect() || Some(m.actor.id) == selected)
                .flat_map(|m| {
                    [
                        m.body,
                        Rect::from_min_max(
                            m.anchor - Vec2::new(15., 25.),
                            m.anchor + Vec2::new(15., 12.),
                        ),
                    ]
                })
                .filter(|r| r.is_finite() && bounds.intersects(*r)),
        );
    }
    let mut cards = Vec::new();
    let mut skipped = if limit > 0 { eligible - limit } else { 0 };
    for marker in &markers[..limit] {
        // A single cast may produce many particles. Give the selected
        // effect a card without covering actors and their health labels.
        if marker.actor.effect() && Some(marker.actor.id) != selected {
            continue;
        }
        let lines = label_lines(painter, marker.actor, fields, labels);
        if lines.is_empty() {
            continue;
        }
        let width = lines.iter().map(|g| g.size().x).fold(0f32, f32::max);
        let height: f32 = lines.iter().map(|g| g.size().y).sum();
        let size = Vec2::new(width.ceil() + 18., height.ceil() + 10.);
        let Some(rect) = place(bounds, size, marker.anchor, marker.body, &occupied) else {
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
        let mut pos = card.rect.min + Vec2::new(9., 5.);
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
