//! Why a port took none of its ready uops in a cycle (not in the reference; part of the issue log, [`super::super::issue`]): read from
//! the state that `dispatch_uops` left, in the order of its checks. For the oldest ready uop of the port, if they differ.

use super::super::Sim;
use super::super::prep::{pf, NO_WB, NONE, RES_DIV};
use std::cmp::Reverse;

/// the other port of the pair took a store to another cache line (ports 4 and 9), or a 256-bit load that needs both (ports 2 and 3)
pub const PAIR: u8 = b'P';
/// `slow256BitMemAcc`: the 256-bit store before
pub const WIDE_STORE: u8 = b'S';
/// `splitLoadCycles`: the load before crosses a cache line
pub const SPLIT: u8 = b'X';
/// `foldedShiftPortCycles`: the shift before
pub const SHIFT: u8 = b'H';
/// the divider is busy
pub const DIVIDER: u8 = b'D';
/// `intDividerPortCycles`: the divide before occupies the port
pub const DIVIDE: u8 = b'I';
/// `queueBinding`: ALU3 took a uop that needs the branch unit, too
pub const BRANCH: u8 = b'B';
/// the accounts of `accessBudget`, `fmaUnitBudget`, `vecMemBudget` and `vecStoreBudget`
pub const ACCESS: u8 = b'A';
pub const FMA: u8 = b'M';
pub const WIDE: u8 = b'V';
pub const VEC_STORE: u8 = b'U';
/// `gprReadPorts`: the register file has no read port left
pub const GPR_READS: u8 = b'G';
/// `wbConflictPorts`: the result cycle is taken
pub const WRITE_BACK: u8 = b'W';

impl Sim<'_> {
    /// logs the ports with a ready uop that dispatched none in cycle `clock` (after `dispatch_uops`)
    #[inline(never)]
    pub(super) fn log_holds(&mut self, clock: i64) {
        let s = &self.sched;
        let busy = s.uops_dispatched_in_prev_cycle.iter().fold(0u32, |m, &u| m | 1 << self.uops[u as usize].actual_port);
        for port in 0..self.n_ports {
            if busy >> port & 1 == 0 {
                if let Some(why) = self.why_held(clock, port) {
                    self.issue_log.as_mut().expect("logged").holds.push((clock, port as u8, why));
                }
            }
        }
    }

    fn why_held(&self, clock: i64, port: usize) -> Option<u8> {
        let (cfg, s) = (self.cfg, &self.sched);
        let first = s.ready_queue[port].peek().map(|&Reverse(u)| u);
        // (a uop that needs the divider goes through the divider's port, whichever port it was given)
        let divides = s.ready_div_uops.iter().chain(&s.ready_int_div_uops).map(|&Reverse(u)| u);
        let divide = divides.filter(|&u| self.uops[u as usize].actual_port as usize == port).min();
        first.or(divide)?;
        if s.held_by_pair >> port & 1 != 0 && first.is_some() {
            return Some(PAIR);
        }
        if port == s.names.int_divider as usize && clock < s.int_div_port_free {
            return Some(DIVIDE);
        }
        if s.ports_can_block && s.blocked_resources[1 + port] != 0.0 {
            // (one of these per port: loads and store addresses are not on the ports of shifts)
            let memory = first.is_some_and(|u| self.prep.props[self.uops[u as usize].prop as usize].has(pf::LOAD | pf::STORE_ADDR));
            return Some(if cfg.slow_256bit_mem_acc && port == s.names.p4 as usize {
                WIDE_STORE
            } else if memory {
                SPLIT
            } else {
                SHIFT
            });
        }
        if let Some(b) = &s.binding {
            let alu3 = s.uops_dispatched_in_prev_cycle.iter().map(|&u| &self.uops[u as usize]).filter(|u| self.prep.ports[u.actual_port as usize] == b'd');
            if alu3.fold(0, |m, u| m | b.blocked_by_alu3(u.prop)) >> port & 1 != 0 {
                return Some(BRANCH);
            }
        }
        let div_busy = |u: u32| {
            if self.prep.props[self.uops[u as usize].prop as usize].int_div != 0 { clock < s.int_div_free } else { s.blocked_resources[RES_DIV] != 0.0 }
        };
        if let Some(d) = divide.filter(|&d| first.map_or(true, |u| d < u)) {
            return Some(if cfg.gpr_read_ports == 0 || div_busy(d) { DIVIDER } else { GPR_READS });
        }
        let prop = |u: u32| &self.prep.props[self.uops[u as usize].prop as usize];
        let u = first?;
        if s.activity[1] <= 0 && prop(u).activity[1] != 0 {
            return Some(ACCESS);
        }
        // the account that the uop waits for (`may` of `dispatch_uops`)
        let account = |u: u32| {
            let p = prop(u);
            if p.activity[0] != 0 && s.activity[0] < p.activity[0] && !p.has(pf::LOAD | pf::STORE_DATA) {
                Some(FMA)
            } else if p.budget128.1 && s.budget128 <= 0 && !cfg.vec_store_budget.is_empty() {
                Some(VEC_STORE)
            } else if self.prep.uses_budget && p.budget.waits_for.is_some_and(|a| s.budgets[a as usize] <= 0) {
                Some(WIDE)
            } else {
                None
            }
        };
        let write_back = |u: u32| {
            let (slot, p) = (s.wb_slot[port], prop(u));
            let lat = if cfg.wb_gpr_only { p.wb_gpr_lat } else { p.wb_lat };
            if slot == NONE || lat == NO_WB {
                return None;
            }
            let taken = &s.wb_taken[slot as usize];
            let entry = taken[(clock + lat) as usize & (taken.len() - 1)];
            let own = match (cfg.wb_fma_only, cfg.wb_fma_only && p.has(pf::FMA), cfg.wb_lat_classes && lat > 1) {
                (false, ..) => 0,
                (_, true, _) => 1 << 1,
                (_, _, true) => 1 << 2,
                _ => 1,
            };
            (entry.0 == clock + lat && entry.1 & !own != 0).then_some(WRITE_BACK)
        };
        // a uop that could go, on a port that did not get to it (without gprReadPorts: a divide with another port took its place)
        if cfg.gpr_read_ports != 0 && s.ready_queue[port].iter().any(|&Reverse(u)| account(u).is_none() && write_back(u).is_none()) {
            return Some(GPR_READS);
        }
        account(u).or(write_back(u)).or(Some(DIVIDER))
    }
}
