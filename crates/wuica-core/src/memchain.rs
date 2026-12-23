//! Loop-carried dependency chains through memory: a store whose value a later load reads (store forwarding), as the
//! simulation modelled them. Not part of the reference's outputs (its report, the limits and the bottlenecks stay as they
//! are); the analysis adds them to the response beside the critical path (docs/WASM-API.md, `memoryChains`).
//!
//! The static latency graph (`facile`, the Dependencies limit) does not say this: its edge from a store to a load of the same
//! address has the store's latency to memory from the tables (0 for most stores: no edge) and no forwarding delay, and it does
//! not know memory renaming. The simulation does: a load whose store buffer entry is that of an earlier store gets its value
//! `storeForwardDelay` (+ `storeForwardFailDelay`) cycles after the store's data (address) is ready, unless memory renaming
//! gives it the stored register's value directly (`Sim::compute_ready_cycle`).
//!
//! The chains are found in a graph of the uops of the last relevant round as the simulation ran them: a node per uop of the
//! loop body (an instruction and the position of the uop in it), an edge from the uop that wrote a value to each uop that
//! read it, with the latency the simulation gave the value (its ready cycle less the producer's dispatch cycle, plus the cycles
//! until this reader could use it: a bypass delay, a value that the renamer computed), the number of iterations between them,
//! and the slack: how much later than that the reader was dispatched. A load that waited for a store gets a node of its own for
//! its value from memory: an edge to it from the store's data uop (1 cycle) or address uop (5 cycles), and one from it to each
//! reader of the load (the forwarding delay). The load's own edge to its readers keeps its latency (the address path). A load
//! whose value came by memory renaming gets edges from the producers of the stored register instead (no memory node: the memory
//! is not on the chain). A load whose forwarding failed and that waited for older instructions, which kept the store from being
//! written to the cache, has no memory node either: the wait is theirs.
//!
//! In the steady state the dispatch cycles advance by the throughput (tp) per iteration, so a cycle of the graph over T
//! iterations has a latency of T * tp less the slack of its edges. The cycle through a memory node with the least slack
//! (Dijkstra) is a chain if its latency per iteration accounts for the simulated throughput: at least 98 % of it, as
//! `printBottlenecks` names a limit a bottleneck (and not above it by more than that). A chain through memory that is
//! shorter than another limit, register chains included, has slack and is not named.
//!
//! The cost: nothing beyond a look at the loads that read a store unless one of them waited for the store and was read on
//! time; then a graph of one round's uops (about 0.15 ms for the 2,949 instructions of the SHA-256 showcase, whose
//! simulation takes about 10 ms). A long block can have a chain per load, each through most of the block: the search ends
//! once the chains have `MAX_STEPS` steps together or the searches have looked at `MAX_EDGES` edges.

use crate::model::{InstrList, Operand};
use crate::sim::{SimResult, READY_UNSET};
use serde::Serialize;

/// A loop-carried dependency chain through memory that accounts for the simulated throughput.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MemoryChain {
    /// the latency of the chain per iteration (cycles)
    pub cycles: f64,
    /// the instructions on the chain in order, starting at a load that reads a store; the latencies add up to `cycles`
    /// times the number of iterations the chain spans (1 for a chain from one iteration to the next)
    pub steps: Vec<ChainStep>,
}

/// An instruction on a [`MemoryChain`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChainStep {
    /// the row of the uop table
    pub row: usize,
    /// the cycles the chain spends in this instruction (a load that reads a store: the forwarding delay, with the penalty
    /// when forwarding fails, and a load-op instruction's operation; a store: until its data or address is ready for the
    /// load)
    pub latency: i64,
    /// for a load that reads a store on the chain: its memory operand (e.g. "[rbp+0x20]")
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
}

/// A load for which store forwarding fails and that waited for the store.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FailedForward {
    /// the row of the uop table
    pub row: usize,
    /// its memory operand
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
}

/// The [`FailedForward`] loads of the last round, in the order of the rows.
pub fn failed_forwards(instrs: &InstrList, r: &SimResult, row_of_instr: &[usize]) -> Vec<FailedForward> {
    let mut out: Vec<FailedForward> = Vec::new();
    for s in r.store_loads.iter().filter(|s| s.fails && s.waited) {
        let Some((slot, rnd)) = slot_of(r, s.load) else { continue };
        let Some(&row) = row_of_instr.get(slot.instr as usize) else { continue };
        if rnd != r.last_relevant_round {
            continue;
        }
        if out.iter().all(|f| f.row != row) {
            out.push(FailedForward { row, address: mem_operand(instrs, slot.instr as usize) });
        }
    }
    out.sort_by_key(|f| f.row);
    out
}

