//! `getInstructions` (uiCA's `instructions.py`): one instruction object for each decoded instruction. The rules that look at one
//! instruction are in [`super::known_instr`], those that look at the whole block in [`super::block_rules`]; here is the loop over the
//! code, with the rules that look at an instruction and the one before it (macro-fusion, JCC erratum).

use super::block_rules::Block;
use super::known_instr::{known_instr, unknown_instr};
use super::port_dicts::{dict_insert, move_one_uop, Dict, PortDicts};
use super::{mem_addr_of, py_int, reg_of, rw, Settings};
use crate::config::UArchConfig;
use crate::data::{ArchData, AttrData};
use crate::decoded::DecodedInstr;
use crate::model::{Instr, Operand, TpKey};
use crate::substr::has;
use crate::x64::{canonical_reg_cow, is_gp_reg};

/// `getInstructions`. The operands are added to `operands`.
pub(super) fn get_instructions(
    disas: &[DecodedInstr],
    settings: Settings,
    data: &ArchData,
    alignment_offset: i64,
    operands: &mut Vec<Operand>,
) -> Vec<Instr> {
    let config = settings.config;
    let mut code = Code {
        settings,
        operands,
        instructions: Vec::with_capacity(disas.len()),
        port_refs: Vec::with_capacity(disas.len()),
        dicts: PortDicts::new(data),
    };
    let zmm_registers_in_use = disas.iter().any(|d| d.reg_operands.values().any(|reg| has(reg, "ZMM")));
    let mut next_addr = alignment_offset;
    for d in disas {
        let addr = next_addr;
        next_addr += (d.opcode.len() / 2) as i64;
        let dec = Decoded::new(d, zmm_registers_in_use);
        let (mut instruction, port_ref) = code.new_instr(&dec);
        set_shared_throughput_key(&mut instruction, config);
        code.fuse_with_previous(&mut instruction, port_ref, addr);
        code.apply_jcc_erratum(&mut instruction, addr, next_addr);
        instruction.op_cache_fields = op_cache_fields(d);
        code.instructions.push(instruction);
        code.port_refs.push(port_ref);
    }

    // From here on, every change of a portData dict is made on a copy: each instruction gets its own dict.
    let port_data: Vec<Dict> = code.port_refs.iter().map(|&r| code.dicts.items(r)).collect();
    let mut block = Block { config, operands: code.operands, instructions: code.instructions, port_data };
    block.limit_ports_of_loads(alignment_offset);
    block.limit_ports_of_stores();
    block.remove_extra_uops();
    block.find_split_loads();
    block.penalize_narrow_stores();
    block.mark_last_instructions();
    block.use_taken_branch_port();
    block.into_instructions()
}

/// The values that `getInstructions` computes from the decoded record alone, before it looks at the table.
pub(super) struct Decoded<'a> {
    pub(super) d: &'a DecodedInstr,
    /// all register operands (at least two) are the same register
    pub(super) same_reg: bool,
    pub(super) uses_indexed_addr: bool,
    pub(super) lcp_stall: bool,
    pub(super) implicit_rsp_change: i64,
    pub(super) is_branch_instr: bool,
    /// a vector instruction in code that uses ZMM registers
    pub(super) zmm_rule_applies: bool,
}

impl<'a> Decoded<'a> {
    fn new(d: &'a DecodedInstr, zmm_registers_in_use: bool) -> Self {
        let any_reg = |name: &str| d.reg_operands.values().any(|r| has(r, name));
        let mut implicit_rsp_change = 0;
        if any_reg("STACKPOP") {
            implicit_rsp_change = 1i64 << py_int(&d.eosz);
        }
        if any_reg("STACKPUSH") {
            implicit_rsp_change = -(1i64 << py_int(&d.eosz));
        }
        Decoded {
            d,
            same_reg: is_same_reg(d),
            uses_indexed_addr: d.mem_operands.values().any(|m| m.index.is_some()),
            lcp_stall: py_int(&d.prefix66) != 0 && immediate_width(d) == 16,
            implicit_rsp_change,
            is_branch_instr: d.reg_operands.iter().any(|(n, r)| has(r, "IP") && rw(d, n).contains('W')),
            zmm_rule_applies: zmm_registers_in_use && any_reg("MM"),
        }
    }
}

/// `immediateWidth`
fn immediate_width(d: &DecodedInstr) -> u32 {
    d.imm_width.unwrap_or(0)
}

