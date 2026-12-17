// Verify during the existing ordered RNG pass. There is one native generator
// across contexts, so a range query must never restart it at the range boundary.
use super::{Model, Record, pair};
use serde::Serialize;
use std::collections::HashMap;

type Key = (u32, u64);
pub type Range = Option<(u32, u64, u64)>;
#[derive(Debug, Clone, Default, Copy, Serialize)]
pub struct Counts {
    pub draws: u64,
    pub verified_draws: u64,
    pub from_seed: u64,
    pub calls: u64,
    pub verified_calls: u64,
    pub no_draw: u64,
    pub seeds: u64,
    pub checkpoints: u64,
    pub boundaries: u64,
}
impl Counts {
    fn add(&mut self, x: &Self) {
        self.draws += x.draws;
        self.verified_draws += x.verified_draws;
        self.from_seed += x.from_seed;
        self.calls += x.calls;
        self.verified_calls += x.verified_calls;
        self.no_draw += x.no_draw;
        self.seeds += x.seeds;
        self.checkpoints += x.checkpoints;
        self.boundaries += x.boundaries;
    }
}
#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    pub at: Option<Key>,
    pub sequence: u64,
    pub call: u64,
    pub mismatch: bool,
    pub reason: String,
}
#[derive(Default, Debug, Clone)]
pub struct Coherence {
    // Run-length group records. Revisiting the same tick is allowed.
    groups: Vec<(Option<Key>, Counts)>,
    totals: Counts,
    pub issues: Vec<Finding>,
    ended: bool,
}
#[derive(Debug, Clone, Default, Serialize)]
pub struct Report {
    pub counts: Counts,
    pub mismatches: usize,
    pub incomplete: usize,
    pub status: &'static str,
    pub outside: usize,
    #[serde(skip)]
    pub rows: Vec<usize>,
}
fn in_range(key: Option<Key>, range: Range) -> bool {
    range.is_none_or(|(ctx, lo, hi)| key.is_some_and(|(c, t)| c == ctx && (lo..=hi).contains(&t)))
}
impl Coherence {
    pub fn report(&self, range: Range) -> Report {
        let mut report = Report::default();
        if range.is_none() {
            report.counts = self.totals
        } else {
            for (k, counts) in &self.groups {
                if in_range(*k, range) {
                    report.counts.add(counts);
                }
            }
        }
        for (i, f) in self.issues.iter().enumerate() {
            // Unscoped coverage warnings cannot safely be assigned to a tick.
            if !in_range(f.at, range) && f.at.is_some() {
                report.outside += 1;
                continue;
            }
            report.rows.push(i);
            if f.mismatch && (range.is_none() || f.at.is_some()) {
                report.mismatches += 1
            } else {
                report.incomplete += 1
            }
        }
        let c = report.counts;
        report.status = if report.mismatches > 0 {
            "Mismatch"
        } else if report.incomplete > 0
            || c.calls != c.verified_calls
            || c.draws != c.verified_draws
        {
            "Incomplete"
        } else if c.calls + c.draws == 0 {
            "No rolls to check"
        } else if !self.ended {
            "Incomplete"
        } else {
            "Coherent"
        };
        report
    }
    fn note(&mut self, r: &Record, mismatch: bool, reason: impl Into<String>) {
        self.issues.push(Finding {
            at: key(r),
            sequence: r.seq,
            call: r.call,
            mismatch,
            reason: reason.into(),
        })
    }
}
fn key(r: &Record) -> Option<Key> {
    (r.flags & 1 != 0).then_some((r.context, r.tick))
}
#[derive(Default)]
pub struct Verifier {
    pending: HashMap<u64, Record>,
    ordinal: Option<u64>,
    selection: bool,
    seed_chain: bool,
    open: HashMap<Key, u64>,
}
fn convert(tag: u32, n: u32) -> Option<u32> {
    match tag {
        0x8000_0000 | 8 => None,
        2 => Some(n & 255),
        4 => Some(n),
        16 => {
            let f = f32::from_bits(n);
            Some(if (-2147483648.0..2147483648.0).contains(&f) {
                (f as i32) as u32
            } else {
                0x8000_0000
            })
        }
        _ => Some(0),
    }
}
fn check_call(r: &Record, draw: Option<&Record>) -> Result<(), (bool, String)> {
    let d = &r.d;
    if r.flags & (2 | 4 | 128) != 0 || r.flags & 24 != 24 {
        return Err((false, "Argument or result was not observed reliably".into()));
    }
    let undefined = d[2] == 0x8000_0000;
    if undefined != (r.flags & 64 != 0) {
        return Err((true, "Undefined flag disagrees with argument".into()));
    }
    let bound = if undefined {
        1
    } else if let Some(n) = convert(d[2], d[3]) {
        if r.flags & 32 == 0 {
            return Err((false, "No captured primitive bound".into()));
        }
        if d[7] != n || d[8] != n.max(1) {
            return Err((
                true,
                format!(
                    "Expected converted n {} and bound {}, read {} and {}",
                    n as i32,
                    n.max(1),
                    d[7] as i32,
                    d[8]
                ),
            ));
        }
        n.max(1)
    } else {
        return Err((
            false,
            "String conversion is not independently verifiable".into(),
        ));
    };
    let need = u32::from(bound > 1);
    if d[9] != need {
        return Err((
            true,
            format!("Bound {bound} expected {need} draw, reported {}", d[9]),
        ));
    }
    if d[13].wrapping_sub(d[12]) != need {
        return Err((true, "Native call count changed by the wrong amount".into()));
    }
    let expected = if need == 0 {
        if draw.is_some() || d[10] != d[11] {
            return Err((true, "A zero-draw call consumed generator state".into()));
        }
        0
    } else {
        let Some(a) = draw else {
            return Err((false, "Missing matching native draw".into()));
        };
        if a.flags & (2 | 4 | 128) != 0 {
            return Err((false, "Matching draw has a capture warning".into()));
        }
        if key(a) != key(r)
            || a.thread != r.thread
            || a.d[10] != 1
            || a.d[5] != d[14]
            || a.d[1] != d[10]
            || a.d[2] != d[11]
            || a.d[6] != d[12]
            || a.d[7] != d[12]
        {
            return Err((
                true,
                "Draw origin, mask, indices or counters disagree with the call".into(),
            ));
        }
        (a.d[0] & d[14]) % bound
    };
    if d[4] != 0 || d[5] != 4 || d[6] != expected {
        return Err((
            true,
            format!(
                "Expected integer {expected} for bound {bound}, read type {} value {}",
                d[5], d[6]
            ),
        ));
    }
    Ok(())
}
impl Verifier {
    pub fn new(selection: bool) -> Self {
        Self {
            selection,
            ..Self::default()
        }
    }
    pub fn consume(&mut self, a: &mut Coherence, m: &mut Model, r: &Record, off: u64) {
        let mut n = Counts::default();
        let prev = (m.checked_draws, m.checked_states, m.checked_ticks);
        let at = key(r);
        let seq = m.last_seq.unwrap_or(0).checked_add(1);
        let gap = seq != Some(r.seq);
        let fault = r.flags & (2 | 4 | 128 | 256) != 0;
        if gap {
            a.note(
                r,
                false,
                format!("Sequence discontinuity after {}", m.last_seq.unwrap_or(0)),
            );
            self.ordinal = None;
            self.pending.clear();
        }
        if m.ended {
            a.note(r, false, "Record after stream end")
        }
        if fault {
            a.note(r, false, format!("Capture warning flags 0x{:x}", r.flags))
        }
        if m.pending.is_some() && r.kind != 2 {
            a.note(r, false, "Checkpoint word set interrupted");
            m.pending = None;
            m.state = None;
        }
        let before = m.state.as_ref().map(|s| s.index);
        let comparable = before.is_some() && !gap && !fault;
        if gap || fault || before.is_none() {
            self.seed_chain = false;
        }
        m.consume(r, off);
        // A contradictory or standalone checkpoint must never be presented
        // as though we had reproduced its state from a preceding seed.
        if r.kind == 4 {
            self.seed_chain = m.state.is_some() && !fault;
        }
        if m.state.is_none() || (r.kind == 2 && m.anchor.is_some() && m.checked_states == prev.1) {
            self.seed_chain = false;
        }
        let d = &r.d;
        match r.kind {
            1 => {
                if m.pending.is_none() {
                    a.note(r, false, "Malformed checkpoint header")
                }
            }
            2 => {
                if m.anchor.is_some() {
                    if m.checked_states != prev.1 {
                        n.checkpoints = 1
                    } else if comparable {
                        a.note(
                            r,
                            true,
                            "Full 624-word state or index disagrees with the preceding draws",
                        )
                    }
                } else if m.pending.is_none() {
                    a.note(r, false, "Invalid, orphaned or unreadable state chunk")
                }
            }
            3 => {
                n.draws = 1;
                if m.checked_draws != prev.0 {
                    n.from_seed = u64::from(self.seed_chain);
                    n.verified_draws = 1
                } else if comparable {
                    a.note(
                        r,
                        true,
                        format!(
                            "MT draw mismatch at index {}. Recorded {} → {}, raw 0x{:08x}",
                            before.unwrap(),
                            d[1],
                            d[2],
                            d[0]
                        ),
                    )
                } else if !fault {
                    a.note(r, false, "No valid preceding state for this draw")
                }
                let ordinal = pair(d, 8);
                if self
                    .ordinal
                    .is_some_and(|p| p.checked_add(1) != Some(ordinal))
                {
                    a.note(r, false, "Native draw ordinal skipped or repeated")
                }
                self.ordinal = Some(ordinal);
                if r.call != 0 && !(self.selection && at.is_none()) {
                    if self.pending.insert(r.call, r.clone()).is_some() {
                        a.note(r, true, "More than one draw for this random(n) ID")
                    }
                } else if r.call == 0 && d[10] == 1 {
                    a.note(r, false, "ActionRandom draw without a call ID")
                }
            }
            4 => {
                n.seeds = 1;
                if !fault && d[2] != 624 {
                    a.note(r, true, "Seed did not reset the generator index to 624")
                }
                if comparable && before != Some(d[1] as usize) {
                    a.note(r, true, "Pre-seed generator index differs")
                }
            }
            5 => {
                n.calls = 1;
                let draw = self.pending.remove(&r.call);
                if r.call == 0 {
                    a.note(r, false, "Call has no identifier")
                } else if let Err((mismatch, msg)) = check_call(r, draw.as_ref()) {
                    a.note(r, mismatch, msg)
                } else if comparable && before != Some(d[11] as usize) {
                    a.note(r, true, "Call's final index differs from generator state")
                } else {
                    n.verified_calls = 1;
                    n.no_draw = u64::from(d[9] == 0);
                }
            }
            6 | 7 => {
                if m.checked_ticks != prev.2 {
                    n.boundaries = 1
                } else if comparable {
                    a.note(
                        r,
                        true,
                        format!("Expected tick MT index {}, read {}", before.unwrap(), d[0]),
                    )
                } else if !fault {
                    a.note(r, false, "No verified state at tick boundary")
                }
                if let Some(k) = at {
                    if r.kind == 6 {
                        if self.open.insert(k, r.seq).is_some() {
                            a.note(r, false, "Repeated tick start")
                        }
                    } else if self.open.remove(&k).is_none() {
                        a.note(r, false, "Tick end without its start")
                    }
                }
            }
            8 => {
                a.ended = true;
                if !m.clean {
                    a.note(r,false,format!("End marker reports {} dropped, {} read faults, {} overlaps, {} descriptor warnings",pair(d,6),d[8],d[9],d[10]))
                }
                if [pair(d, 0), pair(d, 2), pair(d, 4)]
                    != [a.totals.draws, a.totals.calls, a.totals.seeds]
                {
                    a.note(
                        r,
                        false,
                        "End totals disagree with observed draws, calls or seeds",
                    )
                }
            }
            9 => {}
            _ => a.note(r, false, "Unknown RNG event"),
        }
        if matches!(r.kind, 2..=7) {
            a.totals.add(&n);
            if let Some((k, x)) = a.groups.last_mut()
                && *k == at
            {
                x.add(&n)
            } else {
                a.groups.push((at, n))
            }
        }
    }
    pub fn finish(self, a: &mut Coherence, m: &Model, bytes: u64) {
        for (_, r) in self.pending {
            a.note(&r, false, "Native draw has no matching random(n) return")
        }
        for (k, sequence) in self.open {
            a.issues.push(Finding {
                at: Some(k),
                sequence,
                call: 0,
                mismatch: false,
                reason: "Tick start without its end".into(),
            })
        }
        if bytes > 0 {
            for (bad, reason) in [
                (!m.ended, "Missing RNG end marker"),
                (m.pending.is_some(), "Incomplete final checkpoint"),
                (
                    !(bytes - 64).is_multiple_of(128),
                    "Partial final RNG record",
                ),
            ] {
                if bad {
                    a.issues.push(Finding {
                        at: None,
                        sequence: m.last_seq.unwrap_or_default(),
                        call: 0,
                        mismatch: false,
                        reason: reason.into(),
                    })
                }
            }
        }
        a.issues.sort_by_key(|f| f.sequence);
    }
}
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    fn event(k: u32) -> Record {
        let mut r = Record::parse(&[0; 128]).unwrap();
        r.kind = k;
        r.context = 2;
        r.tick = 45;
        r.flags = 1;
        r
    }
    fn example() -> Vec<Record> {
        let mut seed = event(4);
        seed.d[0] = 42;
        seed.d[2] = 624;
        let mut d = event(3);
        d.call = 4;
        d.d[0] = super::super::State::seeded(42).next_word();
        d.d[1] = 624;
        d.d[2] = 1;
        d.d[5] = 0x7fffffff;
        d.d[8] = 1;
        d.d[10] = 1;
        let mut r = event(5);
        r.flags = 57;
        r.call = 4;
        r.d[2] = 4;
        r.d[3] = 11;
        r.d[5] = 4;
        r.d[6] = (d.d[0] & d.d[5]) % 11;
        r.d[7] = 11;
        r.d[8] = 11;
        r.d[9] = 1;
        r.d[10] = 624;
        r.d[11] = 1;
        r.d[13] = 1;
        r.d[14] = d.d[5];
        let mut end = event(8);
        end.flags = 0;
        end.d[0] = 1;
        end.d[2] = 1;
        end.d[4] = 1;
        let mut rows = vec![seed, d, r, end];
        for (i, r) in rows.iter_mut().enumerate() {
            r.seq = i as u64 + 1
        }
        rows
    }
    fn verify(rows: &[Record]) -> Coherence {
        let (mut a, mut m, mut v) = (Coherence::default(), Model::default(), Verifier::default());
        for r in rows {
            v.consume(&mut a, &mut m, r, r.seq * 128)
        }
        v.finish(&mut a, &m, 64 + rows.len() as u64 * 128);
        a
    }
    pub(crate) fn coherent_sample() -> Coherence {
        verify(&example())
    }
    #[test]
    fn coherent_and_scoped() {
        let a = verify(&example());
        assert_eq!(a.report(None).counts.from_seed, 1);
        assert_eq!(a.report(None).status, "Coherent");
        assert_eq!(a.report(Some((2, 45, 45))).counts.verified_calls, 1);
        assert_eq!(a.report(Some((2, 46, 50))).status, "No rolls to check")
    }
    #[test]
    fn distinguish_damaged_return_and_missing_draw() {
        let mut rows = example();
        rows[2].d[6] ^= 1;
        let a = verify(&rows);
        assert_eq!(a.report(None).mismatches, 1);
        assert_eq!(a.issues[0].sequence, 3);
        let mut rows = example();
        rows.remove(1);
        assert_eq!(verify(&rows).report(None).status, "Incomplete");
        let mut rows = example();
        rows[1].d[0] ^= 1;
        assert_eq!(verify(&rows).report(None).status, "Mismatch");
        assert_eq!(verify(&example()[..3]).report(None).status, "Incomplete")
    }
    #[test]
    fn zero_one_undefined_and_unsupported() {
        let mut r = event(5);
        r.flags = 57;
        r.d[5] = 4;
        r.d[8] = 1;
        for (ty, bits, n) in [(4, 0, 0), (16, 1.8f32.to_bits(), 1), (2, 257, 1)] {
            r.d[2] = ty;
            r.d[3] = bits;
            r.d[7] = n;
            assert!(check_call(&r, None).is_ok());
        }
        r.flags = 89;
        r.d[2] = 0x80000000;
        assert!(check_call(&r, None).is_ok());
        r.flags = 25;
        r.d[2] = 8;
        assert!(!check_call(&r, None).unwrap_err().0);
        assert_eq!(convert(16, (-3.7f32).to_bits()), Some((-3i32) as u32));
        assert_eq!(convert(16, f32::NAN.to_bits()), Some(0x80000000))
    }
    #[test]
    fn multiple_contexts_share_one_generator() {
        let mut rows = example();
        rows[0].context = 4;
        rows[1].d[8] = 73;
        let a = verify(&rows);
        assert_eq!(a.report(Some((2, 45, 45))).status, "Coherent");
        rows[1].context = 9;
        assert_eq!(verify(&rows).report(None).status, "Mismatch")
    }
    #[test]
    #[ignore = "Set CT_RNG_STREAM to an exported clean full stream"]
    fn full_rng_stream() {
        use std::io::Read;
        let path = std::env::var("CT_RNG_STREAM").unwrap();
        let f = std::fs::File::open(path).unwrap();
        let bytes = f.metadata().unwrap().len();
        let mut f = std::io::BufReader::new(f);
        let mut h = [0; 64];
        f.read_exact(&mut h).unwrap();
        assert_eq!(&h[..8], b"CCTRNG01");
        let (mut a, mut m, mut v) = (Coherence::default(), Model::default(), Verifier::default());
        for off in (64..bytes).step_by(128) {
            let mut b = [0; 128];
            f.read_exact(&mut b).unwrap();
            v.consume(&mut a, &mut m, &Record::parse(&b).unwrap(), off);
        }
        v.finish(&mut a, &m, bytes);
        println!("{}", serde_json::to_string(&a.report(None)).unwrap());
        for x in a.issues.iter().take(8) {
            println!("{x:?}")
        }
        assert_eq!(a.report(None).status, "Coherent")
    }
}
