//! Main menu, navigation between session views and the empty workspace.
use super::*;
use castle_telemetry_studio::vanilla::Edition;
mod packs;

pub(super) const PLAYBACK_COPY: &str = "Extract for playback…";
pub(super) const PLAYBACK_HINT: &str = "Save a larger copy for faster playback and seeking. Keep all recorded data and leave the original unchanged.";

// Only track open toolbar menus. Colour previews, context menus and other
// popups elsewhere in the app retain their own dismissal rules.
pub(super) fn toolbar_menu(ui: &mut egui::Ui, title: &str, content: impl FnOnce(&mut egui::Ui)) -> egui::Response {
    let (button, menu) = egui::menu::MenuButton::new(title).ui(ui, content);
    dismiss_on_leave(&button, menu.map(|inner| inner.response.rect));
    button
}

pub(super) fn dismiss_on_leave(button: &egui::Response, menu: Option<Rect>) {
    let ctx = &button.ctx;
    let popup = egui::Popup::default_response_id(button);
    let timer = popup.with("pointer_left");
    let reset = || ctx.data_mut(|data| data.remove::<f64>(timer));
    let keyboard = popup.with("keyboard-navigation");
    let Some(bounds) = menu else {
        ctx.data_mut(|data| data.remove::<bool>(keyboard));
        reset();
        return;
    };
    let (pointer, held, now) = ctx.input(|i| (i.pointer.hover_pos(), i.pointer.any_down(), i.time));
    // A stationary pointer outside the menu should not dismiss a list
    // that is being browsed from the keyboard. Mouse movement takes over.
    let last_input = ctx.input(|input| input.raw.events.iter().rev().find_map(|e| match e {
        egui::Event::PointerMoved(_) | egui::Event::PointerButton { .. } => Some(false),
        egui::Event::Key {
            key: egui::Key::ArrowUp | egui::Key::ArrowDown | egui::Key::Enter, pressed: true, ..
        } => Some(true),
        _ => None,
    }));
    let browsing = ctx.data_mut(|data| {
        if let Some(value) = last_input { data.insert_temp(keyboard, value); }
        data.get_temp::<bool>(keyboard).unwrap_or(false)
    });
    // Do not interrupt slider drags or travel from a menu to its child popup.
    if browsing || held || button.clicked() || pointer.is_some_and(|p| {
        button.rect.expand(3.).contains(p) || bounds.expand(3.).contains(p)
            || ctx.layer_id_at(p).is_some_and(|layer| layer.order == egui::Order::Foreground)
    }) {
        reset();
        return;
    }
    let left = ctx.data_mut(|data| *data.get_temp_mut_or_insert_with(timer, || now));
    let remaining = 0.18 - (now - left);
    if remaining <= 0. {
        egui::Popup::close_id(ctx, popup);
        reset();
        ctx.request_repaint();
    } else {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining));
    }
}

// Pin the base pack by identity, even if it is missing or renamed.
// This key is only for display. Lookup and mod detection retain their own order.
pub(super) fn pack_menu_key(id: Edition, label: &str) -> (bool, String) {
    (id != Edition::Vanilla0614, label.to_lowercase())
}

