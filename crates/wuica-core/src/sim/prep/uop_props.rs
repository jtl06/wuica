//! The properties of the uops ([`PropInfo`]), made from the `UopProperties` of an instruction.

use super::builder::{invalid, Builder, Current, PropRanges};
use super::classes::{is_vec_op, reg_file_kind, starts_with_one_of, string_flags, vec_class, vec_reg_number, vr};
use super::costs::{activity_cost, budget128, budget_cost, int_div};
use super::{pf, InKey, Key, OutKey, PropInfo, VecRegUse, KEY_NONE, NONE, NO_VREG, NO_WB};
use crate::config::UArchConfig;
use crate::model::{Instr, InstrList, OpId, Operand, UopProperties};
use crate::sim::{idx, SimError};
use crate::x64::{canonical_reg_cow, is_gp_reg};

impl Builder<'_> {
    /// adds the properties of the uops, of the register-merge uops and of the stack-sync uop of an instruction
    pub fn add_props(&mut self, cur: &Current) -> Result<PropRanges, SimError> {
        let from_string = string_flags(&cur.instr.instr_str);
        let first = idx(self.prep.props.len());
        for p in &cur.instr.uop_properties_list {
            let prop = self.uop_prop(cur, p, from_string)?;
            self.prep.props.push(prop);
        }
        let first_merge = idx(self.prep.props.len());
        for p in &cur.instr.reg_merge_uop_properties_list {
            let prop = self.uop_prop(cur, p, from_string)?;
            self.prep.props.push(prop);
        }
        let stack_sync = idx(self.prep.props.len());
        self.prep.props.push(self.stack_sync_prop(cur, from_string));
        Ok(PropRanges { first, first_merge, stack_sync })
    }

    /// one property; its ports, operands and address go to the lists of [`super::Prep`]. `from_string`: [`string_flags`] of the instruction
    fn uop_prop(&mut self, cur: &Current, p: &UopProperties, from_string: u32) -> Result<PropInfo, SimError> {
        let (list, config, instr) = (self.list, self.config, cur.instr);
        let ports = self.prep.add_ports(p.possible_ports.as_deref().unwrap_or(&[]))?;
        let mask = if ports.n == 0 { self.slot_port_mask(instr)? } else { ports.mask };
        // (the numbers of renamed operands of a uop are stored as u16; a uop of an instruction with many load uops, e.g. WBINVD,
        // has one input operand per load uop, more than 255 on some CPUs; no instruction in the tables has 65535 uops)
        if p.input_operands.len() > u16::MAX as usize || p.output_operands.len() > u16::MAX as usize {
            return Err(invalid("too many operands"));
        }
        let in_keys = self.add_in_keys(p)?;
        let (out_keys, reg_files) = self.add_out_keys(p)?;
        let mem_addr = p.mem_addr.as_ref().map_or(NONE, |m| self.add_mem_addr(cur.ii, m));
        let (wb_lat, wb_gpr_lat) = result_latencies(list, config, instr, p);
        let flags = uop_flags(p) | vec_part_flags(list, config, instr, p, reg_files) | early_forward_flags(config, instr, p);
        let flags = instr_prop_flags(instr, from_string, flags) | reg_files;
        let p015 = self.prep.p015;
        let only_p015 = mask != 0 && mask & !p015 == 0;
        let bypass = self.bypass_table.of_uop(cur.bypass, p.is_load_uop, p.is_store_data_uop, false, self.reads_vector(in_keys));
        Ok(PropInfo {
            flags,
            instr: cur.ii as u32,
            port_mask: mask,
            ports_start: ports.start,
            n_ports: ports.n,
            port0: ports.first,
            port_list: ports.list,
            in_keys,
            src_only_in: src_only_in(list, p),
            out_keys,
            tp_res: cur.tp_res as u32,
            tp: instr.tp.unwrap_or(0.0),
            div_cycles: p.div_cycles,
            int_div: int_div(config, &instr.instr_str, p.div_cycles),
            forward_delay: p.forward_delay,
            forward_fail_delay: p.forward_fail_delay,
            mem_addr,
            wb_lat,
            wb_gpr_lat,
            budget128: if self.has_store { budget128(config, instr, p) } else { (0, false) },
            bypass,
            has_bypass: bypass.to != 0 || config.vec_bypass_costs.is_some() && vec_class(&instr.instr_str).1 != vr::NONE,
            fold_delay: has_fold_delay(config, instr, p, flags),
            budget: budget_cost(config, &instr.instr_str, flags, p.div_cycles, wb_lat, only_p015),
            dispatch_effects: self.has_dispatch_effects(instr, p, flags, mask),
            no_fp_entry: false,
            vreg: vec_reg_use(config, list, instr, p),
            activity: activity_cost(config, &instr.instr_str, || instr.access_width(), p, self.wide_code),
        })
    }

    /// the property of the stack-sync uop of an instruction (which writes RSP)
    fn stack_sync_prop(&self, cur: &Current, from_string: u32) -> PropInfo {
        let (config, instr, uop) = (self.config, cur.instr, &self.stack_sync);
        let (ports, alu_mask, p015) = (uop.ports, uop.ports.mask, self.prep.p015);
        let has_ports = if ports.n > 0 { pf::HAS_PORTS } else { 0 };
        let bypass = self.bypass_table.of_uop(cur.bypass, false, false, true, false);
        let flags = instr_prop_flags(instr, from_string, pf::FIRST | pf::STACK_SYNC | reg_file_kind("RSP") | has_ports);
        PropInfo {
            flags,
            instr: cur.ii as u32,
            port_mask: alu_mask,
            ports_start: ports.start,
            n_ports: ports.n,
            port0: ports.first,
            port_list: ports.list,
            in_keys: (uop.in_key, 1),
            // (RSP is also the output)
            src_only_in: 0,
            out_keys: (uop.out_key, 1),
            tp_res: cur.tp_res as u32,
            tp: instr.tp.unwrap_or(0.0),
            div_cycles: 0,
            int_div: 0,
            forward_delay: 0,
            forward_fail_delay: 0,
            mem_addr: NONE,
            // {RSP: 1}
            wb_lat: 1,
            wb_gpr_lat: 1,
            budget128: (0, false),
            bypass,
            has_bypass: bypass.to != 0,
            fold_delay: false,
            budget: budget_cost(config, &instr.instr_str, flags, 0, 1, alu_mask != 0 && alu_mask & !p015 == 0),
            dispatch_effects: !config.queue_binding.is_empty(),
            no_fp_entry: false,
            vreg: VecRegUse { dest: NO_VREG, src: NO_VREG, zero: false, internal: 0, takes: false },
            activity: [0, 0],
        }
    }

    /// slotPorts: the ports that a uop without a port has only for the rank of the uops behind it (portRankWindow)
    fn slot_port_mask(&self, instr: &Instr) -> Result<u32, SimError> {
        let mut mask = 0;
        for port in instr.slot_ports.iter().flat_map(|s| s.chars()) {
            mask |= 1 << self.prep.port_of(&port.to_string())?;
        }
        Ok(mask)
    }

    /// (is it a pseudo operand, its key, is it a register) of an operand
    fn key_of(&mut self, op: OpId) -> Result<(bool, Key, bool), SimError> {
        let keys = &mut self.prep.keys;
        match self.list.operands.get(op as usize) {
            Some(Operand::Reg { reg, .. }) => Ok((false, keys.reg(reg), true)),
            Some(Operand::Flag { flags }) => Ok((false, keys.intern(flags), false)),
            Some(Operand::Mem { .. }) => Ok((false, KEY_NONE, false)),
            Some(Operand::Pseudo) => Ok((true, KEY_NONE, false)),
            None => Err(invalid("operand index out of range")),
        }
    }

    /// adds the input operands; returns `PropInfo::in_keys`
    fn add_in_keys(&mut self, p: &UopProperties) -> Result<(u32, u32), SimError> {
        let start = idx(self.prep.in_key_list.len());
        for &op in &p.input_operands {
            let (is_pseudo, key, _) = self.key_of(op)?;
            self.prep.in_key_list.push(InKey { op, is_pseudo, key });
        }
        Ok((start, idx(p.input_operands.len())))
    }

    /// whether one of the inputs is in a vector register, or passed on inside of the instruction
    fn reads_vector(&self, in_keys: (u32, u32)) -> bool {
        let inputs = &self.prep.in_key_list[in_keys.0 as usize..(in_keys.0 + in_keys.1) as usize];
        inputs.iter().any(|k| k.key == KEY_NONE || self.prep.keys.info[k.key as usize].has_mm)
    }

    /// adds the output operands; returns `PropInfo::out_keys` and the register files that they count toward ([`reg_file_kind`])
    fn add_out_keys(&mut self, p: &UopProperties) -> Result<((u32, u32), u32), SimError> {
        let start = idx(self.prep.out_key_list.len());
        let mut reg_files = 0;
        for &op in &p.output_operands {
            if let Some(Operand::Reg { reg, .. }) = self.list.operands.get(op as usize) {
                reg_files |= reg_file_kind(reg);
            }
            let (is_pseudo, key, is_reg) = self.key_of(op)?;
            let lat = p.latencies.iter().find(|(o, _)| *o == op).map_or(1, |(_, l)| *l);
            self.prep.out_key_list.push(OutKey { op, is_pseudo, key, is_reg, lat });
        }
        Ok(((start, idx(p.output_operands.len())), reg_files))
    }

    /// [`PropInfo::dispatch_effects`]: what `Sim::dispatch_effects` looks at
    fn has_dispatch_effects(&self, instr: &Instr, p: &UopProperties, flags: u32, mask: u32) -> bool {
        let config = self.config;
        let alu3 = self.prep.port_idx[b'd' as usize];
        (p.is_load_uop && config.load_queue_size != 0)
            || (p.is_load_uop && config.split_load_cycles != 0 && instr.split_load_pattern.is_some())
            || (config.folded_shift_port_cycles != 0 && flags & pf::FOLD_SHIFT != 0)
            || (config.slow_256bit_mem_acc && flags & pf::M256 != 0)
            || (!config.queue_binding.is_empty() && alu3 != u8::MAX && mask >> alu3 & 1 != 0)
    }
}

