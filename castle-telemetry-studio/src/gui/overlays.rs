//! Per-overlay visual styles. Pattern spacing and line weight use screen
//! units so that zooming in on one attack does not magnify the stroke.
use super::*;

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(super) enum Pattern {
    Solid,
    Dashed,
    Dotted,
}
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(super) struct Style {
    pub line: bool,
    pub fill: bool,
    pub label: bool,
    pattern: Pattern,
    weight: f32,
    gap: f32,
    dash: f32,
    stroke: [u8; 4],
    inside: [u8; 4],
}
impl Style {
    fn new([r, g, b]: [u8; 3], fill: bool) -> Self {
        Self {
            line: true,
            fill,
            label: true,
            pattern: Pattern::Solid,
            weight: 1.6,
            gap: 6.,
            dash: 10.,
            stroke: [r, g, b, 255],
            inside: [r, g, b, 35],
        }
    }
    fn colour(rgba: [u8; 4]) -> Color32 {
        let [r, g, b, a] = rgba;
        Color32::from_rgba_unmultiplied(r, g, b, a)
    }
    pub fn ink(&self) -> Color32 {
        Self::colour(self.stroke)
    }
    pub fn segment(&self, p: &egui::Painter, a: Pos2, b: Pos2) {
        if !self.line || !a.is_finite() || !b.is_finite() {
            return;
        }
        let stroke = Stroke::new(self.weight.clamp(0.5, 8.), self.ink());
        let clip = p.clip_rect().expand(8.);
        let d = b - a;
        let len = d.length();
        if !len.is_finite() || len <= 0. || !Rect::from_two_pos(a, b).intersects(clip) {
            return;
        }
        let unit = d / len;
        let (mut lo, mut hi) = (0f32, len);
        for j in 0..2 {
            if unit[j].abs() < 1e-8 {
                continue;
            }
            let (u, v) = (
                (clip.min[j] - a[j]) / unit[j],
                (clip.max[j] - a[j]) / unit[j],
            );
            lo = lo.max(u.min(v));
            hi = hi.min(u.max(v));
        }
        if hi < lo {
            return;
        }
        let point = |pos| a + unit * pos;
        if self.pattern == Pattern::Solid {
            p.line_segment([point(lo), point(hi)], stroke);
            return;
        }
        let dot = self.pattern == Pattern::Dotted;
        let width = if dot {
            stroke.width
        } else {
            self.dash.clamp(1., 64.)
        };
        let period = width + self.gap.clamp(1., 32.);
        let start = lo - lo.rem_euclid(period);
        let count = (((hi - start) / period).ceil() as usize).min(16384);
        for j in 0..=count {
            let offset = start + j as f32 * period;
            if offset > hi {
                break;
            }
            if dot {
                let pos = point(offset);
                p.circle_filled(
                    pos,
                    stroke.width * 0.75 + 0.75,
                    Color32::from_black_alpha(self.stroke[3] / 2),
                );
                p.circle_filled(pos, stroke.width * 0.75, stroke.color);
            } else if offset + width > lo {
                p.line_segment(
                    [point(offset.max(lo)), point((offset + width).min(hi))],
                    stroke,
                );
            }
        }
    }
    pub fn marker(&self, p: &egui::Painter, c: Pos2, r: f32) {
        if self.fill {
            p.circle_filled(c, r, Self::colour(self.inside));
        }
        if self.line {
            p.circle_stroke(c, r, Stroke::new(self.weight.clamp(0.5, 8.), self.ink()));
        }
    }
    pub fn quad(&self, p: &egui::Painter, pts: [Pos2; 4], label: &str) {
        if !pts.iter().all(|q| q.is_finite()) || !Rect::from_points(&pts).intersects(p.clip_rect())
        {
            return;
        }
        if pts[0] == pts[3] && pts[1] == pts[2] {
            // A projectile with a measured height of zero is a segment.
            // Avoid filling a degenerate polygon or stroking it twice.
            self.segment(p, pts[0], pts[1]);
        } else {
            if self.fill {
                p.add(egui::Shape::convex_polygon(
                    pts.to_vec(),
                    Self::colour(self.inside),
                    Stroke::NONE,
                ));
            }
            for i in 0..4 {
                self.segment(p, pts[i], pts[(i + 1) % 4]);
            }
        }
        if self.label && !label.is_empty() {
            let at = pts[0]
                + Vec2::new(
                    5.,
                    if label == "CAMERA" && pts[0].y > p.clip_rect().top() + 20. {
                        -17.
                    } else {
                        5.
                    },
                );
            let gal = p.layout_no_wrap(label.into(), FontId::proportional(11.), self.ink());
            p.rect_filled(
                Rect::from_min_size(at, gal.size()).expand2(Vec2::new(3., 1.)),
                2,
                Color32::from_black_alpha((174u16 * u16::from(self.stroke[3]) / 255) as u8),
            );
            p.galley(at, gal, self.ink());
        }
    }
}
pub(super) const CAMERA: usize = 0;
pub(super) const MELEE: usize = 1;
pub(super) const PROJECTILE: usize = 2;
pub(super) const MAGIC: usize = 3;
pub(super) const EXPLOSION: usize = 4;
pub(super) const FIRE: usize = 5;
pub(super) const BSP: usize = 6;
pub(super) const WAYPOINT: usize = 7;
pub(super) const HEIGHT: usize = 8;
pub(super) const ORIGIN: usize = 9;
pub(super) const NAMES: [&str; 10] = [
    "Camera bounds",
    "Melee",
    "Projectiles",
    "Magic",
    "Explosions",
    "Fire and geysers",
    "BSP lines",
    "Waypoints",
    "Body height",
    "World origin",
];
#[derive(Serialize, Deserialize, PartialEq, Clone)]
#[serde(default)]
pub(super) struct Styles {
    pub items: [Style; 10],
    pub enabled: [bool; 5],
    pub custom: [bool; 4],
    selected: usize,
}
impl Default for Styles {
    fn default() -> Self {
        let colours = [
            [154, 208, 255],
            [255, 119, 94],
            [255, 203, 72],
            [179, 141, 255],
            [255, 143, 59],
            [255, 80, 90],
            [241, 45, 42],
            [143, 255, 130],
            [94, 210, 245],
            [98, 232, 211],
        ];
        let mut items = std::array::from_fn(|i| Style::new(colours[i], (1..=5).contains(&i)));
        items[CAMERA].pattern = Pattern::Dotted;
        items[CAMERA].weight = 1.9;
        Self {
            items,
            enabled: [true; 5],
            custom: [false; 4],
            selected: MELEE,
        }
    }
}
fn colour_picker(ui: &mut egui::Ui, rgba: &mut [u8; 4]) {
    // Converting to premultiplied colour and back can round translucent
    // components. Preserve their original bytes until the user edits them.
    let mut value = *rgba;
    if ui.color_edit_button_srgba_unmultiplied(&mut value).changed() {
        *rgba = value;
    }
}
fn opacity(ui: &mut egui::Ui, name: &str, alpha: &mut u8) {
    let mut pct = (f32::from(*alpha) * 100. / 255.).round();
    if ui
        .add(
            egui::Slider::new(&mut pct, 0.0..=100.)
                .fixed_decimals(0)
                .suffix("%")
                .text(name),
        )
        .changed()
    {
        *alpha = (pct * 255. / 100.).round() as u8;
    }
}
impl Styles {
    pub(super) fn sanitize(&mut self) {
        self.selected = self.selected.min(self.items.len() - 1);
        for st in &mut self.items {
            st.weight = st.weight.clamp(0.5, 8.);
            st.gap = st.gap.clamp(1., 32.);
            st.dash = st.dash.clamp(1., 64.);
        }
    }
}
pub(super) fn menu(ui: &mut egui::Ui, s: &mut Settings) {
    let menu = egui::menu::MenuConfig::default()
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    egui::menu::MenuButton::new("Overlays")
        .config(menu)
        .ui(ui, |ui| {
            let old = s.styles.clone();
            ui.set_min_width(255.);
            egui::ScrollArea::vertical()
                .id_salt("overlay_editor")
                .max_height((ui.ctx().content_rect().height() - 100.).max(100.))
                .show(ui, |ui| editor(ui, &mut s.styles));
            if s.styles != old {
                s.save();
            }
        });
}

