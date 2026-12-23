//! `Scheduler`: port assignment, dispatch, and the tracking of when uops become ready and finish.

use super::renamer::same_line_folded_offsets;
use super::prep::{domain_index, inf, pf, vc, vr, PortList, Prep, NONE, NO_WB, RES_DIV};
use super::prep::{CL_AES, CL_FLOGIC, CL_FMUL, CL_IMUL, CL_INT};
use super::queue_binding::{Bound, QueueBinding};
use super::idx;
use super::{crash, opt, FxHashMap, Sim, SimError, NO_PORT};
use crate::config::UArchConfig;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

pub mod holds;

/// the rule of `addNewUops` for uops with more than one port
#[derive(Clone, Copy, PartialEq, Eq)]
enum PortAssignment {
    /// `isAMD` or `portAssignment == 'leastLoaded'`: the least-loaded port, ties broken by `portLastAssigned`
    Amd,
    /// `portAssignment == 'ICL'` (or 10 ports)
    Icl,
    /// 8 ports
    Eight,
    /// the other microarchitectures
    Other,
}

/// The ports that the rules of the scheduler refer to by name, as indices (`NO_PORT` if there is no such port), and the
/// orders of the tie-break rules.
struct PortNames {
    p2: u8,
    p3: u8,
    p4: u8,
    p7: u8,
    p8: u8,
    p9: u8,
    /// `dividerPort`
    divider: u8,
    /// `intDividerPort`
    int_divider: u8,
    /// `secondTakenBranchPort`
    second_taken_branch: u8,
    /// '0', '1', '5'
    p0: u8,
    p1: u8,
    p5: u8,
    /// rank of each port in the order of the key `-int(port, 16)` (then the port order); `(usage, rank)` sorts like
    /// `(usage, -int(port, 16))`
    rank_neg_hex: [u8; 32],
    /// rank of each port in the order of `int(port, 16)`
    rank_hex: [u8; 32],
}


pub(crate) struct Scheduler {
    /// `len(self.uops)`
    n_uops: i64,
    port_usage: Vec<i64>,
    /// `portUsageAtStartOfCycle` of the previous and of the current cycle
    port_usage_prev_cycle: Vec<i64>,
    port_usage_cur_cycle: Vec<i64>,
    /// (indices of the ports)
    next_p23_port: u8,
    next_p49_port: u8,
    next_p78_port: u8,
    assignment: PortAssignment,
    names: PortNames,
    /// the port usage counter is decreased one cycle after uops are dispatched
    uops_dispatched_in_prev_cycle: Vec<u32>,
    /// heaps of uop indices
    ready_queue: Vec<BinaryHeap<Reverse<u32>>>,
    /// the ports whose ready queue is not empty
    ready_mask: u32,
    ready_div_uops: BinaryHeap<Reverse<u32>>,
    /// the uops that wait for the integer divider, and the cycle in which it is free again (`intDividerPort`)
    ready_int_div_uops: BinaryHeap<Reverse<u32>>,
    int_div_free: i64,
    int_div_port_free: i64,
    /// the port indices in the order in which `dispatchUops` visits them: of the ports, or with `gprReadPorts` by their kind (not used
    /// with the budget, which has its own order)
    dispatch_order: Vec<u8>,
    /// used as a tie-breaker on AMD CPUs
    port_last_assigned: Vec<i64>,
    n_ports_assigned: i64,
    /// the mask of the load ports
    pub(crate) agu_mask: u32,
    /// `aguGroupPort`: the preferred load port, and the uops of the current issue group on each port
    agu_first: usize,
    agu_in_group: Vec<i64>,
    /// the dispatch slot of each fused uop issued in this cycle (all slots count, also the extra ones of `twoSlotIndexedMem` and
    /// `microcodeDispatch`)
    pub(super) dispatch_slots: Vec<u8>,
    /// a port is only blocked with slow256BitMemAcc, splitLoadCycles, foldedShiftPortCycles or a TP key named after it
    ports_can_block: bool,
    /// `queueBinding` (None without it), and the fused uops that enter the scheduler in this cycle
    pub(super) binding: Option<Box<QueueBinding>>,
    pub(super) bound: Vec<Bound>,
    /// `loadQueueSize`: the entries in use, and the cycles in which those of the dispatched loads are freed
    pub(crate) load_queue_used: i64,
    pub(crate) load_queue_free: BinaryHeap<Reverse<i64>>,
    uops_ready_in_cycle: CycleBuckets,
    /// uops not yet added to uopsReadyInCycle (in order)
    non_ready_uops: Vec<u32>,
    /// reused buffers
    non_ready_uops_spare: Vec<u32>,
    pending_uops_spare: Vec<u32>,
    uops_dispatched_spare: Vec<u32>,
    port_combinations_buf: Vec<(u32, usize)>,
    dispatched_sorted_buf: Vec<u32>,
    /// dispatched, but not finished uops (sorted)
    pending_uops: Vec<u32>,
    pending_store_fence_uops: VecDeque<u32>,
    store_uops_since_last_store_fence: Vec<u32>,
    pending_load_fence_uops: VecDeque<u32>,
    load_uops_since_last_load_fence: Vec<u32>,
    /// for how many remaining cycles a resource will be blocked
    blocked_resources: Vec<f64>,
    /// the resources that may be non-zero (each once): the others stay 0 in updateBlockedResources
    blocked_active: Vec<u32>,
    blocked_is_active: Vec<bool>,
    /// a resource became free or a fence finished at the end of this cycle: uops that waited for it can become ready in the next one
    wakes_next_cycle: bool,
    /// uops that have an operand that is written by a non-executed uop: producer uop -> uops (in insertion order), as linked
    /// lists in `dep_nodes`: (first node, last node) for each producer
    dep_lists: Vec<(u32, u32)>,
    /// (uop, next node)
    dep_nodes: Vec<(u32, u32)>,
    /// uops for the FP scheduler's ports that are in the FP scheduler (`nFPUopsInScheduler`, see `fpSchedulerSize`)
    n_fp_uops_in_scheduler: i64,
    /// uops waiting in the non-scheduling queue (`fpNonSchedulingQueue`)
    fp_non_scheduling_queue: VecDeque<u32>,
    /// `fpSchedulers`: port index -> the scheduler that has the port (NONE: none), the uops that wait in each scheduler and for each port,
    /// and the port that the next uop with two free ports in a scheduler takes
    fp_sched_of_port: Vec<u32>,
    /// the ports of each FP scheduler (masks)
    fp_sched_ports: [u32; 2],
    fp_sched_count: [i64; 2],
    fp_port_count: Vec<i64>,
    fp_toggle: [bool; 2],
    /// `queueOfPort` (`schedulerQueues`): port index -> the first queue that has the port (NONE: none)
    queue_of_port: Vec<u32>,
    /// `queueCount`: the uops that wait in each queue
    queue_count: Vec<i64>,
    /// `wbTaken` (`wbConflictPorts`): port index -> index into `wb_taken`, or NONE
    wb_slot: Vec<u32>,
    /// the result cycles taken on each port of `wbConflictPorts`: (cycle, the classes (bit c: class c) of the uops that claimed it), a ring
    /// indexed by the cycle that is longer than every latency
    wb_taken: Vec<Vec<(i64, u8)>>,
    /// reused buffer: the sorted ready queue of a port with write-back conflicts
    wb_sorted_buf: Vec<u32>,
    /// `vecStoreBudget`
    budget128: i64,
    /// `wbWaits` (`wbMaxOvertakes`): ready uop -> the number of cycles in which its result cycle was taken
    wb_waits: FxHashMap<u32, i64>,
    /// `budgets` (`vecMemBudget`): the two accounts
    budgets: [i64; 2],
    /// the accounts of `fmaUnitBudget` and `accessBudget`
    activity: [i64; 2],
    /// the ports (a mask) that take nothing in this cycle because of the other port of their pair (two stores, two 256-bit loads)
    held_by_pair: u32,
}

/// `uopsReadyInCycle`: cycle -> uops, for the cycles after the current one. A ring of buckets indexed by `cycle & mask`; it
/// grows when a uop becomes ready further in the future than it covers. Every bucket holds the uops of exactly one cycle in
/// `clock + 1 ..= clock + len`, because the scheduler takes the bucket of each cycle in that cycle. A bucket is a linked list
/// (in insertion order) of nodes in one arena, whose freed nodes are reused: no allocation per bucket.
struct CycleBuckets {
    /// (first node, last node) of each bucket, NONE if empty
    slots: Vec<(u32, u32)>,
    /// (uop, next node)
    nodes: Vec<(u32, u32)>,
    /// list of free nodes
    free: u32,
}

/// the set bits of a mask in increasing order
fn set_bits(mut mask: u32) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        let bit = mask.trailing_zeros();
        (mask != 0).then(|| {
            mask &= mask - 1;
            bit as usize
        })
    })
}

impl CycleBuckets {
    fn new() -> CycleBuckets {
        CycleBuckets { slots: vec![(NONE, NONE); 64], nodes: Vec::new(), free: NONE }
    }

    /// adds `u` to the bucket of `cycle` (`clock < cycle`)
    fn push(&mut self, clock: i64, cycle: i64, u: u32) {
        debug_assert!(cycle > clock);
        let mut len = self.slots.len() as i64;
        if cycle - clock > len {
            // grow: move every bucket to its position in the larger ring
            while cycle - clock > len {
                len *= 2;
            }
            let old = std::mem::replace(&mut self.slots, vec![(NONE, NONE); len as usize]);
            let old_mask = old.len() as i64 - 1;
            for (i, v) in old.into_iter().enumerate() {
                if v.0 == NONE {
                    continue;
                }
                // the cycle of this bucket: the one in clock+1 ..= clock+old_len with (c & old_mask) == i
                let c = clock + 1 + (i as i64 - (clock + 1)).rem_euclid(old_mask + 1);
                self.slots[(c & (len - 1)) as usize] = v;
            }
        }
        let node = if self.free != NONE {
            let n = self.free;
            self.free = self.nodes[n as usize].1;
            self.nodes[n as usize] = (u, NONE);
            n
        } else {
            self.nodes.push((u, NONE));
            idx(self.nodes.len()) - 1
        };
        let mask = self.slots.len() as i64 - 1;
        let slot = &mut self.slots[(cycle & mask) as usize];
        if slot.0 == NONE {
            *slot = (node, node);
        } else {
            let last = slot.1;
            slot.1 = node;
            self.nodes[last as usize].1 = node;
        }
    }

