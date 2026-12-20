//! Charts and user-defined analyses share one worker and one numeric language.
use super::*;
use crate::gui::dialogs::Operation;
use anyhow::{Context, Result, ensure};
use castle_telemetry_studio::analysis::script::{self, Mode, Program};
use std::fmt::Write;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
pub(super) fn numeric(x: &Value) -> Option<f64> {
    if x.get("status").is_some_and(|s| s != "ok") || x["type"] == 2147483648_u64 {
        return None;
    }
    let x = x.get("value").unwrap_or(x);
    x.as_f64()
        .or_else(|| x.as_bool().map(|b| u8::from(b) as f64))
        .filter(|x| x.is_finite())
}
fn field_token(f: &Field) -> String {
    let prefix = match f {
        Field::Record(_) => "record.",
        Field::Property(_) => "prop.",
        Field::Binding(_) => "binding.",
        Field::Appearance(_) => "appearance.",
    };
    let v = format!("{}{}", prefix, f.name());
    if v.bytes()
        .all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'_')
    {
        v
    } else {
        format!("`{v}`")
    }
}
fn read_actor(a: Actor<'_>, k: &str) -> Option<f64> {
    let f = if let Some(k) = k.strip_prefix("record.") {
        Field::Record(k.into())
    } else if let Some(k) = k.strip_prefix("appearance.") {
        Field::Appearance(k.into())
    } else if let Some(k) = k.strip_prefix("binding.") {
        Field::Binding(k.into())
    } else {
        Field::Property(k.strip_prefix("prop.").unwrap_or(k).into())
    };
    let answer = a.cell(&f).or_else(|| a.record.get(k))?;
    numeric(answer)
}
fn path(v: &Value, k: &str) -> Option<f64> {
    if let Some(x) = v.get(k) {
        return numeric(x);
    }
    let mut at = v;
    for t in k.split('.') {
        at = if at.is_array() {
            at.get(t.parse::<usize>().ok()?)?
        } else {
            at.get(t)?
        };
    }
    numeric(at)
}
fn prefix_lookup(actors: &[Actor<'_>], k: &str) -> Option<f64> {
    let (who, name) = k.split_once('.')?;
    let role = match who.get(..1)? {
        "p" => "player",
        "e" => "enemy",
        "a" => "ally",
        "d" => "drop",
        "o" => "animal",
        "u" => "",
        _ => return None,
    };
    let slot = who.get(1..)?.parse::<u64>().ok()?;
    let mut candidates = actors.iter().filter(|a| {
        if role.is_empty() {
            slot != 0 && a.record["uid"] == slot
        } else {
            a.role() == role && a.record["slot"] == slot
        }
    });
    let a = candidates.next()?;
    if candidates.next().is_some() {
        return None;
    }
    read_actor(*a, name)
}
#[derive(Default)]
struct Series {
    name: String,
    points: Vec<(u64, f64)>,
    hidden: bool,
    missing: usize,
    lo: f64,
    hi: f64,
}
impl Series {
    fn add(&mut self, tick: u64, value: Option<f64>, cut: bool) {
        if let Some(x) = value {
            if self.points.is_empty() {
                self.lo = x;
                self.hi = x
            }
            self.lo = self.lo.min(x);
            self.hi = self.hi.max(x);
            if cut && !self.points.is_empty() {
                self.points.push((tick, f64::NAN))
            }
            self.points.push((tick, x))
        } else {
            self.missing += 1;
            if self.points.last().is_some_and(|(_, v)| v.is_finite()) {
                self.points.push((tick, f64::NAN))
            }
        }
    }
}
#[derive(Default)]
struct Product {
    lines: Vec<Series>,
    summaries: Vec<String>,
    marks: Vec<(u64, String)>,
    selected_mark: Option<usize>,
    reclaim_markers: bool,
    unknown: Vec<String>,
    samples: usize,
    lo: u64,
    hi: u64,
    context: u32,
}
impl Product {
    fn has_visible_values(&self) -> bool {
        // Series are created with a numeric sample before any gap separators.
        self.lines.iter().any(|s| !s.hidden && !s.points.is_empty())
    }

    fn has_output(&self) -> bool {
        !(self.lines.is_empty() && self.summaries.is_empty() && self.marks.is_empty())
    }
}
struct Group {
    state: script::State,
    last: Option<u64>,
    series: Vec<(usize, Series)>,
    accepted: usize,
}
struct Compute<'a> {
    p: &'a Program,
    groups: BTreeMap<String, Group>,
    observed: BTreeSet<String>,
    data: Product,
}
struct Event<'a> {
    tick: u64,
    slot: u64,
    uid: u64,
    reset: bool,
    group: &'a str,
    note: &'a str,
}
impl<'a> Compute<'a> {
    fn new(p: &'a Program, (context, lo, hi): GraphRange) -> Self {
        Self {
            p,
            groups: BTreeMap::new(),
            observed: BTreeSet::new(),
            data: Product {
                lo,
                hi,
                context,
                ..Default::default()
            },
        }
    }
    fn row(&mut self, e: Event<'_>, get: impl Fn(&str) -> Option<f64>) {
        let Self {
            p,
            groups,
            observed,
            data,
        } = self;
        let g = groups.entry(e.group.into()).or_insert_with(|| Group {
            state: p.start(),
            last: None,
            series: p
                .lines
                .iter()
                .enumerate()
                .filter(|(_, l)| l.mode == Mode::Plot)
                .map(|(i, l)| {
                    (
                        i,
                        Series {
                            name: format!("{} {}", e.group, l.name).trim().into(),
                            ..Default::default()
                        },
                    )
                })
                .collect(),
            accepted: 0,
        });
        let contiguous = matches!(
            p.source.as_str(),
            "players" | "ticks" | "actors" | "slots" | "enemies"
        );
        let cut = e.reset || contiguous && g.last.is_some_and(|t| t.checked_add(1) != Some(e.tick));
        g.last = Some(e.tick);
        data.samples += 1;
        p.eval(&mut g.state, cut, |k| {
            let n = match k {
                "tick" => Some(e.tick as f64),
                "context" => Some(data.context as f64),
                "slot" if e.slot != 0 => Some(e.slot as f64),
                "uid" if e.uid != 0 => Some(e.uid as f64),
                "duration" => Some(((data.hi - data.lo) as f64 + 1.) / 30.),
                "seconds" => Some((e.tick - data.lo) as f64 / 30.),
                _ => get(k),
            };
            if n.is_some() && !observed.contains(k) {
                observed.insert(k.into());
            }
            n
        });
        g.accepted += g.state.accepted as usize;
        for (i, line) in &mut g.series {
            line.add(e.tick, g.state.get(*i), cut)
        }
        for (i, l) in p.lines.iter().enumerate() {
            if l.mode == Mode::Mark && g.state.get(i).is_some_and(|x| x != 0.) {
                data.marks.push((
                    e.tick,
                    format!("{}  {}  {}", e.group, l.name, e.note).trim().into(),
                ))
            }
        }
    }
    fn finish(mut self) -> Product {
        self.data.unknown = self
            .p
            .inputs()
            .filter(|k| !self.observed.contains(*k))
            .map(str::to_owned)
            .collect();
        for (name, mut g) in self.groups {
            if g.accepted == 0
                && g.series.iter().all(|(_, s)| s.points.is_empty())
                && self
                    .p
                    .lines
                    .iter()
                    .enumerate()
                    .all(|(i, _)| g.state.get(i).is_none())
            {
                continue;
            }
            g.state.finish();
            let mut text = String::new();
            for (i, line) in self.p.lines.iter().enumerate() {
                if matches!(
                    line.mode,
                    Mode::Last | Mode::Min | Mode::Max | Mode::Sum | Mode::Mean
                ) {
                    let _ = write!(
                        text,
                        "   {}  {}",
                        line.name,
                        g.state.get(i).map_or_else(|| "—".into(), |v| v.to_string())
                    );
                }
            }
            let t = &g.state.trial;
            if t.rolls > 0 {
                let _ = write!(
                    text,
                    "   {} / {}   expected {}   95% {:?}   p = {}",
                    t.crits,
                    t.rolls,
                    t.expected,
                    t.interval.unwrap_or_default(),
                    t.p_value.unwrap_or_default()
                );
            }
            if !text.is_empty() {
                self.data.summaries.push(format!("{name}{text}"))
            }
            self.data.lines.extend(
                g.series
                    .into_iter()
                    .map(|(_, s)| s)
                    .filter(|s| !s.points.is_empty()),
            );
        }
        self.data.marks.sort_by_key(|(t, _)| *t);
        self.data
    }
}
// Preserve distinct coordinates even when the axis spans a tiny interval.
fn axis_label(x: f64) -> String {
    let text = x.to_string();
    if text.len() > 24 { format!("{x:e}") } else { text }
}

