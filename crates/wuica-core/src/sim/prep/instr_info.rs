//! The attributes of the instructions ([`InstrInfo`]).

use super::builder::{invalid, Builder, Current, PropRanges};
use super::classes::{bare_mnemonic, cluster, domain_bit, domain_index, is_aes, is_fast_add, is_narrow_load, is_scalar_vec_move, is_vec_op};
use super::classes::{mnemonic_is, starts_with_one_of, vc, vec_class, vector_domain, vr};
use super::uop_props::set_flags;
use super::{inf, AvKind, InstrInfo, Key, KEY_NONE, NONE};
use crate::config::UArchConfig;
use crate::model::{ExtraUops, Instr, InstrList, OpId, Operand};
use crate::sim::{idx, op_cache, SimError};
use crate::substr::has;
use crate::x64::{canonical_reg_cow, is_gp_reg, is_high8_reg, reg_size};

/// a register operand of an instruction
struct RegOperand {
    key: Key,
    /// `getRegSize`
    size: i64,
    is_implicit_stack_operand: bool,
    is_high8: bool,
}

/// the register operands of an instruction
struct RegOperands {
    inputs: Vec<RegOperand>,
    outputs: Vec<RegOperand>,
    /// the registers of its addresses
    addr: Vec<RegOperand>,
}