    /// takes the bucket of `cycle`: returns its first node (walk it with `next`)
    fn take(&mut self, cycle: i64) -> u32 {
        let mask = self.slots.len() as i64 - 1;
        std::mem::replace(&mut self.slots[(cycle & mask) as usize], (NONE, NONE)).0
    }

    /// the number of cycles from `cycle` on without uops, at most `n`
    fn n_empty(&self, cycle: i64, n: i64) -> i64 {
        let mask = self.slots.len() as i64 - 1;
        (0..n.min(mask + 1)).find(|i| self.slots[(cycle + i & mask) as usize].0 != NONE).unwrap_or(n)
    }

    /// (uop, next node) of a node of a taken bucket, which is freed
    #[inline]
    fn next(&mut self, node: u32) -> (u32, u32) {
        let (u, next) = self.nodes[node as usize];
        self.nodes[node as usize].1 = self.free;
        self.free = node;
        (u, next)
    }
}

impl Scheduler {
    pub fn new(prep: &Prep, cfg: &UArchConfig) -> Scheduler {
        let n_ports = prep.ports.len();
        let n_resources = prep.n_resources;
        let idx = |c: u8| prep.port_idx[c as usize];
        let mut rank_neg_hex = [0u8; 32];
        let mut rank_hex = [0u8; 32];
        let mut order: Vec<usize> = (0..n_ports).collect();
        order.sort_by_key(|&p| (-prep.port_hex[p], p));
        for (r, &p) in order.iter().enumerate() {
            rank_neg_hex[p] = r as u8;
        }
        order.sort_by_key(|&p| (prep.port_hex[p], p));
        for (r, &p) in order.iter().enumerate() {
            rank_hex[p] = r as u8;
        }
        let names = PortNames {
            p2: idx(b'2'),
            p3: idx(b'3'),
            p4: idx(b'4'),
            p7: idx(b'7'),
            p8: idx(b'8'),
            p9: idx(b'9'),
            int_divider: if cfg.int_divider_port.len() == 1 { idx(cfg.int_divider_port.as_bytes()[0]) } else { NO_PORT },
            divider: if cfg.divider_port.len() == 1 { idx(cfg.divider_port.as_bytes()[0]) } else { NO_PORT },
            second_taken_branch: match cfg.second_taken_branch_port.as_deref().map(str::as_bytes) {
                Some(&[c]) => idx(c),
                _ => NO_PORT,
            },
            p0: idx(b'0'),
            p1: idx(b'1'),
            p5: idx(b'5'),
            rank_neg_hex,
            rank_hex,
        };
        let assignment = if cfg.is_amd || cfg.port_assignment.as_deref() == Some("leastLoaded") {
            PortAssignment::Amd
        } else if cfg.port_assignment.as_deref() == Some("ICL") || (cfg.port_assignment.is_none() && n_ports == 10) {
            PortAssignment::Icl
        } else if n_ports == 8 {
            PortAssignment::Eight
        } else {
            PortAssignment::Other
        };
        let mut dispatch_order: Vec<u8> = (0..n_ports as u8).collect();
        if cfg.gpr_read_ports != 0 {
            dispatch_order.sort_by_key(|&p| {
                let c = prep.ports[p as usize] as char;
                if cfg.store_addr_ports.contains(c) {
                    3
                } else if cfg.store_data_ports.contains(c) {
                    2
                } else {
                    cfg.load_ports.contains(c) as u8
                }
            });
        }
        let queue_of_port: Vec<u32> = (0..n_ports)
            .map(|p| {
                let c = prep.ports[p] as char;
                cfg.scheduler_queues.iter().position(|(ports, _)| ports.contains(c)).map_or(NONE, |q| q as u32)
            })
            .collect();
        let agu_mask: u32 = (0..n_ports).filter(|&p| cfg.load_ports.as_bytes().contains(&prep.ports[p])).map(|p| 1u32 << p).sum();
        let fp_sched_of_port: Vec<u32> = (0..n_ports)
            .map(|p| {
                let c = prep.ports[p] as char;
                cfg.fp_schedulers.iter().position(|(ports, _)| ports.contains(c)).map_or(NONE, |q| q as u32)
            })
            .collect();
        let binding = QueueBinding::new(prep, cfg, &queue_of_port, agu_mask);
        Scheduler {
            n_uops: 0,
            port_usage: vec![0; n_ports],
            port_usage_prev_cycle: vec![0; n_ports],
            port_usage_cur_cycle: vec![0; n_ports],
            // (only used for uops whose ports are these two, which then exist)
            next_p23_port: names.p2,
            next_p49_port: names.p4,
            next_p78_port: names.p7,
            assignment,
            names,
            uops_dispatched_in_prev_cycle: Vec::new(),
            ready_queue: (0..n_ports).map(|_| BinaryHeap::new()).collect(),
            ready_mask: 0,
            ready_div_uops: BinaryHeap::new(),
            ready_int_div_uops: BinaryHeap::new(),
            int_div_free: i64::MIN,
            int_div_port_free: i64::MIN,
            dispatch_order,
            port_last_assigned: vec![-1; n_ports],
            n_ports_assigned: 0,
            agu_mask,
            agu_first: (0..n_ports).find(|&p| cfg.agu_group_port.as_bytes().first() == Some(&prep.ports[p])).unwrap_or(usize::MAX),
            agu_in_group: vec![0; n_ports],
            dispatch_slots: Vec::new(),
            ports_can_block: cfg.slow_256bit_mem_acc
                || cfg.split_load_cycles != 0
                || cfg.folded_shift_port_cycles != 0
                || prep.tp_key_blocks_port,
            binding,
            bound: Vec::new(),
            load_queue_used: 0,
            load_queue_free: BinaryHeap::new(),
            uops_ready_in_cycle: CycleBuckets::new(),
            non_ready_uops: Vec::new(),
            non_ready_uops_spare: Vec::new(),
            pending_uops_spare: Vec::new(),
            uops_dispatched_spare: Vec::new(),
            port_combinations_buf: Vec::new(),
            dispatched_sorted_buf: Vec::new(),
            pending_uops: Vec::new(),
            pending_store_fence_uops: VecDeque::new(),
            store_uops_since_last_store_fence: Vec::new(),
            pending_load_fence_uops: VecDeque::new(),
            load_uops_since_last_load_fence: Vec::new(),
            blocked_resources: vec![0.0; n_resources],
            blocked_active: Vec::new(),
            blocked_is_active: vec![false; n_resources],
            wakes_next_cycle: false,
            dep_lists: Vec::new(),
            dep_nodes: Vec::new(),
            n_fp_uops_in_scheduler: 0,
            fp_non_scheduling_queue: VecDeque::new(),
            fp_sched_ports: [0, 1].map(|q| (0..n_ports).filter(|&p| fp_sched_of_port[p] == q).fold(0, |m, p| m | 1 << p)),
            fp_sched_of_port,
            fp_sched_count: [0; 2],
            fp_port_count: vec![0; n_ports],
            fp_toggle: [false; 2],
            queue_of_port,
            queue_count: vec![0; cfg.scheduler_queues.len()],
            wb_slot: (0..n_ports)
                .map(|p| cfg.wb_conflict_ports.as_bytes().iter().position(|&c| c == prep.ports[p]).map_or(NONE, |i| i as u32))
                .collect(),
            wb_taken: {
                let longest = prep.props.iter().flat_map(|p| [p.wb_lat, p.wb_gpr_lat]).filter(|&l| l != NO_WB).max().unwrap_or(0).max(0);
                vec![vec![(i64::MIN, 0); (longest as usize + 1).next_power_of_two()]; cfg.wb_conflict_ports.len()]
            },
            wb_sorted_buf: Vec::new(),
            budget128: 0,
            wb_waits: FxHashMap::default(),
            budgets: [0, 0],
            activity: [0, 0],
            held_by_pair: 0,
        }
    }
}

impl Scheduler {
    /// `blockedResources[r]` may now be non-zero
    #[inline]
    fn mark_blocked(&mut self, r: usize) {
        if !self.blocked_is_active[r] {
            self.blocked_is_active[r] = true;
            self.blocked_active.push(r as u32);
        }
    }

    /// reserves space for about `n_uops` uops
    pub fn reserve(&mut self, n_uops: usize) {
        self.dep_lists.reserve(n_uops);
        self.dep_nodes.reserve(n_uops);
    }
}

impl<'a> Sim<'a> {
    /// `Scheduler.isFull`
    pub(crate) fn scheduler_is_full(&self) -> bool {
        if self.sched.n_uops + self.cfg.issue_width > self.cfg.rs_width {
            return true;
        }
        if let Some(full) = self.sched.binding.as_ref().and_then(|b| b.is_full(self.cfg)) {
            return full;
        }
        // (schedulerQueues; none in most configurations)
        self.sched.queue_count.iter().zip(&self.cfg.scheduler_queues).any(|(&c, (_, size))| c + self.cfg.issue_width > *size)
    }