#[test]
fn axis_ticks_keep_nearby_values_distinct() {
    for n in [1.2345000000001, 1.2345000000002, -1.234567891234567e-98, f64::MAX] {
        assert_eq!(axis_label(n).parse::<f64>().unwrap().to_bits(), n.to_bits());
    }
}

#[derive(Default, Clone)]
struct Progress {
    done: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
}
impl Progress {
    fn check(&self, count: usize) -> Result<()> {
        self.done.store(count, Ordering::Relaxed);
        ensure!(!self.stop.load(Ordering::Relaxed), "Cancelled");
        Ok(())
    }
}
type GraphRange = (u32, u64, u64);

fn run_range(
    info: &Arc<Info>,
    (context, lo, hi): GraphRange,
    p: &Program,
    reader: &mut Option<Session>,
    progress: &Progress,
) -> Result<Product> {
    ensure!(lo <= hi, "Start must be at or before end");
    let prior = progress.done.load(Ordering::Relaxed);
    progress.check(prior)?;
    let source = &p.source;
    let mut calc = Compute::new(p, (context, lo, hi));
    let ticks = &info.ticks;
    let first = ticks.partition_point(|t| (t.context, t.tick) < (context, lo));
    let last = ticks.partition_point(|t| (t.context, t.tick) <= (context, hi));
    let universal = |k: &str| {
        matches!(
            k,
            "tick" | "slot" | "uid" | "duration" | "seconds" | "context"
        )
    };
    let indexed = matches!(
        source.as_str(),
        "players" | "hits" | "rolls" | "drops" | "transfers"
    );
    let expand = source == "players"
        && calc.p.inputs().any(|k| {
            !universal(k)
                && !matches!(
                    k,
                    "health"
                        | "dealt"
                        | "effective"
                        | "damage_tick"
                        | "hp_change"
                        | "received"
                        | "healed"
                        | "bracket"
                        | "zero_damage"
                        | "measured"
                        | "number_hits"
                        | "unmeasured"
                        | "shown"
                )
        });
    if (!indexed || expand) && reader.is_none() {
        *reader = Some(Session {
            info: info.clone(),
            container: container::Container::open(&info.path)?,
        });
    }
    if indexed {
        info.analysis
            .visit_inputs(source, context, lo, hi, |row| {
                progress.check(prior + calc.data.samples)?;
                let label = if source == "drops" || source == "transfers" {
                    String::new()
                } else {
                    format!("P{}", row.slot)
                };
                let event = Event {
                    tick: row.tick,
                    slot: row.slot,
                    uid: row.uid,
                    reset: row.reset,
                    group: &label,
                    note: row.note,
                };
                if expand
                    && let Some(session) = reader.as_mut()
                {
                    let index = ticks[first..last]
                        .binary_search_by_key(&row.tick, |t| t.tick)
                        .map_err(|_| anyhow::anyhow!("Tick missing from index"))?
                        + first;
                    let d = session.chart_detail(index, "input")?;
                    let actors = attributes::actors(&d);
                    let actor = actors
                        .iter()
                        .find(|a| a.record["uid"] == row.uid && a.role() == "player");
                    calc.row(event, |k| {
                        (row.read)(k)
                            .or_else(|| prefix_lookup(&actors, k))
                            .or_else(|| actor.and_then(|a| read_actor(*a, k)))
                    });
                } else {
                    calc.row(event, row.read)
                }
                Ok(())
            })?;
    } else {
        let session = reader.as_mut().context("Missing recording reader")?;
        let event = source.strip_prefix("event ");
        let kind = event.unwrap_or(if source == "rng" { "rng" } else { "input" });
        let mut last_scene = None;
        for (i, t) in ticks[first..last].iter().enumerate() {
            progress.check(prior + calc.data.samples)?;
            let d = session
                .chart_detail(first + i, kind)
                .with_context(|| format!("Reading tick {}", t.tick))?;
            let actors = attributes::actors(&d);
            let reset = last_scene
                .replace(t.scene_id())
                .is_some_and(|prior| prior != t.scene_id());
            let common = |k: &str| match k {
                "entities" => Some(t.entities as f64),
                "qpc" => Some(t.qpc as f64),
                "flags" => Some(t.flags() as f64),
                "scene_id" => Some(t.scene_id() as f64),
                _ => prefix_lookup(&actors, k).or_else(|| {
                    let (key, tail) = k.split_once('.')?;
                    let name = match key {
                        "camera" => "camera_state",
                        "tick_end" => "tick_end",
                        _ => return None,
                    };
                    let v = d.records.iter().rev().find(|v| v["event"] == name)?;
                    path(v, tail).or_else(|| path(&v["properties"], tail))
                }),
            };
            let row = Event {
                tick: t.tick,
                slot: 0,
                uid: 0,
                reset,
                group: "",
                note: "",
            };
            if source == "ticks" {
                calc.row(row, common)
            } else if event.is_some() || source == "rng" {
                let records = if source == "rng" { &d.rng } else { &d.records };
                for (j, v) in records
                    .iter()
                    .filter(|v| event.is_none_or(|name| v["event"] == name))
                    .enumerate()
                {
                    let note = v["name"].as_str().unwrap_or_default();
                    calc.row(
                        Event {
                            tick: t.tick,
                            slot: v["slot"].as_u64().unwrap_or(0),
                            uid: v["uid"].as_u64().unwrap_or(0),
                            reset: reset && j == 0,
                            group: "",
                            note,
                        },
                        |k| {
                            path(v, k)
                                .or_else(|| path(&v["decoded"], k))
                                .or_else(|| common(k))
                        },
                    )
                }
            } else {
                for a in &actors {
                    if source == "enemies" && a.role() != "enemy" {
                        continue;
                    }
                    let slot = a.record["slot"].as_u64().unwrap_or_default();
                    let uid = a.record["uid"].as_u64().unwrap_or_default();
                    let label = if source == "slots" && slot != 0 {
                        format!("{} {slot}", a.role())
                    } else if uid != 0 {
                        format!("{} #{uid}", a.role())
                    } else {
                        format!("{} {slot} @{}", a.role(), t.tick)
                    };
                    calc.row(
                        Event {
                            tick: t.tick,
                            slot,
                            uid,
                            reset,
                            group: &label,
                            note: "",
                        },
                        |k| {
                            if let Some(role) = k.strip_prefix("is_") {
                                return Some(u8::from(a.role() == role) as f64);
                            }
                            read_actor(*a, k).or_else(|| common(k))
                        },
                    );
                }
            }
        }
    }
    progress.check(prior + calc.data.samples)?;
    Ok(calc.finish())
}