/// A node of the graph: a uop of the loop body (an instruction, the position of the uop in it), or the value from memory of
/// a load that read a store
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Slot {
    instr: u32,
    /// the position of the uop among the instruction's uops (register merge uops from MERGE, stack sync uops from SYNC)
    pos: u32,
    mem: bool,
}

/// the edges are those into the uops of this many of the last relevant rounds (the steady state repeats them)
const CONSUMER_ROUNDS: i64 = 1;
/// no further chain is looked for once those found have this many steps together (the response would grow with the square of
/// the block's length)
const MAX_STEPS: usize = 10_000;
/// nor once the searches have looked at this many edges (the time would)
const MAX_EDGES: usize = 20_000_000;
const MERGE: u32 = 1 << 20;
const SYNC: u32 = 1 << 21;

/// The memory chains of a simulation that account for its throughput, the longest first. `row_of_instr`: the row of the uop
/// table of each instruction.
pub fn memory_chains(instrs: &InstrList, r: &SimResult, row_of_instr: &[usize]) -> Vec<MemoryChain> {
    // nothing to find if no load waited for a store (the common case: a look at the loads that read a store)
    if !(r.tp > 0.0) || !r.store_loads.iter().any(|s| s.waited) {
        return Vec::new();
    }
    let mut consumers = Vec::new();
    for list in &r.relevant_instr_instances_for_instr {
        for &inst in list {
            let ii = &r.instr_instances[inst as usize];
            if ii.rnd >= r.last_relevant_round - (CONSUMER_ROUNDS - 1) {
                let main = ii.uops().flat_map(|l| r.laminated_uops[l as usize].unfused_uops());
                let extra = ii.reg_merge_uops.iter().chain(&ii.stack_sync_uops).flat_map(|&l| r.laminated_uops[l as usize].unfused_uops());
                consumers.extend(main.chain(extra));
            }
        }
    }
    // A chain that accounts for the throughput has at most the 2 % per iteration it may fall short of it as slack (a chain over
    // two iterations: 4 %; plus a cycle or two): an edge with more is not on such a chain. Nothing to find (and no graph
    // to make) if no reader of a value from memory was on time.
    let slack = (0.04 * r.tp).ceil() as i64 + 2;
    let on_time = |v: u32| {
        let (start, n) = r.uops[v as usize].ren_in;
        (start..start + n).any(|j| {
            let slack = slack + input_delay(r, j);
            let Some(p) = r.ren_lists.get(j as usize).and_then(|&k| r.ren_ops.get(k as usize)).map(|o| o.uop) else { return false };
            matches!(r.store_loads.binary_search_by_key(&p, |s| s.load), Ok(k) if read_on_time(r, k, v, slack))
        })
    };
    if !consumers.iter().any(|&v| on_time(v)) {
        return Vec::new();
    }
    let mut raw = RawEdges { slack, edges: Vec::new() };
    for &v in &consumers {
        raw.add_inputs(r, v);
    }
    Graph::new(r, raw.edges).chains(instrs, r, row_of_instr, slack)
}

/// how much later than it was ready the reader could use the input `r.ren_lists[j]`
fn input_delay(r: &SimResult, j: u32) -> i64 {
    r.input_delays.binary_search_by_key(&j, |d| d.0).map_or(0, |k| r.input_delays[k].1)
}

/// whether the uop `v` read the value of the load `r.store_loads[k]` within `slack` cycles after it was ready, where that
/// value waited for a store (store forwarding), and not for older instructions that kept the store from being written
fn read_on_time(r: &SimResult, k: usize, v: u32, slack: i64) -> bool {
    let sl = &r.store_loads[k];
    sl.waited && !sl.renamed && sl.held <= slack && sl.ready != READY_UNSET && r.uops.get(v as usize).and_then(|u| u.dispatched).is_some_and(|d| d - sl.ready <= slack)
}

/// The edges of the graph between the uops as the simulation ran them, before their nodes are numbered. Only the edges on
/// time are kept: those whose reader was dispatched no later than `slack` cycles after the edge's latency (on a chain that
/// accounts for the throughput, every edge is on time).
struct RawEdges {
    slack: i64,
    edges: Vec<(Slot, Slot, Edge)>,
}

/// An edge: the value of `source` is ready `cost` cycles after it was dispatched, for `target`, `time` iterations later;
/// `target` was dispatched `slack` cycles after that
#[derive(Debug, Clone, Copy)]
struct Edge {
    source: u32,
    target: u32,
    cost: i64,
    time: i64,
    slack: i64,
}

