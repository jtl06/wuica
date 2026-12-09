//! The `-json` output (`generateJSONOutput`) written as JSON directly, without a tree of `serde_json::Value`s.
//!
//! The reference builds a dict per event and dumps it; [`SimResult::to_json`] (feature `trace-oracle`, the tests' oracle) did
//! the same with `serde_json::Value`s: some 20 times the size of the text in small allocations, about 85 % of the time of a
//! request with a trace (docs/PORTING.md, "Checks"). Here one pass over the instruction instances, in the order of `to_json`,
//! records each event as a small value (which uop, of what kind), and a [`Serialize`] implementation writes them; numbers and
//! strings are formatted by serde_json as before. The text is the same byte for byte (`crates/wuica/tests/trace_oracle.rs`
//! compares it with the oracle's: on a sample of the simulation fixtures by default, on every case with
//! `WUICA_TRACE_ORACLE_ALL=1`). What has to be kept from the dicts:
//! - the keys of a cycle are in the order of their first event (the events are appended instance by instance, so a cycle
//!   can list `addedToRS` before `addedToIQ`); `cycle` is always first, and every cycle up to `max_cycle` is written;
//! - `dispatched` is a dict keyed by port: a second dispatch to the same port in a cycle replaces the first one's uop and
//!   keeps its place;
//! - `dependsOn` lists the dicts of the producers that were already written when the uop entered the scheduler (in the
//!   order of the instances), the uop itself included.

use super::prep::NONE;
use super::SimResult;
use serde::ser::{SerializeMap, SerializeSeq, Serializer};
use serde::Serialize;
use serde_json::value::RawValue;

/// The keys of a cycle's events, in the order of the reference's dict when they come first.
const KEYS: [&str; 10] =
    ["addedToIQ", "removedFromIQ", "addedToIDQ", "removedFromIDQ", "addedToRB", "removedFromRB", "addedToRS", "readyForDispatch", "dispatched", "executed"];
const ADDED_TO_IQ: u8 = 0;
const REMOVED_FROM_IQ: u8 = 1;
const ADDED_TO_IDQ: u8 = 2;
const REMOVED_FROM_IDQ: u8 = 3;
const ADDED_TO_RB: u8 = 4;
const REMOVED_FROM_RB: u8 = 5;
const ADDED_TO_RS: u8 = 6;
const READY_FOR_DISPATCH: u8 = 7;
const DISPATCHED: u8 = 8;
const EXECUTED: u8 = 9;

/// A uop's dict: `{rnd, instrID, lamUopID, [regMergeUop | stackSyncUop: true], [fUopID, [uopID]]}`.
#[derive(Clone, Copy)]
struct Desc {
    rnd: i64,
    instr: u32,
    lam: usize,
    /// 0: none, 1: regMergeUop, 2: stackSyncUop
    flag: u8,
    fused: Option<usize>,
    unfused: Option<usize>,
}

#[derive(Clone, Copy)]
enum Item<'a> {
    /// `{rnd, instr}`
    Instance { rnd: i64, instr: u32 },
    /// a laminated uop's dict and its `source`
    Lam(Desc, Option<&'static str>),
    /// a fused or unfused uop's dict
    Uop(Desc),
    /// an unfused uop's dict and its `dependsOn`: `deps[start..start + len]`
    Rs(Desc, u32, u32),
    /// `dispatched`: the port's name (`Port` + it is the key) and the uop's dict
    Port(&'a str, Desc),
}

struct Event<'a> {
    cycle: u32,
    /// the place of the key in its cycle (the order of first events)
    rank: u8,
    key: u8,
    item: Item<'a>,
}

/// The events of a trace, before they are written.
pub(crate) struct Trace<'a> {
    r: &'a SimResult,
    instr_list: Vec<InstrEntry<'a>>,
    n_cycles: usize,
    /// by cycle, then by rank; in the order of the instances within a key
    events: Vec<Event<'a>>,
    deps: Vec<Desc>,
}