struct Results {
    choice: scope::Choice,
    src: String,
    products: Vec<Product>,
    selected: usize,
    reveal: bool,
    gameplay: Totals,
}

fn gameplay(info: &Info, context: u32) -> bool {
    info.context_details
        .get(&context)
        .is_some_and(session::ContextDetail::gameplay)
        && !scope::pause_only(info, context)
}

#[derive(Default)]
struct Totals {
    contexts: usize,
    samples: usize,
    series: usize,
    markers: usize,
}
impl Totals {
    // Counts can be added. Custom script outputs (means, rates, tests, etc.)
    // always belong to the individual context where they were calculated.
    fn include(&mut self, info: &Info, out: &Product) {
        if gameplay(info, out.context) {
            self.contexts += 1;
            self.samples += out.samples;
            self.series += out.lines.len();
            self.markers += out.marks.len();
        }
    }
}

fn run(
    info: Arc<Info>,
    choice: scope::Choice,
    active: u32,
    src: String,
    progress: Progress,
) -> Result<Results> {
    let ranges = choice.ranges(&info, active);
    ensure!(!ranges.is_empty(), "Choose a range with recorded ticks.");
    let program = Program::compile(&src)?;
    let mut reader = None;
    let mut products = Vec::new();
    let mut gameplay = Totals::default();
    // One worker and reader for the whole recording, fresh history for each timeline.
    for &range in &ranges {
        let out = run_range(&info, range, &program, &mut reader, &progress)
            .with_context(|| format!("Context {}", range.0))?;
        gameplay.include(&info, &out);
        if ranges.len() == 1 || out.has_output() {
            products.push(out);
        }
    }
    let selected = products
        .iter()
        .position(|p| p.context == active)
        .unwrap_or(0);
    Ok(Results {
        choice,
        src,
        products,
        selected,
        reveal: true,
        gameplay,
    })
}

fn copy_values(products: &[Product]) -> String {
    let mut data = String::from("context\tseries\ttick\tvalue\n");
    for out in products {
        for line in out.lines.iter().filter(|l| !l.hidden) {
            for &(t, y) in &line.points {
                if y.is_finite() {
                    let _ = writeln!(data, "{}\t{}\t{t}\t{y}", out.context, line.name);
                }
            }
        }
    }
    data
}

fn context_picker(ui: &mut egui::Ui, info: &Info, results: &mut Results) {
    let total = &results.gameplay;
    if results.choice.all && total.contexts > 1 {
        ui.strong(format!(
            "Combined gameplay   ·   {} sessions   ·   {} samples   ·   {} series   ·   {} markers",
            total.contexts, total.samples, total.series, total.markers
        ))
        .on_hover_text(
            crate::gui::i18n::tr("Auxiliary contexts are excluded. Each script runs independently for each session."),
        );
    }
    if results.products.len() <= 1 {
        return;
    }
    const ID: &str = "graph-results-contexts";
    ui.horizontal_wrapped(|ui| {
        ui.weak(format!("{} contexts with results", results.products.len()));
        if results.products.iter().any(|p| !p.lines.is_empty())
            && ui.add_enabled(
                results.products.iter().any(Product::has_visible_values),
                egui::Button::new(crate::gui::i18n::tr("Copy all contexts")).small(),
            ).on_hover_text(
                crate::gui::i18n::tr("Copy visible series in every context, including context IDs.")
            ).clicked()
        {
            ui.ctx().copy_text(copy_values(&results.products));
        }
    });
    if let Some(index) = list_focus::moved(
        ui.ctx(), ID, Some(results.selected), results.products.len(),
    ) {
        results.selected = index;
        results.reveal = true;
    }
    let row = ui.spacing().interact_size.y;
    let pitch = row + ui.spacing().item_spacing.y;
    let mut scroll = egui::ScrollArea::vertical().id_salt(ID).max_height(4. * pitch);
    if std::mem::take(&mut results.reveal) {
        scroll = scroll.vertical_scroll_offset((results.selected as f32 - 1.5).max(0.) * pitch);
    }
    scroll.show_rows(ui, row, results.products.len(), |ui, rows| {
        for i in rows {
            let p = &results.products[i];
            let kind = if gameplay(info, p.context) {
                "Gameplay"
            } else {
                "Auxiliary"
            };
            let title = format!(
                "{kind} {}   ·   ticks {} – {}   ·   {} samples   ·   {} series   ·   {} markers",
                p.context, p.lo, p.hi, p.samples, p.lines.len(), p.marks.len()
            );
            if ui
                .add(egui::Button::selectable(results.selected == i, &title).truncate())
                .on_hover_text(&title)
                .clicked()
            {
                results.selected = i;
                list_focus::claim(ui.ctx(), ID);
            }
        }
    });
}

