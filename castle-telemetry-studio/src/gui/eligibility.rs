//! Explain non-spatial damage gates from per-invocation measurements.
//! Nothing here invokes a game function, rolls RNG or mutates a recording.
use super::*;
#[derive(Clone, Copy, PartialEq, Debug)]
enum Verdict {
    Pass,
    Block,
    Force,
    Maybe,
    Unknown,
}
use Verdict::*;
impl Verdict {
    fn badge(self) -> (&'static str, Color32) {
        match self {
            Pass => ("Eligible", Color32::from_rgb(103, 220, 175)),
            Block => ("Blocked", Color32::from_rgb(255, 134, 116)),
            Force => ("Juggle only", Color32::from_rgb(147, 195, 255)),
            Maybe => ("Conditional", Color32::from_rgb(244, 198, 105)),
            Unknown => ("Unknown", Color32::from_gray(168)),
        }
    }
}
type Decision = (Verdict, &'static str);
fn attack(call: &Value) -> Option<(i32, i32)> {
    let a = &call["hit_state"]["attacker"];
    let read = |v: &Value| v.as_i64().and_then(|i| i32::try_from(i).ok());
    Some((read(&a["punch_group"])?, read(&a["punch_num"])?))
}
fn air((g, n): (i32, i32)) -> Decision {
    match (g, n) {
        (200 | 201, 2) | (4, 2 | 3) => (
            Force,
            "Air branch calls f_CallJuggle1 without direct damage",
        ),
        (4, _) => (Block, "No direct damage in this airborne branch"),
        (200 | 201, _) | (2, 3) | (300, _) => (Pass, "Air branch permits damage"),
        (_, n) if n < 3 => (Pass, "Air branch permits damage"),
        _ => (
            Block,
            "Air branch has no direct damage for this punch number",
        ),
    }
}
fn bool_at(call: &Value, key: &str, bit: u32) -> Option<bool> {
    let side = if bit < 10 { "attacker" } else { "target" };
    let h = &call["hit_state"];
    let v = &h[side][key];
    if let Some(x) = v.as_f64() {
        Some(x != 0.)
    } else if h["absent"].as_u64().unwrap_or_default() & (1 << bit) != 0 {
        Some(false)
    } else {
        v.as_bool()
    }
}
pub(super) fn splash(call: &Value) -> bool {
    call["name"] == "f_MeleeCheckHit" && bool_at(call, "splashattack", 4) == Some(true)
}
pub(super) fn label(call: &Value, base: &str, rules: bool) -> String {
    let mut name = if splash(call) {
        "Splash".to_owned()
    } else if call["name"] == "f_MeleeCheckHit"
        && let Some(pair) = attack(call)
    {
        let (g, n) = pair;
        let hint = if rules {
            match air(pair).0 {
                Block => " · Air blocked",
                Force => " · Air juggle only",
                _ => "",
            }
        } else {
            ""
        };
        format!("punch{g}_{n}{hint}")
    } else {
        base.to_string()
    };
    if bool_at(call, "hitnohit", 2) == Some(true) {
        name.push_str(" · hitnohit")
    }
    if bool_at(call, "unblockable", 5) == Some(true) {
        name.push_str(" · unblockable")
    }
    name
}
fn check(c: &Value) -> Option<Decision> {
    let h = &c["hit_state"];
    let a = &h["attacker"];
    let t = &h["target"];
    let b = |k, i| bool_at(c, k, i);
    let target = |k: &str| t[k].as_f64();
    let kind = c["name"].as_str()?;
    if kind == "f_ProjectileHit" {
        return Some((
            Maybe,
            "Shot loops over candidates internally. See player and enemy rules below.",
        ));
    }
    if kind == "f_MeleeCheckHit" && !b("alive", 10)? {
        return Some((Block, "Target is not alive"));
    }
    if target("invincible_timer").is_some_and(|x| x > 0.) {
        return Some((
            Block,
            "Positive invincible_timer stops standard damage, even with hitnohit",
        ));
    }
    if kind == "f_FireBurnHit" {
        if target("health")? <= 0. {
            return Some((Block, "No remaining health"));
        }
        if target("fire_timer")? > 0. {
            return Some((Block, "Fire timer still active"));
        }
    }
    if kind == "f_MagicExplosionCheckHit" || kind == "f_ExplosionCheckHit" {
        if b("nohit", 12)? {
            return Some((Block, "nohit prevents this explosion"));
        }
        if kind == "f_MagicExplosionCheckHit" {
            if target("body_y")? <= -100. {
                return Some((Block, "Magic requires body_y above −100"));
            }
        } else {
            if target("body_y")? <= -80. {
                return Some((Block, "Blast requires body_y above −80"));
            }
            if b("owner_is_target", 8)? || b("victim_is_target", 9)? {
                return Some((Block, "Blast excludes owner or original victim"));
            }
            if c["hazard"]["body_offset_y"].as_f64()? < -60. {
                return Some((Block, "Explosion body is above its permitted band"));
            }
        }
    }
    if target("health").is_some_and(|x| x <= 0.) {
        return Some((
            Block,
            "Zero HP available to lose. Impact or juggle can still occur.",
        ));
    }
    if kind != "f_MeleeCheckHit" {
        return match kind {
            "f_StompCheckHit"
            | "f_FireBurnHit"
            | "f_MagicExplosionCheckHit"
            | "f_ExplosionCheckHit" => {
                target("invincible_timer")?;
                Some((
                    Pass,
                    if matches!(kind, "f_FireBurnHit" | "f_StompCheckHit") {
                        "No nohit gate on this path. Damage timer checked separately."
                    } else {
                        "Non-spatial explosion checks passed"
                    },
                ))
            }
            _ => None,
        };
    }
    let splash = b("splashattack", 4)?;
    if splash && target("toss_clock")? > 0. {
        return Some((Block, "Splash cannot hit while toss_clock is positive"));
    }
    let jump = b("jumping", 11)?;
    let normal =
        !jump && (!b("nohit", 12)? || b("hitnohit", 2)? || b("stomping", 3)? && b("onground", 13)?);
    if !normal {
        if target("body_y")? >= 0. {
            return Some((Block, "Normal gate closed and body_y is not negative"));
        }
        if a["invincible_timer"].as_f64().is_some_and(|x| x > 0.) {
            return Some((Block, "Attacker timer closes the air branch"));
        }
        let r = air(attack(c)?);
        if r.0 == Block {
            return Some(r);
        }
        a["invincible_timer"].as_f64()?;
        target("invincible_timer")?;
        if b("uniquehit", 19) == Some(true) {
            return Some((Maybe, "A unique hit handler may intercept this attack"));
        }
        return Some(r);
    }
    target("invincible_timer")?;
    let (g, n) = attack(c)?;
    if b("uniquehit", 19) == Some(true) {
        return Some((Maybe, "Custom hit handler may intercept before damage"));
    }
    if !b("unblockable", 5)? && !b("frozen", 18)? {
        if b("blocking", 17)? {
            return Some(if splash {
                (Maybe, "Splash block depends on the live level")
            } else {
                (Block, "Target is blocking")
            });
        }
        let odds = if a["body_y"].as_f64()? < 0. {
            "air_block_odds"
        } else {
            "full_block_odds"
        };
        if target(odds).is_some_and(|n| n > 0.) {
            return Some((Maybe, "A random block is possible"));
        }
    }
    match (g, n) {
        (6, 2) | (6, 4..) | (200 | 201, 5..) => {
            Some((Block, "No direct damage case in the normal branch"))
        }
        (1 | 200 | 201, 1) => Some((
            Maybe,
            "Jab, block or damage-chain handling can change the outcome",
        )),
        _ => Some((
            Pass,
            if b("nohit", 12) == Some(true) {
                "Normal path bypasses nohit. Invincibility still applies."
            } else {
                "Normal path open. Height alone does not select the air branch."
            },
        )),
    }
}
fn same(a: &Value, b: &Value) -> bool {
    if let (Some(x), Some(y)) = (
        a["uid"].as_u64().filter(|x| *x != 0),
        b["uid"].as_u64().filter(|x| *x != 0),
    ) {
        return x == y;
    }
    a["object"].as_str().is_some_and(|s| s != "0x00000000")
        && a["object"] == b["object"]
        && a["allocation_cookie"].as_u64().is_some_and(|c| c > 0)
        && a["allocation_cookie"] == b["allocation_cookie"]
}
// A slot can be reused before the tick ends. Group only explicit call links
// from this tick. A return value by itself never supplies a target.
#[derive(Default)]
struct ProjectileCheck<'a> {
    contacts: Vec<&'a Value>,
    returned: Option<bool>,
}

