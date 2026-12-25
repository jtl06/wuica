//! The operands of an instruction and the latencies between them: the middle part of the loop body in `getInstructions`.

use super::get_instructions::Decoded;
use super::{new_operand, new_reg, reg_of, rw};
use crate::config::UArchConfig;
use crate::data::{InstrEntry, LatData, LatKind};
use crate::decoded::{DecodedInstr, MemAddr};
use crate::model::{OpId, Operand};
use crate::substr::has;
use crate::x64::canonical_reg;

/// The operands of the decoded instruction by their role, as (XED's name of the operand, register or address): `instrInputRegOperands` etc.
/// The names are the keys of the latency data.
pub(super) struct NamedOperands<'a> {
    pub(super) input_regs: Vec<(&'a str, &'a str)>,
    pub(super) input_mems: Vec<(&'a str, &'a MemAddr)>,
    pub(super) output_regs: Vec<(&'a str, &'a str)>,
    pub(super) output_mems: Vec<(&'a str, &'a MemAddr)>,
    /// `instrFlagOperand`
    flags: Option<&'a str>,
}

impl<'a> NamedOperands<'a> {
    /// `merged_dest`: the destination of a MOVSS or MOVSD to which `movssMergeLatency` applies
    pub(super) fn new(d: &'a DecodedInstr, lat_data: &LatData, merged_dest: Option<&str>) -> Self {
        let special_reg = |r: &str| has(r, "IP") || has(r, "STACK") || has(r, "RFLAGS");
        let mut input_regs: Vec<(&str, &str)> = d
            .reg_operands
            .iter()
            .filter(|(n, r)| {
                !special_reg(r)
                    && (*r != "K0" || has(&d.asm, "k0")) // otherwise, K0 indicates unmasked operations
                    && (rw(d, n).contains('R') || lat_data.has_input(n))
            })
            .map(|(n, r)| (n.as_str(), r.as_str()))
            .collect();
        if let Some(dest) = merged_dest {
            // the merged destination goes last: code that takes a move's input from inputRegOperands[0] keeps the source
            let (mut rest, last): (Vec<_>, Vec<_>) = input_regs.into_iter().partition(|(n, _)| *n != dest);
            rest.extend(last);
            input_regs = rest;
        }
        let mems = |applies: fn(&str) -> bool| -> Vec<(&str, &MemAddr)> {
            d.mem_operands.iter().filter(|(n, _)| applies(rw(d, n))).map(|(n, m)| (n.as_str(), m)).collect()
        };
        NamedOperands {
            input_regs,
            input_mems: mems(|rw| rw.contains('R') || has(rw, "CW")),
            output_regs: d
                .reg_operands
                .iter()
                .filter(|(n, r)| !special_reg(r) && rw(d, n).contains('W'))
                .map(|(n, r)| (n.as_str(), r.as_str()))
                .collect(),
            output_mems: mems(|rw| rw.contains('W')),
            flags: d.reg_operands.iter().find(|(_, r)| *r == "RFLAGS").map(|(n, _)| n.as_str()),
        }
    }
}

/// The operand objects of an instruction and the latencies between them (the fields of `Instr` with these names).
#[derive(Default)]
pub(super) struct InstrOperands {
    pub(super) input_regs: Vec<OpId>,
    pub(super) input_flags: Vec<OpId>,
    pub(super) input_mems: Vec<OpId>,
    pub(super) output_regs: Vec<OpId>,
    pub(super) output_flags: Vec<OpId>,
    pub(super) output_mems: Vec<OpId>,
    /// the address registers of the memory operands
    pub(super) mem_addr_regs: Vec<OpId>,
    /// the addresses that an LEA computes
    pub(super) agens: Vec<OpId>,
    /// (input operand, output operand, latency), in the order of the Python dict
    pub(super) latencies: Vec<(OpId, OpId, i64)>,
}

/// Makes the operand objects of an instruction, in the order of the Python code. They are added to `operands`.
pub(super) fn build_operands(
    dec: &Decoded,
    entry: &InstrEntry,
    config: &UArchConfig,
    lat_data: &LatData,
    may_be_eliminated: bool,
    named: &NamedOperands,
    operands: &mut Vec<Operand>,
) -> InstrOperands {
    let first_word = entry.string.split(' ').next().unwrap_or("");
    let ops = InstrOperands::default();
    let mut builder = OperandBuilder { dec, entry, first_word, config, lat_data, named, operands, ops, output_dict: Vec::new() };
    builder.add_outputs();
    builder.add_input_regs(may_be_eliminated);
    builder.add_false_dependence_on_destination();
    if let Some(flags) = named.flags.filter(|flags| !builder.flags_are_not_read(flags)) {
        builder.add_input_flags(flags);
        builder.merge_unwritten_flags(flags);
    }
    builder.add_input_mems();
    builder.add_address_regs();
    builder.ops
}

