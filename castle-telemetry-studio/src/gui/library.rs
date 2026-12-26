//! Scene-local artwork controls. Only the two visibility sets cross into
//! playback. The preview owns its playhead and never seeks the session.
use super::*;

impl App {
    pub(in super::super) fn art_panel(&mut self, ui: &mut egui::Ui) -> Option<egui::Ui> {
        if self.tab != 0 || !self.world.open {
            self.world.active_library().command.clear();
            return None;
        }
        let max = (ui.available_width() - 270.).clamp(176., 760.);
        let panel = if self.settings.ui.swap {
            egui::Panel::left("scene-art-reverse")
        } else {
            egui::Panel::right("scene-art-library")
        };
        // egui retains a dragged width separately on each side. Apply an
        // explicit settings change once, then allow normal dragging again.
        let width = self.settings.ui.art_width.min(max);
        let id = ui.scope_id().with(("art-library-width", self.settings.ui.swap));
        let changed = ui.data_mut(|data| {
            if data.get_temp::<f32>(id) == Some(width) {
                return false;
            }
            data.insert_temp(id, width);
            true
        });
        let panel = if changed {
            panel.exact_size(width)
        } else {
            panel.default_size(width).size_range(176. ..=max)
        };
        let panel = panel
            .resizable(true)
            .show(ui, |parent| {
                // PanelState remembers the outer size after the drag ends.
                // Keep the natural width of playback controls and long titles
                // out of that measurement, even as the selection changes.
                let area = parent.available_rect_before_wrap();
                parent.expand_to_include_rect(area);
                let mut content = parent.new_child(egui::UiBuilder::new().max_rect(area));
                content.shrink_clip_rect(area);
                content
            });
        let response = panel.response;
        let edge = if self.settings.ui.swap { response.rect.right() } else { response.rect.left() };
        if !changed && ui.ctx().drag_stopped_id().is_some()
            && ui.input(|i| i.pointer.latest_pos().is_some_and(|p| (p.x - edge).abs() < 8.))
            && (self.settings.ui.art_width - response.rect.width()).abs() >= 0.5
        {
            self.settings.ui.art_width = response.rect.width().clamp(176., 760.);
            self.settings.save();
        }
        Some(panel.inner)
    }

    // 025: The viewport collects the current tick's item wheels and name
    // tags. Lay out the reserved panel after that collection, never using
    // the previous tick's values or dropping rows on every other repaint.
    pub(in super::super) fn art_contents(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.world.sound_tab,false,crate::gui::i18n::tr("Art"));
            ui.selectable_value(&mut self.world.sound_tab,true,crate::gui::i18n::tr("Sounds"));
        });
        if self.world.sound_tab {
            ui.spacing_mut().slider_width = (ui.available_width() - 110.).clamp(42., 100.);
            // Consume the same customisable shortcuts as the Art list.
            // Never carry a sound-list navigation event into Art.
            let command = std::mem::take(&mut self.world.library.command);
            self.sound_library(ui, &command);
            return;
        }
        let Some((info, d))=self.info.as_deref().zip(self.detail.as_ref()) else {
            ui.weak(crate::gui::i18n::tr("Open an artwork recording and select a tick."));
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.world.hud_tab, false, crate::gui::i18n::tr("Level"))
                .on_hover_text(crate::gui::i18n::tr("Select level artwork and sky. Double-click to pick the frontmost artwork in either tab."));
            ui.selectable_value(&mut self.world.hud_tab, true, "HUD")
                .on_hover_text(crate::gui::i18n::tr("Select the game HUD, screen filters, pointing hand and pause menu. Double-click to pick across tabs."));
        });
        if self.world.hud_tab {
            let Some(movies) = info.assets.as_deref().map(|b| &b.manifest.movies) else {
                ui.weak(crate::gui::i18n::tr("No screen artwork available."));
                return;
            };
            let pause_detail = self.playback.pause_detail(d).unwrap_or(d);
            let pause_only = d.records.iter().any(|r| r["event"] == "tick_end" && r["scene"] == "pause");
            if !movies.contains_key("pause") {
                self.world.pause_selected = false;
            } else if pause_only {
                self.world.pause_selected = true;
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.world.pause_selected, false, crate::gui::i18n::tr("Screen"));
                    ui.selectable_value(&mut self.world.pause_selected, true, crate::gui::i18n::tr("Pause menu"))
                        .on_hover_text(crate::gui::i18n::tr("Browse pause menu symbols. Placements require a recorded in-game pause."));
                });
            }
            let selected = if self.world.pause_selected {
                self.world.pause_sample(movies, pause_detail)
            } else {
                self.world.hud_sample(movies, d)
            };
            if !self.world.pause_selected {
                self.world.screen_controls(ui, (d.context, d.tick));
            }
            let Some((w, sample)) = selected else {
                ui.weak(crate::gui::i18n::tr("No matching screen artwork at this tick."));
                return;
            };
            if self.world.pause_selected && sample.tree.nodes.is_empty() {
                ui.weak(crate::gui::i18n::tr("No pause menu placements recorded at this tick. Browse Symbols to preview the artwork."));
            }
            if !self.settings.hud {
                ui.weak(crate::gui::i18n::tr("HUD is off in Display."));
            }
            self.world.objects(ui, w, &sample);
            return;
        }
        let scene_name=self.world.resolve_scene(info, d);
        let Some((scene, w)) = info.assets.as_ref()
            .and_then(|b| b.manifest.scenes.iter().find(|s| s.name==scene_name))
            .and_then(|s| s.world.as_ref().map(|w|(s,w))) else {
            ui.label(crate::gui::i18n::tr("This scene has no embedded symbol library."));
            ui.weak(crate::gui::i18n::tr("Choose File → Auto artwork to load artwork from installed packs. Older recordings can lack placement samples."));
            return;
        };
        let sample=self.world.prepare(scene,w,d,info);
        if !self.settings.artwork {
            ui.weak(crate::gui::i18n::tr("Level artwork is off in Display."));
        }
        if let Some((sky, sky_sample)) = info.assets.as_deref()
            .and_then(|b| self.world.sky_sample(&b.manifest.movies, w, &sample))
        {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.world.sky_selected, false, crate::gui::i18n::tr("Scene"));
                ui.selectable_value(&mut self.world.sky_selected, true, crate::gui::i18n::tr("Sky"));
            });
            if self.world.sky_selected {
                if !self.settings.sky {
                    ui.weak(crate::gui::i18n::tr("Sky is off in Display."));
                }
                self.world.objects(ui, sky, &sky_sample);
                return;
            }
        } else {
            self.world.sky_selected = false;
        }
        self.world.objects(ui,w,&sample);
    }
}

