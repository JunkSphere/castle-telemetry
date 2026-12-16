//! Bind MAIN's own HUD fields to observations from this tick only.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Name,
    Gold,
    Level,
    Tally,
}

struct Field {
    #[cfg(test)]
    slot: u64,
    kind: Kind,
    shadow: bool,
}

// A tally and its successors can reuse the same EditText IDs for
// entirely different stats. Identify the layout only, never a data source.
fn tally_field(clip: &str, label: &str, parent: u16, symbol: u16, depth: i32) -> bool {
    if !ownership::tally_clip(clip) {
        return false;
    }
    if !label.is_empty() {
        return label.starts_with("score_") && label.ends_with("_text");
    }
    // Verified pre-0.7.4 layouts. Vanilla #63 and Troll Mod #64 / #433
    // use three centred 24 px fields placed at depths 19, 20 and 21.
    matches!(
        (clip, parent, symbol, depth),
        ("tally", 63, 60, 19)
            | ("tally", 63, 61, 20)
            | ("tally", 63, 62, 21)
            | ("tally", 64, 61, 19)
            | ("tally", 64, 62, 20)
            | ("tally", 64, 63, 21)
            | ("tally2", 433, 61, 19)
            | ("tally2", 433, 62, 20)
            | ("tally2", 433, 63, 21)
    )
}

// The old artwork exporter omitted unrenderable numeric EditText leaves
// from the symbol library. The screen tree still contains their placements.
// Accept those legacy IDs only under their exact MAIN paths and depths.
fn field(w: &World, tree: &Tree, node: &Node) -> Option<Field> {
    if node.clip || !node.visible {
        return None;
    }
    let parent = |n: &Node| tree.nodes.get(n.parent?);
    let label = |n: &Node| name(w, tree, n);
    let p = parent(node)?;
    let key = label(node);
    let depth = node.depth.checked_add(16384)?;
    let (stats, kind, shadow) = match label(p) {
        "textstuff" if matches!(key, "gamertag" | "gamertagbg") => {
            (parent(p)?, Kind::Name, key == "gamertagbg")
        }
        "goldtext" if label(parent(p)?) == "gold" => {
            let shadow = match key {
                "gold" => false,
                "goldbg" => true,
                "" if matches!(
                    (p.symbol, node.symbol, depth),
                    (270, 268, 1) | (233, 231, 1)
                ) =>
                {
                    true
                }
                "" if matches!(
                    (p.symbol, node.symbol, depth),
                    (270, 269, 2) | (233, 232, 2)
                ) =>
                {
                    false
                }
                _ => return None,
            };
            (parent(parent(p)?)?, Kind::Gold, shadow)
        }
        "stats"
            if key == "level"
                || (key.is_empty()
                    && matches!(
                        (p.symbol, node.symbol, depth),
                        (277, 276, 86) | (240, 239, 86)
                    )) =>
        {
            (p, Kind::Level, false)
        }
        clip if tally_field(clip, key, p.symbol, node.symbol, depth) => (p, Kind::Tally, false),
        _ => return None,
    };
    let hud = parent(stats)?;
    if (kind != Kind::Tally && label(stats) != "stats") || hud.parent != Some(0) || !hud.clip {
        return None;
    }
    // The screen root doubles as the tree's transform anchor. Its children
    // belong to MAIN's stage, never to a level's game clip.
    let stage = w
        .stage
        .get(usize::from(tree.nodes[0].frame.checked_sub(1)?))?;
    let placement = stage
        .iter()
        .find(|p| p.id == hud.symbol && i32::from(p.depth) - 16384 == hud.depth)?;
    let _slot = match placement.name.as_str() {
        "hud1" => 1,
        "hud2" => 2,
        "hud3" => 3,
        "hud4" => 4,
        _ => return None,
    };
    Some(Field {
        #[cfg(test)]
        slot: _slot,
        kind,
        shadow,
    })
}

