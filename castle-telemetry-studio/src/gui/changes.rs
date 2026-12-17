//! The tag inspector reads the selected tick only. Keep global write order
//! when filtering to a single actor or property. No adjacent-frame diffing.
use super::*;

#[derive(Default)]
pub(super) struct Panel {
    pub open: bool,
    all: bool,
    search: String,
    anchor: Option<Rect>,
}
#[derive(Debug)]
struct Row<'a> {
    order: u64,
    stamp: u64,
    uid: u64,
    name: &'a str,
    before: &'a Value,
    after: &'a Value,
}
impl<'a> Row<'a> {
    fn parse(value: &'a Value) -> Option<Self> {
        let r = value.as_array()?;
        if r.len() != 6 {
            return None;
        }
        let uid = r[2].as_u64()?;
        if uid == 0 {
            return None;
        }
        Some(Self {
            order: r[0].as_u64()?,
            stamp: r[1].as_u64()?,
            uid,
            name: r[3].as_str()?,
            before: &r[4],
            after: &r[5],
        })
    }
}
#[derive(Default)]
struct Log<'a> {
    rows: Vec<Row<'a>>,
    expected: Option<u64>,
    start: Option<u64>,
    partial: bool,
}
impl<'a> Log<'a> {
    fn read(detail: &'a Detail) -> Self {
        let mut result = Self::default();
        for record in &detail.records {
            match record["event"].as_str() {
                Some("attribute_writes") => {
                    result.partial |= record["flags"].as_u64().unwrap_or_default() != 0;
                    let Some(changes) = record["changes"].as_array() else {
                        result.partial = true;
                        continue;
                    };
                    for v in changes {
                        if let Some(r) = Row::parse(v) {
                            result.partial |= r.order != result.rows.len() as u64 + 1;
                            result.rows.push(r);
                        } else {
                            result.partial = true;
                        }
                    }
                }
                Some("tick_end") => {
                    result.expected = record["writes"].as_u64();
                    result.start = record["begin_qpc"].as_u64();
                    result.partial |= record["write_flags"].as_u64().unwrap_or(0) != 0;
                }
                _ => (),
            }
        }
        result.partial |= result
            .expected
            .map_or(!result.rows.is_empty(), |n| n != result.rows.len() as u64);
        result
    }
}
fn cell(v: &Value) -> String {
    if v.is_null() {
        return "absent".into();
    }
    let Some(a) = v.as_array() else {
        return "?".into();
    };
    let (Some(kind), Some(bits)) = (
        a.first().and_then(Value::as_u64),
        a.get(1)
            .and_then(Value::as_u64)
            .and_then(|b| u32::try_from(b).ok()),
    ) else {
        return "?".into();
    };
    match kind {
        0x80000000 => "undefined".into(),
        2 => (bits & 255 != 0).to_string(),
        4 => (bits as i32).to_string(),
        16 => f32::from_bits(bits).to_string(),
        8 if v[3] == 1 => format!("{:?}", v[2].as_str().unwrap_or("")),
        8 => format!("string #{bits}"),
        _ if a.len() >= 4 => format!("0x{:08x} / {}", v[2].as_u64().unwrap_or(0), v[3]),
        _ => format!("type {kind} · 0x{bits:08x}"),
    }
}
fn legacy(ui: &mut egui::Ui, a: Actor<'_>) {
    if a.record["wander_cleared"] == true {
        ui.label(crate::gui::i18n::tr("wander was observed false during movement."));
        if let Some(v) = a.record["properties"]["wander"]["value"].as_bool() {
            ui.monospace(format!("wander at tick end   {v}"));
        }
    }
    ui.weak(crate::gui::i18n::tr("This tick has no ordered property trace. A new recording with intra_tick enabled is needed for write order."));
}

impl Panel {
    pub(super) fn click(&mut self, card: Option<Rect>) {
        self.open = card.is_some();
        self.anchor = card;
        self.search.clear();
        self.all = false;
    }

