pub mod coherence;
use crate::container::{u32le, u64le};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
#[derive(Clone, Debug)]
pub struct Record {
    pub seq: u64,
    pub qpc: u64,
    pub tick: u64,
    pub call: u64,
    pub kind: u32,
    pub flags: u32,
    pub context: u32,
    pub thread: u32,
    pub d: [u32; 20],
}
impl Record {
    pub fn parse(b: &[u8]) -> Result<Self> {
        ensure!(b.len() == 128, "Invalid RNG record length");
        let mut d = [0; 20];
        for (i, x) in d.iter_mut().enumerate() {
            *x = u32le(b, 48 + i * 4);
        }
        Ok(Self {
            seq: u64le(b, 0),
            qpc: u64le(b, 8),
            tick: u64le(b, 16),
            call: u64le(b, 24),
            kind: u32le(b, 32),
            flags: u32le(b, 36),
            context: u32le(b, 40),
            thread: u32le(b, 44),
            d,
        })
    }
    pub fn name(&self) -> &'static str {
        Self::kind_name(self.kind)
    }
    pub(crate) fn kind_name(kind: u32) -> &'static str {
        match kind {
            1 => "state",
            2 => "state_words",
            3 => "draw",
            4 => "seed",
            5 => "random_n",
            6 => "tick_begin",
            7 => "tick_end",
            8 => "end",
            9 => "string_arg",
            _ => "unknown",
        }
    }
    pub fn json(&self) -> Value {
        let d = &self.d;
        let mut v = json!({"event":format!("rng_{}",self.name()),"seq":self.seq,"qpc":self.qpc,"tick":if self.flags&1!=0{Some(self.tick)}else{None},"context":self.context,"thread":self.thread,"call_id":self.call,"flags":self.flags,"raw_words":d});
        v["decoded"] = match self.kind {
            1 => {
                json!({"mt_index":d[0],"native_calls":d[1],"descriptor":d[2],"seed":d[3],"mask":d[4],"reason":d[5],"word_count":d[6],"next_function_rva":d[7],"seed_function_rva":d[8]})
            }
            2 => json!({"word_offset":d[0],"words":&d[1..]}),
            3 => {
                json!({"raw_output":d[0],"mt_index_before":d[1],"mt_index_after":d[2],"caller_rva":format!("0x{:x}",d[3]),"descriptor":d[4],"mask":d[5],"native_calls_before":d[6],"native_calls_after":d[7],"ordinal":pair(d,8),"source":d[10],"parent_as_call":pair(d,11),"seed":d[14]})
            }
            4 => {
                json!({"seed_argument":d[0],"mt_index_before":d[1],"mt_index_after":d[2],"caller_rva":d[3],"native_calls":d[4],"descriptor":d[5],"descriptor_seed":d[6],"mask":d[7]})
            }
            5 => {
                json!({"argument":typed(d[2],d[3],d[1]),"result":typed(d[5],d[6],d[4]),"converted_n":if self.flags&32!=0{Some(d[7] as i32)}else{None},"effective_bound":if self.flags&32!=0{Some(d[8])}else{None},"draws":d[9],"mt_index_before":d[10],"mt_index_after":d[11],"native_calls_before":d[12],"native_calls_after":d[13],"mask":d[14],"vm":d[0],"function":d[15],"parent_as_call":pair(d,16)})
            }
            6 | 7 => {
                json!({"mt_index":d[0],"native_calls":d[1],"seed":d[2],"mask":d[3],"draw_ordinal":pair(d,4),"seed_ordinal":pair(d,6),"descriptor":d[8]})
            }
            8 => {
                json!({"draws":pair(d,0),"random_calls":pair(d,2),"reseeds":pair(d,4),"dropped":pair(d,6),"read_faults":d[8],"overlaps":d[9],"descriptor_mismatches":d[10],"initialization_observations":d[11],"profile_samples":pair(d,12),"profile_qpc":pair(d,14),"profile_max_qpc":pair(d,16)})
            }
            9 => {
                let bytes: Vec<u8> = d[2..]
                    .iter()
                    .flat_map(|x| x.to_le_bytes())
                    .take_while(|b| *b != 0)
                    .collect();
                json!({"name_id":d[0],"string_status":d[1],"text":bytes.iter().map(|b|char::from(*b)).collect::<String>()})
            }
            _ => Value::Null,
        };
        v
    }
}
fn pair(d: &[u32], i: usize) -> u64 {
    d[i] as u64 | ((d[i + 1] as u64) << 32)
}
fn typed(tag: u32, bits: u32, object: u32) -> Value {
    json!({"type":tag,"raw_bits":format!("0x{bits:08x}"),"object":object,"value":match tag{4=>json!(bits as i32),16=>json!(f32::from_bits(bits)),2=>json!((bits&255)!=0),_=>Value::Null}})
}
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub words: Vec<u32>,
    pub index: usize,
}
impl State {
    pub fn seeded(seed: u32) -> Self {
        let mut words = vec![seed];
        for i in 1..624 {
            words.push(words[i - 1].wrapping_mul(69069));
        }
        Self { words, index: 624 }
    }
    pub fn next_word(&mut self) -> u32 {
        if self.index >= 624 {
            if self.index == 625 {
                *self = Self::seeded(4357);
            }
            for i in 0..624 {
                let joined =
                    (self.words[i] & 0x80000000) | (self.words[(i + 1) % 624] & 0x7fffffff);
                self.words[i] = self.words[(i + 397) % 624]
                    ^ (joined >> 1)
                    ^ if joined & 1 != 0 { 0x9908b0df } else { 0 };
            }
            self.index = 0;
        }
        let mut x = self.words[self.index];
        self.index += 1;
        x ^= x >> 11;
        x ^= (x << 7) & 0x9d2c5680;
        x ^= (x << 15) & 0xefc60000;
        x ^ (x >> 18)
    }
    pub fn json(&self) -> Value {
        json!({"mt_index":self.index,"words":self.words})
    }
}
struct Pending {
    call: u64,
    start: u64,
    index: usize,
    flags: u32,
    words: Vec<u32>,
    seen: [bool; 33],
}
#[derive(Default)]
pub struct Model {
    pub state: Option<State>,
    pending: Option<Pending>,
    pub warnings: Vec<String>,
    pub last_seq: Option<u64>,
    pub checked_draws: u64,
    pub checked_ticks: u64,
    pub checked_states: u64,
    pub ended: bool,
    pub clean: bool,
    pub anchor: Option<u64>,
}
impl Model {
    pub fn warn(&mut self, s: &str) {
        if self.warnings.len() < 30 && !self.warnings.iter().any(|x| x == s) {
            self.warnings.push(s.into());
        }
    }
    pub fn consume(&mut self, r: &Record, offset: u64) {
        self.anchor = None;
        if self.ended {
            self.warn("Record after RNG end marker");
        }
        if self.last_seq.is_some_and(|last| last.checked_add(1) != Some(r.seq)) {
            self.state = None;
            self.pending = None;
            self.warn("RNG sequence gap; state unavailable until a valid seed/checkpoint");
        }
        self.last_seq = Some(r.seq);
        if r.flags & (2 | 4 | 128) != 0 {
            self.warn(
                "RNG capture reports read/concurrency/descriptor warnings; coverage is unproven",
            );
            if r.flags & (2 | 4) != 0 {
                self.state = None;
            }
        }
        let d = &r.d;
        match r.kind {
            1 => {
                if d[0] <= 625 && d[6] == 624 {
                    self.pending = Some(Pending {
                        call: r.call,
                        start: offset,
                        index: d[0] as usize,
                        flags: r.flags,
                        words: vec![0; 624],
                        seen: [false; 33],
                    });
                } else {
                    self.state = None;
                    self.warn("Invalid RNG checkpoint metadata");
                }
            }
            2 => {
                let valid = if let Some(p) = &mut self.pending {
                    let i = d[0] as usize;
                    if p.call == r.call && i < 624 && i.is_multiple_of(19) && !p.seen[i / 19] {
                        let n = 19.min(624 - i);
                        p.words[i..i + n].copy_from_slice(&d[1..1 + n]);
                        p.seen[i / 19] = true;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if !valid {
                    self.warn("Invalid or orphan checkpoint word chunk");
                    self.pending = None;
                    self.state = None;
                }
                if self
                    .pending
                    .as_ref()
                    .is_some_and(|p| p.seen.iter().all(|b| *b))
                {
                    let p = self.pending.take().unwrap();
                    if p.flags & (2 | 4) == 0 {
                        let next = State {
                            words: p.words,
                            index: p.index,
                        };
                        if let Some(old) = &self.state {
                            if *old != next {
                                self.warn("RNG checkpoint continuity mismatch");
                            } else {
                                self.checked_states += 1;
                            }
                        }
                        self.state = Some(next);
                        self.anchor = Some(p.start);
                    }
                }
            }
            4 => {
                if r.flags & (2 | 4) == 0 && d[2] == 624 {
                    self.state = Some(State::seeded(d[0]));
                    self.anchor = Some(offset);
                } else {
                    self.state = None;
                    self.warn("Unreadable or invalid RNG seed");
                }
            }
            3 => {
                if self.state.is_none() {
                    self.warn("RNG draw has no recoverable preceding state");
                }
                if let Some(state) = &mut self.state {
                    let pre = state.index == d[1] as usize || (d[1] == 625 && state.index == 624);
                    if !pre || state.next_word() != d[0] || state.index != d[2] as usize {
                        self.state = None;
                        self.warn("RNG draw/state mismatch");
                    } else {
                        self.checked_draws += 1;
                    }
                }
            }
            6 | 7 => {
                if let Some(state) = &self.state {
                    if state.index != d[0] as usize {
                        self.state = None;
                        self.warn("RNG tick index mismatch");
                    } else {
                        self.checked_ticks += 1;
                    }
                }
            }
            8 => {
                if self.pending.is_some() {
                    self.warn("Incomplete RNG checkpoint at end of capture");
                }
                self.ended = true;
                self.clean = r.flags & 256 == 0 && d[6..11].iter().all(|x| *x == 0);
                if !self.clean {
                    self.warn("RNG end marker reports incomplete capture");
                }
            }
            5 | 9 => {}
            _ => self.warn("Unknown RNG record kind"),
        }
    }
}