impl Field {
    fn caption(&self, w: &World, n: &Node, mut observed: Caption) -> Caption {
        // New exports keep the authored metrics. These old MAIN defaults
        // are in the field's local pixels, before the sampled transform.
        let style = w.captions.get(&n.symbol).cloned().unwrap_or_else(|| {
            let mut field = artwork::FieldLabel {
                origin: [0., 0.],
                text: String::new(),
                height: 20.,
                align: 0,
                colour: [255; 4],
            };
            match self.kind {
                Kind::Gold => {
                    field.height = 15.;
                    field.origin = [0., 1.5];
                    field.colour = [255, 255, 204, 255];
                }
                Kind::Level => {
                    field.height = 13.;
                    field.origin = [7.3, 0.7];
                    field.align = 2;
                }
                Kind::Name => field.origin = [0., 2.275],
                Kind::Tally => {
                    field.height = 24.;
                    field.origin = [50.575, 1.425];
                    field.align = 2;
                }
            }
            if self.shadow {
                field.colour = [0, 0, 0, 255];
            }
            field
        });
        if !observed.direct {
            observed.text.clear();
        }
        observed.with_layout(&style, n, 1.)
    }
}

pub(super) fn populate(
    tree: &Tree,
    w: &World,
    lines: &mut BTreeMap<usize, Caption>,
) -> (f64, bool) {
    let mut bottom = 0_f64;
    let mut missing_tally = false;
    for (i, n) in tree.nodes.iter().enumerate() {
        let Some(field) = field(w, tree, n) else {
            continue;
        };
        // A HUD property can already hold the next value while this
        // text field still displays the previous one. Never copy it.
        let observation = lines.remove(&i);
        if field.kind == Kind::Tally && !observation.as_ref().is_some_and(|line| line.direct) {
            missing_tally = true;
        }
        let Some(observed) = observation else {
            continue;
        };
        let line = field.caption(w, n, observed);
        if !line.text.is_empty() {
            bottom = bottom.max(line.at[1] + line.size);
        }
        lines.insert(i, line);
    }
    (bottom, missing_tally)
}

