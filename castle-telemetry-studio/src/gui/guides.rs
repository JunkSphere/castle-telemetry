//! World-space guides use the viewport's own clip and transform. Submit them
//! once after all scenery (including foreground layers) and before labels.
use super::*;

// The game rotates the containing game clip at stage bottom centre.
// Use the stored angle, never an impulse inferred from hits or enemy count.
pub(super) fn rotation(records: &[Value], enabled: bool) -> (f32, f64, f64) {
    let value = || {
        let v = records.iter().find(|v| session::camera(v).is_some())?;
        let deg = session::property(v, "rot")?;
        if deg.abs() > 360. || session::property(v, "ride_rotation").unwrap_or(0.) != 0. {
            return None;
        }
        let x = -session::property(v, "camera_x")?;
        let y = -session::property(v, "compensated_camera_y")?;
        Some((deg.to_radians() as f32, x, y))
    };
    enabled.then(value).flatten().unwrap_or_default()
}

pub(super) fn paint(
    painter: &egui::Painter,
    rect: Rect,
    transform: &impl Fn(f64, f64) -> Pos2,
    bounds: Option<[f64; 4]>,
    settings: &Settings,
) {
    if settings.camera
        && let Some([left, right, top, bottom]) = bounds
    {
        let r = Rect::from_two_pos(transform(left, top), transform(right, bottom));
        settings.styles.items[overlays::CAMERA].quad(
            painter,
            [
                r.left_top(),
                r.right_top(),
                r.right_bottom(),
                r.left_bottom(),
            ],
            "CAMERA",
        );
    }
    if settings.origin && rect.width() > 130. && rect.height() > 94. {
        let origin = transform(0., 0.);
        if origin.is_finite() {
            let custom = settings.styles.custom[overlays::ORIGIN - overlays::BSP];
            let style = &settings.styles.items[overlays::ORIGIN];
            let ink = if custom {
                style.ink()
            } else {
                Color32::from_rgb(98, 232, 211)
            };
            let dark = Color32::from_rgba_unmultiplied(9, 23, 32, 238);
            let visible = rect.contains(origin);
            let at = if visible {
                origin
            } else {
                let d = origin - rect.center();
                let k = ((rect.width() * 0.5 - 24.) / d.x.abs().max(0.0001))
                    .min((rect.height() * 0.5 - 36.) / d.y.abs().max(0.0001));
                rect.center() + d * k
            };
            if custom && visible {
                for axis in [Vec2::X, Vec2::Y] {
                    style.segment(painter, at - axis * 16., at + axis * 16.)
                }
                style.marker(painter, at, 6.);
            } else if visible {
                for axis in [Vec2::X, Vec2::Y] {
                    let line = [at - axis * 16., at + axis * 16.];
                    painter.line_segment(line, Stroke::new(4., dark));
                    painter.line_segment(line, Stroke::new(1.5, ink));
                }
                painter.circle_filled(at, 4., dark);
                painter.circle_stroke(at, 6., Stroke::new(1.6, ink));
            } else {
                let d = (origin - at).normalized();
                painter.arrow(at - d * 15., d * 20., Stroke::new(4., dark));
                painter.arrow(at - d * 15., d * 20., Stroke::new(1.7, ink));
            }
            if custom && !style.label {
                return;
            }
            let label = Pos2::new(
                (at.x + 34.).clamp(rect.left() + 32., rect.right() - 32.),
                (at.y - 17.).clamp(rect.top() + 13., rect.bottom() - 15.),
            );
            painter.rect_filled(Rect::from_center_size(label, Vec2::new(54., 20.)), 4, dark);
            painter.text(
                label,
                Align2::CENTER_CENTER,
                "(0, 0)",
                FontId::monospace(12.),
                ink,
            );
        }
    }
}