type Answer = std::result::Result<Results, String>;
struct Job {
    progress: Progress,
    rx: mpsc::Receiver<Answer>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.progress.stop.store(true, Ordering::Relaxed);
    }
}
#[derive(Default)]
pub(super) struct Panel {
    open: bool,
    editor: bool,
    src: String,
    draft: Option<String>,
    review: bool,
    choice: scope::Choice,
    refresh: Option<Instant>,
    query: String,
    job: Option<Job>,
    result: Option<Results>,
    notice: String,
    zero: bool,
}
impl Panel {
    fn edited(&mut self) {
        self.review = true;
        self.job = None;
        self.refresh = None;
        self.result = None;
        self.draft = Some(self.src.clone());
        self.notice = "Code changed. Press Run to refresh.".into();
    }
    fn restore_draft(&mut self) {
        if let Some(draft) = &self.draft
            && *draft != self.src
        {
            self.src = draft.clone();
            self.editor = true;
            self.edited();
        }
    }
    fn load_draft(&mut self, src: String) {
        self.src = src;
        self.editor = true;
        self.edited();
        self.notice = "Review the file, then press Run.".into();
    }
    fn refresh_due(&mut self, choice: scope::Choice, now: Instant) -> bool {
        // Another report may have changed the shared range since the previous frame.
        if choice != self.choice {
            self.choice = choice;
            self.job = None;
            self.result = None;
            if !self.review {
                self.notice.clear();
                self.refresh = choice.valid_bounds().then_some(now + Duration::from_millis(250));
            }
        }
        self.refresh.is_some_and(|deadline| now >= deadline)
    }
    pub(super) fn set(
        &mut self,
        src: &str,
        editor: bool,
        choice: scope::Choice,
        info: &Arc<Info>,
        context: u32,
    ) {
        self.open = true;
        self.editor = editor;
        self.src = src.into();
        self.start(info, context, choice);
    }
    fn start(&mut self, info: &Arc<Info>, ctx: u32, choice: scope::Choice) {
        self.choice = choice;
        self.review = false;
        self.refresh = None;
        self.job = None;
        self.notice.clear();
        self.result = None;
        if !choice.valid_bounds() { return; }
        let (tx, rx) = mpsc::channel();
        let progress = Progress::default();
        self.job = Some(Job {
            progress: progress.clone(),
            rx,
        });
        let (info, src) = (info.clone(), self.src.clone());
        let handle = std::thread::Builder::new()
            .name("analysis".into())
            .spawn(move || {
                let answer = run(info, choice, ctx, src, progress).map_err(|e| format!("{e:#}"));
                let _ = tx.send(answer);
            });
        if let Err(e) = handle {
            self.job = None;
            self.notice = e.to_string();
        }
    }
    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(job) = &self.job {
            match job.rx.try_recv() {
                Ok(Ok(out)) => self.result = Some(out),
                Ok(Err(s)) => self.notice = s,
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(75));
                    return;
                }
                Err(_) => self.notice = "Worker stopped. Try a smaller range.".into(),
            }
            self.job = None;
        }
    }
    fn save(&mut self) {
        if let Some(path) = Operation::SaveAnalysis.dialog(None)
            .set_file_name("analysis.ctcalc")
            .save_file()
        {
            self.notice = match std::fs::write(&path, &self.src) {
                Ok(()) => {
                    Operation::SaveAnalysis.file(&path);
                    "Saved analysis".into()
                }
                Err(e) => e.to_string(),
            }
        }
    }
    fn load(&mut self) {
        if let Some(path) = Operation::OpenAnalysis.dialog(None)
            .add_filter(crate::gui::i18n::tr("Analysis"), &["ctcalc", "txt"])
            .pick_file()
        {
            match (|| -> Result<String> {
                let raw = assets::read_limited(&path, 65536)?;
                Ok(String::from_utf8(raw)?)
            })() {
                Ok(txt) => {
                    self.load_draft(txt);
                    Operation::OpenAnalysis.file(&path);
                }
                Err(e) => self.notice = e.to_string(),
            }
        }
    }
}
fn palette(i: usize) -> Color32 {
    const C: [u32; 9] = [
        0x55d7ff, 0xffb85e, 0xbfa0ff, 0x70e49d, 0xff869f, 0xe8ed7a, 0x83aafe, 0xc7e3db, 0xf195fa,
    ];
    preferences::rgb([
        (C[i % 9] >> 16) as u8,
        (C[i % 9] >> 8) as u8,
        C[i % 9] as u8,
    ])
}
fn plot(ui: &mut egui::Ui, out: &mut Product, cur: Option<u64>, zero: &mut bool) -> Option<u64> {
    let mut jump = None;
    let count = out.lines.len();
    if count == 0 {
        return None;
    }
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(zero, crate::gui::i18n::tr("Include zero"));
        if ui.small_button(crate::gui::i18n::tr("All")).clicked() {
            for s in &mut out.lines {
                s.hidden = false
            }
        }
        if ui.small_button(crate::gui::i18n::tr("None")).clicked() {
            for s in &mut out.lines {
                s.hidden = true
            }
        }
        ui.weak(crate::gui::i18n::tr("Hover for values  ·  Click to seek"));
    });
    egui::ScrollArea::vertical()
        .id_salt(("graph-lines", out.context))
        .max_height(76.)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (i, line) in out.lines.iter_mut().enumerate() {
                    let mut show = !line.hidden;
                    let c = if ui.visuals().dark_mode {
                        palette(i)
                    } else {
                        palette(i).gamma_multiply(0.58).to_opaque()
                    };
                    if ui
                        .checkbox(&mut show, egui::RichText::new(&line.name).color(c))
                        .on_hover_text(format!(
                            "Min {}   Max {}   {} missing / filtered",
                            line.lo, line.hi, line.missing
                        ))
                        .changed()
                    {
                        line.hidden = !show
                    }
                }
            })
        });
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    for l in out.lines.iter().filter(|s| !s.hidden) {
        min = min.min(l.lo);
        max = max.max(l.hi)
    }
    if !min.is_finite() {
        return None;
    }
    if *zero {
        min = min.min(0.);
        max = max.max(0.)
    }
    if max == min {
        let pad = 1.0_f64.max(min.abs() * 0.05);
        max += pad;
        min -= pad;
    }
    // Measure the five ticks for the whole plot, independently of the playhead.
    let ticks: [_; 5] = std::array::from_fn(|i| {
        let v = min + (max - min) * (i as f64 / 4.);
        let label = ui.painter().layout_no_wrap(
            axis_label(v), FontId::monospace(11.), Color32::LIGHT_GRAY,
        );
        (v, label)
    });
    let margin = ticks.iter().map(|(_, label)| label.size().x + 14.).fold(85., f32::max);
    let width = ui.available_width().max(margin + 145.);
    let (rect, res) = ui.allocate_exact_size(Vec2::new(width, 246.), egui::Sense::click());
    let axis = Rect::from_min_max(
        rect.min + Vec2::new(margin, 15.),
        rect.max - Vec2::new(21., 30.),
    );
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 6., Color32::from_rgb(15, 23, 34));
    let span = out.hi - out.lo;
    let x = |t: u64| {
        axis.left()
            + axis.width()
                * if span == 0 {
                    0.5
                } else {
                    (t.saturating_sub(out.lo) as f64 / span as f64) as f32
                }
    };
    let y = |v: f64| axis.bottom() - axis.height() * ((v - min) / (max - min)) as f32;
    for (n, (v, label)) in ticks.into_iter().enumerate() {
        let py = y(v);
        p.line_segment(
            [Pos2::new(axis.left(), py), Pos2::new(axis.right(), py)],
            Stroke::new(1., Color32::from_gray(56)),
        );
        let origin = Pos2::new(axis.left() - 7. - label.size().x, py - label.size().y * 0.5);
        p.galley(origin, label, Color32::LIGHT_GRAY);
        if n == 0 || n == 4 && span != 0 || width > 520. && span >= 4 {
            let t = out.lo + (span as u128 * n as u128 / 4) as u64;
            p.text(
                Pos2::new(x(t), axis.bottom() + 6.),
                if n == 4 {
                    Align2::RIGHT_TOP
                } else {
                    Align2::CENTER_TOP
                },
                t.to_string(),
                FontId::monospace(11.),
                Color32::LIGHT_GRAY,
            );
        }
    }
    let pointed = res.hover_pos().filter(|q| axis.contains(*q)).map(|q| {
        out.lo
            + ((((q.x - axis.left()) / axis.width()) as f64 * span as f64).round() as u64).min(span)
    });
    let mut values = String::new();
    for (i, line) in out.lines.iter().enumerate().filter(|(_, s)| !s.hidden) {
        let color = palette(i);
        let mut points = vec![];
        let flush = |points: &mut Vec<Pos2>| {
            if points.len() == 1 {
                p.circle_filled(points[0], 2.4, color);
            } else if !points.is_empty() {
                p.add(egui::Shape::line(
                    std::mem::take(points),
                    Stroke::new(1.6, color),
                ));
            }
            points.clear();
        };
        // Preserve both extremes of a narrow spike, even when hundreds of samples share a pixel.
        let mut j = 0;
        let samples = &line.points;
        while j < samples.len() {
            let (t, v) = samples[j];
            if !v.is_finite() {
                flush(&mut points);
                j += 1;
                continue;
            }
            let bin = x(t).floor();
            let start = j;
            let (mut low, mut high) = (j, j);
            j += 1;
            while j < samples.len() && samples[j].1.is_finite() && x(samples[j].0).floor() == bin {
                if samples[j].1 < samples[low].1 {
                    low = j
                }
                if samples[j].1 > samples[high].1 {
                    high = j
                }
                j += 1;
            }
            let mut last = None;
            for k in [start, low.min(high), low.max(high), j - 1] {
                if last != Some(k) {
                    let (t, v) = samples[k];
                    points.push(Pos2::new(x(t), y(v)));
                    last = Some(k)
                }
            }
        }
        flush(&mut points);
        if let Some(t) = pointed {
            let mut found = false;
            for &(_, v) in samples
                [samples.partition_point(|e| e.0 < t)..samples.partition_point(|e| e.0 <= t)]
                .iter()
                .filter(|v| v.1.is_finite())
            {
                p.circle_filled(Pos2::new(x(t), y(v)), 3., color);
                let _ = writeln!(values, "{}   {v}", line.name);
                found = true;
            }
            if !found {
                let _ = writeln!(values, "{}   —", line.name);
            }
        }
    }
    for (t, c) in [(cur, Color32::GRAY), (pointed, Color32::WHITE)] {
        if let Some(t) = t.filter(|t| (out.lo..=out.hi).contains(t)) {
            p.vline(x(t), axis.y_range(), Stroke::new(1., c));
        }
    }
    if let Some(t) = pointed {
        if res.clicked() {
            jump = Some(t)
        }
        res.on_hover_ui_at_pointer(|ui| {
            ui.strong(format!("Tick {t}"));
            ui.monospace(values.trim_end());
        });
    }
    jump
}
fn help(ui: &mut egui::Ui, source: &str) {
    ui.collapsing(crate::gui::i18n::tr("Language and variables"),|ui|{
    ui.label(crate::gui::i18n::tr("Start with one source. Use let for a local value, state for each group’s memory. Conditions after when apply to the rest of this sample. Names are case-sensitive."));
    ui.monospace("let hurt = max(-delta(health), 0)\nstate total = coalesce(total, 0) + coalesce(hurt, 0)\nplot loss = total\nmark big_hit = hurt > 50");
    ui.label(crate::gui::i18n::tr("Outputs use plot, mark, sum, mean, min, max or last followed by name = expression. Use test bound = success for independent critical rolls with chance 1/bound. A trial needs a 0 or 1 outcome."));
    ui.label(crate::gui::i18n::tr("Missing values propagate. Aggregates skip undefined samples and show — if none qualify. History resets on gaps and life changes for continuous series. Slots follow slot numbers across consecutive replacements. Event history counts events. A rate uses 30 ticks per second."));
    ui.monospace("+ - * / % ^   == != < <= > >=   && || !\nabs sqrt min max clamp floor ceil round sin cos\nif(condition, yes, no)  defined(x)  coalesce(x, fallback)\nprev(x)  delta(x)  changed(x)  running(x)\nlag(x,n)   avg(x,n)   rolling(x,n)   rate(x,n)");
    ui.label(crate::gui::i18n::tr("Common fields include tick, context, seconds from selection start, duration in seconds, slot and uid when available. Booleans use 0 and 1. Use a fixed window size. Functions with memory update whenever their line runs."));
    for (src,fields) in SOURCES{
        ui.horizontal_wrapped(|ui|{let label=format!("on {src}");if source.starts_with(&label){ui.strong(label);}else{ui.monospace(label);}ui.label(*fields);});
    }
 });
}
const SOURCES: &[(&str, &str)] = &[
    (
        "players",
        "One series per player. health, effective, damage_tick, dealt, received, hp_change, healed, zero_damage, measured, unmeasured, shown and recorded properties.",
    ),
    (
        "ticks",
        "One row per tick. p1.health, e2.wander, a1.x, u123.y, entities, camera.left, tick_end.insane_mode, flags and qpc.",
    ),
    (
        "actors",
        "One history per recorded UID. prop.x, appearance.weapon, record.frame, binding.jump, is_enemy, is_ally and other role flags.",
    ),
    (
        "enemies",
        "Enemy UID histories only. Select a specific life with when uid == 123.",
    ),
    (
        "slots",
        "History by role and slot. Use when is_enemy && slot == 2 to follow E2.",
    ),
    (
        "hits",
        "Attributed enemy impacts by player. before, after, number, critical, target, call_id and melee.",
    ),
    (
        "rolls",
        "Linked melee roll candidates by player. critical, bound, shown, zero_hp, snapshot and call_id.",
    ),
    (
        "drops",
        "Overlapping item lifetimes. item, variant, source_uid, assigned, weapon, first, last, partial, random, scripted, x and y.",
    ),
    (
        "transfers",
        "Pool transfers with surviving movement and death evidence. rank, priority, generation, active, wander, same_direction, checkout_ok, verified, death, moved, start and end.",
    ),
    (
        "rng",
        "Individual RNG records, including decoded numeric fields. Use when to select a kind.",
    ),
    (
        "event NAME",
        "An event stream such as call_enter or camera_state. Use dotted paths and numbered array entries such as args.0.value.",
    ),
];