impl Builder<'_> {
    /// the attributes of an instruction with the uop properties `props` and the uop grouping `grouping`
    pub fn instr_info(&mut self, cur: &Current, props: PropRanges, grouping: (u32, u32, u32)) -> Result<InstrInfo, SimError> {
        let (list, config, instr) = (self.list, self.config, cur.instr);
        let s = instr.instr_str.as_str();
        let regs = RegOperands {
            inputs: self.reg_operands(&instr.input_reg_operands)?,
            outputs: self.reg_operands(&instr.output_reg_operands)?,
            addr: self.reg_operands(&instr.mem_addr_operands)?,
        };
        let in_mem0 = self.first_input_mem(cur)?;
        let flags = self.instr_flags(instr, &regs);
        let (map_domain, map_delay) = domain_delays(config, s, flags);
        let extra_issue_slots = self.extra_issue_slots(instr, &regs);
        let renamer_flags = self.renamer_flags(instr);
        let folded_input_reg = instr.folded_input_reg.as_deref().map(|r| self.prep.keys.intern(r));
        let (in_regs, out_regs) = self.add_regs(&regs);
        let vec_class = if config.vec_bypass_costs.is_some() { vec_class(s) } else { (vc::LOAD, vr::NONE) };
        let (mov_store_width, mov_load_width) = mov_widths(s);
        Ok(InstrInfo {
            flags,
            len: (instr.opcode.len() / 2) as i64,
            uops_mite: instr.uops_mite,
            uops_ms: instr.uops_ms,
            pos_nominal_opcode: instr.pos_nominal_opcode,
            op_cache_fields: instr.op_cache_fields,
            extra_issue_slots,
            microcode_dispatch: microcode_dispatch(config, instr),
            microcode_extra_cycles: config.microcode_extra_cycles.iter().find(|e| s.starts_with(e.0.as_str())).map_or((0, 0), |e| (e.1, e.2)),
            swaps_names: s.starts_with("XCHG (") && instr.uops == 0 && regs.outputs.len() == 2,
            renamer_flags,
            has_unqueued_uops: !config.queue_binding.is_empty() && has_unqueued_uops(config, list, instr),
            gpr_to_vec: (config.gpr_to_vec_one_per_cycle || config.gpr_to_vec_no_fp_entry) && moves_gpr_to_vec(list, instr),
            op_cache_two_slots: op_cache::takes_two_slots(list, instr),
            op_cache_miss_fields: op_cache::fields(instr),
            n_available_simple_decoders: instr.n_available_simple_decoders,
            implicit_rsp_change: instr.implicit_rsp_change,
            first_prop: props.first,
            n_props: idx(instr.uop_properties_list.len()),
            first_merge_prop: props.first_merge,
            n_merge_props: idx(instr.reg_merge_uop_properties_list.len()),
            stack_sync_prop: props.stack_sync,
            grouping,
            // (`Prep::build_templates` sets these)
            tmpl_uops: (0, 0),
            tmpl_fused: (0, 0),
            tmpl_lams: (0, 0),
            in_reg0: regs.inputs.first().map(|r| r.key),
            out_regs,
            in_regs,
            folded_input_reg,
            is_plain_mov: mnemonic_is(s, "MOV") || mnemonic_is(s, "MOVBE") || mnemonic_is(s, "POP") || mnemonic_is(s, "PUSH"),
            stores_plain: mnemonic_is(s, "MOV") || mnemonic_is(s, "PUSH"),
            mem_width: instr.access_width(),
            renamable_store_width: instr.renamable_store_width(),
            mov_store_width,
            mov_load_width,
            in_mem0,
            av_kind: av_kind(instr),
            dsb_required_entries: instr.uops_mite.max(1),
            map_domain,
            cluster: cluster(s),
            round: s.strip_prefix('V').unwrap_or(s).starts_with("ROUND"),
            map_delay,
            vec_class,
            vec_out: s.split_once(" (").is_some_and(|(m, ops)| !m.contains("TEST") && ops.starts_with(['X', 'Y', 'Z'])),
            zero_live_in: vec_class.1 != vr::NONE && config.zero_live_in_operands.iter().any(|x| x == bare_mnemonic(s)),
            old_dest_counts: vec_class.1 != vr::NONE && !bare_mnemonic(s).starts_with("BLENDV") && !bare_mnemonic(s).starts_with("PBLENDV"),
        })
    }

    fn reg_operands(&mut self, ops: &[OpId]) -> Result<Vec<RegOperand>, SimError> {
        let (list, keys) = (self.list, &mut self.prep.keys);
        ops.iter()
            .map(|&op| match list.operands.get(op as usize) {
                Some(Operand::Reg { reg, is_implicit_stack_operand }) => Ok(RegOperand {
                    key: keys.reg(reg),
                    size: reg_size(reg),
                    is_implicit_stack_operand: *is_implicit_stack_operand,
                    is_high8: is_high8_reg(reg),
                }),
                _ => Err(invalid("register operand expected")),
            })
            .collect()
    }

    /// adds the input and output registers to their lists; returns `InstrInfo::in_regs` and `InstrInfo::out_regs`
    fn add_regs(&mut self, regs: &RegOperands) -> ((u32, u32), (u32, u32)) {
        let (in_reg_list, out_reg_list) = (&mut self.prep.in_reg_list, &mut self.prep.out_reg_list);
        let in_regs = (idx(in_reg_list.len()), idx(regs.inputs.len()));
        in_reg_list.extend(regs.inputs.iter().map(|r| r.key));
        let out_regs = (idx(out_reg_list.len()), idx(regs.outputs.len()));
        out_reg_list.extend(regs.outputs.iter().map(|r| (r.key, r.size)));
        (in_regs, out_regs)
    }

    /// [`InstrInfo::in_mem0`]
    fn first_input_mem(&mut self, cur: &Current) -> Result<u32, SimError> {
        let Some(&op) = cur.instr.input_mem_operands.first() else { return Ok(NONE) };
        match self.list.operands.get(op as usize) {
            Some(Operand::Mem { mem_addr }) => Ok(self.add_mem_addr(cur.ii, mem_addr)),
            _ => Err(invalid("memory operand expected")),
        }
    }

    /// [`InstrInfo::flags`]
    fn instr_flags(&self, instr: &Instr, regs: &RegOperands) -> u32 {
        let (config, rsp) = (self.config, self.rsp);
        let s = instr.instr_str.as_str();
        let (in_regs, out_regs) = (&regs.inputs, &regs.outputs);
        let is_fast_ptr_chasing_source =
            ["MOV (R64, M64)", "MOV (RAX, M64)", "MOV (R32, M32)", "MOV (EAX, M32)", "MOVSXD (R64, M32)", "POP (R64)"].contains(&s);
        let changes_stack_or_high8 = instr.implicit_rsp_change != 0 || out_regs.iter().any(|r| r.is_high8);
        let can_be_used_by_lsd = !(instr.uops_ms != 0 || !config.lsd_stack_and_high8 && changes_stack_or_high8);
        let reads_rsp_explicitly = in_regs.iter().chain(&regs.addr).any(|r| r.key == rsp && !r.is_implicit_stack_operand);
        vector_domain(s)
            | set_flags(&[
                (instr.macro_fused_with_prev_instr, inf::MACRO_FUSED_PREV),
                (instr.macro_fused_with_next_instr, inf::MACRO_FUSED_NEXT),
                (instr.is_branch_instr, inf::BRANCH),
                (instr.cannot_be_in_dsb_due_to_jcc_erratum, inf::JCC_ERRATUM),
                (instr.lcp_stall, inf::LCP_STALL),
                (instr.complex_decoder, inf::COMPLEX_DECODER),
                (instr.is_last_decoded_instr(), inf::LAST_DECODED),
                (!instr.macro_fusible_with.is_empty(), inf::MACRO_FUSIBLE),
                (can_be_used_by_lsd, inf::CAN_BE_USED_BY_LSD),
                (requires_extra_dsb_entry(instr), inf::DSB_EXTRA_ENTRY),
                (is_fast_ptr_chasing_source, inf::FAST_PTR_CHASING_SOURCE),
                (has(s, "I64"), inf::I64),
                (instr.uops == 0, inf::NO_UOPS),
                (out_regs.first().is_some_and(|r| r.size == 32), inf::OUT_REG0_IS_32),
                (reads_rsp_explicitly, inf::READS_RSP_EXPLICITLY),
                (out_regs.iter().any(|r| r.key == rsp), inf::WRITES_RSP),
                (!instr.input_mem_operands.is_empty(), inf::HAS_INPUT_MEM),
                (!instr.output_mem_operands.is_empty(), inf::HAS_OUTPUT_MEM),
                (is_fast_add(s), inf::FAST_ADD),
                (is_aes(s), inf::AES),
                (is_vec_op(s), inf::VEC_OP),
                (s.starts_with("SHA1RNDS4"), inf::SHA1RNDS4),
            ])
    }

    /// [`InstrInfo::extra_issue_slots`]
    fn extra_issue_slots(&self, instr: &Instr, regs: &RegOperands) -> i64 {
        let has_mem = !(instr.input_mem_operands.is_empty() && instr.output_mem_operands.is_empty());
        if !(self.config.two_slot_indexed_mem && instr.retire_slots <= 1 && has_mem) {
            return 0;
        }
        let s = instr.instr_str.as_str();
        let is_vector = regs.inputs.iter().chain(&regs.outputs).any(|r| self.prep.keys.info[r.key as usize].has_mm);
        // MOVZX and 32- and 64-bit MOV only load; MOVSX, MOVSXD and 8- and 16-bit MOV also have the ALU part of a load-op
        let plain_load = instr.output_mem_operands.is_empty()
            && (s.starts_with("MOVZX") || (s.starts_with("MOV ") || s.starts_with("MOV_")) && !is_narrow_load(s));
        let base_and_index = instr.input_mem_operands.iter().chain(&instr.output_mem_operands).any(|&op| {
            let given = |r: &Option<String>| r.as_deref().is_some_and(|r| !r.is_empty());
            matches!(self.list.operands.get(op as usize), Some(Operand::Mem { mem_addr }) if given(&mem_addr.base) && given(&mem_addr.index))
        });
        let rmw = !instr.input_mem_operands.is_empty() && !instr.output_mem_operands.is_empty();
        // (NOP and prefetches with an index are one slot)
        let one_slot = is_vector || plain_load || s.starts_with("NOP") || s.starts_with("PREFETCH");
        i64::from(!one_slot && (base_and_index || rmw || s.starts_with("CMOV")))
    }

    /// [`InstrInfo::renamer_flags`]
    fn renamer_flags(&mut self, instr: &Instr) -> [Key; 2] {
        let config = self.config;
        let mut renamer_flags = [KEY_NONE; 2];
        let folded = instr.folded_input_reg.is_some();
        if folded && config.folded_flag_delay != 0 || !folded && config.idiom_writes_flags && instr.uops == 0 {
            for (key, &op) in renamer_flags.iter_mut().zip(&instr.output_flag_operands) {
                if let Some(Operand::Flag { flags }) = self.list.operands.get(op as usize) {
                    *key = self.prep.keys.intern(flags);
                }
            }
        }
        renamer_flags
    }
}

