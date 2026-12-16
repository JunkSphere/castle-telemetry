//! Main menu, navigation between session views and the empty workspace.
use super::*;
use castle_telemetry_studio::vanilla::Edition;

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
    let Some(bounds) = menu else {
        reset();
        return;
    };
    let (pointer, held, now) = ctx.input(|i| (i.pointer.hover_pos(), i.pointer.any_down(), i.time));
    // Do not interrupt slider drags or travel from a menu to its child popup.
    if held || button.clicked() || pointer.is_some_and(|p| {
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
    fn menu_action(&self, ui: &mut egui::Ui, cmd: &str, label: &str, hint: &str) -> bool {
        let ok = !self.busy
            && match cmd {
                "open" | "recover" | "recorder" => true,
                "auto" => self
                    .info
                    .as_ref()
                    .is_some_and(|s| !s.ticks.is_empty() || s.incomplete_container),
                "compact" => self.info.as_ref().is_some_and(|s| {
                    s.closed && !s.metadata.iter().any(|v| v.get("compact_copy").is_some())
                }),
                _ => self.info.is_some(),
            };
        let mut button = egui::Button::new(label);
        if let Some(bind) = self.settings.ui.bindings.get(cmd) {
            button = button.shortcut_text(bind)
        }
        if ui.add_enabled(ok, button).on_hover_text(hint).clicked() {
            ui.close();
            true
        } else {
            false
        }
    }
    pub(super) fn open_recorder(&mut self) {
        self.playing = false;
        self.held = None;
        self.recorder.launch(self.updates.game_plugins());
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
            "recover" => self.start_recovery(),
            "auto" => self.start_artwork(),
            "extract" if self.info.is_some() => {
                if let Some(dir) = rfd::FileDialog::new()
                    .set_title("Choose a destination for the original streams")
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
                    match cmd {
                        "split" => {
                            if let Some(parent) = rfd::FileDialog::new()
                                .set_title("Choose a destination for the new folder of parts")
                                .pick_folder()
                            {
                                self.work(Work::Split(
                                    path,
                                    parent.join(format!("telemetry-parts-{}", unique())),
                                    self.settings.limit,
                                ))
                            }
                        }
                        "compact"
                            if info.closed
                                && !info
                                    .metadata
                                    .iter()
                                    .any(|v| v.get("compact_copy").is_some()) =>
                        {
                            let name = format!(
                                "{}-compact.cctlog",
                                path.file_stem().unwrap_or_default().to_string_lossy()
                            );
                            if let Some(out) = rfd::FileDialog::new()
                                .set_title("Save a compact recording")
                                .set_file_name(name)
                                .add_filter("Telemetry", &["cctlog"])
                                .save_file()
                            {
                                self.work(Work::Compact(path, out))
                            }
                        }
                        "embed" => {
                            if let Some(manifest) = rfd::FileDialog::new()
                                .set_title("Choose artwork manifests")
                                .add_filter("Artwork manifest", &["json"])
                                .pick_files()
                                && let Some(out) = rfd::FileDialog::new()
                                    .set_title("Save recording with embedded artwork")
                                    .set_file_name("session-with-art.cctlog")
                                    .add_filter("Telemetry", &["cctlog"])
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
            egui::MenuBar::new().ui(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 3.;
                toolbar_menu(ui, "File", |ui| {
                    ui.set_min_width(218.);
                    for (key, name, why) in [
                        (
                            "open",
                            "Open recording…",
                            "Open a log or any one part of a complete set.",
                        ),
                        (
                            "recover",
                            "Recover log…",
                            "Recover an interrupted recording to a separate file.",
                        ),
                    ] {
                        if self.menu_action(ui, key, name, why) {
                            action = Some(key)
                        }
                    }
                    ui.separator();
                    if self.menu_action(ui,"recorder","Recording settings (INI)…","Create or edit the game plugin's INI and see all default rules.") {
                        action=Some("recorder");
                    }
                    ui.separator();
                    ui.strong("Recording artwork");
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
                        if self.menu_action(ui, key, name, why) {
                            action = Some(key)
                        }
                    }
                });
                self.config_menu(ui);
                toolbar_menu(ui, "Export", |ui| {
                    ui.set_min_width(246.);
                    self.selection_button(ui, true);
                    for (key, name, why) in [
                        (
                            "extract",
                            "Export original streams…",
                            "Write the original telemetry streams to a new folder.",
                        ),
                        (
                            "compact",
                            "Compact copy…",
                            "Reduce redundant timing records in auxiliary contexts.",
                        ),
                    ] {
                        if self.menu_action(ui, key, name, why) {
                            action = Some(key)
                        }
                    }
                    ui.separator();
                    ui.strong("Sharing");
                    if self.menu_action(
                        ui,
                        "split",
                        "Split for sharing…",
                        "Choose where to save the complete set of parts.",
                    ) {
                        action = Some("split")
                    }
                    ui.horizontal(|ui| {
                        ui.label("Bytes per part");
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.settings.limit)
                                    .range(129..=10_000_000_000u64)
                                    .speed(100_000),
                            )
                            .changed()
                        {
                            self.settings.save()
                        }
                        if defaults::button(ui, self.settings.limit != parts::DEFAULT_LIMIT, "Restore 19 MB per part") {
                            self.settings.limit = parts::DEFAULT_LIMIT;
                            self.settings.save()
                        }
                    });
                    ui.weak("Includes headers. All parts are needed to open the recording.");
                });
                self.resource_menu(ui);
                ui.separator();
                self.analysis_menu(ui);
                self.mod_menu(ui);
                overlays::menu(ui, &mut self.settings);
                if width >= 765. {
                    ui.separator();
                    if ui.button("Settings").clicked() {
                        self.prefs.open = true
                    }
                    if ui.button("Help").clicked() {
                        self.show_help ^= true
                    }
                } else {
                    toolbar_menu(ui, "More", |ui| {
                        if ui.button("Settings").clicked() {
                            self.prefs.open = true;
                            ui.close()
                        }
                        if ui.button("Help").clicked() {
                            self.show_help = true;
                            ui.close()
                        }
                        if ui.button("Check for updates").clicked() {
                            self.updates.check(ui.ctx(), true);
                            ui.close()
                        }
                    });
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if width >= 765.
                        && ui
                            .button("Check for updates")
                            .on_hover_text("Check GitHub releases and configure startup checks.")
                            .clicked()
                    {
                        self.updates.check(ui.ctx(), true)
                    }
                    if loaded && self.settings.ui.file_tools && ui.available_width() > 229. {
                        ui.separator();
                        self.selection_button(ui, false);
                        if ui
                            .add_enabled(!self.busy, egui::Button::new("Open recording…"))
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
        toolbar_menu(ui, "Resource packs", |ui| {
            ui.set_min_width(308.);
            ui.set_max_width(370.);
            let mut packs = castle_telemetry_studio::mod_pack::regular_packs();
            packs.sort_by_cached_key(|row| pack_menu_key(row.id, &row.label));
            let playback = castle_telemetry_studio::playback_pages::supplements();
            ui.strong("Installed packs");
            ui.add_space(3.);
            egui::ScrollArea::vertical()
                .id_salt("pack-list")
                .max_height(215.)
                .show(ui, |ui| {
                    egui::Grid::new("pack-status")
                        .num_columns(2)
                        .spacing([14., 6.])
                        .min_col_width(68.)
                        .show(ui, |ui| {
                            for row in packs.iter().chain(&playback) {
                                let hint = row.path.display().to_string();
                                ui.allocate_ui_with_layout(
                                    egui::vec2(199., 20.),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.add(egui::Label::new(&row.label).truncate())
                                            .on_hover_text(format!("{}\n{}", row.label, hint));
                                    },
                                );
                                let color = if row.present {
                                    if ui.visuals().dark_mode {
                                        Color32::from_rgb(127, 214, 169)
                                    } else {
                                        Color32::from_rgb(20, 109, 68)
                                    }
                                } else {
                                    ui.visuals().warn_fg_color
                                };
                                ui.colored_label(
                                    color,
                                    if row.present { "Found" } else { "Missing" },
                                )
                                .on_hover_text(hint);
                                ui.end_row();
                            }
                        });
                });
            ui.add_space(4.);
            ui.separator();
            ui.add(egui::Label::new("Hover over a pack to see its file path.").wrap());
            ui.weak("Keep the regular and playback packs together in resource_packs beside Studio.");
            ui.separator();
            if ui
                .add_enabled(
                    !self.busy,
                    egui::Button::new("Build resource pack from data folder…"),
                )
                .clicked()
            {
                ui.close();
                if let Some(folder) = rfd::FileDialog::new()
                    .set_title("Select the mod’s data folder")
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
            if ui.button("Check for updates").clicked() {
                self.updates.check(ui.ctx(), true);
                ui.close()
            }
            let Some(cat) = self.info.as_ref().and_then(|i| i.assets.as_ref()) else {
                return;
            };
            let linked = cat
                .sources
                .values()
                .filter(|(off, _)| *off == u64::MAX)
                .count();
            let current = !cat.linked.packs.is_empty();
            ui.separator();
            ui.strong("This recording");
            if current {
                let names = cat
                    .linked
                    .packs
                    .iter()
                    .map(|p| p.display_name())
                    .collect::<Vec<_>>()
                    .join(" + ");
                let details = if cat.linked.playback_inputs > 0 {
                    format!("Artwork rebuilt from {} pack resources", cat.linked.playback_inputs)
                } else {
                    format!("{linked} images and {} shapes linked", cat.linked.count)
                };
                ui.add(egui::Label::new(format!("Requires {names} · {details}")).wrap());
            } else {
                ui.weak("Self-contained artwork");
            }
            ui.add_enabled_ui(cat.linked.playback_inputs == 0, |ui| {
                ui.menu_button("Save smaller copy", |ui| {
                    let Some(base) = packs.iter().find(|r| r.id == Edition::Vanilla0614) else {
                        return;
                    };
                    for r in &packs {
                        let name = if r.id == base.id {
                            r.label.clone()
                        } else {
                            format!("{} + {}", base.label, r.label)
                        };
                        if ui
                            .add_enabled(
                                !self.busy && base.present && r.present,
                                egui::Button::new(format!("{name}…")),
                            )
                            .on_hover_text("Link only identical artwork. The original stays intact.")
                            .clicked()
                        {
                            ui.close();
                            self.vanilla_copy(Some(r.id))
                        }
                    }
                });
            });
            if ui
                .add_enabled(
                    !self.busy && current,
                    egui::Button::new("Save self-contained copy…"),
                )
                .clicked()
            {
                ui.close();
                self.vanilla_copy(None)
            }
        });
    }
    pub(super) fn pack_editor(&mut self, ctx: &egui::Context) {
        let Some((dir, label)) = &mut self.pack_form else {
            return;
        };
        let mut save = false;
        let mut cancel = false;
        let mut open = true;
        egui::Window::new("Build resource pack")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_width(385.);
                ui.label(dir.display().to_string());
                ui.separator();
                ui.label("Display name including version");
                ui.text_edit_singleline(label);
                ui.weak("For example, Troll Mod 5.1.2. Studio stores this name in the pack.");
                ui.horizontal(|ui| {
                    save = ui
                        .add_enabled(
                            !self.busy && !label.trim().is_empty() && label.len() <= 240,
                            egui::Button::new("Build pack"),
                        )
                        .clicked();
                    cancel = ui.button("Cancel").clicked();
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
        if self.busy && self.load.active() {
            let height = ui.available_height();
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.add_space((height * 0.5 - 120.).max(4.));
                ui.vertical_centered(|ui| {
                    if height >= 280. {
                        ui.image((self.home_icon.id(), Vec2::splat(56.)));
                        ui.add_space(8.);
                    }
                    ui.heading(if self.caching_art { "Preparing artwork" } else { "Opening recording" });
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
                ui.label(&self.status);
                return;
            }
            ui.label("Drop a recording here or open one from your computer.");
            ui.add_space(14.);
            if ui
                .add_sized(
                    [200., 34.],
                    egui::Button::new(egui::RichText::new("Open recording…").strong())
                        .selected(true),
                )
                .clicked()
            {
                self.file_action("open")
            }
            ui.add_space(5.);
            if ui.link("Recover an interrupted recording…").clicked() {
                self.start_recovery()
            }
            ui.add_space(11.);
            ui.weak("Supported files   .cctlog   ·   .cctpart   ·   .jsonl");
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
            ];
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
                        "More views"
                    },
                    |ui| {
                        for (i, s) in labels.into_iter().enumerate().skip(first) {
                            if ui.selectable_value(&mut self.tab, i, s).clicked() {
                                ui.close()
                            }
                        }
                    },
                );
            }
            if self.tab == 0 {
                ui.separator();
                let mut panels = |ui: &mut egui::Ui| {
                    ui.checkbox(&mut self.world.open, "Art library")
                        .on_hover_text("Preview sprites and sounds on the right.");
                    let mut live = self.live_visible();
                    if ui.checkbox(&mut live, "Live values").changed() {
                        self.live.mode = Some(live)
                    }
                    if ui
                        .checkbox(&mut self.targets.open, "Hitbox targets")
                        .on_hover_text("Check each candidate assuming contact.")
                        .changed()
                        && self.targets.open
                    {
                        self.settings.hitboxes = true;
                    }
                };
                if w >= 902. {
                    panels(ui)
                } else {
                    ui.menu_button("Panels", panels);
                }
            }
        });
        ui.separator();
    }
}