impl App {
    fn menu_action(
        &self, ui: &mut egui::Ui, nav: &mut dropdown::Cursor,
        cmd: &str, label: &str, hint: &str,
    ) -> bool {
        let ok = !self.busy
            && match cmd {
                "open" | "recover" | "recorder" | "playback-file" => true,
                "auto" => self
                    .info
                    .as_ref()
                    .is_some_and(|s| !s.ticks.is_empty() || s.incomplete_container),
                "save-demo" => self.info.as_ref().is_some_and(|i| DemoExport::Standard.available(i)),
                "save-reduced-demo" => self.info.as_ref().is_some_and(|i| DemoExport::Reduced.available(i)),
                "compress" | "compress-max" | "playback-current" => self.info.as_ref().is_some_and(|s| s.closed && !s.incomplete_container),
                "compress-linked" => self.info.as_ref().is_some_and(|s| {
                    self.can_link_code() && s.closed && !s.incomplete_container && !s.demo() && !s.recorded_scripts.scripts.is_empty()
                }),
                "compact" => self.info.as_ref().is_some_and(|s| s.can_compact()),
                _ => self.info.is_some(),
            };
        let mut button = egui::Button::new(crate::gui::i18n::tr(label));
        if let Some(bind) = self.settings.ui.bindings.get(cmd) {
            button = button.shortcut_text(bind)
        }
        let full_demo = matches!(cmd, "save-demo" | "save-reduced-demo");
        let hint = if cmd == "compact" && let Some(info) = self.info.as_ref().filter(|i| i.demo()) {
            if info.artwork_bytes == 0 {
                "This Demo already uses resource packs for artwork."
            } else {
                "Replace embedded artwork with verified pack references in a new copy. Recipients need the same packs."
            }
        } else { hint };
        let hint = crate::gui::i18n::tr(hint);
        let hint = if cmd == "compress-linked" && let Some(info) = self.info.as_ref() {
            self.code_hint(info)
        } else if full_demo {
            format!("{hint}\n{}", crate::gui::i18n::tr("This Demo keeps the recorded range. Use Export selection first to trim it to fewer ticks."))
        } else { hint.to_owned() };
        let row = ui.add_enabled(ok, button)
            .on_hover_text(hint.as_str())
            .on_disabled_hover_text(hint.as_str());
        if nav.activate(ui, &row, false) {
            ui.close();
            true
        } else {
            false
        }
    }
    pub(super) fn open_recorder(&mut self) {
        if !self.windows_integration {
            return;
        }
        self.playing = false;
        self.held = None;
        self.recorder.launch(self.updates.game_plugins());
    }
    fn extract_for_playback(&mut self, current: bool) {
        use super::dialogs::Operation;
        let (input, ext) = if current {
            let Some(info) = self.info.as_ref().filter(|s| s.closed && !s.incomplete_container) else { return };
            (info.path.clone(), Some(info.recording_extension()))
        } else {
            let Some(path) = Operation::PlaybackInput.dialog(None)
                .set_title(i18n::tr(PLAYBACK_COPY))
                .add_filter(i18n::tr("Telemetry"), &["cctlog", "cctdemo", "cctpart"])
                .pick_file()
            else { return };
            (path, None)
        };
        self.save_for_playback(input, ext, true);
    }

    pub(super) fn save_for_playback(&mut self, input: PathBuf, ext: Option<&str>, open_after: bool) -> bool {
        // Split and renamed inputs get their real extension from the embedded header.
        let ext = ext.unwrap_or_else(|| {
            if input.extension().is_some_and(|e| e.eq_ignore_ascii_case("cctdemo")) { "cctdemo" } else { "cctlog" }
        });
        let stem = input.file_stem().unwrap_or_default().to_string_lossy();
        let Some(output) = dialogs::Operation::PlaybackOutput.dialog(input.parent())
            .set_title(i18n::tr(PLAYBACK_COPY))
            .set_file_name(format!("{stem}-playback.{ext}"))
            .add_filter(i18n::tr("Telemetry"), &[ext])
            .save_file()
        else { return false };
        self.playing = false;
        self.held = None;
        self.playback.pause();
        self.audio.stop();
        self.documents.loading = None;
        self.work(Work::PlaybackCopy { input, output, open_after, progress: i18n::tr("Extracting recording") });
        true
    }