    pub(super) fn draw(
        &mut self,
        ctx: &egui::Context,
        detail: &Detail,
        selected: Option<Actor<'_>>,
        card: Option<Rect>,
        freq: u64,
        settings: &mut Settings,
    ) {
        if !self.open {
            return;
        }
        let Some(actor) = selected else {
            self.open = false;
            return;
        };
        let id = actor.id;
        if let Some(r) = card {
            self.anchor = Some(r)
        }
        let Some(at) = self.anchor else { return };
        let area = ctx.content_rect().shrink(5.);
        let preferred: f32 = if actor.world_object() { 270. } else { 400. };
        let width = preferred.min((area.width() - 25.).max(120.));
        let x = if at.right() + width + 26. <= area.right() {
            at.right() + 8.
        } else {
            (at.left() - width - 26.).max(area.left())
        };
        let height = if actor.world_object() { 90. } else { 255. };
        let y = at.top().min(area.bottom() - height).max(area.top());
        let mut open = true;
        egui::Window::new(format!("Tick {}   ·   {}", detail.tick, actor.name()))
            .id(egui::Id::unique("tag_write_order"))
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .fixed_pos(Pos2::new(x, y))
            .show(ctx, |ui| {
                ui.set_width(width);
                if settings.selected_label_option(ui, actor) {
                    settings.save();
                }
                if actor.world_object() {
                    return;
                }
                ui.separator();
                let log = Log::read(detail);
                if log.expected.is_none() && log.rows.is_empty() {
                    legacy(ui, actor);
                    return;
                }
                if log.partial {
                    ui.colored_label(
                        Color32::YELLOW,
                        crate::gui::i18n::tr("Incomplete write trace. Some changes may be missing."),
                    );
                }
                let Identity::Tracked { uid, .. } = id else {
                    ui.label(crate::gui::i18n::tr("This sample has no verified actor ID."));
                    return;
                };
                ui.horizontal(|ui| {
                    ui.strong(crate::gui::i18n::tr("Changes"));
                    ui.checkbox(&mut self.all, crate::gui::i18n::tr("All actors"));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search)
                            .desired_width(132.)
                            .hint_text(crate::gui::i18n::tr("Filter fields")),
                    );
                    if ui.small_button(crate::gui::i18n::tr("Clear")).clicked() {
                        self.search.clear()
                    }
                });
                let filtered: Vec<_> = log
                    .rows
                    .iter()
                    .filter(|r| {
                        (self.all || r.uid == uid)
                            && (self.search.trim().is_empty()
                                || attributes::matches_words(&self.search, r.name))
                    })
                    .collect();
                let summary = format!("{} visible   ·   # is the order across all actors", filtered.len());
                ui.add(egui::Label::new(egui::RichText::new(&summary).weak()).truncate())
                    .on_hover_text(summary);
                if filtered.is_empty() {
                    ui.label(crate::gui::i18n::tr("No matching changes recorded."));
                }
                let names: BTreeMap<_, _> = attributes::actors(detail)
                    .iter()
                    .filter_map(|a| match a.id {
                        Identity::Tracked { uid, .. } if !a.world_object() => Some((uid, a.name())),
                        _ => None,
                    })
                    .collect();
                let height = ui.text_style_height(&egui::TextStyle::Monospace) + 4.;
                egui::ScrollArea::both()
                    .id_salt(("writes", uid))
                    .max_height(285.)
                    .auto_shrink([false, true])
                    .show_rows(ui, height, filtered.len(), |ui, range| {
                        for i in range {
                            let r = filtered[i];
                            let label = if self.all {
                                format!(
                                    "{}  ",
                                    names
                                        .get(&r.uid)
                                        .cloned()
                                        .unwrap_or_else(|| format!("UID {}", r.uid))
                                )
                            } else {
                                String::new()
                            };
                            let line = format!(
                                "#{:03}  {label}{}   {} → {}",
                                r.order,
                                r.name,
                                cell(r.before),
                                cell(r.after)
                            );
                            let at = log
                                .start
                                .filter(|&start| start <= r.stamp && freq != 0)
                                .map(|start| {
                                    format!(
                                        "+{} ms   ·   ",
                                        (r.stamp - start) as f64 * 1000. / freq as f64
                                    )
                                })
                                .unwrap_or_default();
                            let mut text = egui::RichText::new(line).monospace();
                            if self.all && r.uid == uid {
                                text = text.color(ui.visuals().hyperlink_color)
                            }
                            ui.add(egui::Label::new(text).extend())
                                .on_hover_text(format!(
                                    "{at}QPC {}\nUID {}   ·   raw {} → {}",
                                    r.stamp, r.uid, r.before, r.after
                                ));
                        }
                    });
                ui.weak(crate::gui::i18n::tr("Direct script properties. Hover a change for timing and raw values."));
            });
        self.open = open;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn interleaved_pages_keep_reverted_values_and_order() {
        let mut d = Detail {
            tick: 42,
            context: 1,
            records: vec![
                json!({"event":"attribute_writes","changes":[[1,10,4,"mod_toggle",[2,0],[2,1]],[2,11,9,"health",[4,30],[4,8]]]}),
                json!({"event":"attribute_writes","changes":[[3,11,4,"mod_toggle",[2,1],[2,0]]]}),
                json!({"event":"tick_end","writes":3,"begin_qpc":1}),
            ],
            rng: vec![],
            state: None,
            state_phase: String::new(),
        };
        let l = Log::read(&d);
        let rows = l
            .rows
            .iter()
            .filter(|v| v.uid == 4)
            .map(|r| (r.order, cell(r.before), cell(r.after)))
            .collect::<Vec<_>>();
        assert_eq!(
            rows,
            vec![
                (1, "false".into(), "true".into()),
                (3, "true".into(), "false".into())
            ]
        );
        assert!(!l.partial);
        d.records.remove(0);
        assert!(Log::read(&d).partial);
        assert_eq!(cell(&json!([4, u32::MAX])), "-1");
        assert_eq!(cell(&json!([16, 0x40800000])), "4");
        assert_eq!(cell(&json!([8, 55, "test", 1])), r#""test""#);
        assert_eq!(cell(&json!(null)), "absent");
    }
}
