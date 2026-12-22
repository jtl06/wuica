//! What each instruction does to the value of its output register, from its uops.info string and operands (`__compute` and
//! `__evaluate` of `CanonicalAddresses`), worked out once per instruction. The tests are the reference's: by exact mnemonic, and on
//! register names as written.

use super::offset::Offset;
use crate::decoded::MemAddr;
use crate::model::{Instr, InstrList, OpId, Operand};
use crate::x64::{canonical_reg_cow, gp_reg_index, is_gp_reg, is_high8_reg, mem_width, reg_size};
use std::borrow::Cow;

/// The number of a canonical register: 0 to 15 for the general-purpose registers, then the others that an address or a [`Rule`] reads
/// (e.g. the vector register of a gather, a segment register in MOV).
pub(super) type Slot = u8;
pub(super) const NO_SLOT: Slot = u8::MAX;
/// (`gp_reg_index`)
pub(super) const RSP: Slot = 4;
pub(super) const RBP: Slot = 5;
const N_GP_REGS: usize = 16;
/// sets of slots are bit masks: 48 registers that are not general-purpose are enough for any instruction set (a [`Rule`] reads the
/// 32 vector registers and the segment, control and debug registers at most)
const MAX_SLOTS: usize = 64;

/// The registers that are not general-purpose, in the order of their slots.
#[derive(Default)]
pub(super) struct OtherRegisters<'a>(Vec<Cow<'a, str>>);

impl<'a> OtherRegisters<'a> {
    pub fn n_slots(&self) -> usize {
        N_GP_REGS + self.0.len()
    }

    /// the slot of the canonical register of `reg` if it has one
    pub fn find(&self, reg: &str) -> Option<Slot> {
        if let Some(i) = gp_reg_index(reg) {
            return Some(i as Slot);
        }
        if self.0.is_empty() {
            return None;
        }
        let canonical = canonical_reg_cow(reg);
        self.0.iter().position(|r| *r == canonical).map(|i| (N_GP_REGS + i) as Slot)
    }

    fn slot(&mut self, reg: &'a str) -> Slot {
        self.find(reg).unwrap_or_else(|| {
            assert!(self.n_slots() < MAX_SLOTS, "too many registers in addresses");
            self.0.push(canonical_reg_cow(reg));
            (self.n_slots() - 1) as Slot
        })
    }
}

/// a set of slots with one element
pub(super) fn bit(slot: Slot) -> u64 {
    if slot == NO_SLOT {
        0
    } else {
        1 << slot
    }
}

/// The constant part of an address that depends on the position of the code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Origin {
    None,
    /// RIP-relative: the (unknown) address of the block; the offset is counted from its start
    Code,
    /// RIP-relative with displacement 0: a relocation that was not applied (object files). All such memory operands have the same
    /// address, as in the operand-by-operand comparison
    Relocation,
    /// the same in LEA: an address that only this instruction gives
    RelocationOfInstr,
}

/// `offset + origin + base + factor * index`, zero-extended from 32 bits if `truncate`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Sum {
    pub offset: Offset,
    pub origin: Origin,
    pub base: Slot,
    pub index: Slot,
    pub factor: i8,
    pub truncate: bool,
}

impl Sum {
    fn constant(x: i64) -> Sum {
        Sum { offset: Offset::new(x), origin: Origin::None, base: NO_SLOT, index: NO_SLOT, factor: 1, truncate: false }
    }

    /// the registers that it reads
    pub fn inputs(&self) -> u64 {
        bit(self.base) | bit(self.index)
    }
}

/// The value that an instruction writes to its only output register.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Rule {
    /// unknown: a new symbol
    Fresh { is_32_bit: bool },
    /// MOV, LEA, ADD, SUB, INC, DEC with 32- and 64-bit registers and zero idioms
    Sum(Sum),
    /// MOVSXD and CDQE to 64 bits
    SignExtend(Slot),
    /// MOVZX and MOVSX between registers: a symbol for each input value. `operation`: the mnemonic, the sizes, and which byte
    Extend { reg: Slot, operation: u32, is_32_bit: bool },
    /// MOV of an immediate to an 8- or 16-bit register: the bytes that it sets
    InsertBytes { reg: Slot, low: Option<u8>, high: Option<u8> },
    /// MOV from memory (`loadValueNumbering`): the value that was last stored to or loaded from the address
    Load { address: Sum, width: u8 },
}

