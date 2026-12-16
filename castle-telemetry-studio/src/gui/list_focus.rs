//! Route one navigation event to one explicitly selected list. The owner
//! survives virtual scrolling, but expires when its list stops rendering.
use super::*;
use std::{fmt::Debug, hash::Hash};

#[derive(Clone, Default)]
struct Focus {
    scope: Option<egui::Id>,
    owner: Option<egui::Id>,
    seen: u64,
    movement: isize,
}

fn state<T>(ctx: &egui::Context, f: impl FnOnce(&mut Focus) -> T) -> T {
    ctx.data_mut(|d| {
        f(d.get_temp_mut_or_insert_with(egui::Id::unique("studio-selected-list"), Focus::default))
    })
}

pub(super) fn claim(ctx: &egui::Context, id: impl Hash + Debug) {
    let now = ctx.cumulative_pass_nr();
    state(ctx, |s| {
        s.owner = Some(egui::Id::unique(id));
        s.seen = now;
        s.movement = 0;
    });
}

fn keys(ctx: &egui::Context, up: Option<&str>, down: Option<&str>) -> isize {
    if ctx.text_edit_focused() || egui::Popup::is_any_open(ctx) {
        return 0;
    }
    ctx.input_mut(|i| {
        let mut movement = 0_isize;
        if i.focused {
            i.events.retain(|event| {
                if let egui::Event::Key { key, modifiers, pressed: true, .. } = event {
                    let chord = preferences::chord(*key, *modifiers);
                    if Some(chord.as_str()) == up {
                        movement = movement.saturating_sub(1);
                        return false;
                    }
                    if Some(chord.as_str()) == down {
                        movement = movement.saturating_add(1);
                        return false;
                    }
                }
                true
            });
        }
        movement
    })
}

pub(super) fn begin(ctx: &egui::Context, app: &App) {
    // Don't send a key through a dialog to a still-visible background list,
    // or between recording tabs that happen to use the same widget IDs.
    let scope = egui::Id::unique((
        app.info.as_ref().map(Arc::as_ptr),
        app.context,
        app.prefs.open,
        app.log_browser.is_open(),
        app.split.is_some(),
        app.recorder.open,
        app.guide.is_some(),
        app.artwork_notice.is_some(),
        app.show_help,
        app.pack_form.is_some(),
    ));
    let now = ctx.cumulative_pass_nr();
    let active = state(ctx, |s| {
        if s.scope.is_some_and(|previous| previous != scope) || now.saturating_sub(s.seen) > 1 {
            s.owner = None;
        }
        s.scope = Some(scope);
        s.movement = 0;
        s.owner.is_some()
    });
    if !active || app.prefs.listen.is_some() || app.updates.working() || app.show_help {
        return;
    }
    #[cfg(windows)]
    if app.updates.reviewing_update() {
        return;
    }
    // Retain the original profile keys so existing remaps and unbindings
    // work in all lists, including when the Art panel is closed.
    let binding = |key: &str| app.settings.ui.bindings.get(key).map(String::as_str);
    let movement = keys(ctx, binding("art_up"), binding("art_down"));
    state(ctx, |s| s.movement = movement);
}

pub(super) fn step(ctx: &egui::Context, id: impl Hash + Debug) -> isize {
    let now = ctx.cumulative_pass_nr();
    state(ctx, |s| {
        if s.owner != Some(egui::Id::unique(id)) {
            return Some(0);
        }
        s.seen = now;
        s.scope.map(|_| std::mem::take(&mut s.movement))
    })
    // Standalone list views without Studio's main shortcut dispatcher.
    .unwrap_or_else(|| keys(ctx, Some("Up"), Some("Down")))
}

pub(super) fn moved(
    ctx: &egui::Context,
    id: impl Hash + Debug,
    selected: Option<usize>,
    len: usize,
) -> Option<usize> {
    let delta = step(ctx, id);
    let current = selected.filter(|&i| i < len)?;
    let next = current.saturating_add_signed(delta).min(len - 1);
    (current != next).then_some(next)
}