    /// `Scheduler.cycle`
    pub(crate) fn scheduler_cycle(&mut self, clock: i64, new_uops: &[u32]) -> Result<(), SimError> {
        {
            let mut node = self.sched.uops_ready_in_cycle.take(clock);
            while node != NONE {
                let (u, next) = self.sched.uops_ready_in_cycle.next(node);
                node = next;
                let uop = &self.uops[u as usize];
                if self.prep.props[uop.prop as usize].int_div != 0 {
                    self.sched.ready_int_div_uops.push(Reverse(u));
                } else if self.prep.props[uop.prop as usize].div_cycles != 0 {
                    self.sched.ready_div_uops.push(Reverse(u));
                } else {
                    let port = uop.actual_port;
                    if port == NO_PORT {
                        // unreachable: only uops that addNewUops assigned a port reach the ready queues
                        return Err(crash("KeyError: None (readyQueue)"));
                    }
                    self.sched.ready_queue[port as usize].push(Reverse(u));
                    self.sched.ready_mask |= 1 << port;
                }
            }
        }
        self.add_new_uops(clock, new_uops)?;
        self.dispatch_uops(clock)?;
        if self.issue_log.is_some() {
            self.log_holds(clock);
        }
        if !self.cfg.fp_schedulers.is_empty() {
            self.fp_leave_non_scheduling_queue(clock);
        }
        while self.cfg.fp_schedulers.is_empty()
            && !self.sched.fp_non_scheduling_queue.is_empty()
            && self.sched.n_fp_uops_in_scheduler < self.cfg.fp_scheduler_size
        {
            self.sched.n_fp_uops_in_scheduler += 1;
            let u = self.sched.fp_non_scheduling_queue.pop_front().expect("not empty");
            self.check_depending_uops_executed(u);
        }
        self.process_pending_uops()?;
        self.process_non_ready_uops(clock)?;
        self.sched.wakes_next_cycle = false;
        self.process_pending_fences(clock);
        // updateBlockedResources (max(0, r - 1) leaves the resources that are 0 unchanged)
        let s = &mut self.sched;
        let mut i = 0;
        while i < s.blocked_active.len() {
            let r = s.blocked_active[i] as usize;
            let v = s.blocked_resources[r] - 1.0;
            let v = if v > 0.0 { v } else { 0.0 };
            s.blocked_resources[r] = v;
            if v == 0.0 {
                s.blocked_is_active[r] = false;
                s.wakes_next_cycle = true;
                s.blocked_active.swap_remove(i);
            } else {
                i += 1;
            }
        }
        Ok(())
    }

    /// whether uops for the port (index) wait in the FP scheduler (`fpSchedulerSize`, `fpSchedulerPorts`)
    #[inline]
    fn is_fp_scheduler_port(&self, port: usize) -> bool {
        self.prep.fp_scheduler_mask & 1 << port != 0
    }

    /// `Scheduler.nGPRReads` (`gprReadPorts`): the general-purpose registers that the ready uop reads from the register file if it is
    /// dispatched in this cycle
    #[inline(never)]
    fn n_gpr_reads(prep: &Prep, uop: &super::SUop, ren_lists: &[u32], ren_ops: &[super::RenamedOperand], clock: i64) -> i64 {
        let prop = &prep.props[uop.prop as usize];
        let (n, ren) = (uop.n_in as usize, uop.ren as usize);
        let (keys, inputs) = (&prep.in_key_list[prop.in_keys.0 as usize..][..n], &ren_lists[ren..ren + n]);
        let is_store_data = prop.has(pf::STORE_DATA);
        let is_alu = !prop.has(pf::LOAD | pf::STORE_ADDR | pf::STORE_DATA);
        // (memory and pseudo operands have KEY_NONE)
        let is_gpr = |i: usize| prep.keys.info[keys[i].key as usize].is_gpr;
        let mut reads = 0;
        for i in 0..n {
            // (the same renamed operand counts once)
            let r = inputs[i];
            if !is_gpr(i) || (0..i).any(|j| inputs[j] == r && is_gpr(j)) {
                continue;
            }
            let op = &ren_ops[r as usize];
            if op.uop != NONE {
                // (the ready cycles of the inputs of a ready uop are known)
                debug_assert!(op.ready != super::READY_UNSET);
                // the value of a zero idiom, or one that becomes ready in this cycle (bypass)
                if (op.ready < 0 && !is_store_data) || (is_alu && op.ready >= clock) {
                    continue;
                }
            }
            reads += 1;
        }
        reads
    }

    /// the accounts (`vecStoreBudget`, `fmaUnitBudget`, `accessBudget`, `vecMemBudget`) get what `cycles` cycles give them
    fn accrue_budgets(&mut self, cycles: i64) {
        let (cfg, s) = (self.cfg, &mut self.sched);
        if let [gain, cap, ..] = cfg.vec_store_budget[..] {
            s.budget128 = (s.budget128 + cycles * gain).min(cap);
        }
        if self.prep.uses_activity {
            for (a, b) in s.activity.iter_mut().zip([&cfg.fma_unit_budget, &cfg.access_budget]) {
                if let [gain, cap, ..] = b[..] {
                    *a = (*a + cycles * gain).min(cap);
                }
            }
        }
        if self.prep.uses_budget {
            for b in &mut s.budgets {
                *b = (*b + cycles * cfg.vec_mem_budget).min(cfg.vec_mem_budget_cap);
            }
        }
    }