struct InstrEntry<'a> {
    asm: &'a str,
    opcode: &'a str,
    url: String,
    id: usize,
    macro_fused_with_next: bool,
    /// the source of the instruction's first instance, if it has one
    source: Option<Option<&'static str>>,
}

impl SimResult {
    /// The content of the `-json` output (`generateJSONOutput`) as JSON text: the same text as
    /// `serde_json::to_string(&self.to_json())`.
    pub fn trace_json(&self) -> Box<RawValue> {
        serde_json::value::to_raw_value(&Trace::new(self)).expect("the trace is serializable")
    }
}

impl<'a> Trace<'a> {
    fn new(r: &'a SimResult) -> Trace<'a> {
        let max_cycle = r.max_cycle;
        let mut first_instance: Vec<Option<u32>> = vec![None; r.instrs.len()];
        for &inst in &r.all_generated_instr_instances {
            let i = r.instr_instances[inst as usize].instr as usize;
            if first_instance[i].is_none() {
                first_instance[i] = Some(inst);
            }
        }
        let instr_list = r
            .instrs
            .iter()
            .enumerate()
            .map(|(id, instr)| InstrEntry {
                asm: &instr.asm,
                opcode: &instr.opcode,
                url: super::get_url(&instr.instr_str),
                id,
                macro_fused_with_next: instr.macro_fused_with_next_instr,
                source: first_instance[id].map(|inst| r.instr_instances[inst as usize].source.map(|s| s.as_str())),
            })
            .collect();

        let n_cycles = (max_cycle + 1).max(0) as usize;
        // per cycle: the rank of each key (u8::MAX: no event yet) and the number of keys
        let mut ranks: Vec<[u8; 10]> = vec![[u8::MAX; 10]; n_cycles];
        let mut n_keys: Vec<u8> = vec![0; n_cycles];
        let mut events: Vec<Event<'a>> = Vec::new();
        let mut push = |cycle: i64, key: u8, item: Item<'a>| {
            let c = cycle as usize;
            let rank = &mut ranks[c][key as usize];
            if *rank == u8::MAX {
                *rank = n_keys[c];
                n_keys[c] += 1;
            }
            events.push(Event { cycle: c as u32, rank: *rank, key, item });
        };
        let in_range = |c: Option<i64>| c.filter(|&c| c >= 0 && c <= max_cycle);

        let mut deps: Vec<Desc> = Vec::new();
        // the dict of each unfused uop, once it has been written (dependsOn lists only those)
        let mut unfused_dict: Vec<Option<Desc>> = vec![None; r.uops.len()];
        for &inst_id in &r.all_generated_instr_instances {
            let inst = &r.instr_instances[inst_id as usize];
            let (instr, rnd) = (inst.instr, inst.rnd);
            if let Some(c) = in_range(inst.predecoded) {
                push(c, ADDED_TO_IQ, Item::Instance { rnd, instr });
            }
            if let Some(c) = in_range(inst.removed_from_iq) {
                push(c, REMOVED_FROM_IQ, Item::Instance { rnd, instr });
            }
            let n_merge = inst.reg_merge_uops.len();
            let n_sync = inst.stack_sync_uops.len();
            let lam_uops = inst.reg_merge_uops.iter().copied().chain(inst.stack_sync_uops.iter().copied()).chain(inst.uops());
            for (lam_i, l) in lam_uops.enumerate() {
                let lam = &r.laminated_uops[l as usize];
                let flag = if lam_i < n_merge {
                    1
                } else if lam_i < n_merge + n_sync {
                    2
                } else {
                    0
                };
                let base = Desc { rnd, instr, lam: lam_i, flag, fused: None, unfused: None };
                if let Some(c) = in_range(lam.added_to_idq) {
                    push(c, ADDED_TO_IDQ, Item::Lam(base, lam.uop_source.map(|s| s.as_str())));
                }
                for (f_i, f) in lam.fused_uops().enumerate() {
                    let f_uop = &r.fused_uops[f as usize];
                    let fd = Desc { fused: Some(f_i), ..base };
                    if let Some(c) = in_range(f_uop.issued) {
                        if lam.added_to_idq.is_some() && f_i == 0 {
                            push(c, REMOVED_FROM_IDQ, Item::Uop(fd));
                        }
                        push(c, ADDED_TO_RB, Item::Uop(fd));
                    }
                    if let Some(c) = in_range(f_uop.retired) {
                        push(c, REMOVED_FROM_RB, Item::Uop(fd));
                    }
                    for (u_i, u) in f_uop.unfused_uops().enumerate() {
                        let uop = &r.uops[u as usize];
                        let ud = Desc { unfused: Some(u_i), ..fd };
                        unfused_dict[u as usize] = Some(ud);
                        if let Some(c) = in_range(f_uop.issued) {
                            if uop.executed != Some(c as f64) {
                                let start = deps.len();
                                let (s, n) = uop.ren_in;
                                for j in s..s + n {
                                    let producer = r.ren_ops[r.ren_lists[j as usize] as usize].uop;
                                    if producer != NONE {
                                        if let Some(d) = unfused_dict[producer as usize] {
                                            deps.push(d);
                                        }
                                    }
                                }
                                push(c, ADDED_TO_RS, Item::Rs(ud, start as u32, (deps.len() - start) as u32));
                            }
                        }
                        if let Some(c) = in_range(uop.ready_for_dispatch) {
                            push(c, READY_FOR_DISPATCH, Item::Uop(ud));
                        }
                        if let Some(c) = in_range(uop.dispatched) {
                            let port: &'a str = match uop.actual_port {
                                Some(p) => r.ports[p as usize].as_str(),
                                None => "",
                            };
                            push(c, DISPATCHED, Item::Port(port, ud));
                        }
                        // the reference fails if the cycle is a float (fractional throughput limits); the event is added to the
                        // cycle in which the fractional cycle lies
                        if let Some(e) = uop.executed {
                            if e <= max_cycle as f64 && e >= 0.0 {
                                push(e.floor() as i64, EXECUTED, Item::Uop(ud));
                            }
                        }
                    }
                }
            }
        }
        // by cycle, then by the order of the keys' first events (stable: the order of the instances within a key)
        events.sort_by_key(|e| (e.cycle, e.rank));
        Trace { r, instr_list, n_cycles, events, deps }
    }
}