impl RawEdges {
    /// an edge from `a` (in round `ra`, dispatched in cycle `da`) to `b` (round `rb`, dispatched `db`) whose value is ready
    /// `cost` cycles after `da`
    fn edge(&mut self, (a, ra, da): (Slot, i64, i64), (b, rb, db): (Slot, i64, i64), cost: i64) {
        let slack = db - (da + cost);
        if rb >= ra && slack <= self.slack {
            self.edges.push((a, b, Edge { source: 0, target: 0, cost, time: rb - ra, slack: slack.max(0) }));
        }
    }

    /// the edges into the uop `v` (of the last relevant rounds)
    fn add_inputs(&mut self, r: &SimResult, v: u32) {
        let uop = &r.uops[v as usize];
        if uop.eliminated {
            return;
        }
        let (Some((vs, vr)), Some(dv)) = (slot_of(r, v), uop.dispatched) else { return };
        let to = (vs, vr, dv);
        let (start, n) = uop.ren_in;
        for j in start..start + n {
            let Some(&ro) = r.ren_lists.get(j as usize).and_then(|&k| r.ren_ops.get(k as usize)) else { continue };
            let p = ro.uop;
            let (Some((ps, pr)), Some(dp)) = (slot_of(r, p), r.uops.get(p as usize).and_then(|u| u.dispatched)) else { continue };
            let late = input_delay(r, j);
            match r.store_loads.binary_search_by_key(&p, |s| s.load) {
                Ok(k) if r.store_loads[k].renamed => {
                    // memory renaming: the value of the register that was stored, as soon as it is ready
                    for &(s, is_data) in stores_of(r, k) {
                        if !is_data {
                            continue;
                        }
                        let (s_start, s_n) = r.uops[s as usize].ren_in;
                        for j2 in s_start..s_start + s_n {
                            let Some(&ro2) = r.ren_lists.get(j2 as usize).and_then(|&k| r.ren_ops.get(k as usize)) else { continue };
                            let q = ro2.uop;
                            let (Some((qs, qr)), Some(dq)) = (slot_of(r, q), r.uops.get(q as usize).and_then(|u| u.dispatched)) else { continue };
                            if ro2.ready != READY_UNSET && ro2.ready >= dq {
                                self.edge((qs, qr, dq), to, ro2.ready - dq + late);
                            }
                        }
                    }
                }
                Ok(k) => {
                    // store forwarding: the load's address path, and the path from the store through memory
                    let sl = r.store_loads[k];
                    self.edge((ps, pr, dp), to, ro.lat - sl.lat_reduced as i64 + late);
                    if !read_on_time(r, k, v, self.slack + late) {
                        continue; // (the memory path to `v` is not on a chain that accounts for the throughput)
                    }
                    let m = Slot { mem: true, ..ps };
                    // (the memory node's "dispatch": when the value is ready, less the delay that its edge to `v` has)
                    let dm = sl.ready - sl.delay;
                    self.edge((m, pr, dm), to, sl.delay + late);
                    for &(s, is_data) in stores_of(r, k) {
                        let (Some((ss, sr)), Some(ds)) = (slot_of(r, s), r.uops.get(s as usize).and_then(|u| u.dispatched)) else { continue };
                        // (on time if the store's data or address, with the delay, made the value as late as it was)
                        self.edge((ss, sr, ds), (m, pr, dm), if is_data { 1 } else { 5 });
                    }
                }
                Err(_) => {
                    if ro.ready != READY_UNSET && ro.ready >= dp {
                        self.edge((ps, pr, dp), to, ro.ready - dp + late); // (not for a value the uop does not compute: a zero idiom)
                    }
                }
            }
        }
    }
}

/// The graph: the nodes of the edges numbered, and the edges grouped by their source
struct Graph {
    slots: Vec<Slot>,
    /// the edges of node `v` are `edges[start[v]..start[v + 1]]`
    edges: Vec<Edge>,
    start: Vec<usize>,
}