/// [`PropInfo::src_only_in`]: `isinstance(inp, RegOperand) and all(getattr(o, 'reg', None) != inp.reg for o in prop.outputOperands)`
fn src_only_in(list: &InstrList, p: &UopProperties) -> u32 {
    let reg_of = |op: OpId| match list.operands.get(op as usize) {
        Some(Operand::Reg { reg, .. }) => Some(reg),
        _ => None,
    };
    let only_in = |&op: &OpId| reg_of(op).is_some_and(|reg| p.output_operands.iter().all(|&o| reg_of(o) != Some(reg)));
    p.input_operands.iter().take(32).enumerate().filter(|(_, op)| only_in(op)).fold(0, |m, (i, _)| m | 1 << i)
}

/// `wbConflictPorts`: [`PropInfo::wb_lat`] and [`PropInfo::wb_gpr_lat`], the result cycle from the static latencies (all of them, or those of
/// the GPR outputs)
fn result_latencies(list: &InstrList, config: &UArchConfig, instr: &Instr, p: &UopProperties) -> (i64, i64) {
    let lats = || p.latencies.iter().map(|&(_, l)| l);
    let first = if config.wb_first_result && !config.wb_gpr_only { lats().filter(|&l| l > 0).min() } else { None };
    let wb_lat = first.or(lats().max()).unwrap_or(NO_WB);
    let wb_gpr_lat = p
        .latencies
        .iter()
        .filter(|&&(o, _)| matches!(list.operands.get(o as usize), Some(Operand::Reg { reg, .. }) if is_gp_reg(&canonical_reg_cow(reg))))
        .map(|&(_, l)| l)
        .reduce(|a, b| if config.wb_first_result { a.min(b) } else { a.max(b) })
        .or_else(|| {
            // wbFlags: a uop that writes only flags
            let flag = |o: OpId| matches!(list.operands.get(o as usize), Some(Operand::Flag { .. }));
            p.latencies.iter().filter(|&&(o, _)| config.wb_flags && flag(o)).map(|&(_, l)| l).max()
        })
        .filter(|_| !(config.wb_no_loop_branch && closes_loop(instr)))
        .unwrap_or(NO_WB);
    (wb_lat, wb_gpr_lat)
}