impl Serialize for Trace<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(Some(3))?;
        m.serialize_entry("parameters", &self.r.parameters)?;
        m.serialize_entry("instructions", &self.instr_list)?;
        m.serialize_entry("cycles", &Cycles(self))?;
        m.end()
    }
}

impl Serialize for InstrEntry<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(None)?;
        m.serialize_entry("asm", self.asm)?;
        m.serialize_entry("opcode", self.opcode)?;
        m.serialize_entry("url", &self.url)?;
        m.serialize_entry("instrID", &self.id)?;
        if self.macro_fused_with_next {
            m.serialize_entry("macroFusedWithNextInstr", &true)?;
        }
        if let Some(source) = self.source {
            m.serialize_entry("source", &source)?;
        }
        m.end()
    }
}

struct Cycles<'t, 'a>(&'t Trace<'a>);

impl Serialize for Cycles<'_, '_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let t = self.0;
        let mut seq = s.serialize_seq(Some(t.n_cycles))?;
        let mut at = 0;
        for cycle in 0..t.n_cycles {
            let start = at;
            while at < t.events.len() && t.events[at].cycle as usize == cycle {
                at += 1;
            }
            seq.serialize_element(&Cycle { t, cycle, events: &t.events[start..at] })?;
        }
        seq.end()
    }
}

struct Cycle<'t, 'a> {
    t: &'t Trace<'a>,
    cycle: usize,
    /// sorted by rank
    events: &'t [Event<'a>],
}