struct OperandBuilder<'a, 'o> {
    dec: &'a Decoded<'a>,
    entry: &'a InstrEntry,
    /// the mnemonic of the table entry
    first_word: &'a str,
    config: &'a UArchConfig,
    lat_data: &'a LatData,
    named: &'a NamedOperands<'a>,
    operands: &'o mut Vec<Operand>,
    /// what is built
    ops: InstrOperands,
    /// `outputOperandsDict`: name -> the output operand with this name, in the order of the Python dict; `None` stands for the flag
    /// operands, `ops.output_flags` (the dict holds that list itself, so flags that are added to the list are also in the dict)
    output_dict: Vec<(&'a str, Option<OpId>)>,
}

impl<'a> OperandBuilder<'a, '_> {
    /// `latData.get((inp, out), 1)`, or with `kind` as the third element of the key
    fn table_latency(&self, inp: &str, out: &str, kind: Option<LatKind>) -> i64 {
        self.lat_data.get(inp, out, kind).unwrap_or(1)
    }

    /// `latencies[(inOp, outOp)] = latData.get((inp, out), 1)` for all output operands; `inp` is the name of `in_op`
    fn set_table_latencies(&mut self, in_op: OpId, inp: &str, kind: Option<LatKind>) {
        for &(out, out_op) in &self.output_dict {
            let lat = self.table_latency(inp, out, kind);
            for &out_op in out_op.as_ref().map_or(&self.ops.output_flags[..], std::slice::from_ref) {
                set_latency(&mut self.ops.latencies, in_op, out_op, lat);
            }
        }
    }

    /// The output operands and `outputOperandsDict`
    fn add_outputs(&mut self) {
        let named = self.named;
        for &(n, r) in &named.output_regs {
            let reg_op = new_reg(self.operands, r);
            self.ops.output_regs.push(reg_op);
            self.output_dict.push((n, Some(reg_op)));
        }
        if let Some(flags) = named.flags {
            self.ops.output_flags = self.new_flag_operands(self.entry.flags_w.as_deref());
            if !self.ops.output_flags.is_empty() {
                self.output_dict.push((flags, None));
            }
        }
        for &(n, m) in &named.output_mems {
            let mem_op = new_operand(self.operands, Operand::Mem { mem_addr: m.clone() });
            self.ops.output_mems.push(mem_op);
            self.output_dict.push((n, Some(mem_op)));
        }
    }

    /// The operands for a set of flags (`flagsR` or `flagsW` of the table): one for the carry flag, one for all others together
    fn new_flag_operands(&mut self, flags: Option<&[String]>) -> Vec<OpId> {
        let flags = flags.unwrap_or(&[]);
        let mut ops = Vec::new();
        if flags.iter().any(|f| f == "C") {
            ops.push(self.new_flag_operand("C"));
        }
        if "SPAZO".chars().any(|flag| contains_flag(flags, flag)) {
            ops.push(self.new_flag_operand("SPAZO"));
        }
        ops
    }

    fn new_flag_operand(&mut self, flags: &str) -> OpId {
        new_operand(self.operands, Operand::Flag { flags: flags.to_string() })
    }

    /// The registers that the instruction reads
    fn add_input_regs(&mut self, may_be_eliminated: bool) {
        let named = self.named;
        for &(inp_n, inp_r) in &named.input_regs {
            if self.is_zero_idiom_input(inp_n, may_be_eliminated) || self.is_destination_not_read(inp_n) {
                continue;
            }
            let reg_op = new_reg(self.operands, inp_r);
            self.ops.input_regs.push(reg_op);
            self.set_table_latencies(reg_op, inp_n, None);
        }
    }

    /// The instruction does not depend on the register operand `inp_n`, e.g., zero idioms; for the experimental configurations, only for
    /// instructions whose operands are the same register (with different registers, a latency of 0 means that the output is available as
    /// soon as the input is)
    fn is_zero_idiom_input(&self, inp_n: &str, may_be_eliminated: bool) -> bool {
        !may_be_eliminated
            && (self.dec.same_reg || !self.config.experimental)
            && self.output_dict.iter().all(|(out, _)| self.table_latency(inp_n, out, None) == 0)
    }

