//! `Scheduler`: port assignment, dispatch, and the tracking of when uops become ready and finish.
//!
//! This file has the state, the cycle, the entry of new uops and the tracking of the dispatched and waiting ones. The rules are in files of
//! their own: [`port_choice`] (the port of a new uop), [`bypass`] (when its inputs are ready), [`dispatch`] (which ready uops go), and
//! [`holds`] (why a port took none, for the issue log).

use super::prep::{pf, Prep, NONE, NO_WB};
use super::queue_binding::{Bound, QueueBinding};
use super::idx;
use super::{crash, opt, FxHashMap, Sim, SimError, NO_PORT};
use crate::config::UArchConfig;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

mod bypass;
mod dispatch;
pub mod holds;
mod port_choice;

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

/// one of the queues of ready uops
#[derive(Clone, Copy)]
enum ReadyQueue {
    /// of a port (index)
    Port(usize),
    /// of the uops that wait for the divider, or for the integer divider (`intDividerPort`)
    Divider,
    IntDivider,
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
    /// the possible ports (a mask) of the uops with several ports issued in this cycle (`PortAssignment::Icl`): with the number of these
    /// uops, or one entry per uop with its issue slot (`portRankWindow`)
    port_combinations_in_cur_cycle: Vec<(u32, usize)>,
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
            port_combinations_in_cur_cycle: Vec::new(),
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

    #[inline(always)]
    fn ready_uops(&self, queue: ReadyQueue) -> &BinaryHeap<Reverse<u32>> {
        match queue {
            ReadyQueue::Port(port) => &self.ready_queue[port],
            ReadyQueue::Divider => &self.ready_div_uops,
            ReadyQueue::IntDivider => &self.ready_int_div_uops,
        }
    }

    #[inline(always)]
    fn ready_uops_mut(&mut self, queue: ReadyQueue) -> &mut BinaryHeap<Reverse<u32>> {
        match queue {
            ReadyQueue::Port(port) => &mut self.ready_queue[port],
            ReadyQueue::Divider => &mut self.ready_div_uops,
            ReadyQueue::IntDivider => &mut self.ready_int_div_uops,
        }
    }

    /// the uops of a ready queue by age, in `wb_sorted_buf`
    fn sort_ready_uops(&mut self, queue: ReadyQueue) {
        let mut sorted = std::mem::take(&mut self.wb_sorted_buf);
        sorted.clear();
        sorted.extend(self.ready_uops(queue).iter().map(|&Reverse(u)| u));
        sorted.sort_unstable();
        self.wb_sorted_buf = sorted;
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
        self.sched.port_combinations_in_cur_cycle.clear();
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
                        self.sched.port_combinations_in_cur_cycle.push((prop.port_mask, issue_slot));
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
                    self.sched.assign_port(self.cfg, &self.prep, prop, issue_slot)?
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