// A placement has its own checkbox even if the symbol or parent is hidden.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum Check {
    Symbol(u16),
    Placement(u64),
    ItemWheels,
    Wheel(u64),
    NameTags,
    NameTag(u64),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Selection {
    id: u16,
    key: Option<u64>,
}
impl Selection {
    fn check(self) -> Check {
        self.key.map_or(Check::Symbol(self.id), Check::Placement)
    }
}
struct Row {
    selection: Selection,
    title: String,
    search: String,
    index: Option<usize>,
}
impl Row {
    fn new(id: u16, key: Option<u64>, title: String, index: Option<usize>) -> Self {
        let search = title.to_lowercase();
        Self {
            selection: Selection { id, key },
            title,
            search,
            index,
        }
    }
}
#[derive(Default)]
pub(super) struct Library {
    command: String,
    reveal: bool,
    placements: bool,
    kind: u8,
    query: String,
    visibility: visibility_filter::Filter<Check>,
    reset_scroll: bool,
    symbols: Vec<Row>,
    instances: Vec<Row>,
    updated: Option<(u32, u64)>,
    screen: bool,
    submovie: bool,
    selected: Option<Selection>,
    list_window: Option<(f32, f32)>,
    tracks: Vec<(u16, String)>,
    player: Player,
}
#[derive(Debug)]
struct Player {
    track: u16,
    frame: usize,
    playing: bool,
    repeat: bool,
    speed: f64,
    since: f64,
    bounds: Option<[f64; 4]>,
}
impl Default for Player {
    fn default() -> Self {
        Self {
            track: 0,
            frame: 0,
            playing: false,
            repeat: true,
            speed: 1.,
            since: 0.,
            bounds: None,
        }
    }
}
impl Player {
    fn seek(&mut self, frame: usize) {
        self.frame = frame;
        self.playing = false;
    }
    // Buttons and remapped shortcuts follow the same Loop setting.
    fn step(&mut self, forward: bool, count: usize) {
        let last = count.saturating_sub(1);
        self.seek(match (forward, self.repeat) {
            (true, true) if self.frame >= last => 0,
            (false, true) if self.frame == 0 => last,
            (true, _) => (self.frame + 1).min(last),
            (false, _) => self.frame.saturating_sub(1),
        });
    }
    fn play(&mut self, now: f64, count: usize) {
        if count <= 1 {
            return;
        }
        if self.frame + 1 >= count {
            self.frame = 0;
        }
        self.playing = true;
        self.since = now;
    }
    fn advance(&mut self, now: f64, count: usize) {
        if !self.playing || count <= 1 {
            return;
        }
        let fps = self.speed * 30.;
        let steps = ((now - self.since) * fps).floor() as usize;
        if steps == 0 {
            return;
        }
        self.since += steps as f64 / fps;
        let next = self.frame.saturating_add(steps);
        if !self.repeat && next >= count - 1 {
            self.seek(count - 1);
        } else {
            self.frame = next % count;
        }
    }
}
fn hud_label(label: &str) -> &str {
    match label {
        "go_arrow" => "Pointing hand · go_arrow",
        "insane_overlay" => "Insane mode filter · insane_overlay",
        _ => label,
    }
}

impl Library {
    fn set_track(&mut self, w: &World, root: u16, track: u16, now: f64) {
        self.player.track = track;
        self.player.frame = 0;
        self.player.bounds = w.preview_bounds(root, track);
        self.player.playing = w.frames(track) > 1;
        self.player.since = now;
    }
    fn select(&mut self, w: &World, selection: Selection, now: f64) {
        if self.selected == Some(selection) {
            return;
        }
        self.selected = Some(selection);
        let id = selection.id;
        self.tracks = vec![(id, format!("Symbol #{id}"))];
        // A static container may hold an animated body. Offer each reachable
        // playhead explicitly. Stop below animations whose children can change.
        let mut queue = vec![id];
        let mut seen = BTreeSet::from([id]);
        while let Some(parent) = queue.pop() {
            if w.frames(parent) != 1 {
                continue;
            }
            let Some(frame) = w.clips.get(&parent).and_then(|f| f.first()) else {
                continue;
            };
            for p in frame {
                if !w.clips.contains_key(&p.id) || !seen.insert(p.id) {
                    continue;
                }
                if w.frames(p.id) > 1 {
                    let name = if p.name.is_empty() { "Sprite" } else { &p.name };
                    self.tracks.push((p.id, format!("{name} #{}", p.id)));
                } else {
                    queue.push(p.id);
                }
            }
        }
        let track = self.tracks.get(1).map_or(id, |t| t.0);
        self.set_track(w, id, track, now);
    }
    fn rows(&mut self, w: &World, sample: &Sample) {
        if self.symbols.is_empty() {
            let mut names = BTreeMap::<u16, BTreeSet<&str>>::new();
            for p in w
                .items
                .iter()
                .chain(w.stage.iter().flatten())
                .chain(w.clips.values().flatten().flatten())
            {
                if !p.name.is_empty() {
                    let label = if self.screen { hud_label(&p.name) } else { &p.name };
                    names.entry(p.id).or_default().insert(label);
                }
            }
            for &id in w.clips.keys().chain(w.shapes.keys()) {
                let mut title = if w.shapes.contains_key(&id) {
                    format!("Shape #{id}")
                } else {
                    format!("Sprite #{id}")
                };
                let count = w.frames(id);
                if let Some(labels) = names.get(&id) {
                    title.push_str("  ·  ");
                    title.push_str(
                        &labels
                            .iter()
                            .copied()
                            .take(3)
                            .collect::<Vec<_>>()
                            .join(", "),
                    );
                }
                if count > 1 {
                    title.push_str(&format!("  ·  {count} frames"));
                }
                let mut row = Row::new(id, None, title, None);
                if let Some(labels) = names.get(&id) {
                    for name in labels.iter().skip(3) {
                        row.search.push(' ');
                        row.search.push_str(&name.to_lowercase());
                    }
                }
                self.symbols.push(row);
            }
        }
        if !self.placements || self.updated == Some(sample.at) {
            return;
        }
        self.updated = Some(sample.at);
        self.instances.clear();
        let tree = &sample.tree;
        for (i, n) in tree.nodes.iter().enumerate() {
            let ink = sample.plan.info.get(i);
            if (self.submovie && i == 0) || ink.is_some_and(|p| p.external) {
                continue;
            }
            let label = if sample.legacy {
                w.items.get(n.key as usize).map_or("", |p| p.name.as_str())
            } else {
                name(w, tree, n)
            };
            let label = if self.screen { hud_label(label) } else { label };
            let kind = if n.game {
                "Game"
            } else if n.clip {
                "Sprite"
            } else {
                "Shape"
            };
            let mut title = format!(
                "{}{kind} #{}",
                "  ".repeat(n.level.min(8) as usize),
                n.symbol
            );
            if !label.is_empty() {
                title.push_str(&format!("  ·  {label}"));
            }
            if ink.is_some_and(|p| p.stencil.is_some()) {
                title.push_str("  ·  mask");
            }
            if !n.own_visible {
                title.push_str("  ·  hidden");
            } else if !n.visible {
                title.push_str("  ·  parent hidden");
            }
            if n.total > 0 {
                title.push_str(&format!("  ·  {}/{}", n.frame, n.total));
            }
            title.push_str(&format!("  ·  depth {}", n.depth));
            self.instances
                .push(Row::new(n.symbol, Some(n.key), title, Some(i)));
        }
    }
}

