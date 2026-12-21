//! Read-only tick expressions. Compile once, run a bounded instruction stream.
//! NaN is the private missing-value sentinel. No user value can produce infinity.
use super::crit::Summary;
use anyhow::{Context, Result, bail, ensure};
use std::{collections::VecDeque, sync::LazyLock};
pub const DAMAGE: &str = r#"on players
# effective is enemy HP actually removed, capped for each impact.
sum damage = effective
sum credited = dealt
sum taken = received
sum healing = healed
sum gained = max(hp_change, 0)
sum lost = max(-hp_change, 0)
sum dps = effective / duration
sum uncertain_hits = unmeasured
plot health = health
plot rolling_dps = rate(damage_tick, 30)"#;
pub const OVERJUGGLE: &str = "Overjuggle";
pub const ZERO: &str = r#"on players
# Exact pre-hit zero and the older tick-bracket proxy are separate.
sum on_zero = zero_damage
sum bracketed = bracket
plot hits_on_zero = zero_damage
mark hit = zero_damage > 0"#;
pub const CRITS: &str = r#"on rolls
# Only the first matched roll per eligible melee call. Unknown outcomes are excluded.
sum displayed = shown
sum unverified = !defined(critical)
when defined(critical) && bound >= 1
sum snapshots = snapshot
sum rolls = 1
sum crits = critical
sum on_zero = critical && zero_hp
sum expected = 1 / bound
test bound = critical
plot observed = running(critical)
plot expected = running(1 / bound)
mark crit = critical"#;
pub const ITEMS: &str = r#"on drops
# One row per checkout lifetime overlapping the range.
when !hud_copy
sum drops = 1
sum with_source = defined(source_uid)
plot item_type = item
mark drop = true"#;
pub const CARRY: &str = r#"on transfers
# Same allocation. Prior movement and death proofs expire on wander reset.
let source_ok = (rank >= 1 && rank <= 3) || generation > 1
let proof = (!strict || (checkout_ok && death_seen)) && (!checkout || checkout_ok)
when source_ok && active && normal && wander && !reset
when priority > 3 && same_direction && proof
sum matches = 1
sum observed = verified
plot inherited = generation
mark strafer = true"#;
pub const HEALTH: &str = "on players\nplot health = health";
pub const DPS: &str = "on players\n# Effective HP removed per second, trailing 30 ticks.\nplot DPS = rate(damage_tick, 30)";
pub const EXAMPLE: &str = "on players\n# Change the threshold or try a field from the picker.\nlet threshold = 100\nlet low = health < threshold\nplot HP = health\nplot DPS = rate(damage_tick, 30)\nsum low_ticks = low\nmark threshold_crossing = low && !prev(low)";
pub const PRESETS: [(&str, &str); 8] = [
    ("Health", HEALTH),
    ("Rolling DPS", DPS),
    ("Damage, DPS and healing", DAMAGE),
    (OVERJUGGLE, ZERO),
    ("Critical hits", CRITS),
    ("Item drops", ITEMS),
    (super::NAME, CARRY),
    ("Low health", EXAMPLE),
];
pub(super) static COMBAT: LazyLock<Program> = LazyLock::new(|| Program::compile(DAMAGE).unwrap());
pub(super) static DEAD: LazyLock<Program> = LazyLock::new(|| Program::compile(ZERO).unwrap());
pub(super) static CRITICAL: LazyLock<Program> = LazyLock::new(|| Program::compile(CRITS).unwrap());
pub(super) static DROP: LazyLock<Program> = LazyLock::new(|| Program::compile(ITEMS).unwrap());
pub(super) static TRANSFER: LazyLock<Program> = LazyLock::new(|| Program::compile(CARRY).unwrap());
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Let,
    State,
    When,
    Plot,
    Mark,
    Sum,
    Last,
    Mean,
    Min,
    Max,
    Test,
}
#[derive(Debug)]
pub struct Line {
    pub name: String,
    pub mode: Mode,
    end: usize,
    reg: usize,
}
#[derive(Debug, Clone, Copy)]
enum Op {
    Value(f64),
    Var(usize),
    Not,
    Neg,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
    And,
    Or,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    Min,
    Max,
    Abs,
    Sqrt,
    Floor,
    Ceil,
    Round,
    Sin,
    Cos,
    Defined,
    Coalesce,
    If,
    Clamp,
    Memory(usize, Memory),
}
#[derive(Debug, Clone, Copy)]
enum Memory {
    Prev,
    Change,
    Delta,
    Running,
    Lag,
    Sum,
    Mean,
    Rate,
}
#[derive(Default, Debug)]
pub struct Program {
    pub source: String,
    pub lines: Vec<Line>,
    pub names: Vec<String>,
    ops: Vec<Op>,
    histories: usize,
    locals: Vec<String>,
}
#[derive(Default)]
struct History {
    samples: VecDeque<f64>,
    sum: f64,
    unknown: usize,
}
#[derive(Default)]
pub struct State {
    regs: Vec<f64>,
    hist: Vec<History>,
    stack: Vec<f64>,
    counts: Vec<usize>,
    outputs: Vec<f64>,
    pub trial: Summary,
    pub accepted: bool,
    pub seen: usize,
}
const UN: f64 = f64::NAN;
fn boolean(v: bool) -> f64 {
    u8::from(v) as f64
}
fn clean(v: f64) -> f64 {
    if v.is_finite() { v } else { UN }
}
fn valid(s: &str) -> bool {
    !s.is_empty()
        && !s.as_bytes()[0].is_ascii_digit()
        && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}