    /// `Scheduler.dispatchUops`
    fn dispatch_uops(&mut self, clock: i64) -> Result<(), SimError> {
        let cfg = self.cfg;
        // the applicable ports (a mask of port indices): those for which a uop is ready
        let mut applicable = self.sched.ready_mask;
        let (div, int_div) = (&self.sched.ready_div_uops, &self.sched.ready_int_div_uops);
        for (queue, port) in [(div, self.sched.names.divider), (int_div, self.sched.names.int_divider)] {
            if port != NO_PORT && !queue.is_empty() {
                applicable |= 1 << port;
            }
        }
        let (p2, p3, p4, p9) = (self.sched.names.p2, self.sched.names.p3, self.sched.names.p4, self.sched.names.p9);

        if p4 != NO_PORT && p9 != NO_PORT && applicable >> p4 & applicable >> p9 & 1 != 0 {
            let (p4, p9) = (p4 as usize, p9 as usize);
            if let (Some(&Reverse(uop4)), Some(&Reverse(uop9))) = (self.sched.ready_queue[p4].peek(), self.sched.ready_queue[p9].peek()) {
                // two stores can be executed in the same cycle if they access the same cache line
                let sbe4 = self.uops[uop4 as usize].store_buffer_entry;
                let sbe9 = self.uops[uop9 as usize].store_buffer_entry;
                if sbe4 == NONE || sbe9 == NONE {
                    // unreachable: only store-data uops can use ports 4 and 9 (tables), and every store-data uop has a store
                    // buffer entry
                    return Err(crash("AttributeError: 'NoneType' object has no attribute 'abstractAddress'"));
                }
                let addrs = &self.rn.addrs.values;
                if let (Some(addr4), Some(addr9)) =
                    (addrs[self.rn.sbes[sbe4 as usize].abstract_address as usize], addrs[self.rn.sbes[sbe9 as usize].abstract_address as usize])
                {
                    let different = if cfg.store_pair_folded_offsets {
                        !same_line_folded_offsets(&addr4, &addr9)
                    } else if addr4.0 != addr9.0 || addr4.1 != addr9.1 || addr4.2 != addr9.2 {
                        true
                    } else {
                        // an address without a displacement (e.g. the stack slot of PUSH m) has displacement 0 (fork fix; upstream:
                        // TypeError for None - None)
                        (addr4.3.unwrap_or(0) - addr9.3.unwrap_or(0)).abs() >= 64
                    };
                    if different {
                        if uop4 <= uop9 {
                            applicable &= !(1 << p9);
                        } else {
                            applicable &= !(1 << p4);
                        }
                    }
                }
            }
        }

        if cfg.slow_256bit_mem_acc {
            if p2 == NO_PORT || p3 == NO_PORT {
                // unreachable: slow256BitMemAcc is only set for SNB and IVB, which have ports 2 and 3
                return Err(crash("KeyError: '2'"));
            }
            let (p2, p3) = (p2 as usize, p3 as usize);
            if let (Some(&Reverse(uop2)), Some(&Reverse(uop3))) = (self.sched.ready_queue[p2].peek(), self.sched.ready_queue[p3].peek()) {
                let is_load = |u: u32| self.prep.props[self.uops[u as usize].prop as usize].has(pf::LOAD);
                let m256 = |u: u32| self.prep.props[self.uops[u as usize].prop as usize].has(pf::M256);
                if is_load(uop2) && is_load(uop3) && (m256(uop2) || m256(uop3)) {
                    applicable &= !(1 << if uop2 < uop3 { p3 } else { p2 });
                }
            }
        }

        self.sched.held_by_pair = !applicable;
        let divider_port = self.sched.names.divider as usize;
        let int_divider_port = self.sched.names.int_divider as usize;
        let mut uops_dispatched = std::mem::take(&mut self.sched.uops_dispatched_spare);
        uops_dispatched.clear();
        self.accrue_budgets(1);
        let b128 = !cfg.vec_store_budget.is_empty();
        let use_activity = self.prep.uses_activity;
        // (none in most configurations)
        let accounts = b128 || use_activity || self.prep.uses_budget;
        let mut gpr_reads_left = cfg.gpr_read_ports;
        // (gprReadPorts: not checked if the ports cannot use up the reads)
        let count_reads = cfg.gpr_read_ports != 0 && applicable.count_ones() as i64 * self.prep.max_gpr_in > cfg.gpr_read_ports;
        // vecMemBudget: loads and stores before the operations (which wait for what is left), each by the age of the oldest ready uop
        let use_budget = self.prep.uses_budget;
        let mut budgets = self.sched.budgets;
        let mut port_order = [0u8; 32];
        let mut n_visited = if use_budget { 0 } else { self.n_ports };
        if use_budget {
            let key = |p: u8| (self.prep.p015 >> p & 1, self.sched.ready_queue[p as usize].peek().map_or(0, |&Reverse(u)| u));
            for p in set_bits(applicable).map(|p| p as u8) {
                // (insertion sort of the few ports; stable)
                let mut j = n_visited;
                let k = key(p);
                while j > 0 && key(port_order[j - 1]) > k {
                    port_order[j] = port_order[j - 1];
                    j -= 1;
                }
                port_order[j] = p;
                n_visited += 1;
            }
        }
        let mut not_visited = u32::MAX;
        for i in 0..n_visited {
            let port = if use_budget { port_order[i] as usize } else { self.sched.dispatch_order[i] as usize };
            if applicable & not_visited == 0 {
                break; // (no uop for the other ports)
            }
            if applicable & (1 << port) == 0 {
                continue;
            }
            not_visited &= !(1 << port);
            let s = &mut self.sched;
            let mut use_div_queue = false;
            if port == divider_port && s.blocked_resources[RES_DIV] == 0.0 {
                if let Some(&Reverse(div)) = s.ready_div_uops.peek() {
                    if s.ready_queue[port].peek().map_or(true, |&Reverse(u)| div < u) {
                        use_div_queue = true;
                    }
                }
            }
            let mut use_int_div_queue = false;
            if port == int_divider_port {
                if clock < s.int_div_port_free {
                    continue;
                }
                if clock >= s.int_div_free {
                    if let Some(&Reverse(div)) = s.ready_int_div_uops.peek() {
                        use_int_div_queue = s.ready_queue[port].peek().map_or(true, |&Reverse(u)| div < u);
                    }
                }
            }
            if s.ports_can_block && s.blocked_resources[1 + port] != 0.0 {
                continue;
            }
            let queue = match (use_int_div_queue, use_div_queue) {
                (true, _) => &mut s.ready_int_div_uops,
                (_, true) => &mut s.ready_div_uops,
                _ => &mut s.ready_queue[port],
            };
            let wb = s.wb_slot[port];
            let (budget128, activity) = (s.budget128, s.activity);
            // whether a uop does not have to wait for an account
            let may = |u: u32| {
                let prop = &self.prep.props[self.uops[u as usize].prop as usize];
                // (fmaUnitBudget: a load or store takes from the account, but does not wait for it)
                let fma_wait = || prop.activity[0] != 0 && activity[0] < prop.activity[0] && !prop.has(pf::LOAD | pf::STORE_DATA);
                (!use_budget || prop.budget.waits_for.map_or(true, |a| budgets[a as usize] > 0))
                    && !(b128 && prop.budget128.1 && budget128 <= 0)
                    && !(use_activity && (fma_wait() || prop.activity[1] != 0 && activity[1] <= 0))
            };
            let Some(&Reverse(first)) = queue.peek() else { continue };
            let uop = &self.uops[first as usize];
            // accessBudget: no uop goes on the port of a load or store that waits
            if use_activity && activity[1] <= 0 && self.prep.props[uop.prop as usize].activity[1] != 0 {
                continue;
            }
            // gprReadPorts: the registers of the oldest ready uop count, whichever uop goes
            if count_reads {
                let n = Self::n_gpr_reads(&self.prep, uop, &self.ren_lists, &self.ren_ops, clock);
                if n > gpr_reads_left {
                    continue;
                }
                gpr_reads_left -= n;
            }
            let u = if wb == NONE {
                if !accounts || may(first) {
                    queue.pop();
                    first
                } else {
                    // the oldest ready uop that does not wait for its account
                    let Some(u) = queue.iter().map(|&Reverse(u)| u).filter(|&u| may(u)).min() else { continue };
                    queue.retain(|&Reverse(x)| x != u);
                    u
                }
            } else {
                // wbConflictPorts: the oldest ready uop whose result cycle is free on this port
                let sorted = &mut s.wb_sorted_buf;
                sorted.clear();
                let taken = &mut s.wb_taken[wb as usize];
                let ring = taken.len() - 1;
                let mut chosen = None;
                let (mut u, mut k) = (first, 0);
                loop {
                    if !accounts || may(u) {
                        let prop = &self.prep.props[self.uops[u as usize].prop as usize];
                        let lat = if cfg.wb_gpr_only { prop.wb_gpr_lat } else { prop.wb_lat };
                        let mut cls = if cfg.wb_fma_only && prop.has(pf::FMA) { 1 } else { 0 };
                        if cfg.wb_lat_classes && cls == 0 && lat != NO_WB && lat > 1 {
                            cls = 2;
                        }
                        let cycle = clock + if lat == NO_WB { 0 } else { lat };
                        let entry = &mut taken[cycle as usize & ring];
                        let m = if entry.0 == cycle { entry.1 } else { 0 };
                        if lat == NO_WB || (if cfg.wb_fma_only { m & !(1u8 << cls) } else { m }) == 0 {
                            chosen = Some(u);
                            if lat != NO_WB {
                                *entry = (cycle, m | 1u8 << cls);
                            }
                            break;
                        }
                        if let Some(max) = cfg.wb_max_overtakes {
                            // no younger uop goes instead of one that has waited in more than this many cycles
                            let n = s.wb_waits.entry(u).or_insert(0);
                            *n += 1;
                            if *n > max {
                                break;
                            }
                        }
                    }
                    if k == 0 {
                        // (the oldest uop is taken in most cycles)
                        sorted.extend(queue.iter().map(|&Reverse(u)| u));
                        sorted.sort_unstable();
                    }
                    k += 1;
                    let Some(&next) = sorted.get(k) else { break };
                    u = next;
                }
                let Some(u) = chosen else { continue };
                if k == 0 {
                    queue.pop();
                } else {
                    queue.retain(|&Reverse(x)| x != u);
                }
                if !s.wb_waits.is_empty() {
                    s.wb_waits.remove(&u);
                }
                u
            };
            if !use_div_queue && !use_int_div_queue && queue.is_empty() {
                s.ready_mask &= !(1 << port);
            }

            if use_activity {
                let cost = self.prep.props[self.uops[u as usize].prop as usize].activity;
                s.activity[0] -= cost[0];
                s.activity[1] -= cost[1];
            }
            if b128 {
                s.budget128 = (s.budget128 - self.prep.props[self.uops[u as usize].prop as usize].budget128.0).max(-cfg.vec_store_budget[7]);
            }
            if use_budget {
                let cost = self.prep.props[self.uops[u as usize].prop as usize].budget.cost;
                budgets[0] -= cost[0];
                budgets[1] -= cost[1];
            }

            self.uops[u as usize].dispatched = clock;
            s.n_uops -= 1;
            // (the queue of the port that dispatches it: for a uop of the divider queue, the divider port)
            if !s.queue_count.is_empty() {
                let q = s.queue_of_port[port];
                if q != NONE {
                    s.queue_count[q as usize] -= 1;
                }
            }
            let bound = self.uops[u as usize].actual_port as usize;
            if s.fp_sched_of_port[bound] != NONE {
                if !self.prep.props[self.uops[u as usize].prop as usize].no_fp_entry {
                    s.fp_sched_count[s.fp_sched_of_port[bound] as usize] -= 1;
                    s.fp_port_count[bound] -= 1;
                }
            } else if self.prep.fp_scheduler_mask & 1 << port != 0 {
                s.n_fp_uops_in_scheduler -= 1;
            }
            // also added to pendingUops (in processPendingUops)
            uops_dispatched.push(u);
            let div_cycles = self.prep.props[self.uops[u as usize].prop as usize].div_cycles;
            let int_div = self.prep.props[self.uops[u as usize].prop as usize].int_div;
            if int_div != 0 {
                s.int_div_free = clock + div_cycles;
                s.int_div_port_free = clock + int_div;
            } else if div_cycles != 0 {
                s.blocked_resources[RES_DIV] += div_cycles as f64;
                s.mark_blocked(RES_DIV);
            }
            if self.prep.props[self.uops[u as usize].prop as usize].dispatch_effects {
                applicable &= !self.dispatch_effects(clock, u, port);
            }
        }

        self.sched.budgets = budgets;

        for i in 0..self.sched.uops_dispatched_in_prev_cycle.len() {
            let u = self.sched.uops_dispatched_in_prev_cycle[i];
            let port = self.uops[u as usize].actual_port;
            if port == NO_PORT {
                // unreachable: dispatched uops come from the ready queues, which only hold uops with a port
                return Err(crash("KeyError: None (portUsage)"));
            }
            self.sched.port_usage[port as usize] -= 1;
        }
        if let Some(b) = &mut self.sched.binding {
            b.end_dispatch(clock, self.sched.uops_dispatched_in_prev_cycle.iter().map(|&u| self.uops[u as usize].queue));
        }
        self.sched.uops_dispatched_spare = std::mem::replace(&mut self.sched.uops_dispatched_in_prev_cycle, uops_dispatched);
        Ok(())
    }

    /// what a dispatched uop with `PropInfo::dispatch_effects` does to the ports and to the load queue; returns the ports (a mask) that take
    /// no uop in the rest of the cycle
    #[inline(never)]
    fn dispatch_effects(&mut self, clock: i64, u: u32, port: usize) -> u32 {
        let (cfg, s) = (self.cfg, &mut self.sched);
        let uop = &self.uops[u as usize];
        let prop = &self.prep.props[uop.prop as usize];
        if cfg.load_queue_size != 0 && prop.has(pf::LOAD) {
            let m = prop.mem_addr;
            let delay = if m == NONE || !self.prep.mem_addrs[m as usize].is_complex() { 0 } else { cfg.complex_address_load_delay };
            s.load_queue_free.push(Reverse(clock + cfg.load_queue_hold + delay));
        }
        if cfg.split_load_cycles != 0 && prop.has(pf::LOAD) {
            if let Some(pattern) = &self.instrs[prop.instr as usize].split_load_pattern {
                let rnd = self.insts[uop.instr_instance as usize].rnd;
                if pattern[rnd.rem_euclid(pattern.len() as i64) as usize] {
                    // a load that crosses a 64-byte line (see splitLoadCycles)
                    s.blocked_resources[1 + port] = cfg.split_load_cycles as f64;
                    s.mark_blocked(1 + port);
                }
            }
        }
        // (not for a shift that only gets flags later)
        let is_gpr = |i: u32| self.prep.keys.info[self.prep.in_key_list[(prop.in_keys.0 + i) as usize].key as usize].is_gpr;
        let gets_register_later = || (0..prop.in_keys.1.min(32)).any(|i| uop.folded_in >> i & 1 != 0 && is_gpr(i));
        if cfg.folded_shift_port_cycles != 0 && uop.folded_in != 0 && prop.has(pf::FOLD_SHIFT) && gets_register_later() {
            s.blocked_resources[1 + port] = cfg.folded_shift_port_cycles as f64;
            s.mark_blocked(1 + port);
        }
        if cfg.slow_256bit_mem_acc && port == s.names.p4 as usize && prop.has(pf::M256) {
            s.blocked_resources[1 + port] = 2.0;
            s.mark_blocked(1 + port);
        }
        match &s.binding {
            Some(b) if self.prep.ports[port] == b'd' => b.blocked_by_alu3(uop.prop),
            _ => 0,
        }
    }