impl Rule {
    /// the registers that it reads
    pub fn inputs(&self) -> u64 {
        match self {
            Rule::Fresh { .. } => 0,
            Rule::Sum(sum) | Rule::Load { address: sum, .. } => sum.inputs(),
            Rule::SignExtend(reg) | Rule::Extend { reg, .. } | Rule::InsertBytes { reg, .. } => bit(*reg),
        }
    }
}

pub(super) fn reg_of(list: &InstrList, op: OpId) -> &str {
    match &list.operands[op as usize] {
        Operand::Reg { reg, .. } => reg,
        other => panic!("register operand expected, not {other:?}"),
    }
}

fn mem_addr_of(list: &InstrList, op: OpId) -> &MemAddr {
    match &list.operands[op as usize] {
        Operand::Mem { mem_addr } => mem_addr,
        other => panic!("memory operand expected, not {other:?}"),
    }
}

/// `endAddress` of each instruction, for a block that starts at the address `start`
pub(super) fn end_addresses(list: &InstrList, start: i64) -> Vec<i64> {
    list.instrs
        .iter()
        .scan(start, |end, instr| {
            *end += (instr.opcode.len() / 2) as i64;
            Some(*end)
        })
        .collect()
}

/// `__mnemonic`: the first word of the uops.info string without the suffix of an encoding variant
pub(super) fn mnemonic(instr_str: &str) -> &str {
    let end = instr_str.bytes().position(|c| c == b' ' || c == b'_').unwrap_or(instr_str.len());
    &instr_str[..end]
}

/// `memWidth(instrStr) or 64`, in bytes, at least 1
pub(super) fn store_bytes(instr: &Instr) -> u64 {
    let bits = mem_width(&instr.instr_str).filter(|&w| w != 0).unwrap_or(64);
    (bits / 8).max(1) as u64
}

/// `movWidth(instrStr, MOV_STORE)` and the stored register, for MOV stores of 32- and 64-bit registers
pub(super) fn stored_value<'a>(list: &'a InstrList, instr: &Instr, regs: &mut OtherRegisters<'a>) -> Option<(u8, Slot)> {
    if instr.output_mem_operands.is_empty() {
        return None;
    }
    let width = if instr.instr_str.starts_with("MOV (M32, R32)") {
        32
    } else if instr.instr_str.starts_with("MOV (M64, R64)") {
        64
    } else {
        return None;
    };
    Some((width, regs.slot(reg_of(list, *instr.input_reg_operands.first()?))))
}

/// `movWidth(instrStr, MOV_LOAD)`
pub(super) fn loaded_width(instr: &Instr) -> Option<u8> {
    if instr.input_mem_operands.is_empty() || instr.output_reg_operands.len() != 1 {
        return None;
    }
    if instr.instr_str.starts_with("MOV (R32, M32)") {
        Some(32)
    } else if instr.instr_str.starts_with("MOV (R64, M64)") {
        Some(64)
    } else {
        None
    }
}

/// `__evaluate`
fn evaluate<'a>(m: &'a MemAddr, end_address: i64, regs: &mut OtherRegisters<'a>) -> Sum {
    let (base, index) = (m.base.as_deref().filter(|b| !b.is_empty()), m.index.as_deref().filter(|i| !i.is_empty()));
    let disp = m.disp.unwrap_or(0);
    let mut sum = Sum::constant(disp);
    if base == Some("RIP") {
        if disp != 0 {
            sum.origin = Origin::Code;
            sum.offset = Offset::new(end_address).add(Offset::new(disp));
        } else {
            sum.origin = Origin::Relocation;
        }
    } else if let Some(base) = base {
        sum.base = regs.slot(base);
    }
    if let Some(index) = index {
        sum.index = regs.slot(index);
    }
    // (1, 2, 4 or 8)
    sum.factor = m.scale.filter(|&s| s != 0).unwrap_or(1) as i8;
    // 32-bit address size
    sum.truncate = [base, index].into_iter().flatten().any(|r| is_gp_reg(r) && reg_size(r) == 32);
    sum
}

/// `getAddress`
pub(super) fn address<'a>(m: &'a MemAddr, end_address: i64, instr: &Instr, is_store: bool, regs: &mut OtherRegisters<'a>) -> Sum {
    let mut sum = evaluate(m, end_address, regs);
    if is_store && instr.implicit_rsp_change != 0 && m.base.as_deref() == Some("RSP") {
        // e.g., PUSH writes below the old RSP
        sum.offset = sum.offset.add(Offset::new(instr.implicit_rsp_change));
    }
    sum
}

