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
    pub(super) fn origin_marker(&self, p: &egui::Painter, at: Pos2) {
        for axis in [Vec2::X, Vec2::Y] {
            self.segment(p, at - axis * 16., at + axis * 16.);
        }
        self.marker(p, at, 6.);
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
        }
    }
}
// Return true for manual edits only. Restoring one property must not also
// switch on "Use custom style" for a guide that currently has it disabled.
fn paint_controls(
    ui: &mut egui::Ui,
    name: &str,
    enabled: &mut bool,
    default_enabled: bool,
    rgba: &mut [u8; 4],
    default: [u8; 4],
) -> bool {
    let mut edited = false;
    ui.horizontal(|ui| {
        edited |= ui.checkbox(enabled, crate::gui::i18n::tr(name)).changed();
        if defaults::button(ui, *enabled != default_enabled, format!("Restore the {name} checkbox.")) {
            *enabled = default_enabled;
        }
        ui.separator();
        // Preserve the original bytes until edited. Premultiplying translucent
        // colours and converting back can otherwise round the RGB components.
        let mut value = *rgba;
        if ui.color_edit_button_srgba_unmultiplied(&mut value).changed() {
            *rgba = value;
            edited = true;
        }
        if defaults::button(
            ui,
            rgba[..3] != default[..3],
            format!("Restore the {name} colour and keep its opacity."),
        ) {
            rgba[..3].copy_from_slice(&default[..3]);
        }
    });
    ui.horizontal(|ui| {
        let mut pct = (f32::from(rgba[3]) * 100. / 255.).round();
        if ui.add(
            egui::Slider::new(&mut pct, 0.0..=100.)
                .fixed_decimals(0)
                .suffix("%")
                .text(format!("{name} opacity")),
        ).changed() {
            rgba[3] = (pct * 255. / 100.).round() as u8;
            edited = true;
        }
        if defaults::button(
            ui,
            rgba[3] != default[3],
            format!("Restore {name} opacity to {:.0}%.", f32::from(default[3]) * 100. / 255.),
        ) {
            rgba[3] = default[3];
        }
    });
    edited
}
fn line_slider(
    ui: &mut egui::Ui,
    enabled: bool,
    name: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    default: f32,
) -> bool {
    ui.horizontal(|ui| {
        let edited = ui.add_enabled(enabled, egui::Slider::new(value, range).text(crate::gui::i18n::tr(name))).changed();
        if defaults::button(ui, *value != default, format!("Restore {name} to {default}.")) {
            *value = default;
        }
        edited
    }).inner
}
impl Styles {
    pub(super) fn sanitize(&mut self) {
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
    // Browsing styles belongs to this popup, not to the settings or Undo.
    let selection = ui.make_persistent_id("overlay_editor_selection");
    let (button, popup) = egui::menu::MenuButton::new(crate::gui::i18n::tr("Overlays"))
        .config(menu)
        .ui(ui, |ui| {
            let old = s.styles.clone();
            ui.set_min_width(292.);
            let current = ui.ctx().data(|data| data.get_temp::<usize>(selection));
            let mut selected = current.unwrap_or(CAMERA);
            let mut scroll = egui::ScrollArea::vertical()
                .id_salt("overlay_editor")
                .max_height((ui.ctx().content_rect().height() - 100.).max(100.));
            if current.is_none() {
                scroll = scroll.vertical_scroll_offset(0.);
            }
            scroll.show(ui, |ui| editor(ui, &mut s.styles, &mut selected));
            ui.ctx().data_mut(|data| data.insert_temp(selection, selected));
            if s.styles != old {
                s.save();
            }
        });
    if popup.is_none() {
        ui.ctx().data_mut(|data| data.remove::<usize>(selection));
    }
    super::navigation::dismiss_on_leave(&button, popup.map(|inner| inner.response.rect));
}

fn editor(ui: &mut egui::Ui, style: &mut Styles, selected: &mut usize) {
    ui.set_min_width(280.);
    ui.spacing_mut().slider_width = 84.;
    let d = &defaults::settings().styles;
    ui.strong(crate::gui::i18n::tr("Choose a style"));
    // A nested ComboBox competes with the enclosing menu for popup focus.
    // Keep all choices directly in the menu so a selection leaves it open.
    let mut nav = dropdown::Cursor::controls(ui);
    egui::Grid::new("overlay_styles")
        .num_columns(2)
        .spacing([8., 2.])
        .show(ui, |ui| {
            for (id, name) in NAMES.into_iter().enumerate() {
                let (section, control) = match id {
                    MELEE..=FIRE => ("Guides", "Attack hitboxes"),
                    HEIGHT => ("Guides", "Height guides"),
                    ORIGIN => ("Guides", "World origin (0, 0)"),
                    _ => ("Guides", name),
                };
                let row = ui.selectable_value(selected, id, crate::gui::i18n::tr(name))
                    .on_hover_text(format!(
                        "Edit the {name} style. Change visibility in Display → {section} → {control}."
                    ));
                nav.activate(ui, &row, *selected == id);
                if id % 2 == 1 {
                    ui.end_row();
                }
            }
        });
    ui.small(crate::gui::i18n::tr("Show or hide overlays in Display."));
    ui.separator();
    let id = *selected;
    if (MELEE..=FIRE).contains(&id) {
        defaults::checkbox(
            ui,
            &mut style.enabled[id - MELEE],
            d.enabled[id - MELEE],
            crate::gui::i18n::tr("Include this attack type"),
        );
    } else if id >= BSP {
        defaults::checkbox(ui, &mut style.custom[id - BSP], d.custom[id - BSP], crate::gui::i18n::tr("Use custom style"));
    }
    let st = &mut style.items[id];
    let default = d.items[id];
    let mut edited = false;
    let point = matches!(id, WAYPOINT | ORIGIN);
    if id != BSP && id != HEIGHT {
        edited |= paint_controls(ui, "Fill", &mut st.fill, default.fill, &mut st.inside, default.inside);
    }
    edited |= paint_controls(ui, "Line", &mut st.line, default.line, &mut st.stroke, default.stroke);
    if !point {
        ui.horizontal(|ui| {
            ui.add_enabled_ui(st.line, |ui| {
                for (p, label) in [
                    (Pattern::Solid, "Solid"),
                    (Pattern::Dashed, "Dashed"),
                    (Pattern::Dotted, "Dotted"),
                ] {
                    edited |= ui.selectable_value(&mut st.pattern, p, crate::gui::i18n::tr(label)).changed();
                }
            });
            if defaults::button(ui, st.pattern != default.pattern, crate::gui::i18n::tr("Restore the line pattern.")) {
                st.pattern = default.pattern;
            }
        });
    }
    edited |= line_slider(ui, st.line, "Width", &mut st.weight, 0.5..=8., default.weight);
    if !point && st.pattern != Pattern::Solid {
        edited |= line_slider(ui, st.line, "Gap", &mut st.gap, 1.0..=32., default.gap);
        if st.pattern == Pattern::Dashed {
            edited |= line_slider(ui, st.line, "Dash", &mut st.dash, 1.0..=64., default.dash);
        }
    }
    if id < BSP || id == ORIGIN {
        edited |= defaults::checkbox(ui, &mut st.label, default.label, crate::gui::i18n::tr("Show name")).changed()
            && st.label != default.label;
    }
    let (rect, _) = ui.allocate_exact_size(Vec2::new(228., 52.), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 4., Color32::from_rgb(14, 25, 36));
    let r = rect.shrink(9.);
    if id == ORIGIN {
        st.origin_marker(p, r.center());
        if st.label {
            p.text(
                r.center() + Vec2::new(50., 0.),
                egui::Align2::CENTER_CENTER,
                "(0, 0)",
                FontId::monospace(12.),
                st.ink(),
            );
        }
    } else if id == WAYPOINT {
        st.marker(p, r.center(), 10.);
    } else if id == HEIGHT {
        let ground = r.center_bottom() - Vec2::Y * 4.;
        st.segment(p, ground, r.center_top());
        st.marker(p, ground, 6.);
    } else if id == BSP {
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
    if edited && id >= BSP {
        style.custom[id - BSP] = true;
    }
    if ui.button(crate::gui::i18n::tr("Reset this style")).clicked() {
        style.items[id] = default;
        if id >= BSP {
            style.custom[id - BSP] = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_defaults_restore_colour_and_opacity_independently() {
        let ctx = egui::Context::default();
        let d = Styles::default().items[MELEE];
        let mut st = d;
        st.fill = false;
        st.inside = [1, 2, 3, 99];
        let frame = |st: &mut Style, events| {
            let mut out = ctx.run_ui(
                egui::RawInput { events, ..Default::default() },
                |ui| {
                    assert!(!paint_controls(ui, "Fill", &mut st.fill, d.fill, &mut st.inside, d.inside));
                },
            );
            out.textures_delta.clear();
            out
        };
        let output = frame(&mut st, vec![]);
        let buttons: Vec<_> = output.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().contains("Default") => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        }).collect();
        assert_eq!(buttons.len(), 3);
        let click = |st: &mut Style, pos| {
            for pressed in [true, false] {
                frame(st, vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
        };
        click(&mut st, buttons[1]);
        assert_eq!(st.inside[..3], d.inside[..3]);
        assert_eq!(st.inside[3], 99);
        click(&mut st, buttons[2]);
        assert_eq!(st.inside, d.inside);
        assert!(!st.fill);
        click(&mut st, buttons[0]);
        assert!(st == d);
    }

    #[test]
    fn inline_picker_keeps_style_controls_separate_from_display() {
        let ctx = egui::Context::default();
        let mut styles = Styles::default();
        for id in 0..NAMES.len() {
            let mut selected = id;
            let before = styles.clone();
            let mut output = egui::FullOutput::default();
            for _ in 0..2 {
                output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(600., 800.))),
                        ..Default::default()
                    },
                    |ui| editor(ui, &mut styles, &mut selected),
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
            assert_eq!(visible("(0, 0)"), id == ORIGIN);
            assert_eq!(serde_json::to_value(&styles).unwrap(), serde_json::to_value(&before).unwrap(), "{}", NAMES[id]);
        }
    }
}