/// whether the uop of `instr` includes the branch that closes the loop (`wbNoLoopBranch`)
fn closes_loop(instr: &Instr) -> bool {
    (instr.is_last_instr && instr.is_branch_instr) || (instr.is_next_to_last_instr && instr.macro_fused_with_next_instr)
}

/// the [`pf`] bits of the attributes of `UopProperties`
fn uop_flags(p: &UopProperties) -> u32 {
    let has_ports = p.possible_ports.as_ref().is_some_and(|ports| !ports.is_empty());
    set_flags(&[
        (p.is_load_uop, pf::LOAD),
        (p.is_store_address_uop, pf::STORE_ADDR),
        (p.is_store_data_uop, pf::STORE_DATA),
        (p.is_first_uop_of_instr, pf::FIRST),
        (p.is_last_uop_of_instr, pf::LAST),
        (p.is_reg_merge_uop, pf::REG_MERGE),
        (has_ports, pf::HAS_PORTS),
    ])
}

/// the flags whose condition holds
pub(super) fn set_flags(flags: &[(bool, u32)]) -> u32 {
    flags.iter().filter(|f| f.0).fold(0, |m, f| m | f.1)
}

/// `splitLoadAllocatesReg`, `internalUopAllocatesReg`: [`pf::VEC_LOAD_PART`] or [`pf::VEC_INTERNAL`] for a uop of an instruction with a vector
/// register operand that writes no register itself (`reg_files`: 0)
fn vec_part_flags(list: &InstrList, config: &UArchConfig, instr: &Instr, p: &UopProperties, reg_files: u32) -> u32 {
    if !(config.split_load_allocates_reg || config.internal_uop_allocates_reg) {
        return 0;
    }
    let has_ports = p.possible_ports.as_ref().is_some_and(|ports| !ports.is_empty());
    // (the operands of this instruction: `list.operands` holds those of the whole loop)
    let is_vec = |&o: &OpId| matches!(list.operands.get(o as usize), Some(Operand::Reg { reg, .. }) if reg_file_kind(reg) == pf::WRITES_VEC);
    let vec_part = reg_files == 0
        && has_ports
        && !(p.is_store_address_uop || p.is_store_data_uop)
        && (instr.output_reg_operands.iter().any(is_vec) || instr.input_reg_operands.iter().any(is_vec));
    let vec_internal = vec_part
        && !p.is_load_uop
        && !p.output_operands.iter().any(|&o| matches!(list.operands.get(o as usize), Some(Operand::Flag { .. } | Operand::Reg { .. })));
    set_flags(&[(vec_part && p.is_load_uop, pf::VEC_LOAD_PART), (vec_internal, pf::VEC_INTERNAL)])
}