fn projectile_checks(detail: &Detail) -> BTreeMap<u64, ProjectileCheck<'_>> {
    let mut checks = BTreeMap::new();
    for row in &detail.records {
        let event = row["event"].as_str();
        if !matches!(event, Some("call_enter" | "call_exit" | "projectile_contact"))
            || row["context"] != detail.context || row["tick"] != detail.tick
        {
            continue;
        }
        let key = if event == Some("projectile_contact") { "parent_call_id" } else { "call_id" };
        let Some(id) = row[key].as_u64().filter(|&id| id != 0) else { continue };
        if event == Some("call_enter") && row["name"] == "f_ProjectileHit" {
            checks.insert(id, ProjectileCheck::default());
        } else if let Some(check) = checks.get_mut(&id) {
            match event {
                Some("projectile_contact") => check.contacts.push(row),
                Some("call_exit") => check.returned = row["return"]["value"].as_bool(),
                _ => {}
            }
        }
    }
    for check in checks.values_mut() {
        check.contacts.sort_by_key(|row| row["ordinal"].as_u64().unwrap_or(u64::MAX));
    }
    checks
}

fn contact_actor(ui: &mut egui::Ui, actors: &[Actor<'_>], id: &Value, chosen: &mut Option<Identity>) {
    let Some(uid) = id.as_u64().filter(|&uid| uid != 0) else {
        ui.weak(i18n::tr("Unknown"));
        return;
    };
    if let Some(actor) = actors.iter().find(|a| a.record["uid"] == uid) {
        if ui.link(format!("UID {uid}")).on_hover_text(actor.name()).clicked() {
            *chosen = Some(actor.id);
        }
    } else {
        ui.monospace(format!("UID {uid}"));
    }
}

fn measured(c: &Value, d: &Detail) -> String {
    let Some(cid) = c["call_id"].as_u64().filter(|id| *id != 0) else {
        return String::new();
    };
    let mut parents = BTreeSet::from([cid]);
    let mut hits = BTreeMap::new();
    let mut result = Vec::new();
    for e in &d.records {
        if e["event"] == "call_enter"
            && e["parent_call_id"]
                .as_u64()
                .is_some_and(|k| parents.contains(&k))
            && let Some(id) = e["call_id"].as_u64()
        {
            parents.insert(id);
            if e["name"] == "f_Damage"
                && (c["name"] == "f_ProjectileHit" || same(&c["args"][1], &e["args"][0]))
            {
                hits.insert(id, e);
            }
        }
        if e["event"] == "call_exit"
            && let Some(id) = e["call_id"].as_u64()
            && let Some(hit) = hits.remove(&id)
        {
            let uid = hit["args"][0]["uid"].as_u64().unwrap_or(0);
            result.push(
                match (
                    hit["hp_before"]["value"].as_f64(),
                    e["hp_after"]["value"].as_f64(),
                ) {
                    (Some(a), Some(b)) => format!("#{uid}  HP {a} → {b}"),
                    _ => format!("f_Damage #{uid} · HP unavailable"),
                },
            );
        }
    }
    if result.is_empty() {
        return "No linked HP measurement".into();
    }
    result.join("   ")
}
fn who(ui: &mut egui::Ui, actors: &[Actor<'_>], arg: &Value, chosen: &mut Option<Identity>) {
    if let Some(actor) = actors.iter().find(|a| same(a.record, arg)) {
        if ui
            .link(actor.name())
            .on_hover_text(crate::gui::i18n::tr("Inspect this actor"))
            .clicked()
        {
            *chosen = Some(actor.id);
        }
    } else if let Some(n) = arg["uid"].as_u64().filter(|x| *x != 0) {
        ui.monospace(format!("#{n}"));
    } else {
        ui.monospace(arg["object"].as_str().unwrap_or("—"));
    }
}
#[derive(Default)]
pub(super) struct Panel {
    pub open: bool,

    pub focus: Option<(u32, u64, u64)>,
}
fn adjacent_checks(ticks: &[u64], tick: u64) -> (Option<u64>, Option<u64>) {
    (ticks[..ticks.partition_point(|&t| t < tick)].last().copied(),
     ticks.get(ticks.partition_point(|&t| t <= tick)).copied())
}
impl App {
    pub(super) fn target_panel(&mut self, ctx: &egui::Context) {
        if !self.targets.open {
            return;
        }
        let mut chosen = None;
        let mut focus = self.targets.focus;
        let mut jump = None;

        egui::Window::new(crate::gui::i18n::tr("Hitbox targets")).id(egui::Id::unique("target_checks"))
          .open(&mut self.targets.open).default_width(468.).default_height(370.).resizable(true).vscroll(true).hscroll(true)
          .show(ctx,|ui|{
            let Some((d,info))=self.detail.as_ref().zip(self.info.as_deref())else{ui.weak(crate::gui::i18n::tr("Open a recording to inspect attack checks."));return};
            let title = egui::RichText::new(format!("Tick {}   ·   Assuming contact", d.tick)).strong();
            ui.add(egui::Label::new(title).extend());
            let ticks = info.attack_ticks.get(&d.context).map(Vec::as_slice).unwrap_or_default();
            if !ticks.is_empty() {
                let (prev, next) = adjacent_checks(ticks, d.tick);
                ui.horizontal_wrapped(|ui| {
                    for (text, dest) in [("Previous check",prev),("Next check",next)] {
                        let r = ui.add_enabled(dest.is_some(), egui::Button::new(text));
                        if r.clicked() { jump = dest; }
                        if let Some(t) = dest { r.on_hover_text(format!("Go to tick {t}")); }
                    }
                    ui.weak(format!("{} ticks with checks", ticks.len()));
                });
                if self.settings.gameplay_only {
                    ui.label(crate::gui::i18n::tr("Turn off Gameplay only to see hitboxes."));
                } else if !self.settings.hitboxes {
                    ui.small(crate::gui::i18n::tr("Enable Attack hitboxes in Display to see the recorded areas."));
                }
            }
            ui.small(crate::gui::i18n::tr("Ignores range and overlap. Each row follows a recorded check in call order. Eligible means the listed gates pass. Blocking, callbacks and other effects can still change HP."));
            let reference=info.references.resolve(self.mod_choice);
            ui.small(format!("{} · Conditional on the recorded target state. Only supported checks have a verdict.",reference.label()));
            let actors=attributes::actors(d);
            const LIST: &str = "hitbox-targets";
            let checks: Vec<_> = d.records.iter().filter(|v| session::is_attack_check(v)).collect();
            let key = |c: &&Value| egui::Id::unique((d.context, d.tick, c["call_id"].as_u64()));
            let projectiles = projectile_checks(d);
            let (previous, moved) = inspect::row_selection(ctx, LIST, &checks, key);
            for (i, &c) in checks.iter().enumerate() {
                let id=c["call_id"].as_u64().unwrap_or_default();
                let shot = projectiles.get(&id);
                let contacts = shot.map(|s| s.contacts.as_slice()).unwrap_or_default();
                let reveal = focus == Some((d.context, d.tick, id));
                let selected = reveal || moved.or(previous) == Some(i);
                let vanilla=reference.known_gate(c["name"].as_str().unwrap_or(""));
                let base = if hitboxes::magic_jump(c, d) {
                    "Magic jump"
                } else {
                    c["name"].as_str().unwrap_or("Attack")
                };
                let title = label(c, base, vanilla);
                let (verdict,reason)=if !vanilla{(Unknown,hitboxes::geometry_note(c,reference).unwrap_or("Rule set unverified"))}else{check(c).unwrap_or((Unknown,"Required dispatch values were not captured"))};
                let (badge,colour)=verdict.badge();
                ui.separator();
                ui.push_id(id,|ui|{
                    let mut actor = None;
                    let r=ui.horizontal(|ui|{
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                        ui.colored_label(colour,badge);
                        if ui.selectable_label(selected, egui::RichText::new(&title).strong()).clicked() {
                            inspect::pick(ctx, LIST, key(&c));
                        }
                        if contacts.is_empty() {
                            who(ui,&actors,&c["args"][0],&mut actor);
                            if c["name"]!="f_ProjectileHit"{ui.label("→");who(ui,&actors,&c["args"][1],&mut actor);}
                        }
                    });
                    if reveal || moved == Some(i) {
                        r.response.scroll_to_me(Some(egui::Align::TOP));
                        if reveal {
                            inspect::pick(ctx, LIST, key(&c));
                            focus = None;
                        }
                    }
                    let depth = hitboxes::depth_note(c, reference);
                    if !depth.is_empty() {
                        ui.add(egui::Label::new(egui::RichText::new(depth).small()).extend());
                    }
                    ui.label(i18n::tr(reason));
                    if c["name"]=="f_ProjectileHit" && vanilla{
                        ui.small(crate::gui::i18n::tr("Enemy path bypasses nohit for body_y < 0. Player path needs nohit off or hitnohit. Team, owner, block and splash checks still apply."));
                    }
                    if let Some(returned) = shot.and_then(|s| s.returned) {
                        ui.monospace(format!("f_ProjectileHit → {returned}"));
                    }
                    if !contacts.is_empty() {
                        ui.strong(i18n::tr("Recorded projectile contacts"));
                        for row in contacts {
                            ui.horizontal_wrapped(|ui| {
                                if let Some(order) = row["ordinal"].as_u64().filter(|&n| n > 0) {
                                    ui.weak(format!("{order}."));
                                }
                                contact_actor(ui, &actors, &row["projectile_uid"], &mut actor);
                                ui.label("→");
                                contact_actor(ui, &actors, &row["target_uid"], &mut actor);
                                if let Some(result) = row["result"].as_str() {
                                    ui.strong(result);
                                }
                                if let Some(evidence) = row["evidence"].as_str() {
                                    ui.weak(evidence);
                                }
                                if let Some(n) = row["trace_omitted"].as_u64().filter(|&n| n > 0) {
                                    ui.weak(format!("trace_omitted {n}"));
                                }
                            });
                        }
                    }
                    if actor.is_some() {
                        chosen = actor;
                        inspect::pick(ctx, LIST, key(&c));
                    }
                    let hp = egui::RichText::new(measured(c, d)).small();
                    ui.add(egui::Label::new(hp).extend());
                    let details = ui.collapsing(format!("Call {id}   ·   Inspect recorded conditions"),|ui|{
                        if let Some(h)=c.get("hit_state"){
                            egui::Grid::new(("gates",id)).striped(true).show(ui,|ui|{
                                for k in ["attacker","target"] {
                                    if let Some(rows)=h[k].as_object(){
                                        for (name,v) in rows{if !v.is_null(){ui.weak(k);ui.label(name);ui.monospace(v.to_string());ui.end_row();}}
                                    }
                                }
                            });
                        }
                        render_record(ui,c,&BTreeSet::new());
                        for contact in contacts {
                            render_record(ui,contact,&BTreeSet::new());
                        }
                    });
                    if details.header_response.clicked() {
                        inspect::pick(ctx, LIST, key(&c));
                    }
                });
            }
            if checks.is_empty() {
                if info.metadata.iter().any(|m| m["event"] == "session" && m["hitboxes"] == false) {
                    ui.label(crate::gui::i18n::tr("Hitbox recording was off. Enable hitboxes in Recording settings for your next session."));
                } else if ticks.is_empty() {
                    ui.label(crate::gui::i18n::tr("No attack checks were recorded in this context."));
                } else {
                    ui.label(crate::gui::i18n::tr("No attack checks on this tick. Choose Previous check or Next check to find one."));
                }
            }
            ui.separator();
            if reference.known_gate("f_MeleeCheckHit") {ui.small(crate::gui::i18n::tr("Air branch in vanilla requires the normal path to fail, body_y < 0 and the attacker's timer to be clear. hitnohit can bypass nohit. It does not cancel invincible_timer. A juggle can move a target without costing HP."));}
        });
        if let Some(tick) = jump
            && let Some(info) = self.info.as_ref()
            && let Ok(index) = self.indices.binary_search_by_key(&tick, |&i| info.ticks[i].tick)
        {
            self.cursor = index;
            self.playing = false;
            self.held = None;
            self.playback.pause();
            focus = None;
            ctx.request_repaint();
        }
        self.targets.focus = focus;
        if let Some(id) = chosen {
            self.select_actor(Some(id));
            self.playing = false;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn projectile_contacts_follow_the_call_and_preserve_unknown_targets() {
        let check = |id| json!({"event":"call_enter","context":3,"tick":5,"name":"f_ProjectileHit",
            "call_id":id,"args":[{"object":"0x00001234"}]});
        let mut d = Detail {
            context: 3, tick: 5, rng: vec![], state: None, state_phase: String::new(),
            records: vec![
                json!({"event":"entity","uid":11,"properties":{"y":15}}),
                json!({"event":"entity","uid":12,"properties":{"y":15}}),
                check(6), check(7), check(8), check(9), check(10),
                json!({"event":"call_exit","call_id":6,"context":3,"tick":5,"return":{"value":true}}),
                json!({"event":"call_exit","call_id":7,"context":3,"tick":5,"return":{"value":false}}),
                json!({"event":"call_enter","name":"f_Damage","parent_call_id":6,"args":[{"uid":11}]}),
            ],
        };
        assert!(projectile_checks(&d)[&6].contacts.is_empty());
        let contact = |id, order, shot, target: Option<u64>| json!({
            "event":"projectile_contact","context":3,"tick":5,"parent_call_id":id,
            "ordinal":order,"projectile_uid":shot,"target_uid":target});
        d.records.extend([
            contact(6,2,20,Some(12)), contact(6,1,20,Some(11)), // two contacts on the way out
            contact(7,0,20,None), contact(8,3,20,Some(12)), // unknown and return trip
            contact(9,4,21,Some(11)), // new projectile life at the same address
            json!({"event":"projectile_contact","context":4,"tick":5,"parent_call_id":6}),
            json!({"event":"projectile_contact","context":3,"tick":6,"parent_call_id":6}),
        ]);
        let shots = projectile_checks(&d);
        assert_eq!(shots[&6].returned, Some(true));
        let out = &shots[&6].contacts;
        assert_eq!(out.len(), 2);
        assert_eq!(out[0]["target_uid"], 11);
        assert_eq!(out[1]["target_uid"], 12);
        assert_eq!(shots[&7].returned, Some(false));
        assert!(shots[&7].contacts[0]["target_uid"].is_null());
        assert_eq!(shots[&8].contacts[0]["projectile_uid"], 20);
        assert_eq!(shots[&9].contacts[0]["projectile_uid"], 21);
        assert!(shots[&10].contacts.is_empty());
        assert_eq!(shots[&10].returned, None);
    }

    #[test]
    fn jump_over_ticks_without_checks() {
        let ticks = [4, 8, 15];
        assert_eq!(adjacent_checks(&[], 0), (None, None));
        assert_eq!(adjacent_checks(&ticks, 4), (None, Some(8)));
        assert_eq!(adjacent_checks(&ticks, 7), (Some(4), Some(8)));
        assert_eq!(adjacent_checks(&ticks, 8), (Some(4), Some(15)));
        assert_eq!(adjacent_checks(&ticks, u64::MAX), (Some(15), None));
    }
    fn attack100() -> Value {
        json!({"event":"call_enter","name":"f_MeleeCheckHit","hit_state":{"attacker":{"punch_group":100,"punch_num":3,"stomping":0,"splashattack":0,"hitnohit":0,"unblockable":0,"invincible_timer":0,"body_y":0},"target":{"health":10,"body_y":-12,"alive":1,"jumping":1,"invincible_timer":0,"nohit":0,"blocking":0,"frozen":0}}})
    }
    #[test]
    fn recorded_splash_flag_controls_the_name_independently_of_damage_gates() {
        let mut c = attack100();
        c["hit_state"]["attacker"]["punch_group"] = 400.into();
        c["hit_state"]["attacker"]["punch_num"] = Value::Null;
        assert_eq!(label(&c, "Melee", true), "Melee");
        c["hit_state"]["attacker"]["splashattack"] = 1.into();
        c["hit_state"]["target"]["toss_clock"] = 2.into();
        assert_eq!(label(&c, "f_MeleeCheckHit", false), "Splash");
        assert_eq!(check(&c).unwrap().0, Block);
        c["hit_state"]["attacker"]["punch_num"] = 3.into();
        c["hit_state"]["attacker"]["unblockable"] = 1.into();
        assert_eq!(label(&c, "Melee", true), "Splash · unblockable");
        c["name"] = "f_ProjectileHit".into();
        assert!(!splash(&c));
    }
    #[test]
    fn air_uses_jump_and_nohit_not_just_height() {
        let mut v = attack100();
        assert_eq!(check(&v).unwrap().0, Block);
        v["hit_state"]["target"]["jumping"] = json!(0);
        assert_eq!(check(&v).unwrap().0, Pass);
        v["hit_state"]["target"]["nohit"] = json!(1);
        assert_eq!(check(&v).unwrap().0, Block);
        v["hit_state"]["attacker"]["hitnohit"] = json!(1);
        assert_eq!(check(&v).unwrap().0, Pass);
        v["hit_state"]["target"]["invincible_timer"] = json!(1);
        assert_eq!(check(&v).unwrap().0, Block);
        assert_eq!(check(&json!({"name":"f_MeleeCheckHit"})), None)
    }
    #[test]
    fn group_exceptions_and_motion_without_damage() {
        for (g, n, v) in [
            (100, 2, Pass),
            (101, 3, Block),
            (2, 3, Pass),
            (4, 3, Force),
            (200, 2, Force),
            (201, 3, Pass),
            (300, 6, Pass),
            (4, 4, Block),
        ] {
            assert_eq!(air((g, n)).0, v)
        }
    }
    #[test]
    fn magic_and_fire_gate_inputs() {
        let mut c = attack100();
        c["name"] = json!("f_MagicExplosionCheckHit");
        c["hit_state"]["target"]["body_y"] = json!(-100);
        assert_eq!(check(&c).unwrap().0, Block);
        c["name"] = json!("f_FireBurnHit");
        c["hit_state"]["target"]["fire_timer"] = json!(1);
        assert_eq!(check(&c).unwrap().0, Block);
    }
}
