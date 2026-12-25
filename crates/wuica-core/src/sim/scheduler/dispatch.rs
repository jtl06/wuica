//! `Scheduler.dispatchUops`: which ready uops the ports take in a cycle.

use super::{ReadyQueue, Scheduler};
use crate::config::UArchConfig;
use crate::sim::prep::{pf, Prep, PropInfo, NONE, NO_WB, RES_DIV};
use crate::sim::renamer::same_line_folded_offsets;
use crate::sim::{crash, RenamedOperand, SUop, Sim, SimError, NO_PORT, READY_UNSET};
use std::cmp::Reverse;

impl Scheduler {
    /// `activityWindow`: whether the thread stands still
    #[inline(always)]
    pub(in crate::sim) fn is_stopped(&self, clock: i64) -> bool {
        clock < self.paused_until
    }

    /// `activityWindow`: whether nothing is dispatched in this cycle, because the uops of the window have cost too much
    #[inline(always)]
    pub(super) fn is_paused(&mut self, clock: i64, cfg: &UArchConfig, allowance: Option<[(i64, i64); 2]>, per_cycle: i64) -> bool {
        let Some(limits) = allowance else { return false };
        if clock < self.paused_until {
            return true;
        }
        let (start, cost) = self.window;
        // (rounded to the nearest cycle; the later end counts)
        let end = |i: usize| (limits[i].1 != 0 && cost[i] > limits[i].0).then(|| start + (cost[i] + limits[i].1 / 2) / limits[i].1);
        if let Some(end) = end(0).max(end(1)) {
            self.paused_until = end;
            self.window = (end.max(clock), [0, 0]);
            self.resumed.push(self.window.0);
            if clock < self.paused_until {
                return true;
            }
        } else if clock - start >= cfg.activity_window {
            self.window = (clock, [0, 0]);
        }
        self.window.1[0] += per_cycle;
        false
    }

    /// the ports (a mask of port indices) for which a uop is ready
    #[inline(always)]
    fn ports_with_ready_uops(&self) -> u32 {
        let mut applicable = self.ready_mask;
        for (queue, port) in [(&self.ready_div_uops, self.names.divider), (&self.ready_int_div_uops, self.names.int_divider)] {
            if port != NO_PORT && !queue.is_empty() {
                applicable |= 1 << port;
            }
        }
        applicable
    }

    /// the ready queue that a port serves in this cycle: its own, or that of its divider if the divider is free and its oldest uop is
    /// older; None if the port is blocked
    #[inline(always)]
    fn queue_to_serve(&self, clock: i64, port: usize) -> Option<ReadyQueue> {
        let older_than_port_queue = |div: u32| self.ready_queue[port].peek().map_or(true, |&Reverse(u)| div < u);
        let mut queue = ReadyQueue::Port(port);
        if port == self.names.divider as usize && self.blocked_resources[RES_DIV] == 0.0 {
            if self.ready_div_uops.peek().is_some_and(|&Reverse(div)| older_than_port_queue(div)) {
                queue = ReadyQueue::Divider;
            }
        }
        if port == self.names.int_divider as usize {
            if clock < self.int_div_port_free {
                return None;
            }
            if clock >= self.int_div_free {
                if self.ready_int_div_uops.peek().is_some_and(|&Reverse(div)| older_than_port_queue(div)) {
                    queue = ReadyQueue::IntDivider;
                }
            }
        }
        if self.ports_can_block && self.blocked_resources[1 + port] != 0.0 {
            return None;
        }
        Some(queue)
    }

    /// removes a uop from a ready queue
    #[inline(always)]
    fn remove_ready(&mut self, queue: ReadyQueue, u: u32) {
        let uops = self.ready_uops_mut(queue);
        if uops.peek() == Some(&Reverse(u)) {
            uops.pop();
        } else {
            uops.retain(|&Reverse(x)| x != u);
        }
        let is_empty = uops.is_empty();
        if let (ReadyQueue::Port(port), true) = (queue, is_empty) {
            self.ready_mask &= !(1 << port);
        }
    }