impl Serialize for Cycle<'_, '_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(None)?;
        m.serialize_entry("cycle", &self.cycle)?;
        let mut at = 0;
        while at < self.events.len() {
            let start = at;
            let rank = self.events[at].rank;
            while at < self.events.len() && self.events[at].rank == rank {
                at += 1;
            }
            let group = &self.events[start..at];
            let key = group[0].key;
            if key == DISPATCHED {
                m.serialize_entry(KEYS[key as usize], &Dispatched(group))?;
            } else {
                m.serialize_entry(KEYS[key as usize], &Group { t: self.t, events: group })?;
            }
        }
        m.end()
    }
}

struct Group<'t, 'a> {
    t: &'t Trace<'a>,
    events: &'t [Event<'a>],
}

impl Serialize for Group<'_, '_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut seq = s.serialize_seq(Some(self.events.len()))?;
        for e in self.events {
            match e.item {
                Item::Instance { rnd, instr } => seq.serialize_element(&InstanceDict { rnd, instr })?,
                Item::Lam(d, source) => seq.serialize_element(&DescDict { d, source: Some(source), deps: None })?,
                Item::Uop(d) | Item::Port(_, d) => seq.serialize_element(&DescDict { d, source: None, deps: None })?,
                Item::Rs(d, start, len) => {
                    let deps = &self.t.deps[start as usize..(start + len) as usize];
                    seq.serialize_element(&DescDict { d, source: None, deps: Some(deps) })?
                }
            }
        }
        seq.end()
    }
}

/// `dispatched` of a cycle: `{"Port<name>": dict}`; a port that comes again keeps its first place and gets the last dict
struct Dispatched<'t, 'a>(&'t [Event<'a>]);

impl Serialize for Dispatched<'_, '_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut ports: Vec<(&str, Desc)> = Vec::with_capacity(self.0.len());
        for e in self.0 {
            if let Item::Port(name, d) = e.item {
                match ports.iter_mut().find(|(n, _)| *n == name) {
                    Some(p) => p.1 = d,
                    None => ports.push((name, d)),
                }
            }
        }
        let mut m = s.serialize_map(Some(ports.len()))?;
        for (name, d) in ports {
            m.serialize_entry(&PortKey(name), &DescDict { d, source: None, deps: None })?;
        }
        m.end()
    }
}

/// `"Port" + name`
struct PortKey<'n>(&'n str);

impl Serialize for PortKey<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(&format_args!("Port{}", self.0))
    }
}

struct InstanceDict {
    rnd: i64,
    instr: u32,
}

impl Serialize for InstanceDict {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(Some(2))?;
        m.serialize_entry("rnd", &self.rnd)?;
        m.serialize_entry("instr", &self.instr)?;
        m.end()
    }
}

/// a uop's dict; with `source` (laminated uops: `addedToIDQ`) or `dependsOn` (`addedToRS`)
struct DescDict<'d> {
    d: Desc,
    source: Option<Option<&'static str>>,
    deps: Option<&'d [Desc]>,
}

impl Serialize for DescDict<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let d = &self.d;
        let mut m = s.serialize_map(None)?;
        m.serialize_entry("rnd", &d.rnd)?;
        m.serialize_entry("instrID", &d.instr)?;
        m.serialize_entry("lamUopID", &d.lam)?;
        match d.flag {
            1 => m.serialize_entry("regMergeUop", &true)?,
            2 => m.serialize_entry("stackSyncUop", &true)?,
            _ => {}
        }
        if let Some(source) = self.source {
            m.serialize_entry("source", &source)?;
        }
        if let Some(f) = d.fused {
            m.serialize_entry("fUopID", &f)?;
        }
        if let Some(u) = d.unfused {
            m.serialize_entry("uopID", &u)?;
        }
        if let Some(deps) = self.deps {
            m.serialize_entry("dependsOn", &Deps(deps))?;
        }
        m.end()
    }
}

struct Deps<'d>(&'d [Desc]);

impl Serialize for Deps<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut seq = s.serialize_seq(Some(self.0.len()))?;
        for &d in self.0 {
            seq.serialize_element(&DescDict { d, source: None, deps: None })?;
        }
        seq.end()
    }
}
