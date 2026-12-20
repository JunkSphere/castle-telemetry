//! Split limits are stored in bytes. Keep the editable decimal text separate
//! until the user confirms, so clearing or pasting cannot save a partial limit.
use super::*;

const MB: u64 = 1_000_000;
pub(super) const MAX_LIMIT: u64 = 10_000 * MB;

fn as_mb(bytes: u64) -> String {
    let text = format!("{}.{:06}", bytes / MB, bytes % MB);
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn parse_mb(text: &str) -> Result<u64, &'static str> {
    const FORMAT: &str = "Enter a size in MB, for example 25 or 19.5.";
    const RANGE: &str = "Enter a size from 0.000129 to 10000 MB.";
    let lower = text.trim().to_ascii_lowercase();
    let number = lower.strip_suffix("mb").unwrap_or(&lower).trim_end();
    let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
    if (whole.is_empty() && fraction.is_empty())
        || !whole.bytes().chain(fraction.bytes()).all(|b| b.is_ascii_digit())
    {
        return Err(FORMAT);
    }
    if fraction.len() > 6 {
        return Err("Use up to six decimal places.");
    }
    // Decimal fixed point keeps every previously saved byte limit exact.
    let whole = if whole.is_empty() {
        0
    } else {
        whole.parse::<u64>().map_err(|_| RANGE)?
    };
    let fractional_bytes = fraction.bytes().zip([100_000_u64, 10_000, 1_000, 100, 10, 1])
        .map(|(digit, place)| u64::from(digit - b'0') * place)
        .sum::<u64>();
    let limit = whole.checked_mul(MB)
        .and_then(|bytes| bytes.checked_add(fractional_bytes))
        .ok_or(RANGE)?;
    if (parts::MIN_LIMIT..=MAX_LIMIT).contains(&limit) {
        Ok(limit)
    } else {
        Err(RANGE)
    }
}

pub(super) struct Dialog {
    path: PathBuf,
    size: u64,
    text: String,
    focus: bool,
}

enum Action {
    Edit,
    Cancel,
    Choose(u64),
}

impl Dialog {
    fn show(&mut self, ctx: &egui::Context) -> Action {
        let mut action = Action::Edit;
        let modal = egui::Modal::new(egui::Id::unique("split_for_sharing")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 64.).clamp(270., 394.));
            ui.spacing_mut().item_spacing.y = 7.;
            ui.heading(crate::gui::i18n::tr("Split for sharing"));
            let file = self.path.file_name().unwrap_or_default().to_string_lossy();
            ui.add(egui::Label::new(file.as_ref()).truncate())
                .on_hover_text(self.path.display().to_string());
            let edit = ui.horizontal_wrapped(|ui| {
                ui.label(crate::gui::i18n::tr("Maximum per part"));
                let mut edit = egui::TextEdit::singleline(&mut self.text)
                    .desired_width(112.)
                    .hint_text("19")
                    .show(ui);
                if std::mem::take(&mut self.focus) {
                    // Type a new value immediately without first clearing the old one.
                    use egui::text::{CCursor, CCursorRange};
                    edit.response.request_focus();
                    edit.state.cursor.set_char_range(Some(CCursorRange::two(
                        CCursor::new(0), CCursor::new(self.text.chars().count()),
                    )));
                    edit.state.store(ctx, edit.response.id);
                }
                ui.label("MB");
                if defaults::button(ui, self.text != as_mb(parts::DEFAULT_LIMIT), crate::gui::i18n::tr("Restore 20 MB per part")) {
                    self.text = as_mb(parts::DEFAULT_LIMIT);
                    self.focus = true;
                    ctx.request_repaint();
                }
                edit.response
            }).inner;
            let submit = edit.lost_focus() && !egui::Popup::is_any_open(ui.ctx())
                && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let preview = parse_mb(&self.text).and_then(|limit| {
                parts::part_count(self.size, limit)
                    .map(|count| (limit, count))
                    .map_err(|_| "Too many parts. Increase the size per part.")
            });
            match preview {
                Ok((_, count)) => {
                    let unit = if count == 1 { "part" } else { "parts" };
                    ui.strong(format!("{} MB in {count} {unit}", as_mb(self.size)));
                }
                Err(message) => {
                    // Single-line edits release focus on Enter. Keep typing in
                    // the same field when the input still needs correcting.
                    if submit {
                        edit.request_focus();
                    }
                    ui.colored_label(ui.visuals().warn_fg_color, message);
                }
            }
            ui.weak(crate::gui::i18n::tr("The limit includes each file header. Keep all parts together and open any one to load the recording."));
            ui.horizontal(|ui| {
                let choose = ui.add_enabled(preview.is_ok(), egui::Button::new(crate::gui::i18n::tr("Choose folder…")));
                if (choose.clicked() || submit) && let Ok((limit, _)) = preview {
                    action = Action::Choose(limit);
                }
                if ui.button(crate::gui::i18n::tr("Cancel")).clicked() {
                    action = Action::Cancel;
                }
            });
        });
        if modal.should_close() { Action::Cancel } else { action }
    }
}