    /// `wbConflictPorts`: whether the result cycle of a uop dispatched in this cycle is free on the port with the number `slot` in
    /// `wb_taken`; then the uop claims it
    #[inline(always)]
    fn claim_result_cycle(&mut self, clock: i64, cfg: &UArchConfig, slot: u32, prop: &PropInfo) -> bool {
        let lat = if cfg.wb_gpr_only { prop.wb_gpr_lat } else { prop.wb_lat };
        if lat == NO_WB {
            return true;
        }
        let mut cls = if cfg.wb_fma_only && prop.has(pf::FMA) { 1 } else { 0 };
        if cfg.wb_lat_classes && cls == 0 && lat > 1 {
            cls = 2;
        }
        let cycle = clock + lat;
        let taken = &mut self.wb_taken[slot as usize];
        let ring = taken.len() - 1;
        let entry = &mut taken[cycle as usize & ring];
        // the classes of the uops that claimed the cycle
        let m = if entry.0 == cycle { entry.1 } else { 0 };
        let is_free = (if cfg.wb_fma_only { m & !(1u8 << cls) } else { m }) == 0;
        if is_free {
            *entry = (cycle, m | 1u8 << cls);
        }
        is_free
    }

    /// `wbMaxOvertakes`: counts the cycles in which the result cycle of a uop was taken; whether it has waited in so many that no younger uop
    /// goes instead
    #[inline(always)]
    fn has_waited_too_long(&mut self, cfg: &UArchConfig, u: u32) -> bool {
        let Some(max) = cfg.wb_max_overtakes else { return false };
        let n = self.wb_waits.entry(u).or_insert(0);
        *n += 1;
        *n > max
    }
}