    pub(super) fn playback_prompt(&mut self, ctx: &egui::Context) {
        use super::i18n::tr;
        let width = (ctx.content_rect().width() - 64.).clamp(160., 475.);
        if let Some((path, title)) = &self.file_progress {
            egui::Modal::new(egui::Id::unique("extracting_playback")).show(ctx, |ui| {
                ui.set_width(width);
                ui.heading(tr(title));
                ui.add(egui::Label::new(path.file_name().unwrap_or_default().to_string_lossy().into_owned()).truncate())
                    .on_hover_text(path.display().to_string());
                ui.horizontal_wrapped(|ui| {
                    ui.spinner();
                    if self.load.cancelled() {
                        ui.label(tr("Cancelling…"));
                    } else {
                        ui.label(&self.status);
                        if ui.add_enabled(self.load.active(), egui::Button::new(tr("Cancel"))).clicked() {
                            self.load.cancel();
                        }
                    }
                });
            });
            return;
        }
        let Some(request) = self.playback_offer.take() else { return };
        let mut hide = !self.settings.suggest_playback;
        let (mut extract, mut open, mut cancel) = (false, false, false);
        let modal = egui::Modal::new(egui::Id::unique("suggest_playback")).show(ctx, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 8.;
            ui.heading(tr("Faster playback"));
            ui.add(egui::Label::new(request.path.file_name().unwrap_or_default().to_string_lossy().into_owned()).truncate())
                .on_hover_text(request.path.display().to_string());
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 230.).max(76.)).show(ui, |ui| {
                ui.label(tr("This recording uses heavy compression. Opening it and jumping between ticks may be slow."));
                ui.label(tr("Extract a larger copy once for faster playback. All recorded data is preserved and the original stays unchanged."));
            });
            ui.separator();
            if ui.checkbox(&mut hide, tr("Do not ask again")).changed() {
                self.settings.suggest_playback = !hide;
                self.settings.save();
            }
            ui.horizontal_wrapped(|ui| {
                extract = ui.add(egui::Button::new(tr(PLAYBACK_COPY)).fill(ui.visuals().selection.bg_fill)).clicked();
                open = ui.button(tr("Open as is")).clicked();
                cancel = ui.button(tr("Cancel")).clicked();
            });
        });
        if open {
            self.work(Work::Open { request, suggest_playback: false });
        } else if cancel || modal.should_close() {
            self.finish_cancellation(ctx);
        } else if !extract || !self.save_for_playback(request.path.clone(), None, true) {
            // Cancelling the save dialog lets the user choose how to open the original.
            self.playback_offer = Some(request);
        }
    }

    fn file_action(&mut self, cmd: &str) {
        if self.busy {
            return;
        }
        let unique = || {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        };
        match cmd {
            "recorder" => self.open_recorder(),
            "open" => self.browse_recordings(),
            "playback-file" => self.extract_for_playback(false),
            "playback-current" => self.extract_for_playback(true),
            "recover" => self.start_recovery(),
            "auto" => self.start_artwork(),
            "extract" if self.info.is_some() => {
                if let Some(dir) = crate::gui::dialogs::Operation::Extract.dialog(None)
                    .set_title(crate::gui::i18n::tr("Choose a destination for the original streams"))
                    .pick_folder()
                {
                    self.work(Work::Extract(
                        dir.join(format!("telemetry-export-{}", unique())),
                    ))
                }
            }
            _ => {
                if let Some(info) = self.info.as_ref() {
                    let path = info.path.clone();
                    let ext = info.recording_extension();
                    match cmd {
                        "split" => self.start_split(path),
                        "save-demo" | "save-reduced-demo" => {
                            let mode = if cmd == "save-reduced-demo" { DemoExport::Reduced } else { DemoExport::Standard };
                            if !mode.available(info) { return; }
                            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
                            let suffix = if mode == DemoExport::Reduced { "-reduced" } else { "" };
                            let name = format!("{stem}{suffix}.cctdemo");
                            if let Some(mut out) = crate::gui::dialogs::Operation::Demo.dialog(None)
                                .set_title(i18n::tr(mode.title()))
                                .set_file_name(name)
                                .add_filter(crate::gui::i18n::tr("Demo"), &[castle_telemetry_studio::demo::EXTENSION])
                                .save_file()
                            {
                                if out.extension().is_none() { out.set_extension(castle_telemetry_studio::demo::EXTENSION); }
                                self.playing = false;
                                self.held = None;
                                self.work(Work::Demo { out, range: None, mode })
                            }
                        }
                        "compress" | "compress-max" | "compress-linked" if info.closed && !info.incomplete_container => {
                            let link_code = cmd == "compress-linked";
                            if link_code && (!self.can_link_code() || info.demo() || info.recorded_scripts.scripts.is_empty()) { return; }
                            let maximum = link_code || cmd == "compress-max";
                            let (label, suffix) = if link_code {
                                ("Save with linked code…", "linked")
                            } else if maximum {
                                ("Save with maximum compression…", "max")
                            } else {
                                ("Save compressed copy…", "compressed")
                            };
                            // A part filename cannot tell us whether this is a Demo.
                            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
                            if let Some(mut output) = crate::gui::dialogs::Operation::Compress.dialog(None)
                                .set_title(i18n::tr(label))
                                .set_file_name(format!("{stem}-{suffix}.{ext}"))
                                .add_filter(i18n::tr("Telemetry"), &[ext])
                                .save_file()
                            {
                                if output.extension().is_none() { output.set_extension(ext); }
                                self.playing = false;
                                self.held = None;
                                self.work(Work::Compress {
                                    maximum,
                                    link_code: link_code.then_some(self.mod_choice),
                                    input: path,
                                    output,
                                    progress: i18n::tr("Compressing recording"),
                                    saved: i18n::tr("Compressed copy saved"),
                                });
                            }
                        }
                        "compact" if info.can_compact() =>
                        {
                            let name = format!(
                                "{}-compact.{ext}",
                                path.file_stem().unwrap_or_default().to_string_lossy()
                            );
                            if let Some(out) = crate::gui::dialogs::Operation::Compact.dialog(None)
                                .set_title(crate::gui::i18n::tr("Save a compact recording"))
                                .set_file_name(name)
                                .add_filter(crate::gui::i18n::tr("Telemetry"), &[ext])
                                .save_file()
                            {
                                self.work(Work::Compact(path, out))
                            }
                        }
                        "embed" => {
                            if let Some(manifest) = crate::gui::dialogs::Operation::Manifest.dialog(None)
                                .set_title(crate::gui::i18n::tr("Choose artwork manifests"))
                                .add_filter(crate::gui::i18n::tr("Artwork manifest"), &["json"])
                                .pick_files()
                                && let Some(out) = crate::gui::dialogs::Operation::Bundle.dialog(None)
                                    .set_title(crate::gui::i18n::tr("Save recording with embedded artwork"))
                                    .set_file_name(format!("session-with-art.{ext}"))
                                    .add_filter(crate::gui::i18n::tr("Telemetry"), &[ext])
                                    .save_file()
                            {
                                self.work(Work::Bundle(path, manifest, out))
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui) {
        let loaded = self.info.is_some();
        let width = ui.available_width();
        let mut action = None;
        ui.scope(|ui| {
            ui.spacing_mut().interact_size.y = if self.settings.ui.compact { 21. } else { 26. };
            // Leave room for longer translated top-level captions.
            let (toolbar_min, actions_min) = if super::i18n::english() {
                (765., 265.)
            } else {
                (1000., 415.)
            };
            let compact_menu = width < toolbar_min;
            egui::MenuBar::new().ui(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 3.;
                toolbar_menu(ui, crate::gui::i18n::tr("File"), |ui| {
                    let mut nav = dropdown::Cursor::new(ui);
                    ui.set_min_width(218.);
                    for (key, name, why) in [
                        (
                            "open",
                            "Manage recordings…",
                            "Open, rename, extract or split a recording.",
                        ),
                        ("playback-file", PLAYBACK_COPY, PLAYBACK_HINT),
                        (
                            "recover",
                            "Recover log…",
                            "Recover an interrupted recording to a separate file.",
                        ),
                    ] {
                        if self.menu_action(ui, &mut nav, key, name, why) {
                            action = Some(key)
                        }
                    }
                    if self.windows_integration {
                        ui.separator();
                        if self.menu_action(
                            ui,
                            &mut nav,
                            "recorder",
                            "Recording settings (INI)…",
                            "Create or edit the game plugin's INI and see all default rules.",
                        ) {
                            action = Some("recorder");
                        }
                    }
                    ui.separator();
                    ui.strong(crate::gui::i18n::tr("Recording artwork"));
                    for (key, name, why) in [
                        (
                            "auto",
                            "Auto artwork…",
                            "Find artwork in the matching game data folder.",
                        ),
                        (
                            "embed",
                            "Embed artwork…",
                            "Use one or more existing JSON manifests.",
                        ),
                    ] {
                        if self.menu_action(ui, &mut nav, key, name, why) {
                            action = Some(key)
                        }
                    }
                });
                self.config_menu(ui);
                toolbar_menu(ui, crate::gui::i18n::tr("Export"), |ui| {
                    let mut nav = dropdown::Cursor::new(ui);
                    ui.set_min_width(246.);
                    self.selection_button(ui, Some(&mut nav));
                    for (key, name, why) in [
                        ("playback-current", PLAYBACK_COPY, PLAYBACK_HINT),
                        (
                            "extract",
                            "Export original streams…",
                            "Write the original telemetry streams to a new folder.",
                        ),
                        ("save-demo", DemoExport::Standard.title(), DemoExport::Standard.hint()),
                        ("save-reduced-demo", DemoExport::Reduced.title(), DemoExport::Reduced.hint()),
                        (
                            "compress",
                            "Save compressed copy…",
                            "Keep all recorded data, including RNG data and embedded artwork. New compressed copies of Logs and Demos require Studio 0.9.2 or newer.",
                        ),
                        (
                            "compress-max",
                            "Save with maximum compression…",
                            "Try slower lossless compression. Keep all gameplay, RNG and embedded artwork. Opening a maximum-compression Log may require Studio 0.9.9 or newer.",
                        ),
                        (
                            "compress-linked",
                            "Save with linked code…",
                            "Store only verified script differences when smaller. Reading linked code requires the matching mod or Vanilla playback packs.",
                        ),
                        (
                            "compact",
                            "Compact copy…",
                            "Reduce redundant timing records in auxiliary contexts.",
                        ),
                    ] {
                        if self.menu_action(ui, &mut nav, key, name, why) {
                            action = Some(key)
                        }
                    }
                    ui.separator();
                    ui.strong(crate::gui::i18n::tr("Sharing"));
                    if self.menu_action(
                        ui, &mut nav,
                        "split",
                        "Split for sharing…",
                        "Set the maximum size in MiB and choose where to save the parts.",
                    ) {
                        action = Some("split")
                    }
                });
                self.resource_menu(ui);
                ui.separator();
                self.analysis_menu(ui);
                self.mod_menu(ui);
                overlays::menu(ui, &mut self.settings, self.info.as_deref());
                if !compact_menu {
                    ui.separator();
                    if ui.button(crate::gui::i18n::tr("Settings")).clicked() {
                        self.prefs.open = true
                    }
                    if ui.button(crate::gui::i18n::tr("Help")).clicked() {
                        self.show_help ^= true
                    }
                } else {
                    toolbar_menu(ui, crate::gui::i18n::tr("More"), |ui| {
                        let mut nav = dropdown::Cursor::new(ui);
                        let row = ui.button(crate::gui::i18n::tr("Settings"));
                        if nav.activate(ui, &row, false) {
                            self.prefs.open = true;
                            ui.close()
                        }
                        let row = ui.button(crate::gui::i18n::tr("Help"));
                        if nav.activate(ui, &row, false) {
                            self.show_help = true;
                            ui.close()
                        }
                        if self.windows_integration {
                            let row = ui.button(crate::gui::i18n::tr("Check for updates"));
                            if nav.activate(ui, &row, false) {
                                self.updates.check(ui.ctx(), true);
                                ui.close()
                            }
                        }
                    });
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.windows_integration && self.updates.toolbar_button(ui, compact_menu) {
                        self.updates.check(ui.ctx(), true)
                    }
                    if loaded && self.settings.ui.file_tools && ui.available_width() > actions_min {
                        ui.separator();
                        self.selection_button(ui, None);
                        if ui
                            .add_enabled(!self.busy, egui::Button::new(crate::gui::i18n::tr("Manage recordings…")))
                            .clicked()
                        {
                            action = Some("open")
                        }
                    }
                });
            });
        });
        if let Some(cmd) = action {
            self.file_action(cmd)
        } else if !self.prefs.call.is_empty() {
            let cmd = std::mem::take(&mut self.prefs.call);
            self.file_action(&cmd)
        }
    }
    fn resource_menu(&mut self, ui: &mut egui::Ui) {
        let cache = ui.scope_id().with("resource-pack-inventory");
        let mut open = false;
        toolbar_menu(ui, crate::gui::i18n::tr("Resource packs"), |ui| {
            open = true;
            ui.set_width((ui.ctx().content_rect().width() - 36.).clamp(260., 394.));
            let inventory = packs::inventory(ui, cache);
            packs::show(ui, &inventory);
            ui.separator();
            let mut nav = dropdown::Cursor::controls(ui);
            let build = ui.add_enabled(!self.busy, egui::Button::new(crate::gui::i18n::tr("Build resource pack from data folder…")));
            if nav.activate(ui, &build, false) {
                ui.close();
                if let Some(folder) = crate::gui::dialogs::Operation::PackData.dialog(None)
                    .set_title(crate::gui::i18n::tr("Select the mod’s data folder"))
                    .pick_folder()
                {
                    let dir = if folder
                        .file_name()
                        .is_some_and(|s| s.eq_ignore_ascii_case("data"))
                    {
                        folder.parent().unwrap_or(&folder)
                    } else {
                        &folder
                    };
                    let label = dir
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string();
                    self.pack_form = Some((folder, label));
                }
            }
            if self.windows_integration {
                let updates = ui.button(crate::gui::i18n::tr("Check for updates"));
                if nav.activate(ui, &updates, false) {
                    self.updates.check(ui.ctx(), true);
                    ui.close()
                }
            }
            let Some(cat) = self.info.as_ref().and_then(|i| i.assets.as_ref()) else {
                return;
            };
            if let Some(label) = &cat.pack_preview {
                ui.separator();
                ui.strong(crate::gui::i18n::tr("Local artwork preview"));
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(label).wrap());
                    ui.add(egui::Label::new(crate::gui::i18n::tr("Share the original log, or choose File → Auto artwork to build a copy from matching game files.")).wrap());
                });
                return;
            }
            let linked = cat
                .sources
                .values()
                .filter(|(off, _)| *off == u64::MAX)
                .count();
            let current = !cat.linked.packs.is_empty();
            ui.separator();
            ui.strong(crate::gui::i18n::tr("This recording"));
            if current {
                let names = packs::requirements(&inventory, &cat.linked.packs);
                let details = if cat.linked.playback_inputs > 0 {
                    format!("Artwork rebuilt from {} pack resources", cat.linked.playback_inputs)
                } else {
                    format!("{linked} images and {} shapes linked", cat.linked.count)
                };
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(format!("Requires {names}")).wrap());
                    ui.add(egui::Label::new(details).wrap());
                });
            } else {
                ui.weak(crate::gui::i18n::tr("Self-contained artwork"));
            }
            ui.add_enabled_ui(cat.linked.playback_inputs == 0, |ui| {
                let submenu = ui.menu_button(crate::gui::i18n::tr("Save smaller copy"), |ui| {
                    let mut choices = dropdown::Cursor::new(ui);
                    let packs = inventory.iter().filter_map(|row| row.regular.as_ref());
                    let Some(base) = packs.clone().find(|r| r.id == Edition::Vanilla0614) else {
                        return;
                    };
                    for r in packs {
                        let name = if r.id == base.id {
                            r.label.clone()
                        } else {
                            format!("{} + {}", base.label, r.label)
                        };
                        let row = ui.add_enabled(
                            !self.busy && base.present && r.present,
                            egui::Button::new(format!("{name}…")),
                        ).on_hover_text(crate::gui::i18n::tr("Link only identical artwork. The original stays intact."));
                        if choices.activate(ui, &row, false) {
                            ui.close();
                            self.vanilla_copy(Some(r.id))
                        }
                    }
                });
                nav.control(ui, &submenu.response);
            });
            let standalone = ui.add_enabled(
                !self.busy && current, egui::Button::new(crate::gui::i18n::tr("Save self-contained copy…")),
            );
            if nav.activate(ui, &standalone, false) {
                ui.close();
                self.vanilla_copy(None)
            }
        });
        if !open {
            ui.ctx().data_mut(|d| d.remove::<packs::Inventory>(cache));
        }
    }
    pub(super) fn pack_editor(&mut self, ctx: &egui::Context) {
        let Some((dir, label)) = &mut self.pack_form else {
            return;
        };
        let mut save = false;
        let mut cancel = false;
        let mut open = true;
        egui::Window::new(crate::gui::i18n::tr("Build resource pack"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_width(385.);
                ui.label(dir.display().to_string());
                ui.separator();
                ui.label(crate::gui::i18n::tr("Display name including version"));
                ui.text_edit_singleline(label);
                ui.weak(crate::gui::i18n::tr("For example, Troll Mod 5.1.2. Studio stores this name in the pack."));
                ui.horizontal(|ui| {
                    save = ui
                        .add_enabled(
                            !self.busy && !label.trim().is_empty() && label.len() <= 240,
                            egui::Button::new(crate::gui::i18n::tr("Build pack")),
                        )
                        .clicked();
                    cancel = ui.button(crate::gui::i18n::tr("Cancel")).clicked();
                });
            });
        if save {
            let (dir, label) = self.pack_form.take().unwrap();
            self.work(Work::PackMod(dir, label))
        } else if !open || cancel {
            self.pack_form = None
        }
    }
    pub(super) fn home(&mut self, ui: &mut egui::Ui) {
        if self.busy && self.load.active() && self.file_progress.is_none() {
            let height = ui.available_height();
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.add_space((height * 0.5 - 120.).max(4.));
                ui.vertical_centered(|ui| {
                    if height >= 280. {
                        ui.image((self.home_icon.id(), Vec2::splat(56.)));
                        ui.add_space(8.);
                    }
                    ui.heading(crate::gui::i18n::tr(if self.caching_art { "Preparing artwork" } else { "Opening recording" }));
                    self.loading_progress(ui);
                });
            });
            return;
        }
        let top = (ui.available_height() * 0.5 - 121.).max(8.);
        ui.add_space(top);
        ui.vertical_centered(|ui| {
            ui.image((self.home_icon.id(), Vec2::splat(56.)));
            ui.add_space(10.);
            ui.heading(
                egui::RichText::new("Castle Telemetry Studio")
                    .size(24.)
                    .strong(),
            );
            ui.add_space(5.);
            if self.busy {
                ui.spinner();
                ui.label(crate::gui::i18n::tr(&self.status));
                return;
            }
            ui.label(crate::gui::i18n::tr("Drop a recording here or open one from your computer."));
            ui.add_space(14.);
            if ui
                .add_sized(
                    [200., 34.],
                    egui::Button::new(egui::RichText::new(crate::gui::i18n::tr("Manage recordings…")).strong())
                        .selected(true),
                )
                .clicked()
            {
                self.file_action("open")
            }
            ui.add_space(5.);
            if ui.link(crate::gui::i18n::tr("Recover an interrupted recording…")).clicked() {
                self.start_recovery()
            }
            ui.add_space(11.);
            ui.weak(crate::gui::i18n::tr("Supported files   .cctlog   ·   .cctdemo   ·   .cctpart   ·   .jsonl"));
        });
    }
    pub(super) fn session_tabs(&mut self, ui: &mut egui::Ui) {
        let w = ui.available_width();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            let labels = [
                "Positions",
                "Entities",
                "AS calls",
                "RNG",
                "Session",
                "Unscoped / stats",
                "Inputs",
                "Sounds",
            ].map(crate::gui::i18n::tr);
            for (i, s) in labels.into_iter().enumerate().take(if w < 675. {
                if w < 355. { 1 } else { 3 }
            } else {
                8
            }) {
                if ui.selectable_label(self.tab == i, s).clicked() {
                    self.tab = i
                }
            }
            if w < 675. {
                let first = if w < 355. { 1 } else { 3 };
                ui.menu_button(
                    if self.tab >= first {
                        labels[self.tab]
                    } else {
                        crate::gui::i18n::tr("More views")
                    },
                    |ui| {
                        let mut nav = dropdown::Cursor::new(ui);
                        for (i, s) in labels.into_iter().enumerate().skip(first) {
                            nav.select_value(ui, &mut self.tab, i, s);
                        }
                    },
                );
            }
            if let Some(info) = &self.info {
                ui.separator();
                if recorder::badge(ui, info) {
                    self.tab = 4;
                }
            }
            if self.tab == 0 {
                ui.separator();
                let mut panels = |ui: &mut egui::Ui| {
                    let mut nav = (w < 902.).then(|| dropdown::Cursor::new(ui));
                    let mut checkbox = |value: &mut bool, label: &str| {
                        if let Some(nav) = nav.as_mut() {
                            nav.checkbox(ui, value, label)
                        } else {
                            ui.checkbox(value, label)
                        }
                    };
                    checkbox(&mut self.world.open, crate::gui::i18n::tr("Art library"))
                        .on_hover_text(crate::gui::i18n::tr(if self.windows_integration {
                            "Preview sprites and sounds on the right."
                        } else {
                            "Show art and sound library"
                        }));
                    let mut live = self.live_visible();
                    if checkbox(&mut live, crate::gui::i18n::tr("Live values")).changed() {
                        self.live.mode = Some(live)
                    }
                    if checkbox(&mut self.targets.open, crate::gui::i18n::tr("Hitbox targets"))
                        .on_hover_text(crate::gui::i18n::tr("Check each candidate assuming contact."))
                        .changed() && self.targets.open
                    {
                        self.settings.hitboxes = true;
                    }
                };
                if w >= 902. {
                    panels(ui)
                } else {
                    ui.menu_button(crate::gui::i18n::tr("Panels"), panels);
                }
            }
        });
        ui.separator();
    }
}