    /// `zeroLatencyDestNotRead`: POPCNT, the mask blends etc. do not read their destination
    fn is_destination_not_read(&self, inp_n: &str) -> bool {
        self.config.zero_latency_dest_not_read
            && !rw(self.dec.d, inp_n).contains('R')
            && !self.output_dict.is_empty()
            && self.output_dict.iter().all(|(out, _)| self.table_latency(inp_n, out, None) == 0)
            && !merges_under_mask(&self.entry.string)
    }

    /// `gmDestFalseDep`: the register destination is also read (the old value), with the instruction's latency
    fn add_false_dependence_on_destination(&mut self) {
        let named = self.named;
        let Some(&(_, dest_reg)) = named.output_regs.first() else { return };
        if !self.config.gm_dest_false_dep.iter().any(|m| m == self.first_word || *m == self.entry.string) {
            return;
        }
        let canon = canonical_reg(dest_reg);
        if self.ops.input_regs.iter().any(|&op| canonical_reg(reg_of(self.operands, op)) == canon) {
            return;
        }
        let dest_op = self.ops.output_regs[0];
        let dep_lat = self.ops.latencies.iter().filter(|&&(_, o, _)| o == dest_op).map(|&(_, _, l)| l).max().unwrap_or(1);
        let reg_op = new_reg(self.operands, dest_reg);
        self.ops.input_regs.push(reg_op);
        set_latency(&mut self.ops.latencies, reg_op, dest_op, dep_lat);
    }

    /// Experimental configurations: if uops.info measured a latency of 0 from the flags to all register outputs (shifts and rotates by CL),
    /// the flags are not an input.
    fn flags_are_not_read(&self, flags: &str) -> bool {
        let output_regs = &self.named.output_regs;
        self.config.experimental && !output_regs.is_empty() && output_regs.iter().all(|(out, _)| self.table_latency(flags, out, None) == 0)
    }

    /// The flags that the instruction reads. `flags`: the name of the flag operand
    fn add_input_flags(&mut self, flags: &str) {
        self.ops.input_flags = self.new_flag_operands(self.entry.flags_r.as_deref());
        for i in 0..self.ops.input_flags.len() {
            self.set_table_latencies(self.ops.input_flags[i], flags, None);
        }
    }

    /// `gmFlagMerge`: the flags are renamed as one unit, so a partial writer waits for the old flags (1 cycle) and passes them on; the
    /// register and memory outputs do not wait for them. `flags`: the name of the flag operand
    fn merge_unwritten_flags(&mut self, flags: &'a str) {
        if !self.config.gm_flag_merge.iter().any(|m| m == self.first_word) {
            return;
        }
        let flags_w = self.entry.flags_w.as_deref().unwrap_or(&[]);
        let writes_carry = contains_flag(flags_w, 'C');
        let writes_others = "SPZO".chars().all(|flag| contains_flag(flags_w, flag));
        if writes_carry && writes_others {
            return;
        }
        // outputOperandsDict.setdefault(instrFlagOperand, outputFlagOperands)
        if !self.output_dict.iter().any(|(n, _)| *n == flags) {
            self.output_dict.push((flags, None));
        }
        let reg_flag_lat = self.named.input_regs.iter().map(|&(n, _)| self.table_latency(n, flags, None)).max().unwrap_or(1);
        let mut new_inputs: Vec<OpId> = Vec::new();
        for (group, is_written) in [("C", writes_carry), ("SPAZO", writes_others)] {
            if !is_written {
                new_inputs.extend(self.pass_flags_on(group, reg_flag_lat));
            }
        }
        for &in_op in &self.ops.input_flags {
            for &(_, out_op) in &self.output_dict {
                match out_op {
                    // the flag operands
                    None => self.ops.output_flags.iter().for_each(|&out_op| set_latency(&mut self.ops.latencies, in_op, out_op, 1)),
                    Some(out_op) if new_inputs.contains(&in_op) => set_latency(&mut self.ops.latencies, in_op, out_op, 0),
                    Some(_) => {}
                }
            }
        }
    }