/// The value of the output register (`__compute`), `None` if the instruction has no output register or more than one.
pub(super) fn output_rule<'a>(
    list: &'a InstrList,
    instr: &'a Instr,
    end_address: i64,
    load_value_numbering: bool,
    regs: &mut OtherRegisters<'a>,
) -> Option<Rule> {
    let &[out_op] = instr.output_reg_operands.as_slice() else { return None };
    let out_reg = reg_of(list, out_op);
    let input = |i: usize| instr.input_reg_operands.get(i).map(|&op| reg_of(list, op));
    let n_inputs = instr.input_reg_operands.len();
    if !is_gp_reg(out_reg) {
        return Some(Rule::Fresh { is_32_bit: false });
    }
    let mnemonic = mnemonic(&instr.instr_str);
    let size = reg_size(out_reg);
    if let (8 | 16, "MOV", Some(immediate), 1, true) = (size, mnemonic, instr.immediate, n_inputs, input(0) == Some(out_reg)) {
        let bytes = immediate.to_le_bytes();
        let reg = regs.slot(out_reg);
        return Some(match (size, is_high8_reg(out_reg)) {
            (_, true) => Rule::InsertBytes { reg, low: None, high: Some(bytes[0]) },
            (16, _) => Rule::InsertBytes { reg, low: Some(bytes[0]), high: Some(bytes[1]) },
            _ => Rule::InsertBytes { reg, low: Some(bytes[0]), high: None },
        });
    }
    if size != 32 && size != 64 {
        return Some(Rule::Fresh { is_32_bit: false });
    }
    let is_32_bit = size == 32;
    if let Some(&mem_op) = instr.input_mem_operands.first().or(instr.output_mem_operands.first()) {
        return Some(match loaded_width(instr) {
            Some(width) if load_value_numbering => {
                Rule::Load { address: evaluate(mem_addr_of(list, mem_op), end_address, regs), width }
            }
            _ => Rule::Fresh { is_32_bit },
        });
    }
    // register + factor * (register or constant)
    let mut plus = |x: i64, factor: i64| Sum { offset: Offset::new(x).mul(factor), base: input(0).map_or(NO_SLOT, |r| regs.slot(r)), ..Sum::constant(0) };
    let sum = match mnemonic {
        "LEA" => instr.agen_operands.first().map(|&op| {
            let m = mem_addr_of(list, op);
            if m.base.as_deref() == Some("RIP") && m.disp.unwrap_or(0) == 0 {
                Sum { origin: Origin::RelocationOfInstr, ..Sum::constant(0) }
            } else {
                evaluate(m, end_address, regs)
            }
        }),
        "XOR" | "SUB" if instr.immediate.is_none() && (n_inputs == 0 || (n_inputs == 2 && input(0) == input(1))) => Some(Sum::constant(0)),
        "MOV" if n_inputs > 0 => Some(plus(0, 1)),
        "MOV" => instr.immediate.map(Sum::constant),
        "ADD" | "SUB" if n_inputs > 0 => {
            let sign = if mnemonic == "ADD" { 1 } else { -1 };
            match instr.immediate {
                Some(immediate) => Some(plus(immediate, sign)),
                None if n_inputs == 2 => {
                    let sum = plus(0, 1);
                    Some(Sum { index: regs.slot(input(1)?), factor: sign as i8, ..sum })
                }
                None => None,
            }
        }
        "INC" if n_inputs > 0 => Some(plus(1, 1)),
        "DEC" if n_inputs > 0 => Some(plus(1, -1)),
        "MOVSXD" | "CDQE" if n_inputs > 0 && size == 64 => return Some(Rule::SignExtend(regs.slot(input(0)?))),
        "MOVZX" | "MOVSX" if n_inputs > 0 => {
            let from = input(0)?;
            let is_movzx = mnemonic == "MOVZX";
            // (mnemonic, size, getRegSize(inputs[0]), isHigh8) as a number
            let operation = 1 << 30 | (is_movzx as u32) << 20 | (is_32_bit as u32) << 19 | (is_high8_reg(from) as u32) << 18 | (reg_size(from) & 0xffff) as u32;
            return Some(Rule::Extend { reg: regs.slot(from), operation, is_32_bit: is_32_bit || is_movzx });
        }
        _ => None,
    };
    Some(match sum {
        // (an address of 32 bits in a 64-bit LEA stays truncated)
        Some(sum) => Rule::Sum(Sum { truncate: sum.truncate || is_32_bit, ..sum }),
        None => Rule::Fresh { is_32_bit },
    })
}