/// `storeForwardEarly`: [`pf::EARLY_FORWARD`] and [`pf::EARLY_FROM_GPR`]
fn early_forward_flags(config: &UArchConfig, instr: &Instr, p: &UopProperties) -> u32 {
    let early = config.store_forward_early && p.is_load_uop && instr.output_mem_operands.is_empty();
    set_flags(&[
        (early && !is_vec_op(&instr.instr_str) && !instr.instr_str.starts_with("MOVSX"), pf::EARLY_FORWARD),
        (early && instr.uops == 1 && is_vec_op(&instr.instr_str) && !instr.instr_str.contains("YMM"), pf::EARLY_FROM_GPR),
    ])
}

/// [`PropInfo::fold_delay`]
fn has_fold_delay(config: &UArchConfig, instr: &Instr, p: &UopProperties, flags: u32) -> bool {
    (config.folded_store_data_delay != 0 && p.is_store_data_uop)
        || (config.folded_shift_delay != 0
            && flags & (pf::LOAD | pf::STORE) == 0
            && (flags & pf::FOLD_SHIFT != 0 || starts_with_one_of(&instr.instr_str, &config.folded_delay_instrs)))
}

/// `flags` and the [`pf`] bits of a property that come from its instruction (`from_string`: [`string_flags`])
fn instr_prop_flags(instr: &Instr, from_string: u32, flags: u32) -> u32 {
    let mut f = flags | from_string;
    let first = flags & pf::FIRST != 0;
    if instr.is_load_serializing {
        f |= pf::LOAD_SERIALIZING;
    }
    if instr.is_store_serializing {
        f |= pf::STORE_SERIALIZING;
    }
    if instr.mem_renaming {
        f |= pf::MEM_RENAMING;
    }
    if instr.may_be_eliminated && flags & (pf::REG_MERGE | pf::STACK_SYNC) == 0 {
        f |= pf::ELIM_CANDIDATE;
    }
    if instr.uops != 0 || flags & pf::STACK_SYNC != 0 {
        f |= pf::RENAMED;
    }
    if first && instr.tp.is_some() {
        f |= pf::FIRST_TP;
    }
    if first && instr.store_commit_cycles != 0.0 {
        f |= pf::FIRST_STORE_COMMIT;
    }
    if first && instr.is_serializing_instr {
        f |= pf::FIRST_SERIALIZING;
    }
    if first && !instr.reg_merge_uop_properties_list.is_empty() {
        f |= pf::FIRST_MERGE;
    }
    if flags & (pf::LAST | pf::REG_MERGE | pf::STACK_SYNC) != 0 {
        f |= pf::ENDS_INSTR;
    }
    if instr.is_taken_branch_uop_instr {
        f |= pf::TAKEN_BRANCH;
    }
    f
}

