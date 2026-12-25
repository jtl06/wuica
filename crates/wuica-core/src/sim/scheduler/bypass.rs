//! `Scheduler.getReadyForDispatchCycle`: the cycle in which a uop can be dispatched, from the ready cycles of its inputs and the bypass
//! delays between the units of the producer and of the consumer (the tables: `sim/prep/bypass_table.rs`, and `vecBypassCosts`).

use crate::sim::prep::{pf, vc, vr, When, NONE};
use crate::sim::{crash, opt, Sim, SimError, NO_PORT};

impl Sim<'_> {
    /// `Scheduler.getReadyForDispatchCycle` (None: the ready cycle of an input is not known yet)
    pub(in crate::sim) fn get_ready_for_dispatch_cycle(&mut self, clock: i64, u: u32) -> Result<Option<i64>, SimError> {
        let op_ready_cycle = if self.prep.props[self.uops[u as usize].prop as usize].has_bypass {
            self.inputs_ready_with_bypass(u)
        } else {
            // (most uops: no bypass delay can apply)
            self.inputs_ready(u)
        };
        match op_ready_cycle {
            Some(c) => self.after_issue(clock, u, c),
            None => Ok(None),
        }
    }

    /// the cycle in which the last input of a uop is ready (-1 without inputs)
    #[inline(always)]
    fn inputs_ready(&mut self, u: u32) -> Option<i64> {
        let mut op_ready_cycle = -1;
        let (folded_in, ren_start) = (self.uops[u as usize].folded_in, self.uops[u as usize].ren);
        for j in self.uops[u as usize].ren_in() {
            let r = self.ren_lists[j as usize];
            let mut c = self.get_ready_cycle(r)?;
            if folded_in != 0 {
                c += self.folded_delay(u, j - ren_start);
            }
            op_ready_cycle = op_ready_cycle.max(c);
        }
        Some(op_ready_cycle)
    }

    /// the same with the bypass delays
    fn inputs_ready_with_bypass(&mut self, u: u32) -> Option<i64> {
        let cfg = self.cfg;
        let mut op_ready_cycle = -1;
        // vecBypassCosts: the row of the uop, the largest cost so far, and the last value from memory
        let costs = cfg.vec_bypass_costs.as_ref().map(|c| (c, self.vec_row(u))).filter(|c| c.1 != vr::NONE).map(|(c, row)| c[row as usize]);
        let (mut bypass_cost, mut load_cycle) = (0, -1);
        // the largest delay of the whole uop
        let mut uop_delay = None;
        let (folded_in, ren_start) = (self.uops[u as usize].folded_in, self.uops[u as usize].ren);
        for j in self.uops[u as usize].ren_in() {
            let (i, r) = (j - ren_start, self.ren_lists[j as usize]);
            let mut c = self.get_ready_cycle(r)?;
            if folded_in != 0 {
                c += self.folded_delay(u, i);
            }
            let producer = self.ren_ops[r as usize].uop;
            if producer != NONE {
                let (input, whole_uop) = self.bypass_delay(producer, u, i);
                c += input;
                uop_delay = uop_delay.max(whole_uop);
            }
            if let Some(costs) = &costs {
                let class = self.vec_input_class(u, r);
                if class == vc::LOAD {
                    load_cycle = load_cycle.max(c + costs[class as usize]);
                    continue;
                }
                // (a general-purpose register has no bypass: neither the earlier value nor the cost)
                let first_key = self.prep.props[self.uops[u as usize].prop as usize].in_keys.0;
                let k = &self.prep.in_key_list[(first_key + i) as usize];
                if k.is_pseudo || !self.prep.keys.info[k.key as usize].is_gpr {
                    if class == vc::FMA || class == vc::AES {
                        c -= 1;
                    }
                    bypass_cost = costs[class as usize].max(bypass_cost);
                }
            }
            op_ready_cycle = op_ready_cycle.max(c);
        }
        if let Some(costs) = &costs {
            if self.uops[u as usize].old_dest != NONE {
                bypass_cost = costs[self.vec_value_class(self.uops[u as usize].old_dest) as usize].max(bypass_cost);
            }
            op_ready_cycle = (op_ready_cycle + bypass_cost).max(load_cycle);
        }
        op_ready_cycle += uop_delay.unwrap_or(0);
        Some(op_ready_cycle)
    }

    /// the delays of the value that input `i` of `consumer` gets from `producer`: of this input, and of the whole uop
    #[inline(always)]
    fn bypass_delay(&self, producer: u32, consumer: u32, i: u32) -> (i64, Option<i64>) {
        let from = self.prep.props[self.uops[producer as usize].prop as usize].bypass.from;
        let reader = &self.prep.props[self.uops[consumer as usize].prop as usize];
        let (mut input, mut whole_uop) = (0, None);
        let mut rows = from & reader.bypass.to;
        while rows != 0 {
            let row = self.prep.bypass_delays[rows.trailing_zeros() as usize];
            rows &= rows - 1;
            let applies = match row.when {
                When::Always => true,
                When::ProducerOnPort01 => self.is_on_port_0_or_1(producer),
                When::ConsumerOnPort01 => self.is_on_port_0_or_1(consumer),
                When::OnlyRead => reader.src_only_in & 1u32.checked_shl(i).unwrap_or(0) != 0,
            };
            if applies && row.whole_uop {
                whole_uop = whole_uop.max(Some(row.cycles));
            } else if applies {
                input += row.cycles;
            }
        }
        (input, whole_uop)
    }

    /// whether a uop is bound to port 0 or 1
    #[inline(always)]
    fn is_on_port_0_or_1(&self, u: u32) -> bool {
        let names = &self.sched.names;
        [names.p0, names.p1].contains(&self.uops[u as usize].actual_port)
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

    /// vecBypassCosts: the class ([`vc`]) of the input `ren_op` of the uop `u`
    #[inline(always)]
    fn vec_input_class(&self, u: u32, ren_op: u32) -> u8 {
        let ii = self.prep.props[self.uops[u as usize].prop as usize].instr as usize;
        let zero_live_in = self.ren_ops[ren_op as usize].uop == NONE && self.prep.info[ii].zero_live_in;
        if zero_live_in { vc::ZERO } else { self.vec_value_class(ren_op) }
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
