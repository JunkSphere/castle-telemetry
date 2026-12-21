//! Split limits are stored in bytes. Keep the editable decimal text separate
//! until the user confirms, so clearing or pasting cannot save a partial limit.
use super::*;

const MIB: u64 = 1024 * 1024;
const SCALE: u64 = 10_000_000;
pub(super) const MAX_LIMIT: u64 = 10_000 * MIB;

fn as_mib(bytes: u64) -> String {
    // Round up on display so rounding down on input recovers the exact byte count.
    let fraction = ((bytes % MIB) * SCALE).div_ceil(MIB);
    let text = format!("{}.{fraction:07}", bytes / MIB);
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn parse_mib(text: &str) -> Result<u64, &'static str> {
    const FORMAT: &str = "Enter a size in MiB, for example 25 or 19.5.";
    const RANGE: &str = "Enter a size from 0.0001231 to 10000 MiB.";
    let lower = text.trim().to_ascii_lowercase();
    let number = lower.strip_suffix("mib").unwrap_or(&lower).trim_end();
    let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
    if (whole.is_empty() && fraction.is_empty())
        || !whole.bytes().chain(fraction.bytes()).all(|b| b.is_ascii_digit())
    {
        return Err(FORMAT);
    }
    if fraction.len() > 7 {
        return Err("Use up to seven decimal places.");
    }
    // Decimal fixed point keeps every previously saved byte limit exact.
    let whole = if whole.is_empty() {
        0
    } else {
        whole.parse::<u64>().map_err(|_| RANGE)?
    };
    let digits = fraction.bytes().zip([1_000_000_u64, 100_000, 10_000, 1_000, 100, 10, 1])
        .map(|(digit, place)| u64::from(digit - b'0') * place)
        .sum::<u64>();
    if whole == 10_000 && digits != 0 {
        return Err(RANGE);
    }
    let fractional_bytes = digits * MIB / SCALE;
    let limit = whole.checked_mul(MIB)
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
                ui.label("MiB");
                if defaults::button(ui, self.text != as_mib(parts::DEFAULT_LIMIT), crate::gui::i18n::tr("Restore 20 MiB per part")) {
                    self.text = as_mib(parts::DEFAULT_LIMIT);
                    self.focus = true;
                    ctx.request_repaint();
                }
                edit.response
            }).inner;
            let submit = edit.lost_focus() && !egui::Popup::is_any_open(ui.ctx())
                && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let preview = parse_mib(&self.text).and_then(|limit| {
                parts::part_count(self.size, limit)
                    .map(|count| (limit, count))
                    .map_err(|_| "Too many parts. Increase the size per part.")
            });
            match preview {
                Ok((_, count)) => {
                    let unit = if count == 1 { "part" } else { "parts" };
                    ui.strong(format!("{} MiB in {count} {unit}", as_mib(self.size)));
                }
                Err(message) => {
                    // Single-line edits release focus on Enter. Keep typing in
                    // the same field when the input still needs correcting.
                    if submit {
                        edit.request_focus();
                    }
                    ui.colored_label(ui.visuals().warn_fg_color, crate::gui::i18n::tr(message));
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
            text: as_mib(self.settings.limit),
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
    fn mebibytes_keep_existing_byte_limits_exact() {
        assert_eq!(as_mib(parts::DEFAULT_LIMIT), "20");
        assert_eq!(Settings::default().limit, 20_971_520);
        for limit in [19_000_000, 19_900_000, 20_000_000, 25_500_000] {
            let mut saved: Settings = serde_json::from_value(serde_json::json!({"limit": limit})).unwrap();
            saved.sanitize().unwrap();
            assert_eq!(saved.limit, limit);
        }
        assert_eq!(parse_mib(" 19.5 MiB "), Ok(19 * MIB + MIB / 2));
        assert_eq!(parse_mib(".25"), Ok(MIB / 4));
        assert_eq!(parse_mib("430"), Ok(430 * MIB));
        assert_eq!(parse_mib("0.0001231"), Ok(129));
        assert_eq!(parse_mib("1.0000009"), Ok(MIB));
        for limit in [129, 999_999, 19_000_001, 423_753_009, MAX_LIMIT] {
            assert_eq!(parse_mib(&as_mib(limit)), Ok(limit));
        }
        for bad in ["", ".", "0", "0.0001230", "20 MB", "1.2.3", "1e6", "1.00000009", "-1",
            "10000.0000001", "18446744073709551615", "18446744073709551616"] {
            assert!(parse_mib(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn preview_accounts_for_a_header_in_each_part() {
        let limit = parts::DEFAULT_LIMIT;
        assert_eq!(parts::part_count(20_971_392, limit).unwrap(), 1);
        assert_eq!(parts::part_count(20_971_393, limit).unwrap(), 2);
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
            size: 75 * MIB,
            text: as_mib(parts::DEFAULT_LIMIT),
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
        assert!(matches!(pass(&mut dialog, vec![key(Key::Enter)]), Action::Choose(26_738_688)));
    }
}