/// [`InstrInfo::av_kind`]
fn av_kind(instr: &Instr) -> AvKind {
    let s = instr.instr_str.as_str();
    match instr.immediate {
        _ if has(s, "MOV") && !has(s, "CMOV") => AvKind::Copy,
        Some(imm) if has(s, "ADD") => AvKind::Add(imm),
        Some(imm) if has(s, "SUB") => AvKind::Sub(imm),
        _ if has(s, "INC") => AvKind::Inc,
        _ if has(s, "DEC") => AvKind::Dec,
        _ => AvKind::Fresh,
    }
}

/// movWidth: `re.match(r'MOV \(M(32|64), R(32|64)\)')` with equal widths (the store and the load)
fn mov_widths(s: &str) -> (Option<i64>, Option<i64>) {
    let width = |form32: &str, form64: &str| if s.starts_with(form32) { Some(32) } else { s.starts_with(form64).then_some(64) };
    (width("MOV (M32, R32)", "MOV (M64, R64)"), width("MOV (R32, M32)", "MOV (R64, M64)"))
}

/// [`inf::DSB_EXTRA_ENTRY`]: an immediate that needs more than 32 bits, or more than 16 with a memory operand
fn requires_extra_dsb_entry(instr: &Instr) -> bool {
    instr.immediate.is_some_and(|imm| {
        !(-(1i64 << 31)..(1i64 << 31)).contains(&imm) || (!(-(1i64 << 15)..(1i64 << 15)).contains(&imm) && !instr.mem_addr_operands.is_empty())
    })
}