pub(super) fn reveal(position: usize, pitch: f32, offset: f32, height: f32) -> f32 {
    let top = position as f32 * pitch;
    offset.min(top).max(top + pitch - height.max(pitch))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pass(ctx: &egui::Context, keys: &[egui::Key], mut draw: impl FnMut(&mut egui::Ui)) {
        let events = keys.iter().flat_map(|&key| {
            [true, false].map(|pressed| egui::Event::Key {
                key, pressed, repeat: false, physical_key: None,
                modifiers: egui::Modifiers::NONE,
            })
        }).collect();
        let mut out = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| draw(ui));
        out.textures_delta.clear();
    }

    #[test]
    fn remaps_work_without_the_art_panel_and_expire_with_the_list() {
        use egui::Key::{ArrowDown, ArrowUp, J};
        let ctx = egui::Context::default();
        let mut app = App::create(ctx.clone(), None, false);
        app.settings = Settings::profile_defaults();
        app.world.open = false;
        app.settings.ui.bindings.insert("art_down".into(), "J".into());
        app.settings.ui.bindings.remove("art_up");
        pass(&ctx, &[], |_| {
            begin(&ctx, &app);
            claim(&ctx, "inspect");
        });
        pass(&ctx, &[ArrowDown, ArrowUp, J, J], |_| {
            begin(&ctx, &app);
            app.shortcuts(&ctx);
            assert_eq!(step(&ctx, "level-art"), 0);
            assert_eq!(moved(&ctx, "inspect", Some(1), 7), Some(3));
            assert_eq!(step(&ctx, "inspect"), 0);
            assert!(ctx.input(|i| i.key_pressed(ArrowDown) && i.key_pressed(ArrowUp)));
        });
        pass(&ctx, &[], |_| begin(&ctx, &app));
        pass(&ctx, &[J], |_| {
            begin(&ctx, &app);
            assert_eq!(step(&ctx, "inspect"), 0);
            claim(&ctx, "inspect");
        });
        app.context += 1;
        pass(&ctx, &[J], |_| {
            begin(&ctx, &app);
            assert_eq!(step(&ctx, "inspect"), 0);
        });
    }

    #[test]
    fn text_fields_popups_and_rebinding_take_priority_over_the_list() {
        let ctx = egui::Context::default();
        let mut app = App::create(ctx.clone(), None, false);
        app.settings = Settings::profile_defaults();
        let mut text = String::new();
        pass(&ctx, &[], |ui| {
            begin(&ctx, &app);
            claim(&ctx, "test");
            ui.text_edit_singleline(&mut text).request_focus();
        });
        pass(&ctx, &[egui::Key::ArrowDown], |ui| {
            assert!(ctx.text_edit_focused());
            begin(&ctx, &app);
            assert_eq!(step(&ctx, "test"), 0);
            assert!(ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)));
            ui.text_edit_singleline(&mut text).surrender_focus();
        });
        pass(&ctx, &[egui::Key::ArrowDown], |_| {
            egui::Popup::open_id(&ctx, egui::Id::unique("test-popup"));
            begin(&ctx, &app);
            assert_eq!(step(&ctx, "test"), 0);
            assert!(ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)));
            egui::Popup::close_all(&ctx);
        });
        app.prefs.open = true;
        app.prefs.listen = Some("art_up".into());
        pass(&ctx, &[], |_| {
            begin(&ctx, &app);
            claim(&ctx, "command-list");
        });
        pass(&ctx, &[egui::Key::ArrowDown], |_| {
            begin(&ctx, &app);
            app.shortcuts(&ctx);
            assert_eq!(step(&ctx, "command-list"), 0);
            assert_eq!(app.settings.ui.bindings.get("art_up").unwrap(), "Down");
        });
    }
}