impl MovieLibrary {
    fn prepare(
        &mut self,
        movie: (usize, &str, &World),
        source: &Tree,
        base: usize,
        at: (u32, u64),
    ) -> Arc<Sample> {
        let (slot, stem, w) = movie;
        if self.stem != stem {
            *self = Self {
                stem: stem.to_owned(),
                slot,
                library: Library {
                    screen: stem == "main",
                    submovie: true,
                    placements: true,
                    ..Default::default()
                },
                ..Default::default()
            };
        }
        if self.base == base && let Some(s) = &self.sample && s.at == at {
            return s.clone();
        }
        let tree = screens::movie_tree(source, base);
        let sample = Arc::new(Sample {
            at,
            plan: Plan::build(w, &tree, &[]),
            tree,
            legacy: false,
            status: "",
        });
        self.base = base;
        self.sample = Some(sample.clone());
        sample
    }
}

impl Library {
    fn reveal(&mut self, w: &World, sample: &Sample, index: usize, leaf: bool, now: f64) -> bool {
        let Some(mut node) = sample.tree.nodes.get(index) else {
            return false;
        };
        if sample.plan.info.get(index).is_some_and(|p| p.external) {
            return false;
        }
        // A normal HUD click selects the complete stage object (e.g. hud1),
        // while Shift picks the leaf. Dynamic text may only have a parent sprite.
        let exact = w.shapes.contains_key(&node.symbol) || w.clips.contains_key(&node.symbol);
        if !leaf || (self.screen && !exact) {
            let mut parent = node.parent;
            while let Some(i) = parent {
                let Some(n) = sample.tree.nodes.get(i) else { break };
                if n.game || sample.plan.info.get(i).is_some_and(|p| p.external) {
                    break;
                }
                if w.clips.contains_key(&n.symbol) {
                    node = n;
                    if !self.screen || leaf {
                        break;
                    }
                }
                parent = n.parent;
            }
        }
        if !w.clips.contains_key(&node.symbol) && !w.shapes.contains_key(&node.symbol) {
            return false;
        }
        self.placements = true;
        self.kind = 0;
        self.query.clear();
        self.select(w, Selection { id: node.symbol, key: Some(node.key) }, now);
        self.reveal = true;
        true
    }
}