// The overlay is part of the player's animation, separate from the MAIN
// HUD and Studio's labels. Use only a visible native field and the owning
// player's current stage. Never copy values from inventory or player names.
pub(super) fn player_field(
    w: &World,
    tree: &Tree,
    node: &Node,
    line: Caption,
    opacity: f32,
) -> Option<Caption> {
    if !line.direct || line.text.is_empty() || !node.visible || opacity <= 0. {
        return None;
    }
    let root = tree.nodes.first()?;
    let stage = w.stage.get(usize::from(root.frame.checked_sub(1)?))?;
    let parent = |n: &Node| tree.nodes.get(n.parent?);
    let on_stage = |top: &Node| {
        top.parent == Some(0)
            && stage.iter().any(|p| {
                p.name == "overlay" && p.id == top.symbol && i32::from(p.depth) - 16384 == top.depth
            })
    };
    // Some exports omit the empty item counter's EditText metadata.
    // Its three known placements still identify it on the wheel.
    let icon = parent(node)?;
    if icon.symbol == 305
        && name(w, tree, icon) == "icon"
        && name(w, tree, parent(icon)?) == "itemselect"
        && on_stage(parent(parent(icon)?)?)
        && matches!(
            (icon.frame, node.symbol, node.depth.checked_add(16384)?),
            (8, 297, 2) | (9, 302, 6) | (11, 304, 2)
        )
    {
        let legacy = artwork::FieldLabel {
            text: String::new(),
            origin: [0., 1.875],
            height: 32.,
            align: 0,
            colour: [0, 0, 0, 255],
        };
        return Some(line.with_layout(
            w.captions.get(&node.symbol).unwrap_or(&legacy),
            node,
            opacity,
        ));
    }
    // Check every parent and depth on the current frame. Matching just
    // one symbol ID can pick another actor's field or a nested movie.
    let field = w.captions.get(&node.symbol)?;
    let mut child = node;
    while child.parent? != 0 {
        let clip = parent(child)?;
        w.paint_info(Some(clip.symbol), clip.frame, child.depth, child.symbol)?;
        child = clip;
    }
    on_stage(child).then(|| line.with_layout(field, node, opacity))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn score_layout_requires_a_named_tally_or_an_exact_legacy_placement() {
        assert!(tally_field("tally3", "score_bonus_text", 500, 40, 16));
        assert!(tally_field("tally", "", 63, 60, 19));
        assert!(tally_field("tally2", "", 433, 62, 20));
        assert!(!tally_field("tally2", "", 433, 62, 19));
        assert!(!tally_field("tally", "", 433, 62, 20));
        assert!(!tally_field("menu", "score_bonus_text", 500, 40, 16));
        assert!(!tally_field("tally2", "exp_text", 433, 62, 20));
    }

    #[test]
    #[ignore = "requires CT_TALLY_SESSION pointing to the 194922 Troll Mod recording"]
    fn both_tallies_use_only_live_field_values() {
        let path = std::env::var_os("CT_TALLY_SESSION").unwrap();
        let mut session = session::Session::open(std::path::Path::new(&path), |_| {}).unwrap();
        let info = session.info.clone();
        let cat = info.assets.as_deref().unwrap();
        let ctx = egui::Context::default();
        let mut browser = Browser::default();
        let settings = Settings::default();
        for (tick, count) in [(18143, 1), (18159, 2), (18168, 3), (18290, 3)] {
            let i = info
                .ticks
                .iter()
                .position(|t| t.context == 10 && t.tick == tick)
                .unwrap();
            let mut d = session.detail(i).unwrap();
            let tree = Tree::read_stream(&d.records, "screen_tree")
                .unwrap()
                .unwrap();
            let (_, stem, w) = dictionary(&cat.manifest.movies, &tree, 0, false, None).unwrap();
            assert_eq!(stem, "main");
            let ids: Vec<_> = tree
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, n)| {
                    field(w, &tree, n).is_some_and(|f| f.slot == 1 && f.kind == Kind::Tally)
                })
                .map(|(i, _)| i)
                .collect();
            assert_eq!(ids.len(), count);
            let screen = browser.screen(&ctx, &d, Some(cat), &settings, None, true);
            assert!(screen.missing_tally);
            assert!(screen.captions.is_empty());
            assert!(screen.layers.iter().any(|layer| layer.reserve));
            // Inject only in this in-memory test copy. A stale script field
            // must not fill the old gap or override a direct zero/clear.
            let len = d.records.len();
            for (j, id) in ids.iter().enumerate() {
                d.records.push(
                    json!({"event":"display_text","tree":"screen_tree","node":id,
                    "native_text":(["0","007","9"][j]),"text":{"status":"ok","value":999}}),
                );
            }
            let full = browser.screen(&ctx, &d, Some(cat), &settings, None, true);
            assert!(!full.missing_tally);
            assert_eq!(full.captions.len(), count);
            for (j, line) in full.captions.iter().enumerate() {
                assert_eq!(line.text, ["0", "007", "9"][j]);
                assert!(line.direct);
                assert!(line.size > 0.);
                assert_eq!(line.style.unwrap().0, Align2::CENTER_TOP);
            }
            for (raw, missing) in [(json!(""), false), (Value::Null, true)] {
                d.records[len]["native_text"] = raw;
                let cleared = browser.screen(&ctx, &d, Some(cat), &settings, None, true);
                assert_eq!(cleared.missing_tally, missing);
                assert_eq!(cleared.captions[0].text, "");
            }
            d.records[len]
                .as_object_mut()
                .unwrap()
                .remove("native_text");
            let stale = browser.screen(&ctx, &d, Some(cat), &settings, None, true);
            assert!(stale.missing_tally);
            assert_eq!(stale.captions[0].text, "");
        }
    }

    #[test]
    #[ignore = "requires CT_HUD_SESSION pointing to the 192225 artwork recording"]
    fn recorded_hud_and_item_count() {
        let path = std::env::var_os("CT_HUD_SESSION").unwrap();
        let mut session = session::Session::open(std::path::Path::new(&path), |_| {}).unwrap();
        let info = session.info.clone();
        let cat = info.assets.as_deref().unwrap();
        let movies = &cat.manifest.movies;
        let ctx = egui::Context::default();
        let mut browser = Browser::default();
        let settings = Settings::default();
        for tick in [888, 4100] {
            let i = info
                .ticks
                .iter()
                .position(|t| t.context == 10 && t.tick == tick)
                .unwrap();
            let mut d = session.detail(i).unwrap();
            let t = Tree::read_stream(&d.records, "screen_tree")
                .unwrap()
                .unwrap();
            let (_, stem, w) = dictionary(movies, &t, 0, false, None).unwrap();
            assert_eq!(stem, "main");
            let mut lines = captions(&d.records, &t, "screen_tree", None);
            // This log has player_name from hud.gamertag but no
            // display observation for either the label or its shadow.
            assert!(
                d.records
                    .iter()
                    .any(|r| r["event"] == "player_name" && r["source"] == "hud")
            );
            assert_eq!(populate(&t, w, &mut lines), (0., false));
            let screen = browser.screen(&ctx, &d, Some(cat), &settings, None, true);
            assert!(screen.captions.is_empty());
            for k in [Kind::Gold, Kind::Level, Kind::Name] {
                let ids: Vec<_> = t
                    .nodes
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| field(w, &t, n).is_some_and(|f| f.kind == k && f.slot == 1))
                    .map(|(i, _)| i)
                    .collect();
                assert_eq!(ids.len(), if k == Kind::Level { 1 } else { 2 });
                for id in ids {
                    assert!(!lines.contains_key(&id));
                    let value = if k == Kind::Name { "Visible (1)" } else { "17" };
                    for (buffer, expected) in
                        [(json!(value), value), (json!(""), ""), (Value::Null, "")]
                    {
                        d.records.push(json!({"event":"display_text","tree":"screen_tree","node":id,
                            "native_text":buffer, "text":{"status":"ok","string_status":1,"value":"stale"}}));
                        let direct = browser.screen(&ctx, &d, Some(cat), &settings, None, true);
                        assert_eq!(direct.captions.len(), 1);
                        assert_eq!(direct.captions[0].text, expected);
                        assert!(direct.captions[0].size > 0.);
                        d.records.pop();
                    }
                }
            }
            if tick == 888 {
                let tree = Tree::read(&d.records).unwrap().unwrap();
                let player = d
                    .records
                    .iter()
                    .find(|r| r["event"] == "entity" && r["role"] == "player" && r["slot"] == 1)
                    .unwrap();
                let key = ownership::actor_key(player).unwrap();
                let base = tree
                    .nodes
                    .iter()
                    .position(|n| (n.life, n.depth) == key)
                    .unwrap();
                assert!(dictionary(movies, &tree, base, false, Some("@player")).is_some());
                // The old log contains inventory, but no displayed value.
                assert_eq!(session::property(player, "beefies"), Some(9.));
                let mut before = Rendered::default();
                browser.draw_external(&ctx, &d, cat, &tree, &settings, &mut before);
                assert!(before.captions.is_empty());
                for (value, expected) in [(0, "0"), (7, "7")] {
                    d.records.push(json!({"event":"display_text","tree":"display_tree","node":627,"native_text":expected,"numeric_text":value}));
                    let mut rendered = Rendered::default();
                    browser.draw_external(&ctx, &d, cat, &tree, &settings, &mut rendered);
                    assert_eq!(
                        rendered
                            .captions
                            .iter()
                            .filter(|line| line.text == expected)
                            .count(),
                        1
                    );
                    d.records.pop();
                }
            }
        }
    }
}