/// [`PropInfo::vreg`]
fn vec_reg_use(config: &UArchConfig, list: &InstrList, instr: &Instr, p: &UopProperties) -> VecRegUse {
    let mut u = VecRegUse { dest: NO_VREG, src: NO_VREG, zero: false, internal: 0, takes: false };
    if !config.vec_reg_map {
        return u;
    }
    let number = |&o: &OpId| match list.operands.get(o as usize) {
        Some(Operand::Reg { reg, .. }) => vec_reg_number(reg),
        _ => NO_VREG,
    };
    let vec = |&n: &u8| n != NO_VREG;
    u.dest = p.output_operands.iter().map(number).find(vec).unwrap_or(NO_VREG);
    u.src = instr.input_reg_operands.iter().map(number).find(vec).unwrap_or(NO_VREG);
    let name = instr.instr_str.split([' ', '_']).next().unwrap_or("");
    let mut sources = instr.input_reg_operands.iter().map(number).filter(vec);
    let first = sources.next();
    // (the uop of an idiom without a port has no operands: gmZeroIdiomNoPort)
    let dest = if u.dest == NO_VREG && p.is_first_uop_of_instr {
        instr.output_reg_operands.iter().map(number).find(vec).unwrap_or(NO_VREG)
    } else {
        u.dest
    };
    u.zero = dest != NO_VREG
        && instr.input_mem_operands.is_empty()
        && sources.all(|n| Some(n) == first)
        && config.gm_zero_idiom_no_port.iter().any(|x| x == name);
    if u.zero {
        u.dest = dest;
    }
    if p.is_first_uop_of_instr {
        // the uops with a vector result: those on the ports of the FP scheduler
        let on_fp = |q: &UopProperties| q.possible_ports.iter().flatten().any(|p| config.fp_scheduler_ports.contains(&**p));
        let no_mem = |q: &&UopProperties| !(q.is_load_uop || q.is_store_address_uop || q.is_store_data_uop);
        let n = instr.uop_properties_list.iter().filter(no_mem).filter(|q| on_fp(q)).count();
        let visible = !(instr.output_reg_operands.is_empty() && instr.output_flag_operands.is_empty());
        u.internal = n.saturating_sub(visible as usize).min(200) as u8;
    }
    u.takes = u.internal > 0 || u.dest != NO_VREG && !u.zero && !instr.may_be_eliminated;
    u
}