    /// `Scheduler.processPendingUops`
    fn process_pending_uops(&mut self) -> Result<(), SimError> {
        // program order: the pending uops and the uops dispatched in this cycle, sorted
        let mut pending = std::mem::take(&mut self.sched.pending_uops_spare);
        let mut still_pending = std::mem::take(&mut self.sched.pending_uops);
        if self.sched.uops_dispatched_in_prev_cycle.is_empty() {
            std::mem::swap(&mut pending, &mut still_pending);
        } else {
            let mut new = std::mem::take(&mut self.sched.dispatched_sorted_buf);
            new.clear();
            new.extend_from_slice(&self.sched.uops_dispatched_in_prev_cycle);
            new.sort_unstable();
            pending.clear();
            let (mut i, mut j) = (0, 0);
            while i < still_pending.len() && j < new.len() {
                if still_pending[i] < new[j] {
                    pending.push(still_pending[i]);
                    i += 1;
                } else {
                    pending.push(new[j]);
                    j += 1;
                }
            }
            pending.extend_from_slice(&still_pending[i..]);
            pending.extend_from_slice(&new[j..]);
            self.sched.dispatched_sorted_buf = new;
        }
        still_pending.clear();
        for &u in &pending {
            let prop = &self.prep.props[self.uops[u as usize].prop as usize];
            let (flags, tp) = (prop.flags, prop.tp);
            let (is_store_addr, is_store_data) = (flags & pf::STORE_ADDR != 0, flags & pf::STORE_DATA != 0);
            let dispatched = opt(self.uops[u as usize].dispatched).unwrap();
            let mut finish_time = (dispatched + 2) as f64;
            if flags & pf::FIRST_TP != 0 {
                let t = dispatched as f64 + tp;
                if t > finish_time {
                    finish_time = t;
                }
            }

            let mut not_finished = self.uops[u as usize].forward_fails && self.cfg.store_write_buffer.is_some() && !self.finish_blocked_load(u);
            for j in self.uops[u as usize].ren_out() {
                let r = self.ren_lists[j as usize];
                match self.get_ready_cycle(r) {
                    None => {
                        not_finished = true;
                        break;
                    }
                    Some(ready_cycle) => {
                        let uop = &self.uops[u as usize];
                        let ready_cycle = if uop.forward_fails && self.cfg.store_write_buffer.is_some() {
                            ready_cycle - self.rn.failed_loads[uop.older_store as usize].retires_early
                        } else {
                            ready_cycle
                        };
                        if ready_cycle as f64 > finish_time {
                            finish_time = ready_cycle as f64;
                        }
                    }
                }
            }
            if not_finished {
                still_pending.push(u);
                continue;
            }

            if is_store_addr || is_store_data {
                let sbe = self.uops[u as usize].store_buffer_entry;
                if sbe == NONE {
                    // unreachable: store uops get a store buffer entry in the renamer (instructions with ports have uops != 0
                    // in the tables)
                    return Err(crash("AttributeError: 'NoneType' object has no attribute 'addressReadyCycle'"));
                }
                if is_store_addr {
                    let addr_ready = dispatched + 5;
                    self.rn.sbes[sbe as usize].address_ready_cycle = Some(addr_ready);
                    if addr_ready as f64 > finish_time {
                        finish_time = addr_ready as f64;
                    }
                }
                if is_store_data {
                    if let (Some(n), false) = (self.cfg.store_data_finish, is_store_addr) {
                        finish_time = (dispatched + n) as f64;
                    }
                    let data_ready = dispatched + 1;
                    self.rn.sbes[sbe as usize].data_ready_cycle = Some(data_ready);
                    if data_ready as f64 > finish_time {
                        finish_time = data_ready as f64;
                    }
                }
            }

            // dependentUops.pop(uop): uops that are added to the list of this uop while it is processed are in a new list
            if let Some(list) = self.sched.dep_lists.get_mut(u as usize) {
                let mut node = list.0;
                *list = (NONE, NONE);
                while node != NONE {
                    let (dep_uop, next) = self.sched.dep_nodes[node as usize];
                    self.check_depending_uops_executed(dep_uop);
                    node = next;
                }
            }

            self.uops[u as usize].executed = finish_time;
        }
        self.sched.pending_uops = still_pending;
        self.sched.pending_uops_spare = pending;
        Ok(())
    }

    /// `Scheduler.processPendingFences`
    fn process_pending_fences(&mut self, clock: i64) {
        if let Some(&u) = self.sched.pending_load_fence_uops.front() {
            if self.uops[u as usize].executed_by(clock) {
                self.sched.pending_load_fence_uops.pop_front();
                self.sched.wakes_next_cycle = true;
                self.sched.load_uops_since_last_load_fence.clear();
            }
        }
        if let Some(&u) = self.sched.pending_store_fence_uops.front() {
            if self.uops[u as usize].executed_by(clock) {
                self.sched.pending_store_fence_uops.pop_front();
                self.sched.wakes_next_cycle = true;
                self.sched.store_uops_since_last_store_fence.clear();
            }
        }
    }

    /// `Scheduler.processNonReadyUops`
    fn process_non_ready_uops(&mut self, clock: i64) -> Result<(), SimError> {
        let non_ready = std::mem::take(&mut self.sched.non_ready_uops);
        let mut remaining = std::mem::take(&mut self.sched.non_ready_uops_spare);
        remaining.clear();
        for &u in &non_ready {
            if !self.check_uop_ready(clock, u)? {
                remaining.push(u);
            }
        }
        // checkUopReady does not add uops to nonReadyUops
        debug_assert!(self.sched.non_ready_uops.is_empty());
        self.sched.non_ready_uops = remaining;
        self.sched.non_ready_uops_spare = non_ready;
        Ok(())
    }

    /// `Scheduler.checkUopReady`: adds ready uops to uopsReadyInCycle
    fn check_uop_ready(&mut self, clock: i64, u: u32) -> Result<bool, SimError> {
        if self.uops[u as usize].ready_for_dispatch != super::UNSET {
            return Ok(true);
        }
        let prop = &self.prep.props[self.uops[u as usize].prop as usize];
        let (flags, tp_res, tp) = (prop.flags, prop.tp_res as usize, prop.tp);
        let (is_first, is_load, is_store) = (flags & pf::FIRST != 0, flags & pf::LOAD != 0, flags & pf::STORE != 0);
        let not_executed = |sim: &Sim, uops: &[u32]| uops.iter().any(|&u2| !sim.uops[u2 as usize].executed_by(clock));

        if flags & pf::LOAD_SERIALIZING != 0 {
            if is_first {
                let Some(&front) = self.sched.pending_load_fence_uops.front() else {
                    // unreachable: addNewUops queues the first uop of a fence before checkUopReady sees it, and it leaves the
                    // queue only after it has executed
                    return Err(crash("IndexError: deque index out of range (pendingLoadFenceUops)"));
                };
                if front != u || not_executed(self, &self.sched.load_uops_since_last_load_fence) {
                    return Ok(false);
                }
            }
        } else if flags & pf::STORE_SERIALIZING != 0 {
            if is_first {
                let Some(&front) = self.sched.pending_store_fence_uops.front() else {
                    // unreachable: addNewUops queues the first uop of a fence before checkUopReady sees it, and it leaves the
                    // queue only after it has executed
                    return Err(crash("IndexError: deque index out of range (pendingStoreFenceUops)"));
                };
                if front != u || not_executed(self, &self.sched.store_uops_since_last_store_fence) {
                    return Ok(false);
                }
            }
        } else {
            if is_load && self.sched.pending_load_fence_uops.front().is_some_and(|&f| f < u) {
                return Ok(false);
            }
            if is_store && self.sched.pending_store_fence_uops.front().is_some_and(|&f| f < u) {
                return Ok(false);
            }
        }

        // the limit may be a fraction of a cycle; for integers, this is the same as checking for '> 0'
        if is_first && self.sched.blocked_resources[tp_res] >= 1.0 {
            return Ok(false);
        }
        if flags & pf::FIRST_STORE_COMMIT != 0 && self.sched.blocked_resources[self.prep.store_commit_res] >= 1.0 {
            return Ok(false);
        }

        let Some(ready_for_dispatch_cycle) = self.get_ready_for_dispatch_cycle(clock, u)? else { return Ok(false) };

        self.uops[u as usize].ready_for_dispatch = ready_for_dispatch_cycle;
        self.sched.uops_ready_in_cycle.push(clock, ready_for_dispatch_cycle, u);

        if flags & pf::FIRST_TP != 0 {
            self.sched.blocked_resources[tp_res] += tp;
            self.sched.mark_blocked(tp_res);
        }
        if flags & pf::FIRST_STORE_COMMIT != 0 {
            // unlike TP, this does not delay the retirement of the instruction (stores leave the store queue after they retire)
            let r = self.prep.store_commit_res;
            self.sched.blocked_resources[r] += self.prep.store_commit_cycles;
            self.sched.mark_blocked(r);
        }
        if is_load {
            self.sched.load_uops_since_last_load_fence.push(u);
        }
        if is_store {
            self.sched.store_uops_since_last_store_fence.push(u);
        }
        Ok(true)
    }

