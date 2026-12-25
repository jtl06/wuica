//! The port that a uop with several possible ports gets when it is issued: one rule per family of CPUs ([`PortAssignment`]).

use super::{set_bits, PortAssignment, Scheduler};
use crate::config::UArchConfig;
use crate::sim::prep::{PortList, Prep, PropInfo};
use crate::sim::{crash, SimError};

/// alternates between the ports `a` and `b` (which exist: they are the possible ports of the uop); `next`: the one whose turn it is
#[inline(always)]
fn alternate(next: &mut u8, a: u8, b: u8) -> usize {
    let p = *next;
    *next = if p == a { b } else { a };
    p as usize
}

impl Scheduler {
    /// the port of a uop with more than one possible port, issued in the slot `issue_slot` of this cycle
    pub(super) fn assign_port(&mut self, cfg: &UArchConfig, prep: &Prep, prop: &PropInfo, issue_slot: usize) -> Result<usize, SimError> {
        match self.assignment {
            PortAssignment::Amd => Ok(self.assign_least_loaded(prep, prop)),
            PortAssignment::Icl => Ok(self.assign_by_rank(cfg, prop, issue_slot)),
            PortAssignment::Eight => self.assign_min_or_second(prop, issue_slot),
            PortAssignment::Other => self.assign_min_or_max(prop, issue_slot),
        }
    }

    /// [`PortAssignment::Amd`]: the least-loaded applicable port; ties are broken in favor of the port that was not used for the longest time
    #[inline]
    fn assign_least_loaded(&mut self, prep: &Prep, prop: &PropInfo) -> usize {
        // (min returns the first of equal keys, in the order of possiblePorts)
        let list = &prep.port_lists[prop.ports_start as usize..][..prop.n_ports as usize];
        let mut best = list[0] as usize;
        if self.agu_first != usize::MAX && prop.port_mask & !self.agu_mask == 0 {
            // aguGroupPort
            let first = self.agu_first;
            let key = |p: usize| (self.agu_in_group[p], p != first, self.port_last_assigned[p]);
            best = list.iter().map(|&p| p as usize).min_by_key(|&p| key(p)).unwrap_or(best);
            self.agu_in_group[best] += 1;
        } else {
            for &p in &list[1..] {
                let p = p as usize;
                if (self.port_usage[p], self.port_last_assigned[p]) < (self.port_usage[best], self.port_last_assigned[best]) {
                    best = p;
                }
            }
        }
        self.n_ports_assigned += 1;
        self.port_last_assigned[best] = self.n_ports_assigned;
        best
    }

    /// [`PortAssignment::Icl`]: the ports with a usage below the smallest one + 5, in the order of their usage: the first uop of a cycle with
    /// these possible ports gets the first of them, the next uop the second one, and so on. Loads and stores alternate between two ports.
    #[inline]
    fn assign_by_rank(&mut self, cfg: &UArchConfig, prop: &PropInfo, issue_slot: usize) -> usize {
        let window = cfg.port_rank_window;
        let n_pc = self.port_rank(window, prop.port_mask, issue_slot);
        let names = &self.names;
        match prop.port_list {
            PortList::P23 => return alternate(&mut self.next_p23_port, names.p2, names.p3),
            PortList::P49 => return alternate(&mut self.next_p49_port, names.p4, names.p9),
            PortList::P78 => return alternate(&mut self.next_p78_port, names.p7, names.p8),
            _ => {}
        }
        // sorted((usage, -int(port, 16))): (usage, rank) are unique keys; insertion sort of the (few) ports
        let mut sorted = [(0i64, 0u8, 0u8); 32];
        let mut len = 0;
        for p in set_bits(prop.port_mask) {
            let k = (self.port_usage_prev_cycle[p], names.rank_neg_hex[p], p as u8);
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
        sorted[i].2 as usize
    }

    /// the number of uops with the same possible ports (`mask`) that were issued before in this cycle; with `portRankWindow`, every slot
    /// before the window counts as such a uop
    #[inline]
    fn port_rank(&mut self, window: usize, mask: u32, issue_slot: usize) -> usize {
        let port_combinations = &mut self.port_combinations_in_cur_cycle;
        if window != 0 {
            let first = issue_slot.saturating_sub(window);
            let n = port_combinations.iter().filter(|e| e.0 == mask && e.1 >= first && e.1 < issue_slot).count();
            port_combinations.push((mask, issue_slot));
            return first + n;
        }
        match port_combinations.iter_mut().find(|e| e.0 == mask) {
            Some(e) => {
                e.1 += 1;
                e.1 - 1
            }
            None => {
                port_combinations.push((mask, 1));
                0
            }
        }
    }

    /// [`PortAssignment::Eight`]: the port with the smallest usage in even issue slots, the one with the second smallest in odd ones (unless
    /// its usage is higher by 3 or more). Loads alternate between two ports.
    #[inline]
    fn assign_min_or_second(&mut self, prop: &PropInfo, issue_slot: usize) -> Result<usize, SimError> {
        let names = &self.names;
        if prop.port_list == PortList::P23 {
            return Ok(alternate(&mut self.next_p23_port, names.p2, names.p3));
        }
        // the applicable ports by (usage, -int(port, 16)); the keys are unique
        let key = |p: usize| (self.port_usage_cur_cycle[p], names.rank_neg_hex[p]);
        let min_excluding = |excluded: usize| -> Option<usize> {
            let mut m: Option<usize> = None;
            for p in set_bits(prop.port_mask) {
                if p != excluded && m.map_or(true, |m| key(p) < key(m)) {
                    m = Some(p);
                }
            }
            m
        };
        // port with minimum usage so far
        let min_port = min_excluding(usize::MAX).unwrap();
        if issue_slot % 2 == 0 {
            return Ok(min_port);
        }
        // port with second smallest usage so far
        let Some(min2_port) = min_excluding(min_port) else {
            // unreachable: no port combination in the tables repeats a port, so a uop with several ports has at
            // least two distinct ones
            return Err(crash("ValueError: min() arg is an empty sequence"));
        };
        Ok(if self.port_usage_cur_cycle[min2_port] >= self.port_usage_cur_cycle[min_port] + 3 { min_port } else { min2_port })
    }

    /// [`PortAssignment::Other`]: by the issue slot; the port with the smallest usage if the usages differ by 3 or more. Loads alternate
    /// between two ports.
    #[inline]
    fn assign_min_or_max(&mut self, prop: &PropInfo, issue_slot: usize) -> Result<usize, SimError> {
        let names = &self.names;
        if prop.port_list == PortList::P23 {
            return Ok(alternate(&mut self.next_p23_port, names.p2, names.p3));
        }
        // the applicable ports by (usage, int(port, 16)); the keys are unique
        let key = |p: usize| (self.port_usage_cur_cycle[p], names.rank_hex[p]);
        let mut min_port = usize::MAX;
        let mut max_port = usize::MAX;
        for p in set_bits(prop.port_mask) {
            if min_port == usize::MAX || key(p) < key(min_port) {
                min_port = p;
            }
            if max_port == usize::MAX || key(p) > key(max_port) {
                max_port = p;
            }
        }
        let (max_usage, min_usage) = (self.port_usage_cur_cycle[max_port], self.port_usage_cur_cycle[min_port]);
        if max_usage - min_usage >= 3 {
            Ok(min_port)
        } else if prop.port_list == PortList::P015 {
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