    /// Makes a group of flags ("C" or "SPAZO") that the instruction does not write an input and an output, if it is not one already.
    /// Returns the new input.
    fn pass_flags_on(&mut self, group: &str, reg_flag_lat: i64) -> Option<OpId> {
        let is_group = |operands: &[Operand], op: OpId| match &operands[op as usize] {
            Operand::Flag { flags } => flags == group,
            other => panic!("not a flag operand: {other:?}"),
        };
        let mut new_input = None;
        if !self.ops.input_flags.iter().any(|&op| is_group(self.operands, op)) {
            let op = self.new_flag_operand(group);
            self.ops.input_flags.push(op);
            new_input = Some(op);
        }
        if !self.ops.output_flags.iter().any(|&op| is_group(self.operands, op)) {
            let op = self.new_flag_operand(group);
            self.ops.output_flags.push(op);
            for &in_op in &self.ops.input_regs {
                set_latency(&mut self.ops.latencies, in_op, op, reg_flag_lat);
            }
        }
        new_input
    }

    /// The memory operands that the instruction reads, and the addresses that an LEA computes
    fn add_input_mems(&mut self) {
        let named = self.named;
        for &(inp_n, inp_m) in &named.input_mems {
            let mem_op = new_operand(self.operands, Operand::Mem { mem_addr: inp_m.clone() });
            if has(inp_n, "AGEN") {
                self.ops.agens.push(mem_op);
            } else {
                self.ops.input_mems.push(mem_op);
                self.set_table_latencies(mem_op, inp_n, Some(LatKind::Mem));
            }
        }
    }

    /// The base and index registers of all memory operands; those of an LEA are ordinary inputs
    fn add_address_regs(&mut self) {
        let mem_operands = &self.dec.d.mem_operands;
        for (inp_n, inp_m) in mem_operands {
            for (reg, addr_type) in [(&inp_m.base, LatKind::Addr), (&inp_m.index, LatKind::AddrI)] {
                let Some(reg) = reg else { continue };
                let is_implicit_stack_operand =
                    reg == "RSP" && self.dec.implicit_rsp_change != 0 && (mem_operands.len() == 1 || inp_n == "MEM1");
                let reg_op = new_operand(self.operands, Operand::Reg { reg: reg.clone(), is_implicit_stack_operand });
                if has(inp_n, "AGEN") {
                    self.ops.input_regs.push(reg_op);
                } else {
                    self.ops.mem_addr_regs.push(reg_op);
                }
                self.set_table_latencies(reg_op, inp_n, Some(addr_type));
            }
        }
    }
}

/// `latencies[(inOp, outOp)] = lat`: an existing key keeps its position
fn set_latency(latencies: &mut Vec<(OpId, OpId, i64)>, in_op: OpId, out_op: OpId, lat: i64) {
    match latencies.iter_mut().find(|(i, o, _)| (*i, *o) == (in_op, out_op)) {
        Some((_, _, l)) => *l = lat,
        None => latencies.push((in_op, out_op, lat)),
    }
}

/// `flag in flags`, for the sorted letters of the table
fn contains_flag(flags: &[String], flag: char) -> bool {
    flags.iter().any(|f| f.chars().eq([flag]))
}

/// `MERGE_MASKED_RE.match(instrStr)`, `(?!VP?BLENDM)\S+ \([XYZ]MM, K, `: the instruction merges into a vector destination under a mask
/// (the mask blends take the masked elements from a source instead)
fn merges_under_mask(instr_str: &str) -> bool {
    let Some((mnemonic, operands)) = instr_str.split_once(' ') else { return false };
    let blend = mnemonic.starts_with("VBLENDM") || mnemonic.starts_with("VPBLENDM");
    !mnemonic.is_empty() && !blend && ["(XMM, K, ", "(YMM, K, ", "(ZMM, K, "].iter().any(|p| operands.starts_with(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_merging_forms() {
        for s in ["VADDPS_EVEX (XMM, K, XMM, XMM)", "VCVTPD2PS (YMM, K, M512)", "VMOVDQU8 (ZMM, K, ZMM)", "VPBLENDW (XMM, K, XMM)"] {
            assert!(merges_under_mask(s), "{s}");
        }
        for s in ["VBLENDMPS (ZMM, K, ZMM, ZMM)", "VPBLENDMD (YMM, K, YMM, YMM)", "VADDPS (XMM, XMM, XMM)", "VPCMPD (K, K, ZMM, ZMM)", "VMOVDQU8 (M512, K, ZMM)",
                  "VPMOVM2B (ZMM, K)", "POPCNT (R64, R64)", "NOP", " (XMM, K, XMM)", "LOCK ADD (M8, R8l)"] {
            assert!(!merges_under_mask(s), "{s}");
        }
    }
}