    /// `Scheduler.addNewUops`
    fn add_new_uops(&mut self, clock: i64, new_uops: &[u32]) -> Result<(), SimError> {
        // portUsageAtStartOfCycle[clock] = dict(self.portUsage) (not used by the rule for AMD CPUs)
        if self.sched.assignment != PortAssignment::Amd {
            if clock > 0 {
                std::mem::swap(&mut self.sched.port_usage_prev_cycle, &mut self.sched.port_usage_cur_cycle);
            }
            self.sched.port_usage_cur_cycle.copy_from_slice(&self.sched.port_usage);
            if clock == 0 {
                self.sched.port_usage_prev_cycle.copy_from_slice(&self.sched.port_usage);
            }
        }
        // frozenset(possiblePorts) -> count
        let mut port_combinations_in_cur_cycle = std::mem::take(&mut self.sched.port_combinations_buf);
        port_combinations_in_cur_cycle.clear();
        self.sched.agu_in_group.fill(0);
        // the loop branches issued in this cycle (secondTakenBranchPort)
        let mut n_taken_branches = 0;

        // queueBinding: the uops that are bound to queues in this cycle enter the scheduler, which may have been issued before
        let binds = self.sched.binding.is_some();
        if binds {
            self.bind_group(clock, new_uops);
        }
        let n_new = if binds { self.sched.bound.len() } else { new_uops.len() };

        for i in 0..n_new {
            let bound = self.sched.bound.get(i).copied();
            let (fused, issue_slot) = bound.map_or_else(|| (new_uops[i], i), |b| (b.fused, b.issue_slot as usize));
            for u in self.fused[fused as usize].unfused_uops() {
                let prop = &self.prep.props[self.uops[u as usize].prop as usize];
                if !prop.has(pf::HAS_PORTS) || self.uops[u as usize].eliminated {
                    if self.cfg.port_rank_window != 0 && self.cfg.port_rank_eliminated && prop.port_mask != 0 {
                        // an eliminated move or a zero idiom takes no port, but counts for the rank of the uops behind it
                        port_combinations_in_cur_cycle.push((prop.port_mask, issue_slot));
                    }
                    continue;
                }
                if !self.cfg.fp_schedulers.is_empty() && self.sched.fp_sched_of_port[prop.port0 as usize] != NONE {
                    self.sched.n_uops += 1;
                    if prop.no_fp_entry {
                        self.uops[u as usize].actual_port = prop.port0;
                        self.sched.port_usage[prop.port0 as usize] += 1;
                        self.check_depending_uops_executed(u);
                        continue;
                    }
                    // bound to a scheduler by the parity of the dispatch slot, or later (non-scheduling queue)
                    let dispatch_slot = bound.map_or_else(|| self.sched.dispatch_slots[issue_slot], |b| b.dispatch_slot);
                    let q = self.fp_eligible(u, dispatch_slot as usize & 1);
                    if self.sched.fp_non_scheduling_queue.is_empty()
                        && self.sched.fp_sched_count[q] < self.cfg.fp_schedulers[q].1 - self.cfg.issue_width
                    {
                        self.fp_enter_scheduler(u, q);
                    } else {
                        self.sched.fp_non_scheduling_queue.push_back(u);
                    }
                    continue;
                }
                let port = if self.uops[u as usize].actual_port != NO_PORT {
                    // queueBinding
                    self.uops[u as usize].actual_port as usize
                } else if prop.n_ports == 1 {
                    let mut port = prop.port0 as usize;
                    if prop.has(pf::TAKEN_BRANCH) {
                        if n_taken_branches % 2 == 1 {
                            let second = self.sched.names.second_taken_branch as usize;
                            let Some(&usage) = self.sched.port_usage.get(second) else {
                                return Err(crash("KeyError: secondTakenBranchPort (portUsage)"));
                            };
                            if usage < self.sched.port_usage[port] {
                                port = second;
                            }
                        }
                        n_taken_branches += 1;
                    }
                    port
                } else {
                    let (mask, port_list, ports_start, n) = (prop.port_mask, prop.port_list, prop.ports_start as usize, prop.n_ports as usize);
                    self.assign_port(issue_slot, mask, port_list, ports_start, n, &mut port_combinations_in_cur_cycle)?
                };

                self.uops[u as usize].actual_port = port as u8;
                self.sched.port_usage[port] += 1;
                self.sched.n_uops += 1;
                if !self.sched.queue_count.is_empty() {
                    let q = self.sched.queue_of_port[port];
                    if q != NONE {
                        self.sched.queue_count[q as usize] += 1;
                    }
                }

                if self.is_fp_scheduler_port(port) {
                    if !self.sched.fp_non_scheduling_queue.is_empty() || self.sched.n_fp_uops_in_scheduler >= self.cfg.fp_scheduler_size {
                        self.sched.fp_non_scheduling_queue.push_back(u);
                    } else {
                        self.sched.n_fp_uops_in_scheduler += 1;
                        self.check_depending_uops_executed(u);
                    }
                } else {
                    self.check_depending_uops_executed(u);
                }

                let flags = self.prep.props[self.uops[u as usize].prop as usize].flags;
                if flags & pf::LOAD != 0 && self.cfg.load_queue_size != 0 {
                    self.sched.load_queue_used += 1;
                }
                if flags & pf::FIRST != 0 {
                    if flags & pf::STORE_SERIALIZING != 0 {
                        self.sched.pending_store_fence_uops.push_back(u);
                    }
                    if flags & pf::LOAD_SERIALIZING != 0 {
                        self.sched.pending_load_fence_uops.push_back(u);
                    }
                }
            }
        }
        self.sched.port_combinations_buf = port_combinations_in_cur_cycle;
        Ok(())
    }

    /// the possible ports of an FP uop in scheduler `q` (the first and the last of them)
    fn fp_ports_in(&self, u: u32, q: usize) -> Option<(usize, usize)> {
        let prop = &self.prep.props[self.uops[u as usize].prop as usize];
        if prop.n_ports == 1 {
            let p = prop.port0 as usize;
            return (self.sched.fp_sched_of_port[p] == q as u32).then_some((p, p));
        }
        let list = &self.prep.port_lists[prop.ports_start as usize..prop.ports_start as usize + prop.n_ports as usize];
        let mut r = None;
        for &p in list {
            if self.sched.fp_sched_of_port[p as usize] == q as u32 {
                r = Some((r.map_or(p as usize, |x: (usize, usize)| x.0), p as usize));
            }
        }
        r
    }

    /// `q`, or the other scheduler if the uop has no port in `q`
    fn fp_eligible(&self, u: u32, q: usize) -> usize {
        let mask = self.prep.props[self.uops[u as usize].prop as usize].port_mask;
        if mask & self.sched.fp_sched_ports[q] != 0 { q } else { q ^ 1 }
    }

    /// binds an FP uop to scheduler `q` and to one of its ports there: the one with fewer waiting uops, in turn if they are equal
    fn fp_enter_scheduler(&mut self, u: u32, q: usize) {
        let (a, b) = self.fp_ports_in(u, q).expect("a port in the scheduler");
        let s = &mut self.sched;
        let port = if a == b {
            a
        } else if s.fp_port_count[a] != s.fp_port_count[b] {
            if s.fp_port_count[a] < s.fp_port_count[b] { a } else { b }
        } else {
            s.fp_toggle[q] = !s.fp_toggle[q];
            if s.fp_toggle[q] { a } else { b }
        };
        self.uops[u as usize].actual_port = port as u8;
        s.port_usage[port] += 1;
        s.fp_port_count[port] += 1;
        s.fp_sched_count[q] += 1;
        self.check_depending_uops_executed(u);
    }

    /// up to four uops per cycle, in order and at most two per scheduler, leave the non-scheduling queue for the scheduler with fewer
    /// uops (equal: in turn by position and cycle), or for the other one if that has no room
    fn fp_leave_non_scheduling_queue(&mut self, clock: i64) {
        let mut n = [0; 2];
        for k in 0..4 {
            let Some(&u) = self.sched.fp_non_scheduling_queue.front() else { break };
            let c = self.sched.fp_sched_count;
            let q = if c[0] != c[1] { (c[1] < c[0]) as usize } else { (k + clock) as usize & 1 };
            let has_room = |s: &Self, q: usize| n[q] < 2 && s.sched.fp_sched_count[q] < s.cfg.fp_schedulers[q].1;
            let mut q = self.fp_eligible(u, q);
            if !has_room(self, q) {
                q = self.fp_eligible(u, q ^ 1);
                if !has_room(self, q) {
                    break;
                }
            }
            n[q] += 1;
            self.sched.fp_non_scheduling_queue.pop_front();
            self.fp_enter_scheduler(u, q);
        }
    }