/// `sameReg`:
/// `usedRegs = [getCanonicalReg(r) for r in regOperands.values() if r in GPRegs or 'MM' in r]`,
/// `sameReg = len(usedRegs) > 1 and all(r == usedRegs[0] for r in usedRegs)`
fn is_same_reg(d: &DecodedInstr) -> bool {
    let mut used_regs = d.reg_operands.values().filter(|r| is_gp_reg(r) || has(r, "MM")).map(|r| canonical_reg_cow(r));
    let Some(first) = used_regs.next() else { return false };
    let (mut n, mut all_same) = (1, true);
    for r in used_regs {
        n += 1;
        all_same &= r == first;
    }
    n > 1 && all_same
}

/// `opCacheFields`: the immediate and displacement fields (zero displacements are not encoded, except with RBP/R13 as base)
fn op_cache_fields(d: &DecodedInstr) -> i64 {
    let displacements =
        d.mem_operands.values().filter(|m| m.disp.unwrap_or(0) != 0 || matches!(m.base.as_deref(), Some("RBP") | Some("R13"))).count();
    i64::from(immediate_width(d) != 0) + displacements as i64
}

/// `MicroArchConfig.sharedThroughputKeys`: `instrStr.startswith(tuple(prefixes))`; a later key replaces an earlier one
fn set_shared_throughput_key(instruction: &mut Instr, config: &UArchConfig) {
    for (key, prefixes) in &config.shared_throughput_keys {
        if prefixes.iter().any(|p| instruction.instr_str.starts_with(p.as_str())) {
            instruction.tp_key = TpKey::InstrStr(key.clone());
        }
    }
}

/// The code up to the current instruction: the state of the loop in `getInstructions`.
struct Code<'a, 'o> {
    settings: Settings<'a>,
    operands: &'o mut Vec<Operand>,
    instructions: Vec<Instr>,
    /// `port_refs[i]`: the dict object that `instructions[i].portData` refers to
    port_refs: Vec<usize>,
    dicts: PortDicts<'a>,
}

impl Code<'_, '_> {
    /// The instruction object of a decoded instruction and the dict object of its `portData`: from the first table entry that matches,
    /// or an unknown instruction.
    fn new_instr(&mut self, dec: &Decoded) -> (Instr, usize) {
        let data = self.dicts.data;
        let entries = data.instr_data.get(&dec.d.iform).map_or(&[][..], Vec::as_slice);
        match entries.iter().find(|entry| match_xml_attributes(dec.d, &data.attr_data[entry.attr])) {
            Some(entry) => known_instr(dec, entry, self.settings, &mut self.dicts, self.operands),
            None => (unknown_instr(dec.d), self.dicts.new_dict(Dict::new())),
        }
    }

    /// Macro-fusion: if the instruction (a branch at the address `addr`) fuses with the previous one, marks both and gives the previous
    /// one, which stands for the pair, the ports of the fused uop.
    fn fuse_with_previous(&mut self, instruction: &mut Instr, port_ref: usize, addr: i64) {
        let config = self.settings.config;
        let Some(prev) = self.instructions.len().checked_sub(1) else { return };
        // Macrofusion does not happen when the jump is at the beginning of a 64 byte cache line
        if !self.instructions[prev].macro_fusible_with.contains(&instruction.instr_str)
            || addr.rem_euclid(64) == 0
            || !fusible_mem_form(&self.instructions[prev], instruction, self.operands, config)
        {
            return;
        }
        instruction.macro_fused_with_prev_instr = true;
        let prev_instr = &mut self.instructions[prev];
        prev_instr.macro_fused_with_next_instr = true;
        if config.fused_compare_not_unlaminated && prev_instr.uops_ms == 0 {
            prev_instr.retire_slots = prev_instr.retire_slots.min(prev_instr.uops_mite);
        }
        let instr_ports = self
            .dicts
            .first_key(port_ref)
            .unwrap_or_else(|| panic!("IndexError: macro-fused instruction {:?} has no port data", instruction.asm))
            .to_string();
        if prev_instr.uops == 0 {
            prev_instr.uops = instruction.uops;
            self.port_refs[prev] = port_ref;
            return;
        }
        // a copy, so that the port usage of other instructions of the same type is not modified
        self.port_refs[prev] = self.dicts.copy(self.port_refs[prev]);
        let dict = self.dicts.get_mut(self.port_refs[prev]);
        if config.is_amd {
            fuse_ports_amd(dict, instr_ports, &self.instructions[prev], self.operands, config);
        } else if let Some(i) = dict.iter().position(|(p, _)| instr_ports.chars().all(|c| p.contains(c))) {
            let (_, u) = dict.remove(i);
            dict_insert(dict, instr_ports, u);
        }
    }