impl Sim<'_> {
    /// `Scheduler.dispatchUops`: every port takes the oldest of its ready uops that may go
    pub(super) fn dispatch_uops(&mut self, clock: i64) -> Result<(), SimError> {
        let cfg = self.cfg;
        // the ports (a mask) that may still take a uop in this cycle
        let mut applicable = self.sched.ports_with_ready_uops();
        applicable &= !self.port_held_by_other_store(applicable)?;
        if cfg.slow_256bit_mem_acc {
            applicable &= !self.port_held_by_wide_load()?;
        }
        self.sched.held_by_pair = !applicable;
        if self.sched.is_paused(clock, cfg, self.prep.allowance, self.prep.activity_per_cycle) {
            applicable = 0;
        }

        let mut gpr_reads_left = cfg.gpr_read_ports;
        // (gprReadPorts: not checked if the ports cannot use up the reads)
        let count_reads = cfg.gpr_read_ports != 0 && applicable.count_ones() as i64 * self.prep.max_gpr_in > cfg.gpr_read_ports;
        let mut uops_dispatched = std::mem::take(&mut self.sched.uops_dispatched_spare);
        uops_dispatched.clear();
        let mut not_visited = u32::MAX;
        for i in 0..self.n_ports {
            let port = self.sched.dispatch_order[i] as usize;
            if applicable & not_visited == 0 {
                break; // (no uop for the other ports)
            }
            if applicable & (1 << port) == 0 {
                continue;
            }
            not_visited &= !(1 << port);
            let Some(queue) = self.sched.queue_to_serve(clock, port) else { continue };
            let Some(&Reverse(first)) = self.sched.ready_uops(queue).peek() else { continue };
            let uop = &self.uops[first as usize];
            // gprReadPorts: the registers of the oldest ready uop count, whichever uop goes
            if count_reads {
                let n = Self::n_gpr_reads(&self.prep, uop, &self.ren_lists, &self.ren_ops, clock);
                if n > gpr_reads_left {
                    continue;
                }
                gpr_reads_left -= n;
            }
            let Some(u) = self.choose_ready_uop(clock, port, queue, first) else { continue };
            self.sched.remove_ready(queue, u);
            let prop = &self.prep.props[self.uops[u as usize].prop as usize];
            let has_effects = prop.dispatch_effects;
            self.sched.window.1[0] += prop.window_cost[0];
            self.sched.window.1[1] += prop.window_cost[1];
            self.leave_scheduler(clock, u, port);
            // also added to pendingUops (in processPendingUops)
            uops_dispatched.push(u);
            if has_effects {
                applicable &= !self.dispatch_effects(clock, u, port);
            }
        }
        self.end_dispatch(clock, uops_dispatched)
    }

    /// two stores can be executed in the same cycle if they access the same cache line: otherwise, the port (a mask) of the younger one of
    /// the oldest ready stores of ports 4 and 9, or 0
    #[inline(always)]
    fn port_held_by_other_store(&self, applicable: u32) -> Result<u32, SimError> {
        let (p4, p9) = (self.sched.names.p4, self.sched.names.p9);
        if p4 == NO_PORT || p9 == NO_PORT || applicable >> p4 & applicable >> p9 & 1 == 0 {
            return Ok(0);
        }
        let oldest = |p: u8| self.sched.ready_queue[p as usize].peek().map(|&Reverse(u)| u);
        let (Some(uop4), Some(uop9)) = (oldest(p4), oldest(p9)) else { return Ok(0) };
        let sbe4 = self.uops[uop4 as usize].store_buffer_entry;
        let sbe9 = self.uops[uop9 as usize].store_buffer_entry;
        if sbe4 == NONE || sbe9 == NONE {
            // unreachable: only store-data uops can use ports 4 and 9 (tables), and every store-data uop has a store
            // buffer entry
            return Err(crash("AttributeError: 'NoneType' object has no attribute 'abstractAddress'"));
        }
        let address = |sbe: u32| self.rn.addrs.values[self.rn.sbes[sbe as usize].abstract_address as usize];
        let (Some(addr4), Some(addr9)) = (address(sbe4), address(sbe9)) else { return Ok(0) };
        let different = if self.cfg.store_pair_folded_offsets {
            !same_line_folded_offsets(&addr4, &addr9)
        } else if addr4.0 != addr9.0 || addr4.1 != addr9.1 || addr4.2 != addr9.2 {
            true
        } else {
            // an address without a displacement (e.g. the stack slot of PUSH m) has displacement 0 (fork fix; upstream:
            // TypeError for None - None)
            (addr4.3.unwrap_or(0) - addr9.3.unwrap_or(0)).abs() >= 64
        };
        Ok(match (different, uop4 <= uop9) {
            (false, _) => 0,
            (true, true) => 1 << p9,
            (true, false) => 1 << p4,
        })
    }

    /// `slow256BitMemAcc`: a 256-bit load needs both load ports: the port (a mask) of the younger one of the oldest ready loads of ports 2
    /// and 3 if one of them has 256 bits, or 0
    fn port_held_by_wide_load(&self) -> Result<u32, SimError> {
        let (p2, p3) = (self.sched.names.p2, self.sched.names.p3);
        if p2 == NO_PORT || p3 == NO_PORT {
            // unreachable: slow256BitMemAcc is only set for SNB and IVB, which have ports 2 and 3
            return Err(crash("KeyError: '2'"));
        }
        let oldest = |p: u8| self.sched.ready_queue[p as usize].peek().map(|&Reverse(u)| u);
        let (Some(uop2), Some(uop3)) = (oldest(p2), oldest(p3)) else { return Ok(0) };
        let has = |u: u32, flag: u32| self.prep.props[self.uops[u as usize].prop as usize].has(flag);
        let both_load = has(uop2, pf::LOAD) && has(uop3, pf::LOAD);
        if both_load && (has(uop2, pf::M256) || has(uop3, pf::M256)) {
            return Ok(1 << if uop2 < uop3 { p3 } else { p2 });
        }
        Ok(0)
    }

    /// `Scheduler.nGPRReads` (`gprReadPorts`): the general-purpose registers that the ready uop reads from the register file if it is
    /// dispatched in this cycle
    #[inline(never)]
    pub(super) fn n_gpr_reads(prep: &Prep, uop: &SUop, ren_lists: &[u32], ren_ops: &[RenamedOperand], clock: i64) -> i64 {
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
                debug_assert!(op.ready != READY_UNSET);
                // the value of a zero idiom, or one that becomes ready in this cycle (bypass)
                if (op.ready < 0 && !is_store_data) || (is_alu && op.ready >= clock) {
                    continue;
                }
            }
            reads += 1;
        }
        reads
    }

    /// the oldest uop of a ready queue that may go on the port (`first`: the oldest one of all)
    #[inline(always)]
    fn choose_ready_uop(&mut self, clock: i64, port: usize, queue: ReadyQueue, first: u32) -> Option<u32> {
        if self.sched.wb_slot[port] != NONE {
            return self.oldest_with_free_result_cycle(clock, port, queue, first);
        }
        Some(first)
    }

    /// `wbConflictPorts`: the oldest ready uop whose result cycle is free on this port
    fn oldest_with_free_result_cycle(&mut self, clock: i64, port: usize, queue: ReadyQueue, first: u32) -> Option<u32> {
        let (cfg, s) = (self.cfg, &mut self.sched);
        let slot = s.wb_slot[port];
        let (mut u, mut k) = (first, 0);
        loop {
            let prop = &self.prep.props[self.uops[u as usize].prop as usize];
            if s.claim_result_cycle(clock, cfg, slot, prop) {
                break;
            }
            if s.has_waited_too_long(cfg, u) {
                return None;
            }
            if k == 0 {
                // (the oldest uop is taken in most cycles)
                s.sort_ready_uops(queue);
            }
            k += 1;
            u = *s.wb_sorted_buf.get(k)?;
        }
        if !s.wb_waits.is_empty() {
            s.wb_waits.remove(&u);
        }
        Some(u)
    }

    /// the state after `port` has taken the uop `u`: the uop is no longer in the scheduler, and may occupy a divider
    #[inline(always)]
    fn leave_scheduler(&mut self, clock: i64, u: u32, port: usize) {
        let (s, uop) = (&mut self.sched, &mut self.uops[u as usize]);
        let prop = &self.prep.props[uop.prop as usize];
        uop.dispatched = clock;
        s.n_uops -= 1;
        // (the queue of the port that dispatches it: for a uop of the divider queue, the divider port)
        if !s.queue_count.is_empty() {
            let q = s.queue_of_port[port];
            if q != NONE {
                s.queue_count[q as usize] -= 1;
            }
        }
        let bound = uop.actual_port as usize;
        if s.fp_sched_of_port[bound] != NONE {
            if !prop.no_fp_entry {
                s.fp_sched_count[s.fp_sched_of_port[bound] as usize] -= 1;
                s.fp_port_count[bound] -= 1;
            }
        } else if self.prep.fp_scheduler_mask & 1 << port != 0 {
            s.n_fp_uops_in_scheduler -= 1;
        }
        if prop.int_div != 0 {
            s.int_div_free = clock + prop.div_cycles;
            s.int_div_port_free = clock + prop.int_div;
        } else if prop.div_cycles != 0 {
            s.blocked_resources[RES_DIV] += prop.div_cycles as f64;
            s.mark_blocked(RES_DIV);
        }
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

    /// the uops dispatched in the previous cycle no longer count for the usage of their ports; those of this cycle take their place
    #[inline(always)]
    fn end_dispatch(&mut self, clock: i64, uops_dispatched: Vec<u32>) -> Result<(), SimError> {
        for &u in &self.sched.uops_dispatched_in_prev_cycle {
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
}