/// `domainBypassDelayMap`: [`InstrInfo::map_domain`] and [`InstrInfo::map_delay`]; `flags`: [`InstrInfo::flags`]
fn domain_delays(config: &UArchConfig, s: &str, flags: u32) -> (u32, [i64; 3]) {
    let mut map_delay = [0i64; 3];
    let mut map_domain = flags & inf::DOMAINS;
    if config.domain_bypass_delay_map.is_empty() || map_domain == 0 {
        return (0, map_delay);
    }
    if config.scalar_move_int_domain && is_scalar_vec_move(s) {
        map_domain = inf::DOMAIN_INT;
    }
    let pm = s.split(' ').next().unwrap_or("");
    let pm = pm.strip_prefix('V').unwrap_or(pm);
    for dc in [inf::DOMAIN_INT, inf::DOMAIN_FP, inf::DOMAIN_XLANE] {
        if dc == map_domain {
            continue;
        }
        map_delay[domain_index(dc)] = config
            .domain_bypass_delay_map
            .iter()
            .find(|(a, b, pre, _)| domain_bit(a) == map_domain && domain_bit(b) == dc && pm.starts_with(pre.as_str()))
            .map_or(0, |e| e.3);
    }
    (map_domain, map_delay)
}

/// [`InstrInfo::microcode_dispatch`]
fn microcode_dispatch(config: &UArchConfig, instr: &Instr) -> (i64, i64) {
    if let Some(e) = config.microcode_dispatch.iter().find(|e| e.0.iter().any(|p| instr.instr_str.starts_with(p.as_str()))) {
        return (e.1, e.2);
    }
    // microcodeAlone
    let (n, width) = (instr.retire_slots, config.microcode_width);
    if config.microcode_alone && n > config.microcode_ops { ((n + width - 1).div_euclid(width), 0) } else { (0, 0) }
}

fn any_gpr(list: &InstrList, ops: &[OpId]) -> bool {
    ops.iter().any(|&o| matches!(list.operands.get(o as usize), Some(Operand::Reg { reg, .. }) if is_gp_reg(&canonical_reg_cow(reg))))
}

/// [`InstrInfo::gpr_to_vec`]
fn moves_gpr_to_vec(list: &InstrList, instr: &Instr) -> bool {
    starts_with_one_of(&instr.instr_str, &["MOVD ", "MOVQ ", "PINSR", "CVTSI2S"])
        && any_gpr(list, &instr.input_reg_operands)
        && !any_gpr(list, &instr.output_reg_operands)
        && instr.input_mem_operands.is_empty()
}

/// [`InstrInfo::has_unqueued_uops`]
fn has_unqueued_uops(config: &UArchConfig, list: &InstrList, instr: &Instr) -> bool {
    let n_alu: i64 = instr.port_data.iter().filter(|(pc, _)| pc.chars().all(|c| "abcd".contains(c))).map(|(_, n)| n).sum();
    let on_fp = |pc: &str| config.fp_schedulers.iter().any(|f| pc.chars().any(|c| f.0.contains(c)));
    n_alu > instr.retire_slots
        || matches!(instr.extra_uops, Some(ExtraUops::Mul | ExtraUops::Move))
        || (instr.port_data.iter().any(|(pc, _)| on_fp(pc)) && !any_gpr(list, &instr.input_reg_operands))
}