fn editor(ui: &mut egui::Ui, style: &mut Styles) {
    ui.set_min_width(245.);
    style.selected = style.selected.min(NAMES.len() - 1);
    ui.strong("Choose a style");
    // A nested ComboBox competes with the enclosing menu for popup focus.
    // Keep all choices directly in the menu so a selection leaves it open.
    egui::Grid::new("overlay_styles")
        .num_columns(2)
        .spacing([8., 2.])
        .show(ui, |ui| {
            for (id, name) in NAMES.into_iter().enumerate() {
                let (section, control) = match id {
                    MELEE..=FIRE => ("Camera and guides", "Attack hitboxes"),
                    HEIGHT => ("Animation and height", "Height guides"),
                    ORIGIN => ("Camera and guides", "World origin (0, 0)"),
                    _ => ("Camera and guides", name),
                };
                ui.selectable_value(&mut style.selected, id, name)
                    .on_hover_text(format!(
                        "Edit the {name} style. Change visibility in Display → {section} → {control}."
                    ));
                if id % 2 == 1 {
                    ui.end_row();
                }
            }
        });
    ui.small("Show or hide overlays in Display.");
    ui.separator();
    let id = style.selected;
    if (MELEE..=FIRE).contains(&id) {
        ui.checkbox(&mut style.enabled[id - MELEE], "Include this attack type");
    } else if id >= BSP {
        ui.checkbox(&mut style.custom[id - BSP], "Use custom style");
    }
    let st = &mut style.items[id];
    let prev = *st;
    let point = matches!(id, WAYPOINT | ORIGIN);
    if id != BSP && id != HEIGHT {
        ui.horizontal(|ui| {
            ui.checkbox(&mut st.fill, "Fill");
            colour_picker(ui, &mut st.inside);
        });
        opacity(ui, "Fill opacity", &mut st.inside[3]);
    }
    ui.horizontal(|ui| {
        ui.checkbox(&mut st.line, "Line");
        colour_picker(ui, &mut st.stroke);
    });
    opacity(ui, "Line opacity", &mut st.stroke[3]);
    ui.add_enabled_ui(st.line, |ui| {
        if !point {
            ui.horizontal(|ui| {
                for (p, label) in [
                    (Pattern::Solid, "Solid"),
                    (Pattern::Dashed, "Dashed"),
                    (Pattern::Dotted, "Dotted"),
                ] {
                    ui.selectable_value(&mut st.pattern, p, label);
                }
            });
        }
        ui.add(egui::Slider::new(&mut st.weight, 0.5..=8.).text("Width"));
        if !point && st.pattern != Pattern::Solid {
            ui.add(egui::Slider::new(&mut st.gap, 1.0..=32.).text("Gap"));
            if st.pattern == Pattern::Dashed {
                ui.add(egui::Slider::new(&mut st.dash, 1.0..=64.).text("Dash"));
            }
        }
    });
    if id < BSP || id == ORIGIN {
        ui.checkbox(&mut st.label, "Show name");
    }
    let (rect, _) = ui.allocate_exact_size(Vec2::new(228., 52.), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 4., Color32::from_rgb(14, 25, 36));
    let r = rect.shrink(9.);
    if point {
        st.marker(p, r.center(), 10.);
    } else if id == BSP || id == HEIGHT {
        st.segment(p, r.left_center(), r.right_center());
    } else {
        st.quad(
            p,
            [
                r.left_top(),
                r.right_top(),
                r.right_bottom(),
                r.left_bottom(),
            ],
            NAMES[id],
        );
    }
    if *st != prev && id >= BSP {
        style.custom[id - BSP] = true;
    }
    if ui.button("Reset this style").clicked() {
        style.items[id] = Styles::default().items[id];
        if id >= BSP {
            style.custom[id - BSP] = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_picker_keeps_style_controls_separate_from_display() {
        let ctx = egui::Context::default();
        let mut styles = Styles::default();
        for id in 0..NAMES.len() {
            styles.selected = id;
            let before = styles.clone();
            let mut output = egui::FullOutput::default();
            for _ in 0..2 {
                output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(600., 800.))),
                        ..Default::default()
                    },
                    |ui| editor(ui, &mut styles),
                );
                output.textures_delta.clear();
            }
            let visible = |text: &str| output.shapes.iter().any(|s| {
                matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == text)
            });
            assert!(visible("Choose a style") && NAMES.into_iter().all(|name| visible(name)));
            for label in ["Show attack hitboxes", "Show camera bounds", "Show this guide"] {
                assert!(!visible(label));
            }
            assert!(visible("Line") && visible("Reset this style"));
            assert_eq!(visible("Fill"), !matches!(id, BSP | HEIGHT));
            assert_eq!(visible("Include this attack type"), (MELEE..=FIRE).contains(&id));
            assert_eq!(visible("Use custom style"), id >= BSP);
            assert_eq!(visible("Dashed"), !matches!(id, WAYPOINT | ORIGIN));
            assert_eq!(visible("Show name"), id < BSP || id == ORIGIN);
            assert_eq!(serde_json::to_value(&styles).unwrap(), serde_json::to_value(&before).unwrap(), "{}", NAMES[id]);
        }
    }
}