impl Browser {
    fn hud_sample<'a>(
        &mut self,
        movies: &'a BTreeMap<String, World>,
        d: &Detail,
    ) -> Option<(&'a World, Arc<Sample>)> {
        let tree = self.screen_tree(d)?;
        let movie = screens::dictionary(movies, &tree, 0, false, None)?;
        if movie.1 != "main" {
            return None;
        }
        Some((movie.2, self.hud.prepare(movie, &tree, 0, (d.context, d.tick))))
    }

    fn pause_sample<'a>(
        &mut self,
        movies: &'a BTreeMap<String, World>,
        d: &Detail,
    ) -> Option<(&'a World, Arc<Sample>)> {
        let at = (d.context, d.tick);
        if let Some(tree) = self.screen_tree(d)
            && let Some((base, movie)) = screens::pause_stage(movies, &tree, screens::recorded_pause(d))
        {
            return Some((movie.2, self.pause.prepare(movie, &tree, base, at)));
        }
        // Old recordings have the pause dictionary but no placement data.
        // Allow symbol previews without inventing an active frame.
        let (slot, (_, w)) = movies.iter().enumerate().find(|(_, (k, _))| *k == "pause")?;
        if self.pause.stem != "pause" {
            self.pause = MovieLibrary {
                stem: "pause".into(), slot: slot + 1,
                library: Library { submovie: true, ..Default::default() },
                ..Default::default()
            };
        }
        Some((w, Arc::new(Sample {
            at, tree: Tree::default(), legacy: false, plan: Plan::default(), status: "",
        })))
    }

    fn sky_sample<'a>(
        &mut self,
        movies: &'a BTreeMap<String, World>,
        w: &World,
        sample: &Sample,
    ) -> Option<(&'a World, Arc<Sample>)> {
        let tree = &sample.tree;
        let (base, movie) = tree.nodes.iter().enumerate().find_map(|(i, n)| {
            (n.clip && n.level <= 3 && sample.plan.info.get(i)?.external
                && name(w, tree, n).eq_ignore_ascii_case("sky"))
                .then(|| screens::dictionary(movies, tree, i, true, None))
                .flatten()
                .map(|movie| (i, movie))
        })?;
        Some((movie.2, self.sky.prepare(movie, tree, base, sample.at)))
    }

    pub(in super::super) fn reveal_hud(
        &mut self,
        cat: &assets::Catalog,
        d: &Detail,
        index: usize,
        leaf: bool,
        now: f64,
    ) -> bool {
        if let Some((w, sample)) = self.pause_sample(&cat.manifest.movies, d)
            && let Some(local) = index.checked_sub(self.pause.base)
            && local > 0 && local < sample.tree.nodes.len()
            && self.pause.library.reveal(w, &sample, local, leaf, now)
        {
            self.pause_selected = true;
        } else if let Some((w, sample)) = self.hud_sample(&cat.manifest.movies, d)
            && self.hud.library.reveal(w, &sample, index, leaf, now)
        {
            self.pause_selected = false;
        } else {
            return false;
        }
        self.hud_tab = true;
        self.wheels.selected = None;
        self.name_tags.selected = None;
        self.open = true;
        self.sound_tab = false;
        true
    }

    pub(in super::super) fn reveal_placement(
        &mut self,
        w: &World,
        cat: &assets::Catalog,
        index: usize,
        leaf: bool,
        now: f64,
    ) -> bool {
        let Some(sample) = self.sample.clone() else { return false };
        let sky = sample.plan.info.get(index).is_some_and(|ink| ink.external);
        let selected = if sky {
            let Some((w, sample)) = self.sky_sample(&cat.manifest.movies, w, &sample) else {
                return false;
            };
            index.checked_sub(self.sky.base).is_some_and(|i| {
                self.sky.library.reveal(w, &sample, i, leaf, now)
            })
        } else {
            self.library.reveal(w, &sample, index, leaf, now)
        };
        if selected {
            self.hud_tab = false;
            self.sky_selected = sky;
            self.open = true;
            self.sound_tab = false;
        }
        selected
    }

    fn active_library(&mut self) -> &mut Library {
        if self.sound_tab {
            &mut self.library
        } else if self.hud_tab && self.pause_selected {
            &mut self.pause.library
        } else if self.hud_tab {
            &mut self.hud.library
        } else if self.sky_selected {
            &mut self.sky.library
        } else {
            &mut self.library
        }
    }

    pub(in super::super) fn art_list(&self) -> &'static str {
        if self.hud_tab {
            if self.pause_selected { "pause-art" } else { "hud-art" }
        } else if self.sky_selected {
            "sky-art"
        } else {
            "level-art"
        }
    }

    fn screen_controls(&mut self, ui: &mut egui::Ui, at: (u32, u64)) {
        let lib = &mut self.hud.library;
        let disabled = self.hud.blocked.iter().copied().map(Check::Symbol)
            .chain(self.hud.hidden.iter().copied().map(Check::Placement))
            .chain(self.wheels.disabled_keys())
            .chain(self.name_tags.disabled_keys());
        lib.reset_scroll |= lib.visibility.show(ui, disabled);
        self.wheels.controls(ui, at, &lib.visibility);
        if self.wheels.selected.is_some() {
            self.name_tags.selected = None;
            lib.selected = None;
        }
        self.name_tags.controls(ui, at, &lib.visibility);
        if self.name_tags.selected.is_some() {
            self.wheels.selected = None;
            lib.selected = None;
        }
    }

    fn objects(&mut self, ui: &mut egui::Ui, w: &World, sample: &Sample) {
        let list_id = self.art_list();
        let (title, slot) = if self.hud_tab && self.pause_selected {
            ("Pause menu", self.pause.slot)
        } else if self.hud_tab {
            ("MAIN · HUD", self.hud.slot)
        } else if self.sky_selected {
            (self.sky.stem.as_str(), self.sky.slot)
        } else {
            (self.scene.as_str(), 0)
        };
        ui.add(
            egui::Label::new(
                egui::RichText::new(format!(
                    "{}   ·   {} sprites   ·   {} shapes",
                    title,
                    w.clips.len(),
                    w.shapes.len()
                ))
                .weak(),
            )
            .truncate(),
        );
        let reserve = if ui.available_width() < 280. { 418. } else { 324. };
        let h = (ui.available_height() * 0.35)
            .min(ui.available_height() - reserve)
            .clamp(62., 310.);
        let saved = std::mem::replace(&mut self.dictionary, slot);
        self.preview(ui, w, h);
        self.dictionary = saved;
        let (lib, hidden, blocked) = if self.hud_tab && self.pause_selected {
            (&mut self.pause.library, &mut self.pause.hidden, &mut self.pause.blocked)
        } else if self.hud_tab {
            (&mut self.hud.library, &mut self.hud.hidden, &mut self.hud.blocked)
        } else if self.sky_selected {
            (&mut self.sky.library, &mut self.sky.hidden, &mut self.sky.blocked)
        } else {
            (&mut self.library, &mut self.hidden, &mut self.blocked)
        };
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut lib.placements, false, crate::gui::i18n::tr("Symbols"))
                .on_hover_text(crate::gui::i18n::tr("A checkbox controls every copy of the symbol."));
            ui.selectable_value(&mut lib.placements, true, crate::gui::i18n::tr("Placements"))
                .on_hover_text(crate::gui::i18n::tr("Filter by each placement’s own checkbox. A disabled symbol or parent may still hide it. Switch to Symbols to filter all copies at once."));
            if ui.small_button(crate::gui::i18n::tr("Reset visibility")).clicked() {
                hidden.clear();
                blocked.clear();
                if self.hud_tab && !self.pause_selected {
                    self.wheels.reset();
                    self.name_tags.reset();
                }
            }
        });
        lib.rows(w, sample);
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut lib.kind, 0, crate::gui::i18n::tr("All"));
            ui.selectable_value(&mut lib.kind, 1, crate::gui::i18n::tr("Sprites"));
            ui.selectable_value(&mut lib.kind, 2, crate::gui::i18n::tr("Shapes"));
        });
        let mut reset_scroll = std::mem::take(&mut lib.reset_scroll);
        if !self.hud_tab || self.pause_selected {
            let disabled = blocked.iter().copied().map(Check::Symbol)
                .chain(hidden.iter().copied().map(Check::Placement));
            reset_scroll |= lib.visibility.show(ui, disabled);
        }
        ui.horizontal(|ui| {
            let text = if lib.placements {
                "Name, ID or depth"
            } else {
                "Search sprites and shapes"
            };
            let search_width = crate::gui::inspect::search_width(ui);
            reset_scroll |= ui
                .add(
                    egui::TextEdit::singleline(&mut lib.query)
                        .hint_text(crate::gui::i18n::tr(text))
                        .desired_width(search_width),
                )
                .changed();
            if ui.small_button(crate::gui::i18n::tr("Clear")).clicked() {
                lib.query.clear();
                reset_scroll = true;
            }
        });
        let list = if lib.placements {
            &lib.instances
        } else {
            &lib.symbols
        };
        let query = lib.query.trim().to_lowercase();
        let rows: Vec<_> = list
            .iter()
            .filter(|row| lib.visibility.includes(&row.selection.check()))
            .filter(|row| match lib.kind {
                1 => row.index.map_or_else(
                    || w.clips.contains_key(&row.selection.id),
                    |i| sample.tree.nodes[i].clip,
                ),
                2 => row.index.map_or_else(
                    || w.shapes.contains_key(&row.selection.id),
                    |i| !sample.tree.nodes[i].clip,
                ),
                _ => true,
            })
            .filter(|row| query.split_whitespace().all(|q| row.search.contains(q)))
            .collect();
        let mut picked = None;
        let mut bulk = None;
        ui.horizontal_wrapped(|ui| {
            // Placements can appear and disappear on every tick. Reserve room
            // for six digits on each side before laying out the two buttons.
            let width = ui.painter().layout_no_wrap(
                "000000 / 000000".into(),
                egui::TextStyle::Monospace.resolve(ui.style()),
                ui.visuals().text_color(),
            ).size().x;
            let count = egui::RichText::new(format!("{} / {}", rows.len(), list.len()))
                .monospace().weak();
            ui.add_sized([width, ui.spacing().interact_size.y], egui::Label::new(count).extend());
            let hint = if lib.placements {
                "All matching placements and their children"
            } else {
                "Every copy of each matching symbol"
            };
            if ui
                .small_button(crate::gui::i18n::tr("Show matches"))
                .on_hover_text(hint)
                .clicked()
            {
                bulk = Some(true);
            }
            if ui
                .small_button(crate::gui::i18n::tr("Hide matches"))
                .on_hover_text(hint)
                .clicked()
            {
                bulk = Some(false);
            }
        });
        if lib.reveal && lib.selected.is_some_and(|sel| !lib.visibility.includes(&sel.check())) {
            ui.weak(crate::gui::i18n::tr("Selected artwork is filtered out. Press Show all to reveal it."));
        }
        if lib.placements && !sample.status.is_empty() {
            ui.weak(sample.status);
        }
        // Shortcuts belong to this frame. An empty filter must not replay a
        // pending hide or playback command when results become visible again.
        let nav = std::mem::take(&mut lib.command);
        if rows.is_empty() {
            ui.weak(if list.is_empty() {
                "No entries at this tick."
            } else {
                "No matches."
            });
            return;
        }
        if let Some(show) = bulk {
            for r in &rows {
                set_allowed(blocked, hidden, r.selection, show);
            }
        }
        let mut scroll = egui::ScrollArea::vertical().auto_shrink([false, false]);
        if reset_scroll {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        // Navigate in visible order. A search or tab change can leave the
        // old preview selected outside this list. Do not jump to another item.
        let step = list_focus::step(ui.ctx(), list_id);
        if let Some(selected) = lib.selected
            && let Some(current) = rows.iter().position(|r| r.selection == selected)
        {
            let player = &mut lib.player;
            let count = w.frames(player.track).max(1);
            match nav.as_str() {
                "art_play" => {
                    if player.playing {
                        player.playing = false;
                    } else {
                        player.play(ui.input(|i| i.time), count);
                    }
                }
                "art_back" => player.step(false, count),
                "art_next" => player.step(true, count),
                "art_hide" => {
                    let was_hidden = selected.key.map_or_else(
                        || blocked.contains(&selected.id),
                        |k| hidden.contains(&k),
                    );
                    set_allowed(blocked, hidden, selected, was_hidden);
                }
                _ => {}
            }
            let next = current.saturating_add_signed(step).min(rows.len() - 1);
            if next != current || std::mem::take(&mut lib.reveal) {
                picked = Some(rows[next].selection);
                let pitch = 21. + ui.spacing().item_spacing.y;
                let (offset, height) = lib.list_window.unwrap_or((0., ui.available_height()));
                scroll = scroll.vertical_scroll_offset(list_focus::reveal(next, pitch, offset, height));
            }
        }
        let visible = scroll
            .id_salt(("art-rows", slot, lib.placements, lib.kind, &self.scene))
            .show_rows(ui, 21., rows.len(), |ui, range| {
                for index in range {
                    let r = rows[index];
                    let sel = r.selection;
                    let mut show = sel.key.map_or_else(
                        || !blocked.contains(&sel.id),
                        |k| !hidden.contains(&k),
                    );
                    let kind = if w.shapes.contains_key(&sel.id) {
                        Some("Shape")
                    } else if w.clips.contains_key(&sel.id) {
                        Some("Sprite")
                    } else {
                        None
                    };
                    ui.push_id((&self.scene, slot, sel.id, sel.key), |ui| {
                        let row = ui.horizontal(|ui| {
                            let hint = if lib.placements {
                                "Allow this recorded placement and its children"
                            } else {
                                "Allow all placements of this symbol"
                            };
                            if ui.checkbox(&mut show, "").on_hover_text(hint).changed() {
                                set_allowed(blocked, hidden, sel, show);
                                list_focus::claim(ui.ctx(), list_id);
                                picked = Some(sel);
                            }
                            let selected = lib.selected == Some(sel);
                            let rich = egui::RichText::new(&r.title);
                            let color = if !show || blocked.contains(&sel.id) {
                                rich.weak()
                            } else {
                                rich
                            };
                            let line = ui.add(egui::Button::selectable(selected, color).truncate());
                            if line.clicked() {
                                list_focus::claim(ui.ctx(), list_id);
                                picked = Some(sel);
                            }
                            if let Some(i) = r.index {
                                let n = &sample.tree.nodes[i];
                                line.on_hover_text(format!(
                                    "{}\nInstance {}   ·   parent {}\nWorld x {}\nWorld y {}\n{}{}",
                                    r.title.trim(),
                                    i + 1,
                                    n.parent.map_or(0, |p| p + 1),
                                    n.matrix[4],
                                    n.matrix[5],
                                    if blocked.contains(&sel.id) {
                                        "All copies disabled"
                                    } else if !n.visible {
                                        "Hidden in the recording"
                                    } else {
                                        "Recorded as visible"
                                    },
                                    if kind.is_some() { "\nRight-click to hide or restore all copies." } else { "" }
                                ));
                            } else {
                                line.on_hover_text(&r.title);
                            }
                        });
                        if let Some(kind) = kind {
                            row.response.container_context_menu(|ui| {
                                ui.strong(format!("{kind} #{}", sel.id));
                                let mut disabled = blocked.contains(&sel.id);
                                if dropdown::Cursor::new(ui)
                                    .checkbox(ui, &mut disabled, crate::gui::i18n::tr("Disable all of this type"))
                                    .changed()
                                {
                                    // The Symbols tab owns this switch. Keep placement overrides intact.
                                    set_allowed(
                                        blocked,
                                        hidden,
                                        Selection { key: None, ..sel },
                                        !disabled,
                                    );
                                    ui.close();
                                }
                            });
                        }
                    });
                }
            });
        lib.list_window = Some((
            visible.state.clamped_offset().y,
            visible.inner_rect.height(),
        ));
        if let Some(sel) = picked {
            lib.select(w, sel, ui.input(|i| i.time));
            if self.hud_tab && !self.pause_selected {
                self.wheels.selected = None;
                self.name_tags.selected = None;
            }
            ui.ctx().request_repaint();
        }
    }
}

