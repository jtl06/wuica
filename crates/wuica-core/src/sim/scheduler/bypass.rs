//! `Scheduler.getReadyForDispatchCycle`: the cycle in which a uop can be dispatched, from the ready cycles of its inputs and the bypass
//! delays between the units of the producer and of the consumer (one rule per parameter with "Bypass" in its name).

use crate::config::UArchConfig;
use crate::sim::prep::{domain_index, inf, pf, vc, vr, InstrInfo, PropInfo, NONE};
use crate::sim::prep::{CL_AES, CL_FLOGIC, CL_FMUL, CL_IMUL, CL_INT};
use crate::sim::{crash, opt, Sim, SimError, NO_PORT};

/// An input that a uop (the producer, `prod`) writes and another one (the consumer, `cons`) reads, with the attributes of their
/// instructions. The rules give the delay in cycles.
struct Link<'s> {
    cfg: &'s UArchConfig,
    prod: &'s PropInfo,
    cons: &'s PropInfo,
    prod_instr: &'s InstrInfo,
    cons_instr: &'s InstrInfo,
}

impl Link<'_> {
    /// the second source of SHA1RNDS4 (input `i`) from another instruction (see shaSrcBypassDelay)
    #[inline(always)]
    fn sha_src_delay(&self, i: u32) -> i64 {
        if self.cfg.sha_src_bypass_delay != 0
            && self.cons_instr.has(inf::SHA1RNDS4)
            && !self.prod.has(pf::LOAD)
            && !self.prod_instr.has(inf::SHA1RNDS4)
            && self.cons.src_only_in & (1u32.checked_shl(i).unwrap_or(0)) != 0
        {
            self.cfg.sha_src_bypass_delay
        } else {
            0
        }
    }

    /// an input from an instruction of another vector domain (see domainBypassDelay)
    #[inline(always)]
    fn domain_delay(&self) -> i64 {
        if self.cfg.domain_bypass_delay == 0 || self.cons.has(pf::STORE_DATA) {
            return 0;
        }
        let dp = self.prod_instr.flags & inf::DOMAINS;
        let dc = self.cons_instr.flags & inf::DOMAINS;
        if !self.prod.has(pf::LOAD) && dp != 0 && dc != 0 && dp != dc { self.cfg.domain_bypass_delay } else { 0 }
    }

    /// an input from an instruction of another vector domain, by the producer's mnemonic (see domainBypassDelayMap)
    #[inline(always)]
    fn mapped_domain_delay(&self) -> i64 {
        if self.cfg.domain_bypass_delay_map.is_empty() || self.cons.has(pf::STORE_DATA) {
            return 0;
        }
        let (dp, dc) = (self.prod_instr.map_domain, self.cons_instr.map_domain);
        if !self.prod.has(pf::LOAD) && dp != 0 && dc != 0 && dp != dc { self.prod_instr.map_delay[domain_index(dc)] } else { 0 }
    }

    /// between the multipliers and the 1-cycle vector units (see clusterBypassDelay); `prod_on01`, `cons_on01`: the uop is on port 0 or 1
    #[inline(always)]
    fn cluster_delay(&self, prod_on01: impl Fn() -> bool, cons_on01: impl Fn() -> bool) -> i64 {
        if self.cfg.cluster_bypass_delay == 0 || self.cons.has(pf::STORE_DATA | pf::LOAD) || self.prod.has(pf::LOAD) {
            return 0;
        }
        let is_delayed = match (self.prod_instr.cluster, self.cons_instr.cluster) {
            (CL_IMUL | CL_FMUL, CL_INT | CL_FLOGIC | CL_AES) => cons_on01(),
            (CL_INT, CL_FMUL) => true,
            (CL_FLOGIC, CL_FMUL) => prod_on01(),
            _ => false,
        };
        let n = if self.cons_instr.round { 2 } else { 1 };
        if is_delayed { n * self.cfg.cluster_bypass_delay } else { 0 }
    }

    /// between an AES round and another vector instruction, in both directions (see aesBypassDelay)
    #[inline(always)]
    fn aes_delay(&self) -> i64 {
        if self.cfg.aes_bypass_delay == 0 || self.cons.has(pf::STORE_DATA) {
            return 0;
        }
        let (fp, fc) = (self.prod_instr.flags, self.cons_instr.flags);
        let both_vec = fp & inf::VEC_OP != 0 && fc & inf::VEC_OP != 0;
        if !self.prod.has(pf::LOAD) && both_vec && (fp & inf::AES != 0) != (fc & inf::AES != 0) { self.cfg.aes_bypass_delay } else { 0 }
    }

    /// the result of a fast FP add/sub read by an instruction that is not one (see fastAddBypassDelay)
    #[inline(always)]
    fn fast_add_delay(&self) -> i64 {
        let Some(delay) = self.cfg.fast_add_bypass_delay else { return 0 };
        if delay != 0
            && !self.cons.has(pf::STORE_DATA)
            && !self.prod.has(pf::LOAD)
            && self.prod_instr.has(inf::FAST_ADD)
            && !self.cons_instr.has(inf::FAST_ADD)
            // (the stack-synchronization uop before a fast add writes RSP)
            && !self.prod.has(pf::STACK_SYNC)
        {
            delay
        } else {
            0
        }
    }
}

impl Sim<'_> {
    /// `Scheduler.getReadyForDispatchCycle` (None: the ready cycle of an input is not known yet)
    pub(in crate::sim) fn get_ready_for_dispatch_cycle(&mut self, clock: i64, u: u32) -> Result<Option<i64>, SimError> {
        let op_ready_cycle = if self.prep.props[self.uops[u as usize].prop as usize].bypass {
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
        let mut cluster_delay = 0;
        // fastAddDelaysAllInputs: the delay if a fast FP add/sub wrote an input
        let mut fast_add_delay = 0;
        let (folded_in, ren_start) = (self.uops[u as usize].folded_in, self.uops[u as usize].ren);
        for j in self.uops[u as usize].ren_in() {
            let (i, r) = (j - ren_start, self.ren_lists[j as usize]);
            let mut c = self.get_ready_cycle(r)?;
            if folded_in != 0 {
                c += self.folded_delay(u, i);
            }
            let producer = self.ren_ops[r as usize].uop;
            if producer != NONE {
                let link = self.link(producer, u);
                c += link.sha_src_delay(i) + link.domain_delay() + link.mapped_domain_delay() + link.aes_delay();
                cluster_delay = cluster_delay.max(link.cluster_delay(|| self.is_on_port_0_or_1(producer), || self.is_on_port_0_or_1(u)));
                let after_fast_add = link.fast_add_delay();
                if !cfg.fast_add_delays_all_inputs {
                    c += after_fast_add;
                } else if after_fast_add != 0 {
                    fast_add_delay = after_fast_add;
                }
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
        // (the larger of the two delays; fastAddBypassDelay may be negative)
        op_ready_cycle += if cluster_delay != 0 { cluster_delay.max(fast_add_delay) } else { fast_add_delay };
        Some(op_ready_cycle)
    }

    /// the input of `consumer` that `producer` writes
    #[inline(always)]
    fn link(&self, producer: u32, consumer: u32) -> Link<'_> {
        let prod = &self.prep.props[self.uops[producer as usize].prop as usize];
        let cons = &self.prep.props[self.uops[consumer as usize].prop as usize];
        let (prod_instr, cons_instr) = (&self.prep.info[prod.instr as usize], &self.prep.info[cons.instr as usize]);
        Link { cfg: self.cfg, prod, cons, prod_instr, cons_instr }
    }

    /// whether a uop is bound to port 0 or 1 (`clusterBypassDelay`)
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