    /// JCC erratum: an instruction that ends with a branch and crosses or ends at a 32-byte boundary is not in the DSB.
    fn apply_jcc_erratum(&mut self, instruction: &mut Instr, addr: i64, next_addr: i64) {
        if self.settings.config.branch_can_be_last_instr_in_cached_block {
            return;
        }
        if instruction.is_branch_instr && addr.div_euclid(32) != next_addr.div_euclid(32) {
            instruction.cannot_be_in_dsb_due_to_jcc_erratum = true;
        }
        if instruction.macro_fused_with_prev_instr {
            let prev_instr = self.instructions.last_mut().expect("a macro-fused instruction has a predecessor");
            let prev_addr = addr - (prev_instr.opcode.len() / 2) as i64;
            if prev_addr.div_euclid(32) != next_addr.div_euclid(32) {
                prev_instr.cannot_be_in_dsb_due_to_jcc_erratum = true;
            }
        }
    }
}

/// The ports of a macro-fused pair on AMD: one uop of the first instruction (`prev`, with the port data `dict`) that is not a load or a
/// store becomes the fused uop, which is executed by a branch unit (`branch_ports`).
fn fuse_ports_amd(dict: &mut Dict, branch_ports: String, prev: &Instr, operands: &[Operand], config: &UArchConfig) {
    let mut fused_uop_ports = branch_ports;
    // fusedALUBranchPorts: a pair whose first instruction writes a general-purpose register
    if let Some(ports) = config.fused_alu_branch_ports.as_deref().filter(|p| !p.is_empty()) {
        if prev.output_reg_operands.iter().any(|&op| is_gp_reg(&canonical_reg_cow(reg_of(operands, op)))) {
            fused_uop_ports = ports.to_string();
        }
    }
    // the loop ends at the first item that is changed: the items before it are unchanged
    let is_mem_port = |port: char| config.load_ports.contains(port) || config.store_data_ports.contains(port);
    if let Some(i) = dict.iter().position(|(p, _)| !p.chars().any(is_mem_port)) {
        move_one_uop(dict, i, &fused_uop_ports);
    }
}

/// `fusibleMemForm(prevInstr, branch, uArchConfig)` (`amdBranchFusionRules`; on other microarchitectures the instruction data
/// decides)
fn fusible_mem_form(prev: &Instr, branch: &Instr, operands: &[Operand], config: &UArchConfig) -> bool {
    if !config.is_amd {
        return true;
    }
    // inputMemOperands or outputMemOperands
    let mem = if !prev.input_mem_operands.is_empty() { &prev.input_mem_operands } else { &prev.output_mem_operands };
    let rules = config.amd_branch_fusion_rules;
    if rules
        && (prev.instr_str.starts_with("INC ") || prev.instr_str.starts_with("DEC "))
        && matches!(branch.instr_str.split(' ').next().unwrap_or(""), "JB" | "JNB" | "JBE" | "JNBE")
    {
        return false;
    }
    if mem.is_empty() {
        return true;
    }
    if !rules {
        return false;
    }
    for &m in mem {
        let a = mem_addr_of(operands, m);
        // (the displacement as a truth value: not None and not 0)
        if a.base.as_deref() == Some("RIP") || (prev.immediate.is_some() && a.disp.unwrap_or(0) != 0) {
            return false;
        }
    }
    (prev.opcode.len() + branch.opcode.len()) / 2 <= 15
}

/// `xed.matchXMLAttributes(instrD, attrDict)` (C code in uiCA's XED module): false if an attribute that both have differs;
/// `rm` matches if the XML value contains the decoded value.
fn match_xml_attributes(d: &DecodedInstr, attr: &AttrData) -> bool {
    let differs = |xml: &Option<String>, decoded: &str| xml.as_deref().is_some_and(|x| x != decoded);
    if differs(&attr.agen, &d.agen)
        || differs(&attr.bcast, &d.bcast)
        || differs(&attr.eosz, &d.eosz)
        || differs(&attr.high8, &d.high8)
        || differs(&attr.iform, &d.iform)
        || differs(&attr.immzero, &d.immzero)
        || differs(&attr.mask, &d.mask)
        || differs(&attr.rep, &d.rep)
        || differs(&attr.sae, &d.sae)
        || differs(&attr.zeroing, &d.zeroing)
    {
        return false;
    }
    match &attr.rm {
        Some(rm) => rm.contains(d.rm.as_str()),
        None => true,
    }
}