fn tokens(mut s: &str) -> Result<Vec<String>> {
    let mut out = vec![];
    while !s.trim().is_empty() {
        s = s.trim_start();
        let b = s.as_bytes()[0];
        let n = if b == b'`' {
            let n = s[1..].find('`').context("Unclosed quoted field")? + 2;
            out.push(s[1..n - 1].into());
            s = &s[n..];
            continue;
        } else if b.is_ascii_alphanumeric() || b == b'_' || b == b'.' {
            s.bytes()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.'))
                .count()
        } else if ["==", "!=", "<=", ">=", "&&", "||"]
            .iter()
            .any(|t| s.starts_with(t))
        {
            2
        } else {
            ensure!(
                b"()+-*/%!<>,^".contains(&b),
                "Unexpected character near {s}"
            );
            1
        };
        out.push(s[..n].to_owned());
        s = &s[n..];
    }
    Ok(out)
}
struct Parser<'a> {
    v: Vec<String>,
    i: usize,
    p: &'a mut Program,
}
impl Parser<'_> {
    fn eat(&mut self, t: &str) -> bool {
        let found = self.v.get(self.i).is_some_and(|k| k == t);
        self.i += found as usize;
        found
    }
    fn expr(&mut self, min: u8, depth: usize) -> Result<()> {
        use Op::*;
        ensure!(depth < 64, "Expression is too deeply nested");
        let t = self.v.get(self.i).context("Expected a value")?.clone();
        self.i += 1;
        if t == "(" {
            self.expr(0, depth + 1)?;
            ensure!(self.eat(")"), "Expected )");
        } else if matches!(t.as_str(), "!" | "-" | "+") {
            self.expr(9, depth + 1)?;
            if t != "+" {
                self.p.ops.push(if t == "!" { Not } else { Neg })
            }
        } else if self.eat("(") {
            let h = |m| Memory(self.p.histories, m);
            let (n, op) = match t.as_str() {
                "min" => (2, Min),
                "max" => (2, Max),
                "abs" => (1, Abs),
                "sqrt" => (1, Sqrt),
                "floor" => (1, Floor),
                "ceil" => (1, Ceil),
                "sin" => (1, Sin),
                "cos" => (1, Cos),
                "round" => (1, Round),
                "defined" => (1, Defined),
                "coalesce" => (2, Coalesce),
                "if" => (3, If),
                "clamp" => (3, Clamp),
                "prev" => (1, h(self::Memory::Prev)),
                "changed" => (1, h(self::Memory::Change)),
                "delta" => (1, h(self::Memory::Delta)),
                "running" => (1, h(self::Memory::Running)),
                "lag" => (2, h(self::Memory::Lag)),
                "rolling" => (2, h(self::Memory::Sum)),
                "avg" => (2, h(self::Memory::Mean)),
                "rate" => (2, h(self::Memory::Rate)),
                _ => bail!("Unknown function {t}"),
            };
            self.p.histories += usize::from(matches!(op, Memory(..)));
            for j in 0..n {
                if j != 0 {
                    ensure!(self.eat(","), "{t} takes {n} arguments");
                }
                self.expr(0, depth + 1)?;
            }
            ensure!(self.eat(")"), "{t} needs {n} arguments and )");
            self.p.ops.push(op);
        } else {
            let op = match t.as_str() {
                "true" => Value(1.),
                "false" => Value(0.),
                "undefined" => Value(UN),
                _ if t.parse::<f64>().is_ok() => Value(clean(t.parse()?)),
                _ => {
                    ensure!(
                        !matches!(
                            t.as_str(),
                            ")" | ","
                                | "*"
                                | "/"
                                | "%"
                                | "&&"
                                | "||"
                                | "<"
                                | ">"
                                | "=="
                                | "!="
                                | ">="
                                | "<="
                                | "^"
                        ),
                        "Expected a value"
                    );
                    Var(self.p.register(&t))
                }
            };
            self.p.ops.push(op);
        }
        while let Some(sym) = self.v.get(self.i) {
            let (prec, op) = match sym.as_str() {
                "||" => (1, Or),
                "&&" => (2, And),
                "==" => (3, Eq),
                "!=" => (3, Ne),
                ">" => (4, Gt),
                "<" => (4, Lt),
                ">=" => (4, Ge),
                "<=" => (4, Le),
                "+" => (5, Add),
                "-" => (5, Sub),
                "*" => (6, Mul),
                "/" => (6, Div),
                "%" => (6, Mod),
                "^" => (7, Pow),
                _ => break,
            };
            if prec < min {
                break;
            }
            self.i += 1;
            self.expr(prec + u8::from(prec != 7), depth + 1)?;
            self.p.ops.push(op);
        }
        Ok(())
    }
}
impl Program {
    fn register(&mut self, k: &str) -> usize {
        if let Some(i) = self.names.iter().position(|v| v == k) {
            i
        } else {
            self.names.push(k.into());
            self.names.len() - 1
        }
    }
    pub fn compile(src: &str) -> Result<Self> {
        ensure!(src.len() <= 65536, "Program exceeds 64 KiB");
        let mut p = Self::default();
        for (i, line) in src.lines().enumerate() {
            let raw = line.split('#').next().unwrap_or("").trim();
            if raw.is_empty() {
                continue;
            }
            (|| -> Result<()> {
                let (verb, body) = raw
                    .split_once(char::is_whitespace)
                    .context("Expected a command and expression")?;
                let body = body.trim();
                if verb == "on" {
                    ensure!(
                        p.source.is_empty() && p.lines.is_empty(),
                        "Use one source at the start"
                    );
                    p.source = body.into();
                    return Ok(());
                }
                let mode = match verb {
                    "let" => Mode::Let,
                    "state" => Mode::State,
                    "plot" => Mode::Plot,
                    "sum" => Mode::Sum,
                    "mean" => Mode::Mean,
                    "last" => Mode::Last,
                    "min" => Mode::Min,
                    "max" => Mode::Max,
                    "when" => Mode::When,
                    "mark" => Mode::Mark,
                    "test" => Mode::Test,
                    _ => bail!("Unknown command {verb}"),
                };
                let (name, expr) = if mode == Mode::When {
                    ("", body)
                } else {
                    let (a, b) = body.split_once('=').context("Expected name = expression")?;
                    ensure!(valid(a.trim()), "Use a simple output name");
                    (a.trim(), b)
                };
                let mut parser = Parser {
                    v: tokens(expr)?,
                    i: 0,
                    p: &mut p,
                };
                parser.expr(0, 0)?;
                ensure!(parser.i == parser.v.len(), "Unexpected extra input");
                let reg = if matches!(mode, Mode::Let | Mode::State | Mode::Test) {
                    if mode != Mode::Test {
                        p.locals.push(name.into());
                    }
                    p.register(name)
                } else {
                    0
                };
                p.lines.push(Line {
                    name: name.into(),
                    mode,
                    end: p.ops.len(),
                    reg,
                });
                Ok(())
            })()
            .with_context(|| format!("Line {}", i + 1))?;
        }
        ensure!(
            matches!(
                p.source.as_str(),
                "players"
                    | "ticks"
                    | "actors"
                    | "slots"
                    | "enemies"
                    | "hits"
                    | "rolls"
                    | "drops"
                    | "transfers"
                    | "rng"
            ) || p.source.strip_prefix("event ").is_some_and(valid),
            "Start with on players, ticks, actors, slots, enemies, hits, rolls, drops, transfers, rng or event NAME"
        );
        ensure!(
            p.lines
                .iter()
                .any(|l| !matches!(l.mode, Mode::When | Mode::Let | Mode::State)),
            "Include a plot, summary or marker"
        );
        Ok(p)
    }
    pub fn inputs(&self) -> impl Iterator<Item = &str> {
        self.names
            .iter()
            .filter(|n| !self.locals.contains(n))
            .map(String::as_str)
    }
    pub fn start(&self) -> State {
        State {
            regs: vec![UN; self.names.len()],
            hist: (0..self.histories).map(|_| History::default()).collect(),
            counts: vec![0; self.lines.len()],
            outputs: vec![UN; self.lines.len()],
            ..Default::default()
        }
    }
    pub fn eval(&self, state: &mut State, reset: bool, mut get: impl FnMut(&str) -> Option<f64>) {
        if reset {
            state.regs.fill(UN);
            for h in &mut state.hist {
                *h = History::default()
            }
        }
        for (i, k) in self.names.iter().enumerate() {
            if !self.locals.contains(k) {
                state.regs[i] = get(k).map_or(UN, clean)
            }
        }
        state.seen += 1;
        state.accepted = true;
        let mut from = 0;
        for (i, line) in self.lines.iter().enumerate() {
            if !state.accepted {
                if matches!(line.mode, Mode::Plot | Mode::Mark) {
                    state.outputs[i] = UN
                }
                continue;
            }
            for op in &self.ops[from..line.end] {
                state.op(*op)
            }
            from = line.end;
            let x = state.stack.pop().unwrap();
            match line.mode {
                Mode::Let | Mode::State => state.regs[line.reg] = x,
                Mode::When => state.accepted = x.is_finite() && x != 0.,
                Mode::Plot | Mode::Mark => state.outputs[i] = x,
                Mode::Test => {
                    let b = state.regs[line.reg];
                    if let Some(n) = super::crit::denominator(b)
                        && (x == 0. || x == 1.)
                    {
                        let trial = &mut state.trial;
                        trial.rolls += 1;
                        trial.crits += x as usize;
                        *trial.chances.entry(n).or_default() += 1;
                    }
                }
                _ if x.is_finite() => {
                    let count = state.counts[i];
                    let prev = state.outputs[i];
                    state.outputs[i] = if count == 0 {
                        x
                    } else {
                        match line.mode {
                            Mode::Mean => prev + (x - prev) / (count as f64 + 1.),
                            Mode::Min => prev.min(x),
                            Mode::Max => prev.max(x),
                            Mode::Last => x,
                            _ => prev + x,
                        }
                    };
                    state.counts[i] += 1
                }
                _ => (),
            }
        }
    }
    pub fn value(&self, s: &State, k: &str) -> Option<f64> {
        let i = self.lines.iter().position(|l| l.name == k)?;
        s.get(i)
    }
}