impl App {
    pub(super) fn start_split(&mut self, path: PathBuf) {
        let size = container::require_cct(&path)
            .and_then(|_| Ok(path.metadata()?.len()));
        let size = match size {
            Ok(size) => size,
            Err(error) => {
                self.error = true;
                self.status = format!("Cannot split this recording. {error:#}");
                return;
            }
        };
        self.playing = false;
        self.held = None;
        self.split = Some(Dialog {
            path,
            size,
            text: as_mb(self.settings.limit),
            focus: true,
        });
    }

    pub(super) fn split_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.split.take() else { return };
        match dialog.show(ctx) {
            Action::Cancel => return,
            Action::Edit => {}
            Action::Choose(limit) => {
                if let Some(parent) = crate::gui::dialogs::Operation::Split.dialog(None)
                    .set_title(crate::gui::i18n::tr("Choose a destination for the new folder of parts"))
                    .pick_folder()
                {
                    let id = SystemTime::now().duration_since(UNIX_EPOCH)
                        .unwrap_or_default().as_millis();
                    if self.settings.limit != limit {
                        self.settings.limit = limit;
                        self.settings.save();
                    }
                    self.work(Work::Split(
                        dialog.path,
                        parent.join(format!("telemetry-parts-{id}")),
                        limit,
                    ));
                    return;
                }
                dialog.focus = true;
            }
        }
        self.split = Some(dialog);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_megabytes_keep_existing_byte_limits_exact() {
        assert_eq!(as_mb(parts::DEFAULT_LIMIT), "20");
        assert_eq!(Settings::default().limit, 20_000_000);
        for limit in [19_000_000, 19_900_000, 25_500_000] {
            let mut saved: Settings = serde_json::from_value(serde_json::json!({"limit": limit})).unwrap();
            saved.sanitize().unwrap();
            assert_eq!(saved.limit, limit);
        }
        assert_eq!(parse_mb(" 19.5 MB "), Ok(19_500_000));
        assert_eq!(parse_mb(".25"), Ok(250_000));
        assert_eq!(parse_mb("430"), Ok(430_000_000));
        for limit in [129, 999_999, 19_000_001, 423_753_009, MAX_LIMIT] {
            assert_eq!(parse_mb(&as_mb(limit)), Ok(limit));
        }
        for bad in ["", ".", "0", "0.000128", "1.2.3", "1e6", "1.0000009", "-1",
            "10000.000001", "18446744073709551615", "18446744073709551616"] {
            assert!(parse_mb(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn preview_accounts_for_a_header_in_each_part() {
        let limit = parts::DEFAULT_LIMIT;
        assert_eq!(parts::part_count(19_999_872, limit).unwrap(), 1);
        assert_eq!(parts::part_count(19_999_873, limit).unwrap(), 2);
        let two = (limit - 128) * 2;
        assert_eq!(parts::part_count(two, limit).unwrap(), 2);
        assert_eq!(parts::part_count(two + 1, limit).unwrap(), 3);
        assert!(parts::part_count(two, 128).is_err());
        assert!(parts::part_count(u64::MAX, 129).is_err());
    }

    #[test]
    fn editable_limit_accepts_typing_clear_and_paste_without_committing() {
        use egui::{Event, Key, Modifiers};
        let ctx = egui::Context::default();
        let mut dialog = Dialog {
            path: "recording.cctlog".into(),
            size: 75 * MB,
            text: as_mb(parts::DEFAULT_LIMIT),
            focus: true,
        };
        let pass = |dialog: &mut Dialog, events: Vec<Event>| {
            let mut action = Action::Edit;
            let mut output = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                action = dialog.show(ui.ctx());
            });
            output.textures_delta.clear();
            action
        };
        let key = |key| Event::Key {
            key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE,
        };
        pass(&mut dialog, vec![]);
        pass(&mut dialog, vec![]);
        assert!(ctx.text_edit_focused());
        pass(&mut dialog, vec![Event::Text("4".into())]);
        assert_eq!(dialog.text, "4");
        pass(&mut dialog, vec![key(Key::Backspace)]);
        assert_eq!(dialog.text, "");
        assert!(matches!(pass(&mut dialog, vec![key(Key::Enter)]), Action::Edit));
        pass(&mut dialog, vec![Event::Paste("25.5".into())]);
        assert_eq!(dialog.text, "25.5");
        assert!(matches!(pass(&mut dialog, vec![key(Key::Enter)]), Action::Choose(25_500_000)));
    }
}