impl App {
    pub(super) fn open_graph(&mut self, custom: bool) {
        if self.indices.is_empty() {
            return;
        }
        let Some(info) = &self.info else { return };
        if custom && (!self.graphs.src.is_empty() || self.graphs.draft.is_some()) {
            self.graphs.open = true;
            self.graphs.editor = true;
            self.graphs.restore_draft();
            return;
        }
        self.graphs.set(
            if custom {
                script::EXAMPLE
            } else {
                script::HEALTH
            },
            custom,
            self.analysis_scope,
            info,
            self.context,
        );
    }
    pub(super) fn graph_field(&mut self, src: &str) {
        if let Some(info) = &self.info
            && !self.indices.is_empty()
        {
            self.graphs
                .set(src, false, self.analysis_scope, info, self.context);
        }
    }
    pub(super) fn graph_window(&mut self, ctx: &egui::Context) {
        if !self.graphs.open || self.indices.is_empty() {
            return;
        }
        let Some(info) = self.info.clone() else { return };
        let context = self.context;
        let g = &mut self.graphs;
        g.poll(ctx);
        let cur = info.ticks[self.indices[self.cursor]].tick;
        let mut jump = None;
        let mut open = true;
        let mut launch = false;
        egui::Window::new(crate::gui::i18n::tr("Graphs and custom analysis"))
            .id(egui::Id::unique("custom-calcs"))
            .collapsible(false)
            .resizable(true)
            .open(&mut open)
            .default_size(Vec2::new(780., 570.))
            .min_width(380.)
            .vscroll(true)
            .show(ctx, |ui| {
                self.analysis_scope.show(
                    ui, &info, &self.indices, &self.scenes, context, self.cursor,
                );
                let choice = self.analysis_scope;
                ui.horizontal_wrapped(|ui| {
                    egui::ComboBox::from_id_salt("examples")
                        .selected_text(
                            script::PRESETS
                                .iter()
                                .find(|(_, src)| *src == g.src)
                                .map_or("Custom", |(s, _)| *s),
                        )
                        .width(190.)
                        .show_ui(ui, |ui| {
                            let mut nav = dropdown::Cursor::new(ui);
                            for (name, src) in script::PRESETS {
                                let selected = g.src == src;
                                let row = ui.selectable_label(selected, name);
                                if nav.activate(ui, &row, selected) {
                                    g.src = src.into();
                                    launch = true;
                                    ui.close();
                                }
                            }
                        });
                    ui.checkbox(&mut g.editor, crate::gui::i18n::tr("Show / edit code"));
                    if g.draft.as_ref().is_some_and(|draft| *draft != g.src)
                        && ui.button(crate::gui::i18n::tr("Restore draft")).clicked()
                    {
                        g.restore_draft();
                    }
                    if ui.button(crate::gui::i18n::tr("Open code…")).clicked() {
                        g.load()
                    }
                    if ui.button(crate::gui::i18n::tr("Save code…")).clicked() {
                        g.save()
                    }
                    if ui.button(crate::gui::i18n::tr("Copy code")).clicked() {
                        ui.ctx().copy_text(g.src.clone());
                    }
                    if ui.add_enabled(choice.valid_bounds(), egui::Button::new(crate::gui::i18n::tr("Run"))).clicked() {
                        launch = true
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(crate::gui::i18n::tr("Field"));
                    ui.add(
                        egui::TextEdit::singleline(&mut g.query)
                            .desired_width(170.)
                            .hint_text(crate::gui::i18n::tr("Search health, magic, wander…")),
                    );
                    ui.menu_button(crate::gui::i18n::tr("Choose field"), |ui| {
                        let mut nav = dropdown::Cursor::new(ui);
                        egui::ScrollArea::vertical()
                            .max_height(270.)
                            .show(ui, |ui| {
                                for field in &self.attribute_list {
                                    if !field.matches_search(&g.query) {
                                        continue;
                                    }
                                    let token = field_token(field);
                                    ui.horizontal(|ui| {
                                        for (label, prefix) in [
                                            ("Players", "on players\nplot value = "),
                                            ("Enemies", "on enemies\nplot value = "),
                                        ] {
                                            let selected = g.src.strip_prefix(prefix) == Some(token.as_str());
                                            let button = ui.small_button(label);
                                            if nav.activate(ui, &button, selected) {
                                                g.src = format!("{prefix}{token}");
                                                ui.close();
                                                launch = true;
                                            }
                                        }
                                        let copy = ui
                                            .small_button(crate::gui::i18n::tr("Copy"))
                                            .on_hover_text(crate::gui::i18n::tr("Copy field name for use in an expression"));
                                        if nav.activate(ui, &copy, false) {
                                            ui.ctx().copy_text(token.clone());
                                            ui.close();
                                        }
                                        ui.monospace(&token);
                                    });
                                }
                            });
                    });
                    ui.weak(crate::gui::i18n::tr("Use Inspect → Graph for one actor."));
                });
                if g.editor {
                    egui::ScrollArea::vertical()
                        .id_salt("analysis-code")
                        .max_height(196.)
                        .show(ui, |ui| {
                            if ui.add(
                                egui::TextEdit::multiline(&mut g.src)
                                    .code_editor()
                                    .desired_rows(6)
                                    .desired_width(f32::INFINITY),
                            ).changed() {
                                g.edited();
                            }
                        });
                    help(ui, &g.src);
                }
                if launch || g.refresh_due(choice, Instant::now()) {
                    g.start(&info, context, choice);
                    ui.ctx().request_repaint()
                }
                if let Some(deadline) = g.refresh {
                    ui.weak(crate::gui::i18n::tr("Selection changed. Updating…"));
                    ui.ctx().request_repaint_after(deadline.saturating_duration_since(Instant::now()));
                }
                if !g.notice.is_empty() {
                    ui.label(&g.notice);
                }
                if let Some(job) = &g.job {
                    let n = job.progress.done.load(Ordering::Relaxed);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(format!("Read {n} samples"));
                        if ui.button(crate::gui::i18n::tr("Cancel")).clicked() {
                            g.job = None;
                        }
                    });
                }
                let Some(results) = &mut g.result else { return };
                if choice != results.choice || g.src != results.src {
                    ui.weak(crate::gui::i18n::tr("Selection or code changed. Press Run to refresh."));
                    return;
                }
                ui.separator();
                context_picker(ui, &info, results);
                if results.products.is_empty() {
                    ui.label(crate::gui::i18n::tr("No defined results. Check the source, field, condition and range."));
                    return;
                }
                let out = &mut results.products[results.selected];
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("Context {}   ·   ticks {} – {}", out.context, out.lo, out.hi));
                    ui.strong(format!(
                        "{} samples   ·   {} series   ·   {} markers",
                        out.samples,
                        out.lines.len(),
                        out.marks.len()
                    ));
                    if !out.lines.is_empty()
                        && ui
                            .add_enabled(out.has_visible_values(), egui::Button::new(crate::gui::i18n::tr("Copy values")).small())
                            .on_hover_text(
                                crate::gui::i18n::tr("Tab-separated context, series, tick and value. Gaps have no sample."),
                            )
                            .clicked()
                    {
                        ui.ctx().copy_text(copy_values(std::slice::from_ref(out)));
                    }
                });
                if !out.unknown.is_empty() {
                    ui.weak(format!(
                        "No numeric value in range for {}",
                        out.unknown.join(", ")
                    ));
                }
                if !out.has_output() {
                    ui.label(crate::gui::i18n::tr("No defined results. Check the source, field, condition and range."));
                }
                if !out.summaries.is_empty() {
                    let height = ui.text_style_height(&egui::TextStyle::Monospace);
                    egui::ScrollArea::both()
                        .id_salt(("script-results", out.context))
                        .max_height(96.)
                        .show_rows(ui, height, out.summaries.len(), |ui, rows| {
                            for i in rows {
                                let text = egui::RichText::new(&out.summaries[i]).monospace();
                                ui.add(egui::Label::new(text).extend());
                            }
                        });
                }
                let playhead = (out.context == context).then_some(cur);
                jump = plot(ui, out, playhead, &mut g.zero).map(|tick| (out.context, tick));
                if !out.marks.is_empty() {
                    let id = ("graph-markers", out.context);
                    // The focus dispatcher clears ownership on context changes.
                    // Reclaim only for a user-initiated jump from this marker list.
                    if std::mem::take(&mut out.reclaim_markers) && out.context == context {
                        list_focus::claim(ui.ctx(), id);
                    }
                    let row = ui.spacing().interact_size.y;
                    let pitch = row + ui.spacing().item_spacing.y;
                    let mut scroll = egui::ScrollArea::vertical().id_salt(id).max_height(6. * pitch);
                    if let Some(i) =
                        list_focus::moved(ui.ctx(), id, out.selected_mark, out.marks.len())
                    {
                        out.selected_mark = Some(i);
                        jump = Some((out.context, out.marks[i].0));
                        scroll = scroll.vertical_scroll_offset((i as f32 - 2.5).max(0.) * pitch);
                    }
                    scroll.show_rows(ui, row, out.marks.len(), |ui, rows| {
                        for i in rows {
                            let (t, name) = &out.marks[i];
                            let title = format!("Tick {t}   ·   {name}");
                            let marker = egui::Button::selectable(out.selected_mark == Some(i), title);
                            if ui
                                .add(marker.truncate())
                                .on_hover_text(name.as_str())
                                .clicked()
                            {
                                out.selected_mark = Some(i);
                                list_focus::claim(ui.ctx(), id);
                                out.reclaim_markers = context != out.context;
                                jump = Some((out.context, *t));
                            }
                        }
                    });
                }
            });
        g.open = open;
        if !open {
            g.job = None
        }
        if let Some((target, t)) = jump {
            if target != self.context {
                self.change_report_context(target);
                if self.indices.is_empty() {
                    return;
                }
            }
            let idx = self.indices.partition_point(|i| info.ticks[*i].tick < t);
            self.cursor = idx.min(self.indices.len() - 1);
            self.playing = false;
            self.held = None;
            self.requested = None;
            self.playback.pause();
            ctx.request_repaint();
        }
    }
}
pub(super) fn for_actor(a: Actor<'_>, field: &Field, by_slot: bool) -> Option<String> {
    let slot = a.record["slot"].as_u64().unwrap_or_default();
    let uid = a.record["uid"].as_u64().unwrap_or_default();
    let k = field_token(field);
    if by_slot && slot != 0 {
        Some(format!(
            "on slots\nwhen is_{} && slot == {slot}\nplot value = {k}",
            a.role()
        ))
    } else if uid != 0 {
        Some(format!("on actors\nwhen uid == {uid}\nplot value = {k}"))
    } else {
        None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn absent_cells_do_not_plot() {
        for v in [
            serde_json::json!({"status":"missing","value":0}),
            serde_json::json!({"type":2147483648_u64,"value":123}),
            Value::Null,
        ] {
            assert!(numeric(&v).is_none())
        }
        assert_eq!(numeric(&Value::Bool(false)), Some(0.));
    }
    #[test]
    fn script_summary_preserves_the_measurement() {
        let program = Program::compile("on ticks\nsum total = sample").unwrap();
        let mut calc = Compute::new(&program, (2, 1, 1));
        let value = -3135.073486328125;
        calc.row(Event {
            tick: 1, slot: 0, uid: 0, reset: false, group: "", note: "",
        }, |_| Some(value));
        let out = calc.finish();
        assert!(out.summaries[0].contains(&value.to_string()));
    }
    #[test]
    fn discontinuities_split_lines() {
        let mut s = Series::default();
        s.add(4, Some(0.), false);
        s.add(5, None, false);
        s.add(6, Some(1.), false);
        s.add(7, Some(4.), true);
        assert!(s.points[1].1.is_nan() && s.points[3].1.is_nan());
    }
    #[test]
    fn whole_recording_keeps_history_and_copies_separate() {
        let program = Program::compile("on ticks\nplot total = running(context)").unwrap();
        let mut products = [2, 10].map(|context| {
            let mut calc = Compute::new(&program, (context, 7, 8));
            for tick in 7..=8 {
                calc.row(Event {
                    tick, slot: 0, uid: 0, reset: false, group: "", note: "",
                }, |_| None);
            }
            calc.finish()
        });
        assert_eq!(products[0].lines[0].points, [(7, 2.), (8, 4.)]);
        assert_eq!(products[1].lines[0].points, [(7, 10.), (8, 20.)]);
        assert_eq!(
            copy_values(&products),
            "context\tseries\ttick\tvalue\n2\ttotal\t7\t2\n2\ttotal\t8\t4\n10\ttotal\t7\t10\n10\ttotal\t8\t20\n"
        );
        products[0].lines[0].hidden = true;
        assert!(!products[0].has_visible_values());
        assert!(products.iter().any(Product::has_visible_values));
        assert_eq!(copy_values(&products), copy_values(&products[1..]));
        products[1].lines[0].hidden = true;
        assert!(!products.iter().any(Product::has_visible_values));
    }
    #[test]
    fn gameplay_totals_exclude_auxiliary_contexts() {
        let mut info = Info::default();
        for context in [2, 10] {
            info.context_details.entry(context).or_default().snapshots = 1;
        }
        let pause = info.context_details.entry(4).or_default();
        pause.snapshots = 3;
        pause.levels.insert("pause".into());
        let mut totals = Totals::default();
        for context in [2, 4, 9, 10] {
            totals.include(&info, &Product {
                context,
                samples: context as usize,
                lines: vec![Series::default()],
                marks: vec![(1, "marker".into())],
                ..Default::default()
            });
        }
        assert_eq!((totals.contexts, totals.samples, totals.series, totals.markers), (2, 12, 2, 2));
    }
    #[test]
    fn empty_contexts_are_skipped_and_cancellation_is_observed() {
        let mut info = Info::default();
        for context in [1, 2] {
            info.ticks.push(session::Tick { context, tick: 7, ..Default::default() });
        }
        let info = Arc::new(info);
        let progress = Progress::default();
        let execute = || {
            run(
                info.clone(),
                scope::Choice::default(),
                1,
                script::HEALTH.into(),
                progress.clone(),
            )
        };
        assert!(execute().unwrap().products.is_empty());
        progress.stop.store(true, Ordering::Relaxed);
        assert!(execute().is_err());
    }
    #[test]
    fn file_draft_survives_repeated_graph_launches() {
        let info = Arc::new(Info::default());
        let mut panel = Panel::default();
        let original = "on ticks\nplot custom_field = tick";
        panel.load_draft(original.into());
        assert!(panel.review && panel.job.is_none());
        for preset in [script::HEALTH, script::DPS] {
            panel.set(preset, false, scope::Choice::default(), &info, 1);
            assert_eq!(panel.src, preset);
        }
        panel.restore_draft();
        assert_eq!(panel.src, original);
        assert!(panel.review && panel.editor && panel.job.is_none());
    }
    #[test]
    fn range_refresh_settles_and_does_not_launch_user_edits() {
        let mut panel = Panel::default();
        let mut choice = scope::Choice::default();
        let now = Instant::now();
        choice.all = false;
        choice.end = 9;
        assert!(!panel.refresh_due(choice, now));
        choice.start = 10;
        assert!(!panel.refresh_due(choice, now + Duration::from_millis(100)));
        assert!(panel.refresh.is_none());
        choice.start = 2;
        assert!(!panel.refresh_due(choice, now + Duration::from_millis(200)));
        assert!(!panel.refresh_due(choice, now + Duration::from_millis(449)));
        assert!(panel.refresh_due(choice, now + Duration::from_millis(450)));
        panel.src = "on ticks\nplot test_value = tick".into();
        panel.edited();
        choice.all = true;
        assert!(!panel.refresh_due(choice, now + Duration::from_secs(1)));
        assert!(!panel.refresh_due(choice, now + Duration::from_secs(2)));
        panel.src = script::HEALTH.into();
        panel.restore_draft();
        assert_eq!(panel.src, "on ticks\nplot test_value = tick");
        assert!(panel.editor && panel.review && panel.refresh.is_none());
    }
    #[test]
    #[ignore = "Pass a local telemetry file"]
    fn local_graph() {
        let file = PathBuf::from(std::env::var_os("CT_CHART").unwrap());
        let session = Session::open(&file, |_| {}).unwrap();
        let info = session.info;
        let ctx = info.preferred_context();
        let mut tests = 0;
        for (_, src) in script::PRESETS {
            let out = run_range(
                &info, (ctx, 1, 30000), &Program::compile(src).unwrap(),
                &mut None, &Progress::default(),
            ).unwrap();
            eprintln!(
                "{}   samples {}   plots {}   marks {}   {:?}",
                src.lines().next().unwrap(),
                out.samples,
                out.lines.len(),
                out.marks.len(),
                out.summaries.first()
            );
            if src == script::DPS {
                assert!(out.lines.iter().any(|s| s.hi > 0.));
            }
            tests += out.lines.len();
        }
        assert!(tests > 0);
        let out = run_range(
            &info,
            (ctx, 25160, 25190),
            &Program::compile("on ticks\nplot hp = p1.health\nplot count = entities").unwrap(),
            &mut None,
            &Progress::default(),
        )
        .unwrap();
        assert_eq!(out.lines.len(), 2);
    }
}