impl Graph {
    fn new(r: &SimResult, raw: Vec<(Slot, Slot, Edge)>) -> Graph {
        // a number for each possible node: per instruction, its uops (as many as an instance of it has), two register merge
        // uops, two stack sync uops, and a memory node per uop (a node outside these has no number: its edges are left out)
        let n_main: Vec<u32> = r
            .relevant_instr_instances_for_instr
            .iter()
            .map(|list| list.first().map_or(0, |&i| r.instr_instances[i as usize].uops().map(|l| r.laminated_uops[l as usize].n_uops).sum()))
            .collect();
        let mut base = Vec::with_capacity(n_main.len());
        let mut total = 0u32;
        for &n in &n_main {
            base.push(total);
            total += 2 * n + 4;
        }
        let number = |s: &Slot| -> Option<u32> {
            let n = *n_main.get(s.instr as usize)?;
            let off = match s.pos {
                p if s.mem => (p < n).then_some(n + 4 + p)?,
                p if p >= SYNC => (p - SYNC < 2).then_some(n + 2 + p - SYNC)?,
                p if p >= MERGE => (p - MERGE < 2).then_some(n + p - MERGE)?,
                p => (p < n).then_some(p)?,
            };
            Some(base[s.instr as usize] + off)
        };
        // the nodes numbered in the order in which they appear
        let mut dense = vec![u32::MAX; total as usize];
        let mut slots = Vec::new();
        let mut id = |s: &Slot| -> Option<u32> {
            let k = number(s)? as usize;
            if dense[k] == u32::MAX {
                dense[k] = slots.len() as u32;
                slots.push(*s);
            }
            Some(dense[k])
        };
        let mut numbered = Vec::with_capacity(raw.len());
        for (a, b, e) in raw {
            if let (Some(source), Some(target)) = (id(&a), id(&b)) {
                numbered.push(Edge { source, target, ..e });
            }
        }
        // grouped by source (a counting sort)
        let n = slots.len();
        let mut start = vec![0usize; n + 1];
        for e in &numbered {
            start[e.source as usize + 1] += 1;
        }
        for i in 0..n {
            start[i + 1] += start[i];
        }
        let mut next = start.clone();
        let mut edges = numbered.clone();
        for e in numbered {
            edges[next[e.source as usize]] = e;
            next[e.source as usize] += 1;
        }
        Graph { slots, edges, start }
    }

    /// For each memory node: the cycle through it with the least slack (Dijkstra; the slack of an edge is not negative), if
    /// that is at most `budget`: the longest one per iteration of those that span as many iterations. A chain if its latency
    /// per iteration accounts for the throughput.
    fn chains(&self, instrs: &InstrList, r: &SimResult, row_of_instr: &[usize], budget: i64) -> Vec<MemoryChain> {
        let n = self.slots.len();
        let mut out: Vec<MemoryChain> = Vec::new();
        let mut on_chain = vec![false; n];
        let mut dist = vec![i64::MAX; n];
        let mut via: Vec<u32> = vec![u32::MAX; n]; // the edge (index into `edges`) by which a node was reached
        let mut heap = std::collections::BinaryHeap::new();
        let (mut n_steps, mut n_edges) = (0, 0);
        for m in (0..n as u32).filter(|&m| self.slots[m as usize].mem) {
            if n_steps >= MAX_STEPS || n_edges >= MAX_EDGES {
                break;
            }
            if on_chain[m as usize] {
                continue; // (on a chain found from another memory node)
            }
            dist.fill(i64::MAX);
            via.fill(u32::MAX);
            heap.clear();
            // from the edges that leave m, back to m
            let mut back: Option<(i64, u32)> = None;
            for k in self.start[m as usize]..self.start[m as usize + 1] {
                let e = &self.edges[k];
                if e.slack <= budget && e.slack < dist[e.target as usize] {
                    dist[e.target as usize] = e.slack;
                    via[e.target as usize] = k as u32;
                    heap.push(std::cmp::Reverse((e.slack, e.target)));
                }
            }
            while let Some(std::cmp::Reverse((d, v))) = heap.pop() {
                if d > dist[v as usize] {
                    continue;
                }
                if v == m {
                    back = Some((d, via[m as usize]));
                    break;
                }
                n_edges += self.start[v as usize + 1] - self.start[v as usize];
                for k in self.start[v as usize]..self.start[v as usize + 1] {
                    let e = &self.edges[k];
                    let d2 = d + e.slack;
                    if d2 <= budget && d2 < dist[e.target as usize] {
                        dist[e.target as usize] = d2;
                        via[e.target as usize] = k as u32;
                        heap.push(std::cmp::Reverse((d2, e.target)));
                    }
                }
            }
            let Some((_, last)) = back else { continue };
            // the cycle's edges in order, from m
            let mut cycle = vec![self.edges[last as usize]];
            while cycle.last().map(|e| e.source) != Some(m) && cycle.len() <= n {
                let src = cycle.last().map_or(m, |e| e.source);
                cycle.push(self.edges[via[src as usize] as usize]);
            }
            cycle.reverse();
            let cost: i64 = cycle.iter().map(|e| e.cost).sum();
            let time: i64 = cycle.iter().map(|e| e.time).sum();
            if time <= 0 || cycle.first().map(|e| e.source) != Some(m) {
                continue;
            }
            let cycles = cost as f64 / time as f64;
            if !(cycles >= 0.98 * r.tp && cycles * 0.98 <= r.tp) {
                continue;
            }
            for e in &cycle {
                on_chain[e.source as usize] = true;
            }
            if let Some(steps) = self.steps(&cycle, instrs, row_of_instr) {
                n_steps += steps.len();
                out.push(MemoryChain { cycles, steps });
            }
        }
        out.sort_by(|a, b| b.cycles.total_cmp(&a.cycles).then(a.steps[0].row.cmp(&b.steps[0].row)));
        out
    }