fn set_allowed(
    blocked: &mut BTreeSet<u16>,
    hidden: &mut BTreeSet<u64>,
    sel: Selection,
    show: bool,
) {
    if let Some(key) = sel.key {
        if show {
            hidden.remove(&key);
        } else {
            hidden.insert(key);
        }
    } else if show {
        blocked.remove(&sel.id);
    } else {
        blocked.insert(sel.id);
    }
}

impl Browser {
    pub(in super::super) fn art_shortcut(&mut self, s: &str) {
        self.active_library().command = s.into();
    }
    fn preview(&mut self, ui: &mut egui::Ui, w: &World, height: f32) {
        let now = ui.input(|i| i.time);
        let lib = self.active_library();
        let root = lib.selected.map_or(0, |sel| sel.id);
        let width = ui.available_width();
        ui.horizontal_wrapped(|ui| {
            if root == 0 {
                ui.strong(crate::gui::i18n::tr("Artwork preview"));
            } else {
                ui.strong(format!("Preview #{root}"));
                if lib.tracks.len() > 1 {
                    let mut track = lib.player.track;
                    let current = lib
                        .tracks
                        .iter()
                        .find(|t| t.0 == track)
                        .map_or("", |t| t.1.as_str());
                    egui::ComboBox::from_id_salt("art-playhead")
                        .width(if ui.available_width() < 88. { width - 2. } else { ui.available_width() - 2. })
                        .truncate()
                        .selected_text(current)
                        .show_ui(ui, |ui| {
                            let mut nav = dropdown::Cursor::new(ui);
                            for (id, label) in &lib.tracks {
                                nav.select_value(ui, &mut track, *id, label);
                            }
                        });
                    if track != lib.player.track {
                        lib.set_track(w, root, track, now);
                    }
                }
            }
        });
        let (rect, _) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), height),
            egui::Sense::hover(),
        );
        let p = &mut lib.player;
        let count = w.frames(p.track);
        p.advance(now, count);
        ui.add_enabled_ui(count > 1, |ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            ui.horizontal(|ui| {
                let counter = format!("{} / {count}", p.frame + 1);
                let width = ui.painter().layout_no_wrap(
                    format!("{count} / {count}"),
                    egui::TextStyle::Monospace.resolve(ui.style()),
                    ui.visuals().text_color(),
                ).size().x;
                ui.spacing_mut().slider_width = (ui.available_width() - width - 10.).max(34.);
                let mut frame = p.frame + 1;
                if ui
                    .add(egui::Slider::new(&mut frame, 1..=count).show_value(false))
                    .changed()
                {
                    p.seek(frame - 1);
                }
                ui.monospace(counter);
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button(crate::gui::i18n::tr("First")).clicked() {
                    p.seek(0);
                }
                if ui.button(crate::gui::i18n::tr("Prev")).clicked() {
                    p.step(false, count);
                }
                if ui
                    .button(if p.playing { "Pause" } else { "Play" })
                    .clicked()
                {
                    if p.playing {
                        p.playing = false;
                    } else {
                        p.play(now, count);
                    }
                }
                if ui.button(crate::gui::i18n::tr("Next")).clicked() {
                    p.step(true, count);
                }
                ui.checkbox(&mut p.repeat, crate::gui::i18n::tr("Loop"));
                egui::ComboBox::from_id_salt("art-speed")
                    .width(50.)
                    .selected_text(format!("{}×", p.speed))
                    .show_ui(ui, |ui| {
                        let mut nav = dropdown::Cursor::new(ui);
                        for speed in [0.25, 0.5, 1., 2.] {
                            if nav.select_value(ui, &mut p.speed, speed, format!("{speed}×")) {
                                p.since = now;
                            }
                        }
                    });
            });
        });
        if p.playing {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(1. / (30. * p.speed)));
        }
        let key = (root, p.track, p.frame);
        let bounds = p.bounds;
        let painter = ui.painter_at(rect);
        let base = Color32::from_rgb(41, 53, 69);
        painter.rect_filled(rect, 4., base);
        let msg = if root == 0 {
            "Click a sprite or shape below"
        } else if let Some(tile) = self.tile(ui.ctx(), w, key) {
            let [l, t, r, b] = bounds.unwrap_or(tile.rect);
            let zoom = (f64::from(rect.width() - 16.) / (r - l))
                .min(f64::from(rect.height() - 16.) / (b - t))
                .clamp(0.001, 12.);
            let [x0, y0, x1, y1] = tile.rect;
            let point = |x: f64, y: f64| {
                rect.center()
                    + Vec2::new(
                        ((x - (l + r) * 0.5) * zoom) as f32,
                        ((y - (t + b) * 0.5) * zoom) as f32,
                    )
            };
            let target = Rect::from_two_pos(point(x0, y0), point(x1, y1));
            if target.is_finite() {
                painter.image(
                    tile.image.id(),
                    target,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                    Color32::WHITE,
                );
            }
            return;
        } else {
            "Empty frame or unavailable artwork"
        };
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            msg,
            FontId::proportional(13.),
            Color32::from_rgb(206, 218, 231),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn issue_024_translated_tabs_do_not_resize_either_panel() {
        let ctx = egui::Context::default();
        let mut app = App::from_context(ctx.clone(), None);
        app.world.open = true;
        app.world.sound_tab = false;
        app.settings.ui.art_width = 195.;
        for swapped in [false, true] {
            app.settings.ui.swap = swapped;
            for language in ["en-GB", "ru", "ru", "de", "fr", "en-GB"] {
                crate::gui::i18n::activate(Some(language));
                // Views replaces the former row of three simultaneous buttons.
                // Exercise every translated title at the same dragged width.
                for (bar, title) in [
                    (Sidebar::Display, "Display"), (Sidebar::Inspect, "Inspect"),
                    (Sidebar::Raw, "Raw fields"),
                ] {
                    app.sidebar = bar;
                    let mut out = ctx.run_ui(egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1100., 780.))),
                        ..Default::default()
                    }, |ui| {
                        let initial = ui.available_width();
                        let checklist = if swapped {
                            egui::Panel::right("display-reverse")
                        } else {
                            egui::Panel::left("display")
                        };
                        checklist.default_size(220.).min_size(205.).resizable(true)
                            .show(ui, |ui| app.checklist(ui));
                        assert!((initial - ui.available_width() - 220.).abs() < 1., "{language}");
                        let mut art = app.art_panel(ui).unwrap();
                        app.default_header(&mut art, if swapped { panels::Side::Left } else { panels::Side::Right });
                        app.art_contents(&mut art);
                        assert!((initial - ui.available_width() - 415.).abs() < 1., "{language}");
                    });
                    out.textures_delta.clear();
                    for key in ["Views", title, "Art library", "Art", "×"] {
                        let label = if key == "×" { key } else { crate::gui::i18n::tr(key) };
                        assert!(out.shapes.iter().any(|s| matches!(&s.shape,
                            egui::Shape::Text(t) if t.galley.text() == label
                                && s.clip_rect.contains(t.visual_bounding_rect().center()))),
                            "{language} {key}");
                    }
                }
            }
        }
        crate::gui::i18n::activate(None);
    }

    #[test]
    fn issue_025_hud_rows_stay_visible_and_current_on_advances_and_repaints() {
        let ctx = egui::Context::default();
        let mut app = App::from_context(ctx.clone(), None);
        app.world.open = true;
        app.world.hud_tab = true;
        app.world.sound_tab = false;
        app.info = Some(Arc::new(Info {
            assets: Some(Arc::new(assets::Catalog::new(assets::Manifest::default()))),
            ..Default::default()
        }));
        let mut previous = None;
        for tick in [1, 1, 2, 2, 3, 4, 4, 3] {
            app.detail = Some(Detail {
                context: 1, tick, records: vec![], rng: vec![],
                state: None, state_phase: String::new(),
            });
            let mut out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1100., 780.))),
                ..Default::default()
            }, |ui| {
                let mut art = app.art_panel(ui).unwrap();
                // Match the viewport's per-frame collection. Keep the key
                // stable while the player's current frame changes.
                let tree = Tree {
                    nodes: vec![Node {
                        parent: None, symbol: 434, depth: 1, level: 0, key: 3, life: 3,
                        frame: tick as u16, total: 4, clip: true, own_visible: true,
                        visible: true, matrix: [1., 0., 0., 1., 0., 0.], game: false,
                        live_colour: None, colour_sampled: false, order: 0,
                    }],
                    ..Default::default()
                };
                app.world.wheels.begin(app.detail.as_ref().unwrap());
                app.world.wheels.register(1, &tree, 0, 0);
                app.art_contents(&mut art);
            });
            out.textures_delta.clear();
            let label = format!("P1 · Item wheel #434 · {tick}/4");
            let y = out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => Some(t.pos.y),
                _ => None,
            }).expect("the current wheel row must be visible");
            if let Some(old) = previous.replace(y) {
                assert_eq!(old, y);
            }
        }
    }

    #[test]
    fn library_width_default_overrides_each_sides_remembered_width() {
        let ctx = egui::Context::default();
        let mut app = App::from_context(ctx.clone(), None);
        app.world.open = true;
        for width in [217., preferences::Layout::default().art_width] {
            app.settings.ui.art_width = width;
            for swap in [false, true] {
                app.settings.ui.swap = swap;
                for _ in 0..2 {
                    let mut out = ctx.run_ui(egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 720.))),
                        ..Default::default()
                    }, |ui| {
                        let before = ui.available_width();
                        let mut panel = app.art_panel(ui).unwrap();
                        app.art_contents(&mut panel);
                        let used = before - ui.available_width();
                        assert!((used - width).abs() < 1., "Panel used {used} instead of {width}");
                    });
                    out.textures_delta.clear();
                }
            }
        }
    }

    #[test]
    fn hud_selects_the_stage_sprite_and_sky_stays_in_level_art() {
        let placement = |id: u16, depth: u16, name: &str| -> artwork::Placement {
            serde_json::from_value(serde_json::json!({
                "id": id, "depth": depth, "name": name, "mask": 0,
                "transform": [1,0,0,1,0,0],
                "tint": {"multiplier": [1,1,1,1], "offset": [0,0,0,0]}
            })).unwrap()
        };
        let node = |symbol, parent, level, depth, clip, key| Node {
            symbol, parent, level, depth: depth - 16384, clip, key,
            life: 0, frame: u16::from(clip), total: u16::from(clip),
            own_visible: true, visible: true, game: false,
            matrix: [1., 0., 0., 1., 0., 0.],
            colour_sampled: false, live_colour: None, order: key as i64,
        };
        let mut main = World::default();
        main.stage.push(vec![
            placement(15, 3, "insane_overlay"),
            placement(408, 13, "hud1"),
            placement(26, 525, "go_arrow"),
        ]);
        for id in [15, 408] {
            main.clips.insert(id, vec![vec![placement(14, 1, "")]]);
        }
        // The hand's idle frame is empty. Frame 2 shows its own shape,
        // independently of both the translucent filter and the player's HUD.
        let mut hand = vec![vec![]; 50];
        hand[1].push(placement(22, 1, ""));
        main.clips.insert(26, hand);
        for id in [14, 22] {
            main.shapes.insert(id, serde_json::from_value(serde_json::json!({
                "tag":2, "bounds":[0,0,400,200], "data":"r0100000000001015400001e064384c8e09c3873800"
            })).unwrap());
        }
        let mut sky = World::default();
        sky.stage.push(vec![placement(15, 1, "cloud")]);
        sky.clips.insert(15, vec![vec![]]);
        let mut m = assets::Manifest::default();
        let mut pause = World::default();
        pause.stage.push(vec![placement(15, 4, "body")]);
        pause.clips.insert(15, vec![vec![placement(14, 1, "option")]]);
        pause.shapes.insert(14, main.shapes[&14].clone());
        m.movies.insert("pause".into(), pause);
        m.movies.insert("main".into(), main);
        m.movies.insert("sky1".into(), sky);
        let cat = assets::Catalog::new(m);
        let d = Detail {
            context: 1, tick: 933, records: vec![], rng: vec![],
            state: None, state_phase: String::new(),
        };
        let at = (d.context, d.tick);
        let mut browser = Browser::default();
        let mut tree = Tree::default();
        tree.nodes = vec![
            node(0, None, 0, 0, true, 0),
            node(15, Some(0), 1, 3, true, 1),
            node(14, Some(1), 2, 1, false, 2),
            node(408, Some(0), 1, 13, true, 3),
            node(14, Some(3), 2, 1, false, 4),
            node(26, Some(0), 1, 525, true, 5),
            node(22, Some(5), 2, 1, false, 6),
        ];
        tree.nodes[5].frame = 2;
        tree.nodes[5].total = 50;
        browser.screen_sample = Some((at, Some(Arc::new(tree))));
        browser.blocked.insert(15);
        for (index, leaf, id) in [(2, false, 15), (4, false, 408), (6, false, 26), (6, true, 22)] {
            assert!(browser.reveal_hud(&cat, &d, index, leaf, 0.));
            assert!(browser.hud_tab && browser.open && !browser.sound_tab);
            assert_eq!(browser.hud.library.selected.unwrap().id, id);
        }
        let (w, sample) = browser.hud_sample(&cat.manifest.movies, &d).unwrap();
        browser.hud.library.rows(w, &sample);
        for word in ["pointing hand", "filter", "hud1"] {
            assert!(browser.hud.library.instances.iter().any(|r| r.search.contains(word)));
            assert!(browser.hud.library.symbols.iter().any(|r| r.search.contains(word)));
        }
        assert!(browser.hud.library.instances.iter().any(|r| {
            r.selection.id == 26 && r.search.contains("2/50")
        }));
        assert!(browser.hud.blocked.is_empty());
        browser.hud.blocked.insert(15);

        let mut level = World::default();
        level.stage.push(vec![placement(99, 2, "sky")]);
        let mut tree = Tree::default();
        tree.nodes = vec![
            node(0, None, 0, 0, true, 0),
            node(99, Some(0), 1, 2, true, 1),
            node(15, Some(1), 2, 1, true, 2),
        ];
        browser.sample = Some(Arc::new(Sample {
            at, plan: Plan::build(&level, &tree, &[]), tree,
            legacy: false, status: "",
        }));
        assert!(browser.reveal_placement(&level, &cat, 2, false, 0.));
        assert!(!browser.hud_tab && browser.sky_selected);
        assert_eq!(browser.sky.library.selected.unwrap().key, Some(2));
        assert!(browser.sky.blocked.is_empty());
        assert!(browser.blocked.contains(&15) && browser.hud.blocked.contains(&15));

        let (w, empty) = browser.pause_sample(&cat.manifest.movies, &d).unwrap();
        browser.pause.library.rows(w, &empty);
        assert!(empty.tree.nodes.is_empty());
        assert!(browser.pause.library.symbols.iter().any(|r| r.search.contains("option")));
        let paused = Detail { context: 4, tick: 8, ..d.clone() };
        let mut tree = Tree::default();
        tree.nodes = vec![
            node(0, None, 0, 0, true, 0),
            node(15, Some(0), 1, 4, true, 1),
            node(14, Some(1), 2, 1, false, 2),
        ];
        browser.screen_sample = Some(((4, 8), Some(Arc::new(tree))));
        assert!(browser.reveal_hud(&cat, &paused, 2, true, 0.));
        assert!(browser.hud_tab && browser.pause_selected && browser.pause.blocked.is_empty());
        assert_eq!(browser.pause.library.selected.unwrap().id, 14);
        let (w, sample) = browser.pause_sample(&cat.manifest.movies, &paused).unwrap();
        browser.pause.library.rows(w, &sample);
        assert_eq!(browser.pause.library.instances.len(), 2);
    }

    #[test]
    fn art_filter_is_scoped_to_the_movie_and_each_rows_own_checkbox() {
        let mut browser = Browser::default();
        browser.enter_scene("level4");
        let checked = Selection { id: 7, key: Some(8) };
        let unchecked = Selection { id: 8, key: Some(7) };
        let filter = &mut browser.library.visibility;
        filter.capture(false, [Check::Symbol(7), Check::Placement(7)]);
        assert!(!filter.includes(&checked.check()));
        assert!(filter.includes(&unchecked.check()));
        assert!(filter.includes(&Selection { id: 7, key: None }.check()));
        assert!(!filter.includes(&Selection { id: 8, key: None }.check()));
        assert!(!browser.sky.library.visibility.active());
        assert!(!browser.pause.library.visibility.active());
        assert!(!browser.hud.library.visibility.active());
        browser.enter_scene("level5");
        assert!(!browser.library.visibility.active());
    }

    #[test]
    fn hiding_a_symbol_keeps_the_row_and_arrow_navigation_in_the_filtered_list() {
        let mut w = World::default();
        for id in 17..=19 {
            w.clips.insert(id, vec![vec![]; 2]);
        }
        let sample = Sample {
            at: (1, 1),
            tree: Tree::default(),
            legacy: false,
            plan: Plan::default(),
            status: "",
        };
        let mut browser = Browser::default();
        browser.blocked.insert(18);
        browser.library.visibility.capture(true, [Check::Symbol(18)]);
        let ctx = egui::Context::default();
        let frame = |browser: &mut Browser, events| {
            let mut x = 0.;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(520., 800.))),
                    focused: true,
                    events,
                    ..Default::default()
                },
                |ui| {
                    x = ui.max_rect().left() + ui.spacing().interact_size.y * 0.5;
                    browser.objects(ui, &w, &sample);
                },
            );
            out.textures_delta.clear();
            (x, out)
        };
        let (x, out) = frame(&mut browser, vec![]);
        let pos = out.shapes.iter().find_map(|s| {
            let egui::Shape::Text(t) = &s.shape else { return None };
            t.galley.text().starts_with("Sprite #17").then(|| {
                Pos2::new(x, t.visual_bounding_rect().center().y)
            })
        }).unwrap();
        for pressed in [true, false] {
            frame(&mut browser, vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        assert!(browser.blocked.contains(&17));
        assert_eq!(browser.library.selected.unwrap().id, 17);
        frame(&mut browser, vec![egui::Event::Key {
            key: egui::Key::ArrowDown,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert_eq!(browser.library.selected.unwrap().id, 19);
        browser.library.query = "no matching artwork".into();
        browser.art_shortcut("art_hide");
        frame(&mut browser, vec![]);
        browser.library.query.clear();
        frame(&mut browser, vec![]);
        assert!(!browser.blocked.contains(&19));
    }

    #[test]
    fn row_menu_changes_the_symbol_and_keeps_individual_placements() {
        use egui::{Event, PointerButton};
        let mut w = World::default();
        w.clips.insert(69, vec![vec![]; 28]);
        let tree = Tree::read(&[serde_json::json!({
            "event":"display_tree", "flags":1, "first":0,
            "nodes":include_str!("nodes.txt").lines().next().unwrap()
        })])
        .unwrap()
        .unwrap();
        let sample = Sample {
            at: (1, 1),
            tree,
            legacy: false,
            plan: Plan::default(),
            status: "",
        };
        let mut browser = Browser::default();
        browser.library.placements = true;
        browser.library.query = "#69".into();
        // Two instances of the same sprite, one already hidden.
        let key = sample.tree.nodes[4].key;
        browser.hidden.insert(key);
        let ctx = egui::Context::default();
        let frame = |browser: &mut Browser, events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(520., 800.))),
                    events,
                    ..Default::default()
                },
                |ui| browser.objects(ui, &w, &sample),
            );
            out.textures_delta.clear();
            out
        };
        let click = |browser: &mut Browser, label: &str, button| {
            let out = frame(browser, vec![]);
            let pos = out.shapes.iter().find_map(|s| {
                let egui::Shape::Text(t) = &s.shape else { return None };
                (t.galley.text().trim().starts_with(label))
                    .then(|| t.visual_bounding_rect().center())
            }).unwrap_or_else(|| panic!("Missing {label}"));
            let event = |pressed| Event::PointerButton {
                pos, button, pressed, modifiers: egui::Modifiers::NONE,
            };
            frame(browser, vec![Event::PointerMoved(pos), event(true)]);
            frame(browser, vec![event(false)]);
        };
        for disable in [true, false] {
            click(&mut browser, "Sprite #69", PointerButton::Secondary);
            frame(&mut browser, vec![]);
            click(&mut browser, "Disable all of this type", PointerButton::Primary);
            let visible = allowed(&sample.tree, &browser.hidden, &browser.blocked);
            assert!(visible[3] && !visible[4] && !visible[5]);
            assert_eq!(visible[8], !disable);
            assert_eq!(browser.hidden, BTreeSet::from([key]));
            assert!(browser.library.selected.is_none());
            // The other tab must see the same check state.
            browser.library.placements = false;
        }
    }

    #[test]
    fn independent_preview_clamps_loops_and_steps() {
        let mut p = Player::default();
        p.play(1., 28);
        p.advance(1.25, 28);
        assert_eq!(p.frame, 7);
        p.seek(8);
        p.advance(2., 28);
        assert_eq!(p.frame, 8);
        p.speed = 0.5;
        p.play(2., 28);
        p.advance(3., 28);
        assert_eq!(p.frame, 23);
        p.advance(4., 28);
        assert_eq!(p.frame, 10);
        p.repeat = false;
        p.advance(6., 28);
        assert!(!p.playing && p.frame == 27);
        p.play(7., 28);
        assert_eq!(p.frame, 0);
        p.step(false, 28);
        assert!(!p.playing && p.frame == 0);
        p.repeat = true;
        p.step(false, 28);
        assert_eq!(p.frame, 27);
        p.step(true, 28);
        assert_eq!(p.frame, 0);
        p.seek(27);
        p.repeat = false;
        p.step(true, 28);
        assert_eq!(p.frame, 27);
    }
    #[test]
    fn named_and_unnamed_placements_are_separate_from_symbol_toggles() {
        let w:World=serde_json::from_value(serde_json::json!({
            "items":[{"depth":19,"id":11,"name":"floor_plate","transform":[1.,0.,0.,1.,0.,0.],"tint":{"multiplier":[1.,1.,1.,1.],"offset":[0.,0.,0.,0.]},"mask":0}],
            "clips":{"11":[[],[]],"12":[[]]},"shapes":{},"rect":[0.,0.,1.,1.],"omitted":0
        })).unwrap();
        let mut lib = Library::default();
        let sample = Sample {
            at: (1, 1),
            tree: Tree::default(),
            legacy: false,
            plan: Plan::default(),
            status: "",
        };
        lib.rows(&w, &sample);
        assert_eq!(lib.symbols.len(), 2);
        assert!(lib.symbols[0].search.contains("floor_plate"));
        assert!(lib.symbols[1].search.contains("#12"));
        let mut all = BTreeSet::new();
        let mut one = BTreeSet::new();
        let a = Selection {
            id: 11,
            key: Some(22),
        };
        set_allowed(&mut all, &mut one, a, false);
        set_allowed(&mut all, &mut one, lib.symbols[0].selection, false);
        set_allowed(&mut all, &mut one, a, true);
        assert!(one.is_empty() && all.contains(&11));
    }
}