    /// the port of a uop with more than one possible port (`mask`; in the order of `possiblePorts`:
    /// `port_lists[ports_start .. ports_start + n]`)
    fn assign_port(
        &mut self,
        issue_slot: usize,
        mask: u32,
        port_list: PortList,
        ports_start: usize,
        n: usize,
        port_combinations_in_cur_cycle: &mut Vec<(u32, usize)>,
    ) -> Result<usize, SimError> {
        let s = &mut self.sched;
        // alternates between two ports (which exist: they are the possible ports of the uop)
        let alternate = |next: &mut u8, a: u8, b: u8| -> usize {
            let p = *next;
            *next = if p == a { b } else { a };
            p as usize
        };
        match s.assignment {
            PortAssignment::Amd => {
                // least-loaded applicable port; ties are broken in favor of the port that was not used for the longest time
                // (min returns the first of equal keys, in the order of possiblePorts)
                let list = &self.prep.port_lists[ports_start..ports_start + n];
                if s.agu_first != usize::MAX && mask & !s.agu_mask == 0 {
                    // aguGroupPort
                    let first = s.agu_first;
                    let best = list.iter().map(|&p| p as usize).min_by_key(|&p| (s.agu_in_group[p], p != first, s.port_last_assigned[p]));
                    let best = best.unwrap_or(list[0] as usize);
                    s.agu_in_group[best] += 1;
                    s.n_ports_assigned += 1;
                    s.port_last_assigned[best] = s.n_ports_assigned;
                    return Ok(best);
                }
                let mut best = list[0] as usize;
                for &p in &list[1..] {
                    let p = p as usize;
                    if (s.port_usage[p], s.port_last_assigned[p]) < (s.port_usage[best], s.port_last_assigned[best]) {
                        best = p;
                    }
                }
                s.n_ports_assigned += 1;
                s.port_last_assigned[best] = s.n_ports_assigned;
                Ok(best)
            }
            PortAssignment::Icl => {
                let window = self.cfg.port_rank_window;
                let n_pc = if window != 0 {
                    // (mask, issue slot) of the uops of the cycle; every slot before the window counts as a uop with the same ports
                    let first = issue_slot.saturating_sub(window);
                    let n = port_combinations_in_cur_cycle.iter().filter(|e| e.0 == mask && e.1 >= first && e.1 < issue_slot).count();
                    port_combinations_in_cur_cycle.push((mask, issue_slot));
                    first + n
                } else {
                    match port_combinations_in_cur_cycle.iter_mut().find(|e| e.0 == mask) {
                        Some(e) => {
                            e.1 += 1;
                            e.1 - 1
                        }
                        None => {
                            port_combinations_in_cur_cycle.push((mask, 1));
                            0
                        }
                    }
                };
                let names = &s.names;
                match port_list {
                    PortList::P23 => return Ok(alternate(&mut s.next_p23_port, names.p2, names.p3)),
                    PortList::P49 => return Ok(alternate(&mut s.next_p49_port, names.p4, names.p9)),
                    PortList::P78 => return Ok(alternate(&mut s.next_p78_port, names.p7, names.p8)),
                    _ => {}
                }
                // sorted((usage, -int(port, 16))): (usage, rank) are unique keys; insertion sort of the (few) ports
                let mut sorted = [(0i64, 0u8, 0u8); 32];
                let mut len = 0;
                for p in set_bits(mask) {
                    let k = (s.port_usage_prev_cycle[p], names.rank_neg_hex[p], p as u8);
                    let mut i = len;
                    while i > 0 && (sorted[i - 1].0, sorted[i - 1].1) > (k.0, k.1) {
                        sorted[i] = sorted[i - 1];
                        i -= 1;
                    }
                    sorted[i] = k;
                    len += 1;
                }
                let min_port_usage = sorted[0].0;
                // sortedPorts: the prefix with usage < min + 5
                let n_sorted = sorted[..len].iter().take_while(|x| x.0 < min_port_usage + 5).count();
                let i = if window != 0 {
                    n_pc % n_sorted
                } else if issue_slot == 4 {
                    0
                } else if issue_slot == 3 && n_pc == 0 && n_sorted > 1 {
                    1
                } else {
                    n_pc % n_sorted
                };
                Ok(sorted[i].2 as usize)
            }
            PortAssignment::Eight => {
                let names = &s.names;
                // the applicable ports by (usage, -int(port, 16)); the keys are unique
                let key = |p: usize| (s.port_usage_cur_cycle[p], names.rank_neg_hex[p]);
                let min_excluding = |excluded: usize| -> Option<usize> {
                    let mut m: Option<usize> = None;
                    for p in set_bits(mask) {
                        if p != excluded && m.map_or(true, |m| key(p) < key(m)) {
                            m = Some(p);
                        }
                    }
                    m
                };
                // port with minimum usage so far
                let min_port = min_excluding(usize::MAX).unwrap();
                if port_list == PortList::P23 {
                    let (p2, p3) = (names.p2, names.p3);
                    Ok(alternate(&mut s.next_p23_port, p2, p3))
                } else if issue_slot % 2 == 0 {
                    Ok(min_port)
                } else {
                    // port with second smallest usage so far
                    let Some(min2_port) = min_excluding(min_port) else {
                        // unreachable: no port combination in the tables repeats a port, so a uop with several ports has at
                        // least two distinct ones
                        return Err(crash("ValueError: min() arg is an empty sequence"));
                    };
                    Ok(if s.port_usage_cur_cycle[min2_port] >= s.port_usage_cur_cycle[min_port] + 3 { min_port } else { min2_port })
                }
            }
            PortAssignment::Other => {
                let names = &s.names;
                // the applicable ports by (usage, int(port, 16)); the keys are unique
                let key = |p: usize| (s.port_usage_cur_cycle[p], names.rank_hex[p]);
                let mut min_port = usize::MAX;
                let mut max_port = usize::MAX;
                for p in set_bits(mask) {
                    if min_port == usize::MAX || key(p) < key(min_port) {
                        min_port = p;
                    }
                    if max_port == usize::MAX || key(p) > key(max_port) {
                        max_port = p;
                    }
                }
                let (max_usage, min_usage) = (s.port_usage_cur_cycle[max_port], s.port_usage_cur_cycle[min_port]);
                if port_list == PortList::P23 {
                    let (p2, p3) = (names.p2, names.p3);
                    Ok(alternate(&mut s.next_p23_port, p2, p3))
                } else if max_usage - min_usage >= 3 {
                    Ok(min_port)
                } else if port_list == PortList::P015 {
                    let (p0, p1, p5) = (names.p0, names.p1, names.p5);
                    let order: [u8; 4] = if min_port == p0 as usize {
                        [p0, p5, p1, p0]
                    } else if min_port == p1 as usize {
                        [p1, p5, p0, p1]
                    } else {
                        [p5, p1, p0, p5]
                    };
                    // unreachable: only SNB and IVB (issue width 4) use this rule, and only register-merge uops (ports 1, 5)
                    // are issued beyond the issue width
                    let Some(&p) = order.get(issue_slot) else { return Err(crash("IndexError: list index out of range (issueSlot)")) };
                    Ok(p as usize)
                } else if issue_slot % 2 == 0 {
                    Ok(min_port)
                } else {
                    Ok(max_port)
                }
            }
        }
    }

    /// `Scheduler.checkDependingUopsExecuted`: checks if the uop depends on a uop for which the finish time has not been determined
    /// yet; in this case, it is added to dependentUops for this uop; otherwise, it is added to nonReadyUops
    fn check_depending_uops_executed(&mut self, u: u32) {
        for j in self.uops[u as usize].ren_in() {
            let r = self.ren_lists[j as usize];
            if self.get_ready_cycle(r).is_none() {
                let producer = self.ren_ops[r as usize].uop;
                if producer != NONE && self.uops[producer as usize].executed.is_nan() {
                    let s = &mut self.sched;
                    if s.dep_lists.len() <= producer as usize {
                        s.dep_lists.resize(self.uops.len().max(producer as usize + 1), (NONE, NONE));
                    }
                    let node = idx(s.dep_nodes.len());
                    s.dep_nodes.push((u, NONE));
                    let list = &mut s.dep_lists[producer as usize];
                    if list.0 == NONE {
                        *list = (node, node);
                    } else {
                        let last = list.1;
                        list.1 = node;
                        s.dep_nodes[last as usize].1 = node;
                    }
                    return;
                }
            }
        }
        self.sched.non_ready_uops.push(u);
    }

    /// whether a uop may use port 0, and whether it is bound to port 0 or 1
    fn port0_and_01(&self, u: u32) -> (bool, bool) {
        let (mask, port) = (self.prep.props[self.uops[u as usize].prop as usize].port_mask, self.uops[u as usize].actual_port);
        (mask & self.prep.p0_mask != 0, port != NO_PORT && self.prep.p01_mask & 1 << port != 0)
    }

    /// vecBypassCosts: the row ([`vr`]) of a uop
    fn vec_row(&self, u: u32) -> u8 {
        let prop = &self.prep.props[self.uops[u as usize].prop as usize];
        let info = &self.prep.info[prop.instr as usize];
        let row = info.vec_class.1;
        if row == vr::NONE || prop.has(pf::LOAD) || prop.has(pf::STORE) || !prop.has(pf::HAS_PORTS) {
            return vr::NONE;
        }
        match self.port0_and_01(u) {
            // (a uop of the instruction that is not the arithmetic one is a shuffle)
            (false, on01) => if on01 { vr::SHUFFLE1 } else { vr::PORT5 },
            (true, on01) => if row == vr::PORT5 && on01 && info.vec_out { vr::PORT01 } else { row },
        }
    }

    /// vecBypassCosts: the class ([`vc`]) of a renamed operand
    fn vec_value_class(&self, ren_op: u32) -> u8 {
        let u = self.ren_ops[ren_op as usize].uop;
        if u == NONE {
            return vc::LOAD;
        }
        let prop = &self.prep.props[self.uops[u as usize].prop as usize];
        let class = self.prep.info[prop.instr as usize].vec_class.0;
        if class == vc::LOAD || prop.has(pf::LOAD) {
            vc::LOAD
        } else if !prop.has(pf::HAS_PORTS) {
            vc::ZERO
        } else {
            match (class, self.port0_and_01(u)) {
                (vc::FMA, (false, _)) => vc::OTHER,
                (vc::OTHER, (true, true)) => vc::INT,
                _ => class,
            }
        }
    }

    /// `SUop::folded_in`: how much later the uop gets its input `i`
    #[inline(never)]
    fn folded_delay(&self, u: u32, i: u32) -> i64 {
        let uop = &self.uops[u as usize];
        if uop.folded_in & 1u32.checked_shl(i).unwrap_or(0) == 0 {
            return 0;
        }
        let prop = &self.prep.props[uop.prop as usize];
        let key = self.prep.in_key_list[(prop.in_keys.0 + i) as usize].key;
        if !self.prep.keys.info[key as usize].is_gpr {
            self.cfg.folded_flag_delay
        } else if prop.has(pf::STORE_DATA) {
            self.cfg.folded_store_data_delay
        } else {
            self.cfg.folded_shift_delay
        }
    }