    /// The steps of a cycle (its edges in order, `edges[k].target == edges[k + 1].source`): the nodes grouped by instruction,
    /// each with the costs of the edges that leave it, starting at a memory node
    fn steps(&self, cycle: &[Edge], instrs: &InstrList, row_of_instr: &[usize]) -> Option<Vec<ChainStep>> {
        let len = cycle.len();
        let slot = |k: usize| self.slots[cycle[k % len].source as usize];
        // the first node of the group of the first memory node
        let m = (0..len).find(|&k| slot(k).mem)?;
        let mut first = m;
        for _ in 0..len {
            let prev = (first + len - 1) % len;
            if prev == m || slot(prev).instr != slot(m).instr {
                break;
            }
            first = prev;
        }
        let mut steps: Vec<ChainStep> = Vec::new();
        let mut last_instr = None;
        for k in first..first + len {
            let s = slot(k);
            if last_instr != Some(s.instr) {
                steps.push(ChainStep { row: *row_of_instr.get(s.instr as usize)?, latency: 0, address: None });
                last_instr = Some(s.instr);
            }
            let step = steps.last_mut()?;
            step.latency += cycle[k % len].cost;
            if s.mem && step.address.is_none() {
                step.address = mem_operand(instrs, s.instr as usize);
            }
        }
        Some(steps)
    }
}

/// the store uops of `r.store_loads[k]`
fn stores_of(r: &SimResult, k: usize) -> &[(u32, bool)] {
    let (s, n) = r.store_loads[k].stores;
    r.store_load_stores.get(s as usize..(s + n) as usize).unwrap_or(&[])
}

/// The node of a uop (its instruction and position) and the round of its instance; `None` for a uop that is not one
fn slot_of(r: &SimResult, u: u32) -> Option<(Slot, i64)> {
    let uop = r.uops.get(u as usize)?;
    let ii = r.instr_instances.get(uop.instr_instance as usize)?;
    let in_list = |list: &[u32]| list.iter().position(|&l| r.laminated_uops.get(l as usize).is_some_and(|l| l.unfused_uops().contains(&u)));
    let pos = if uop.is_reg_merge_uop {
        MERGE + in_list(&ii.reg_merge_uops)? as u32
    } else if uop.is_stack_sync_uop {
        SYNC + in_list(&ii.stack_sync_uops)? as u32
    } else {
        let first = r.laminated_uops.get(ii.first_uop as usize)?.first_uop;
        u.checked_sub(first)?
    };
    Some((Slot { instr: ii.instr, pos, mem: false }, ii.rnd))
}

/// The memory operand that an instruction reads, in Intel syntax ("[rbp+0x20]", "[rdx+rax*1]", "[rip-0x8]")
fn mem_operand(instrs: &InstrList, instr: usize) -> Option<String> {
    let i = instrs.instrs.get(instr)?;
    let op = *i.input_mem_operands.first()?;
    let Operand::Mem { mem_addr: m } = instrs.operands.get(op as usize)? else { return None };
    let mut s = String::from("[");
    if let Some(b) = &m.base {
        s.push_str(&b.to_lowercase());
    }
    if let Some(x) = &m.index {
        if s.len() > 1 {
            s.push('+');
        }
        s.push_str(&format!("{}*{}", x.to_lowercase(), m.scale.unwrap_or(1)));
    }
    match m.disp {
        Some(d) if d != 0 || s.len() == 1 => {
            let sign = if d < 0 { "-" } else if s.len() > 1 { "+" } else { "" };
            s.push_str(&format!("{sign}0x{:x}", d.unsigned_abs()));
        }
        _ => {}
    }
    s.push(']');
    Some(s)
}