impl State {
    pub fn get(&self, i: usize) -> Option<f64> {
        self.outputs.get(i).copied().filter(|v| v.is_finite())
    }
    pub fn finish(&mut self) {
        self.trial.finish()
    }
    fn pop(&mut self) -> f64 {
        self.stack.pop().expect("compiled expression")
    }
    fn op(&mut self, op: Op) {
        use Op::*;
        let x = match op {
            Value(x) => x,
            Var(i) => self.regs[i],
            Neg => -self.pop(),
            Not => {
                let v = self.pop();
                if v.is_finite() { boolean(v == 0.) } else { UN }
            }
            Defined => boolean(self.pop().is_finite()),
            Abs => self.pop().abs(),
            Floor => self.pop().floor(),
            Ceil => self.pop().ceil(),
            Round => self.pop().round(),
            Sqrt => self.pop().sqrt(),
            Cos => self.pop().cos(),
            Sin => self.pop().sin(),
            Clamp | If => {
                let c = self.pop();
                let b = self.pop();
                let a = self.pop();
                if !a.is_finite() {
                    UN
                } else if matches!(op, If) {
                    if a == 0. { c } else { b }
                } else if b <= c {
                    a.clamp(b, c)
                } else {
                    UN
                }
            }
            Memory(i, kind) => {
                use self::Memory::*;
                let n = if matches!(kind, Lag | Sum | Mean | Rate) {
                    self.pop()
                } else {
                    1.
                };
                let x = self.pop();
                let h = &mut self.hist[i];
                if n < 1. || n.fract() != 0. {
                    UN
                } else if matches!(kind, Running) {
                    if x.is_finite() {
                        h.sum += x;
                        h.sum
                    } else {
                        UN
                    }
                } else {
                    let n = n as usize;
                    let prior = h
                        .samples
                        .len()
                        .checked_sub(n)
                        .and_then(|j| h.samples.get(j))
                        .copied()
                        .unwrap_or(UN);
                    h.samples.push_back(x);
                    if x.is_finite() {
                        h.sum += x
                    } else {
                        h.unknown += 1
                    }
                    while h.samples.len() > n {
                        let t = h.samples.pop_front().unwrap();
                        if t.is_finite() {
                            h.sum -= t
                        } else {
                            h.unknown -= 1
                        }
                    }
                    match kind {
                        Prev | Lag => prior,
                        Delta => x - prior,
                        Change if prior.is_finite() && x.is_finite() => boolean(x != prior),
                        Change => UN,
                        _ if h.unknown > 0 => UN,
                        Sum => h.sum,
                        Rate => h.sum * 30. / h.samples.len() as f64,
                        _ => h.sum / h.samples.len() as f64,
                    }
                }
            }
            _ => {
                let b = self.pop();
                let a = self.pop();
                match op {
                    Coalesce => {
                        if a.is_finite() {
                            a
                        } else {
                            b
                        }
                    }
                    And if a == 0. || b == 0. => 0.,
                    Or if a.is_finite() && a != 0. || b.is_finite() && b != 0. => 1.,
                    _ if !a.is_finite() || !b.is_finite() => UN,
                    Add => a + b,
                    Sub => a - b,
                    Mul => a * b,
                    Div => a / b,
                    Mod => a % b,
                    Pow => a.powf(b),
                    Min => a.min(b),
                    Max => a.max(b),
                    And => 1.,
                    Or => 0.,
                    Lt => boolean(a < b),
                    Gt => boolean(a > b),
                    Le => boolean(a <= b),
                    Ge => boolean(a >= b),
                    Eq => boolean(a == b),
                    Ne => boolean(a != b),
                    _ => unreachable!(),
                }
            }
        };
        self.stack.push(clean(x))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arithmetic_and_unknown() {
        let p=Program::compile("on players\nlet a = 2 * 3 + 2^3\nplot b = a == 14 && !defined(x)\nplot c = coalesce(x, a)\nplot d = if(defined(x), 1/x, undefined)\nplot e = min(x, 1)\nplot f = x != 0").unwrap();
        let mut s = p.start();
        p.eval(&mut s, false, |_| None);
        assert_eq!(s.get(1), Some(1.));
        assert_eq!(s.get(2), Some(14.));
        for i in 3..6 {
            assert_eq!(s.get(i), None)
        }
        p.eval(&mut s, false, |_| Some(0.));
        assert_eq!(s.get(3), None);
        assert_eq!(s.get(4), Some(0.));
    }
    #[test]
    fn state_and_gaps() {
        let p=Program::compile("on players\nstate t = coalesce(t, 0)+1\nplot v = t\nplot r = rate(x, 2)\nplot d = delta(x)").unwrap();
        let mut s = p.start();
        for x in [1., 3.] {
            p.eval(&mut s, false, |_| Some(x))
        }
        assert_eq!(s.get(1), Some(2.));
        assert_eq!(s.get(2), Some(60.));
        assert_eq!(s.get(3), Some(2.));
        p.eval(&mut s, true, |_| None);
        assert_eq!(s.get(1), Some(1.));
        assert_eq!(s.get(2), None);
        assert_eq!(s.get(3), None);
    }
    #[test]
    fn templates_compile() {
        for (_, src) in PRESETS {
            Program::compile(src).unwrap();
        }
        for bad in [
            "on players\nplot f = (",
            "on players\nplot y = system(x)",
            "on ticks\nplot x = max(2)",
        ] {
            assert!(Program::compile(bad).is_err());
        }
    }
}

#[derive(Default, Debug, Clone)]
pub(super) struct Transfer {
    pub tick: u64,
    pub slot: u64,
    pub uid: u64,
    pub source: u64,
    pub rank: u32,
    pub generation: u32,
    pub moved: u64,
    pub death: u64,
    pub priority: u32,
    pub wander: Option<bool>,
    pub active: bool,
    pub normal: bool,
    pub reset: bool,
    pub same: bool,
    pub strict: bool,
    pub checkout: bool,
    pub checked: bool,
    pub death_seen: bool,
    pub verified: bool,
    pub direction: [f64; 2],
    pub event: Option<usize>,
}
impl Transfer {
    pub(super) fn field(&self, k: &str) -> Option<f64> {
        Some(match k {
            "rank" => self.rank as f64,
            "source_uid" => self.source as f64,
            "generation" => self.generation as f64,
            "moved" => self.moved as f64,
            "death" => self.death as f64,
            "priority" => self.priority as f64,
            "wander" => boolean(self.wander?),
            "active" => boolean(self.active),
            "normal" => boolean(self.normal),
            "reset" => boolean(self.reset),
            "same_direction" => boolean(self.same),
            "strict" => boolean(self.strict),
            "checkout" => boolean(self.checkout),
            "checkout_ok" => boolean(self.checked),
            "death_seen" => boolean(self.death_seen),
            "verified" => boolean(self.verified),
            "dx" => self.direction[0],
            "dy" => self.direction[1],
            _ => return None,
        })
    }
}
impl super::Delta {
    // Silence on a covered, occupied tick is an observed count of zero.
    // A missing counter is still missing. Never coerce absent arbitrary inputs.
    pub(super) fn for_tick(&self, k: &str, covered: bool) -> Option<f64> {
        if k == "damage_tick" {
            if self.unmeasured_hits != 0 {
                return None;
            }
            return self.effective.or_else(|| {
                (covered
                    && self.health.is_some()
                    && self.dealt.unwrap_or_default() == 0.
                    && self.shown.is_none())
                .then_some(0.)
            });
        }
        self.field(k)
    }