    /// `Scheduler.getReadyForDispatchCycle`
    pub(super) fn get_ready_for_dispatch_cycle(&mut self, clock: i64, u: u32) -> Result<Option<i64>, SimError> {
        let mut op_ready_cycle = -1;
        if !self.prep.props[self.uops[u as usize].prop as usize].bypass {
            // (most uops: no bypass delay can apply)
            let (folded_in, ren_start) = (self.uops[u as usize].folded_in, self.uops[u as usize].ren);
            for j in self.uops[u as usize].ren_in() {
                let r = self.ren_lists[j as usize];
                let Some(mut c) = self.get_ready_cycle(r) else { return Ok(None) };
                if folded_in != 0 {
                    c += self.folded_delay(u, j - ren_start);
                }
                op_ready_cycle = op_ready_cycle.max(c);
            }
            return self.after_issue(clock, u, op_ready_cycle);
        }
        // vecBypassCosts: the row of the uop, the largest cost so far, and the last value from memory
        let costs = self.cfg.vec_bypass_costs.as_ref().map(|c| (c, self.vec_row(u))).filter(|c| c.1 != vr::NONE).map(|(c, row)| c[row as usize]);
        let (mut bypass_cost, mut load_cycle) = (0, -1);
        let mut cluster_input = 0;
        // fastAddDelaysAllInputs: an input was written by a fast FP add/sub
        let mut fast_add_input = false;
        let folded_in = self.uops[u as usize].folded_in;
        let ren_start = self.uops[u as usize].ren;
        for j in self.uops[u as usize].ren_in() {
            let r = self.ren_lists[j as usize];
            match self.get_ready_cycle(r) {
                None => return Ok(None),
                Some(mut c) => {
                    if self.cfg.sha_src_bypass_delay != 0 {
                        // the second source of SHA1RNDS4 from another instruction (see shaSrcBypassDelay)
                        let producer = self.ren_ops[r as usize].uop;
                        let cons = &self.prep.props[self.uops[u as usize].prop as usize];
                        if producer != NONE && self.prep.info[cons.instr as usize].has(inf::SHA1RNDS4) {
                            let prod = &self.prep.props[self.uops[producer as usize].prop as usize];
                            if !prod.has(pf::LOAD)
                                && !self.prep.info[prod.instr as usize].has(inf::SHA1RNDS4)
                                && cons.src_only_in & (1u32.checked_shl(j - ren_start).unwrap_or(0)) != 0
                            {
                                c += self.cfg.sha_src_bypass_delay;
                            }
                        }
                    }
                    if folded_in != 0 {
                        c += self.folded_delay(u, j - ren_start);
                    }
                    if self.cfg.domain_bypass_delay != 0 {
                        // an input from an instruction of another vector domain (see domainBypassDelay)
                        let producer = self.ren_ops[r as usize].uop;
                        let cons = &self.prep.props[self.uops[u as usize].prop as usize];
                        if producer != NONE && !cons.has(pf::STORE_DATA) {
                            let prod = &self.prep.props[self.uops[producer as usize].prop as usize];
                            let dp = self.prep.info[prod.instr as usize].flags & inf::DOMAINS;
                            let dc = self.prep.info[cons.instr as usize].flags & inf::DOMAINS;
                            if !prod.has(pf::LOAD) && dp != 0 && dc != 0 && dp != dc {
                                c += self.cfg.domain_bypass_delay;
                            }
                        }
                    }
                    if !self.cfg.domain_bypass_delay_map.is_empty() {
                        // an input from an instruction of another vector domain, by the producer's mnemonic (see
                        // domainBypassDelayMap)
                        let producer = self.ren_ops[r as usize].uop;
                        let cons = &self.prep.props[self.uops[u as usize].prop as usize];
                        if producer != NONE && !cons.has(pf::STORE_DATA) {
                            let prod = &self.prep.props[self.uops[producer as usize].prop as usize];
                            let pi = &self.prep.info[prod.instr as usize];
                            let dc = self.prep.info[cons.instr as usize].map_domain;
                            if !prod.has(pf::LOAD) && pi.map_domain != 0 && dc != 0 && pi.map_domain != dc {
                                c += pi.map_delay[domain_index(dc)];
                            }
                        }
                    }
                    if self.cfg.cluster_bypass_delay != 0 {
                        // between the multipliers and the 1-cycle vector units (see clusterBypassDelay)
                        let producer = self.ren_ops[r as usize].uop;
                        let cons = &self.prep.props[self.uops[u as usize].prop as usize];
                        if producer != NONE && !cons.has(pf::STORE_DATA) && !cons.has(pf::LOAD) {
                            let prod = &self.prep.props[self.uops[producer as usize].prop as usize];
                            let cp = self.prep.info[prod.instr as usize].cluster;
                            let cc = self.prep.info[cons.instr as usize].cluster;
                            let n = &self.sched.names;
                            let on01 = |u: u32| [n.p0, n.p1].contains(&self.uops[u as usize].actual_port);
                            if !prod.has(pf::LOAD) && match (cp, cc) {
                                (CL_IMUL | CL_FMUL, CL_INT | CL_FLOGIC | CL_AES) => on01(u),
                                (CL_INT, CL_FMUL) => true,
                                (CL_FLOGIC, CL_FMUL) => on01(producer),
                                _ => false,
                            } {
                                let n = if self.prep.info[cons.instr as usize].round { 2 } else { 1 };
                                cluster_input = cluster_input.max(n * self.cfg.cluster_bypass_delay);
                            }
                        }
                    }
                    if self.cfg.aes_bypass_delay != 0 {
                        // between an AES round and another vector instruction, in both directions (see aesBypassDelay)
                        let producer = self.ren_ops[r as usize].uop;
                        let cons = &self.prep.props[self.uops[u as usize].prop as usize];
                        if producer != NONE && !cons.has(pf::STORE_DATA) {
                            let prod = &self.prep.props[self.uops[producer as usize].prop as usize];
                            let fp = self.prep.info[prod.instr as usize].flags;
                            let fc = self.prep.info[cons.instr as usize].flags;
                            if !prod.has(pf::LOAD) && fp & inf::VEC_OP != 0 && fc & inf::VEC_OP != 0 && (fp & inf::AES != 0) != (fc & inf::AES != 0) {
                                c += self.cfg.aes_bypass_delay;
                            }
                        }
                    }
                    if let Some(delay) = self.cfg.fast_add_bypass_delay.filter(|&d| d != 0) {
                        // the result of a fast FP add/sub read by an instruction that is not one (see fastAddBypassDelay)
                        let producer = self.ren_ops[r as usize].uop;
                        let cons = &self.prep.props[self.uops[u as usize].prop as usize];
                        if producer != NONE && !cons.has(pf::STORE_DATA) {
                            let prod = &self.prep.props[self.uops[producer as usize].prop as usize];
                            // (the stack-synchronization uop before a fast add writes RSP)
                            if !prod.has(pf::LOAD)
                                && self.prep.info[prod.instr as usize].has(inf::FAST_ADD)
                                && !self.prep.info[cons.instr as usize].has(inf::FAST_ADD)
                                && !prod.has(pf::STACK_SYNC)
                            {
                                if self.cfg.fast_add_delays_all_inputs {
                                    fast_add_input = true;
                                } else {
                                    c += delay;
                                }
                            }
                        }
                    }
                    if let Some(costs) = &costs {
                        let ii = self.prep.props[self.uops[u as usize].prop as usize].instr as usize;
                        let zero_live_in = self.ren_ops[r as usize].uop == NONE && self.prep.info[ii].zero_live_in;
                        let class = if zero_live_in { vc::ZERO } else { self.vec_value_class(r) };
                        if class == vc::LOAD {
                            load_cycle = load_cycle.max(c + costs[class as usize]);
                            continue;
                        }
                        // (a general-purpose register has no bypass: neither the earlier value nor the cost)
                        let first_key = self.prep.props[self.uops[u as usize].prop as usize].in_keys.0;
                        let k = &self.prep.in_key_list[(first_key + j - ren_start) as usize];
                        if k.is_pseudo || !self.prep.keys.info[k.key as usize].is_gpr {
                            if class == vc::FMA || class == vc::AES {
                                c -= 1;
                            }
                            bypass_cost = costs[class as usize].max(bypass_cost);
                        }
                    }
                    if c > op_ready_cycle {
                        op_ready_cycle = c;
                    }
                }
            }
        }
        if let Some(costs) = &costs {
            if self.uops[u as usize].old_dest != NONE {
                bypass_cost = costs[self.vec_value_class(self.uops[u as usize].old_dest) as usize].max(bypass_cost);
            }
            op_ready_cycle = (op_ready_cycle + bypass_cost).max(load_cycle);
        }
        let fast_add_delay = if fast_add_input { self.cfg.fast_add_bypass_delay.unwrap_or(0) } else { 0 };
        // (the larger of the two delays; fastAddBypassDelay may be negative)
        op_ready_cycle += if cluster_input != 0 { cluster_input.max(fast_add_delay) } else { fast_add_delay };
        self.after_issue(clock, u, op_ready_cycle)
    }

    /// the end of `Scheduler.getReadyForDispatchCycle`: the issue-to-dispatch delay
    #[inline]
    fn after_issue(&self, clock: i64, u: u32, op_ready_cycle: i64) -> Result<Option<i64>, SimError> {
        // unreachable: uops reach checkUopReady only after addNewUops, which gets the uops issued in this cycle
        let issued = opt(self.fused[self.uops[u as usize].fused_uop as usize].issued).ok_or_else(|| crash("TypeError: issued is None"))?;
        let d = issued + self.cfg.issue_dispatch_delay;
        let mut ready_cycle = op_ready_cycle;
        if op_ready_cycle < d {
            ready_cycle = d;
        } else if op_ready_cycle == d || op_ready_cycle == d + 1 {
            ready_cycle = op_ready_cycle + 1;
        }
        Ok(Some(ready_cycle.max(clock + 1)))
    }
}

impl<'a> Sim<'a> {
    /// Skips the cycles after `clock` in which nothing can happen, the last one at most in cycle `last`; returns their number. An
    /// instruction with a very low throughput (more than 10,000 cycles in the tables for a few) fills the scheduler or the reorder buffer
    /// with instructions that wait for it; the result is the same as with one step per cycle.
    ///
    /// It only knows the state in which the renamer and the front end stand still, no uop is ready or unfinished after its dispatch, no
    /// fence is pending or finished in this cycle, and something waits for a blocked resource. It lasts until an operand becomes ready,
    /// the oldest uop of the reorder buffer can retire, or a blocked resource is about to be free. A new rule that looks at the clock has
    /// to be added here, or has to exclude the state, as `queueBinding` and `storeWriteBuffer` do.
    pub(super) fn skip_idle_cycles(&mut self, clock: i64, last: i64) -> i64 {
        let (cfg, s) = (self.cfg, &self.sched);
        let waits_for_resource = !s.blocked_active.is_empty()
            && !s.wakes_next_cycle
            && s.ready_mask == 0
            && s.uops_dispatched_in_prev_cycle.is_empty()
            && s.pending_uops.is_empty()
            && s.ready_div_uops.is_empty()
            && s.ready_int_div_uops.is_empty()
            && s.fp_non_scheduling_queue.is_empty()
            && s.pending_load_fence_uops.is_empty()
            && s.pending_store_fence_uops.is_empty();
        if !waits_for_resource || s.binding.is_some() || cfg.store_write_buffer.is_some() || self.issue_log.is_some() {
            return 0;
        }
        let renamer_waits = self.rob.len() as i64 + cfg.issue_width > cfg.rb_width || self.scheduler_is_full();
        let front_end_waits = self.idq.len() as i64 + cfg.dsb_width > cfg.idq_width;
        if !renamer_waits || !front_end_waits {
            return 0;
        }
        // (blockedResources counts down by 1 per cycle; a uop can go below 1)
        let blocked = s.blocked_active.iter().map(|&r| s.blocked_resources[r as usize]).fold(f64::INFINITY, f64::min);
        let mut n = (last - clock).min(blocked as i64 - 1);
        if let Some(&fused) = self.rob.front() {
            // (NaN: not executed)
            let executed = self.fused[fused as usize].of(&self.uops).iter().map(|u| u.executed);
            if executed.clone().all(|e| !e.is_nan()) {
                n = n.min(executed.fold(0.0, f64::max) as i64 + cfg.retire_delay - clock);
            }
        }
        n = s.uops_ready_in_cycle.n_empty(clock + 1, n);
        if n <= 0 {
            return 0;
        }
        self.accrue_budgets(n);
        let s = &mut self.sched;
        for &r in &s.blocked_active {
            s.blocked_resources[r as usize] -= n as f64;
        }
        // (portUsageAtStartOfCycle of the last skipped cycle)
        s.port_usage_cur_cycle.copy_from_slice(&s.port_usage);
        self.regs.clock = clock + n;
        n
    }
}