    pub(super) fn field(&self, k: &str) -> Option<f64> {
        match k {
            "health" => self.health,
            "dealt" => self.dealt,
            "effective" => self
                .effective
                .or_else(|| (self.dealt == Some(0.) && self.unmeasured_hits == 0).then_some(0.)),
            "hp_change" => self.hp,
            "received" => self.received,
            "healed" => self.heals,
            "bracket" => self.bracket,
            "zero_damage" => self.zero,
            "measured" => Some(self.measured_hits as f64),
            "number_hits" => Some(self.number_hits as f64),
            "unmeasured" => Some(self.unmeasured_hits as f64),
            "shown" => self.shown,
            _ => None,
        }
    }
}
pub(super) fn item_field(e: &super::items::Entry, k: &str) -> Option<f64> {
    Some(match k {
        "item" => e.item? as f64,
        "variant" => e.variant? as f64,
        "first" => e.first as f64,
        "last" => e.last as f64,
        "x" => e.x?,
        "y" => e.y?,
        "source_uid" => e.evidence.actor? as f64,
        "assigned" => e.evidence.assigned_item? as f64,
        "weapon" => e.evidence.assigned_weapon? as f64,
        "hud_copy" => 0.,
        "partial" => boolean(e.evidence.partial),
        "random" => boolean(e.selection.starts_with("Random")),
        "scripted" => boolean(e.selection.starts_with("Scripted")),
        _ => return None,
    })
}
#[derive(Clone, Debug)]
pub(super) struct Impact {
    pub tick: u64,
    pub slot: u64,
    pub uid: u64,
    pub target: u64,
    pub call: u64,
    pub before: Option<f64>,
    pub after: Option<f64>,
    pub number: Option<f64>,
    pub critical: Option<bool>,
    pub melee: bool,
}
impl Impact {
    fn field(&self, k: &str) -> Option<f64> {
        match k {
            "target" => Some(self.target as f64),
            "call_id" => Some(self.call as f64),
            "before" => self.before,
            "after" => self.after,
            "number" => self.number,
            "critical" => self.critical.map(boolean),
            "melee" => Some(boolean(self.melee)),
            _ => None,
        }
    }
}
pub struct Input<'a> {
    pub tick: u64,
    pub slot: u64,
    pub uid: u64,
    pub reset: bool,
    pub note: &'a str,
    pub read: &'a dyn Fn(&str) -> Option<f64>,
}
impl super::Index {
    pub fn visit_inputs(
        &self,
        source: &str,
        ctx: u32,
        lo: u64,
        hi: u64,
        mut visit: impl FnMut(Input<'_>) -> Result<()>,
    ) -> Result<()> {
        ensure!(lo <= hi, "Start is after end");
        match source {
            "players" => {
                if let Some(c) = self.contexts.get(&ctx) {
                    for (i, rows) in c.rows.iter().enumerate() {
                        let mut old = None;
                        for d in &rows[rows.partition_point(|d| d.tick < lo)
                            ..rows.partition_point(|d| d.tick <= hi)]
                        {
                            let reset = d.reset || old != Some((d.tick, d.uid));
                            old = Some((d.tick.saturating_add(1), d.uid));
                            visit(Input {
                                tick: d.tick,
                                slot: i as u64 + 1,
                                uid: d.uid,
                                reset,
                                note: "",
                                read: &|k| d.for_tick(k, self.combat || !c.impacts.is_empty()),
                            })?;
                        }
                    }
                }
            }
            "rolls" => self.rolls.visit(ctx, lo, hi, visit)?,
            "hits" => {
                if let Some(c) = self.contexts.get(&ctx) {
                    for h in c.impacts.iter().filter(|h| (lo..=hi).contains(&h.tick)) {
                        visit(Input {
                            tick: h.tick,
                            slot: h.slot,
                            uid: h.uid,
                            reset: false,
                            note: "",
                            read: &|k| h.field(k),
                        })?;
                    }
                }
            }
            "drops" => {
                for e in self.drops.report(ctx, lo, hi, false).rows {
                    let note = format!("{} · {} · {}", e.name, e.origin, e.selection);
                    visit(Input {
                        tick: e.from,
                        slot: e.slot,
                        uid: e.uid,
                        reset: false,
                        note: &note,
                        read: &|k| item_field(&e, k),
                    })?;
                }
            }
            "transfers" => {
                if let Some(c) = self.contexts.get(&ctx) {
                    for t in &c.transfers {
                        let event = t.event.and_then(|i| self.instances.get(i));
                        let end = event.map_or(t.tick, |e| e.end);
                        if end < lo || t.tick > hi {
                            continue;
                        }
                        let note = format!(
                            "E{} #{} · {}–{} · {}",
                            t.slot,
                            t.uid,
                            t.tick,
                            end,
                            if t.verified { "observed" } else { "candidate" }
                        );
                        visit(Input {
                            tick: t.tick.max(lo),
                            slot: t.slot,
                            uid: t.uid,
                            reset: false,
                            note: &note,
                            read: &|k| match k {
                                "start" => Some(t.tick as f64),
                                "end" => Some(end as f64),
                                _ => t.field(k),
                            },
                        })?;
                    }
                }
            }
            _ => bail!("Unknown indexed source"),
        }
        Ok(())
    }
}
