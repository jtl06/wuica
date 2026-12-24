//! Instruction objects: what uiCA's `getInstructions`, `adjustLatenciesAndAddMergeUops` and `computeUopProperties` produce, and
//! what the simulator consumes. The JSON form of [`InstrList`] is the format of the instruction fixtures
//! (`tools/export_fixtures.py`), with the names of the Python attributes.
//!
//! Operands are compared by identity in uiCA: two `RegOperand('RAX')` objects are different keys of the latency dicts. Operands
//! are therefore stored once, in [`InstrList::operands`], and referred to by index ([`OpId`]). They are numbered in the order in
//! which a traversal of the instructions first reaches them (the fields of [`Instr`] in declaration order, operands of
//! `latencies` as (input, output), then the uop properties); [`InstrList::renumbered`] establishes this numbering.

use crate::decoded::MemAddr;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

/// Index into [`InstrList::operands`].
pub type OpId = u32;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Operand {
    Reg {
        reg: String,
        #[serde(rename = "isImplicitStackOperand")]
        is_implicit_stack_operand: bool,
    },
    /// a group of flags: "C" or "SPAZO"
    Flag { flags: String },
    Mem {
        #[serde(rename = "memAddr")]
        mem_addr: MemAddr,
    },
    /// a value passed between the uops of an instruction
    Pseudo,
}

/// Instructions with the same key share a throughput limit (`Instr::tp`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TpKey {
    /// the instruction string, or the key of `sharedThroughputKeys` that the instruction string matches (a string as well, so a key
    /// with the name of an instruction string shares that instruction's limit, as in the reference)
    InstrStr(String),
    /// a key of its own: ("narrowStore", index of the instruction)
    Own(String, usize),
}

/// The name of a port: one character. The names that [`port_name`] knows need no memory of their own.
pub type PortName = Cow<'static, str>;

pub(crate) fn port_name(port: char) -> PortName {
    // (the characters from '0' on, in the order of their codes)
    const NAMES: &str = "0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz";
    let i = (port as usize).wrapping_sub('0' as usize);
    match NAMES.get(i..i.wrapping_add(1)) {
        Some(name) => Cow::Borrowed(name),
        None => Cow::Owned(port.to_string()),
    }
}

/// The properties of an (unfused-domain) uop of an instruction (uiCA's `UopProperties`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UopProperties {
    /// `None` for uops that do not need a port
    #[serde(rename = "possiblePorts")]
    pub possible_ports: Option<Vec<PortName>>,
    #[serde(rename = "inputOperands")]
    pub input_operands: Vec<OpId>,
    #[serde(rename = "outputOperands")]
    pub output_operands: Vec<OpId>,
    /// (output operand, latency), in the order of the Python dict; an output that is not listed has latency 1
    pub latencies: Vec<(OpId, i64)>,
    #[serde(rename = "divCycles")]
    pub div_cycles: i64,
    #[serde(rename = "isLoadUop")]
    pub is_load_uop: bool,
    #[serde(rename = "forwardDelay")]
    pub forward_delay: i64,
    #[serde(rename = "forwardFailDelay")]
    pub forward_fail_delay: i64,
    #[serde(rename = "isStoreAddressUop")]
    pub is_store_address_uop: bool,
    #[serde(rename = "memAddr")]
    pub mem_addr: Option<MemAddr>,
    #[serde(rename = "isStoreDataUop")]
    pub is_store_data_uop: bool,
    #[serde(rename = "isFirstUopOfInstr")]
    pub is_first_uop_of_instr: bool,
    #[serde(rename = "isLastUopOfInstr")]
    pub is_last_uop_of_instr: bool,
    #[serde(rename = "isRegMergeUop")]
    pub is_reg_merge_uop: bool,
}

/// The kinds of AMD instructions whose port data contains uops that only occupy ports (`extraUops` of the instruction data).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExtraUops {
    /// a widening multiply: its uops without a result do not wait for its inputs
    Mul,
    /// a move from a vector to a general-purpose register: its integer uops coincide with those of a widening multiply
    Move,
}

impl ExtraUops {
    pub fn from_data(s: &str) -> Option<ExtraUops> {
        match s {
            "mul" => Some(ExtraUops::Mul),
            "move" => Some(ExtraUops::Move),
            _ => None,
        }
    }
}

/// An instruction of the analyzed code (uiCA's `Instr`; `is_unknown` for `UnknownInstr`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Instr {
    #[serde(rename = "isUnknown")]
    pub is_unknown: bool,
    pub asm: String,
    /// the instruction's bytes as uppercase hex
    pub opcode: String,
    #[serde(rename = "posNominalOpcode")]
    pub pos_nominal_opcode: i64,
    /// the uops.info name, e.g. "ADD (R64, R64)"; empty for unknown instructions
    #[serde(rename = "instrStr")]
    pub instr_str: String,
    /// (ports, number of uops), in the order of the Python dict; the ports are one character each
    #[serde(rename = "portData")]
    pub port_data: Vec<(String, i64)>,
    pub uops: i64,
    #[serde(rename = "retireSlots")]
    pub retire_slots: i64,
    #[serde(rename = "uopsMITE")]
    pub uops_mite: i64,
    #[serde(rename = "uopsMS")]
    pub uops_ms: i64,
    #[serde(rename = "divCycles")]
    pub div_cycles: i64,
    #[serde(rename = "inputRegOperands")]
    pub input_reg_operands: Vec<OpId>,
    #[serde(rename = "inputFlagOperands")]
    pub input_flag_operands: Vec<OpId>,
    #[serde(rename = "inputMemOperands")]
    pub input_mem_operands: Vec<OpId>,
    #[serde(rename = "outputRegOperands")]
    pub output_reg_operands: Vec<OpId>,
    #[serde(rename = "outputFlagOperands")]
    pub output_flag_operands: Vec<OpId>,
    #[serde(rename = "outputMemOperands")]
    pub output_mem_operands: Vec<OpId>,
    #[serde(rename = "memAddrOperands")]
    pub mem_addr_operands: Vec<OpId>,
    #[serde(rename = "agenOperands")]
    pub agen_operands: Vec<OpId>,
    /// (input operand, output operand, latency), in the order of the Python dict
    pub latencies: Vec<(OpId, OpId, i64)>,
    /// throughput limit in cycles (can be a fraction)
    #[serde(rename = "TP")]
    pub tp: Option<f64>,
    /// signed immediate
    pub immediate: Option<i64>,
    #[serde(rename = "lcpStall")]
    pub lcp_stall: bool,
    #[serde(rename = "implicitRSPChange")]
    pub implicit_rsp_change: i64,
    #[serde(rename = "mayBeEliminated")]
    pub may_be_eliminated: bool,
    #[serde(rename = "complexDecoder")]
    pub complex_decoder: bool,
    #[serde(rename = "nAvailableSimpleDecoders")]
    pub n_available_simple_decoders: Option<i64>,
    #[serde(rename = "hasLockPrefix")]
    pub has_lock_prefix: bool,
    #[serde(rename = "isBranchInstr")]
    pub is_branch_instr: bool,
    #[serde(rename = "isSerializingInstr")]
    pub is_serializing_instr: bool,
    #[serde(rename = "isLoadSerializing")]
    pub is_load_serializing: bool,
    #[serde(rename = "isStoreSerializing")]
    pub is_store_serializing: bool,
    /// instruction strings (sorted), shared with the table: a copy of them was 56 kB per loop
    #[serde(rename = "macroFusibleWith")]
    pub macro_fusible_with: std::sync::Arc<Vec<String>>,
    #[serde(rename = "macroFusedWithPrevInstr")]
    pub macro_fused_with_prev_instr: bool,
    #[serde(rename = "macroFusedWithNextInstr")]
    pub macro_fused_with_next_instr: bool,
    #[serde(rename = "cannotBeInDSBDueToJCCErratum")]
    pub cannot_be_in_dsb_due_to_jcc_erratum: bool,
    /// canonical register
    #[serde(rename = "foldedInputReg")]
    pub folded_input_reg: Option<String>,
    /// `portRankEliminated`: the ports that a zero idiom or an ADD, SUB, INC, DEC or LEA that the renamer computes would use if it were
    /// executed (it counts as a uop with these ports for the ones behind it in the issue group); absent otherwise
    #[serde(rename = "slotPorts", default, skip_serializing_if = "Option::is_none")]
    pub slot_ports: Option<String>,
    #[serde(rename = "memRenaming")]
    pub mem_renaming: bool,
    #[serde(rename = "TPKey")]
    pub tp_key: TpKey,
    /// `extraUops`: AMD instructions with uops that only occupy ports; absent for the others
    #[serde(rename = "extraUops", default, skip_serializing_if = "Option::is_none")]
    pub extra_uops: Option<ExtraUops>,
    #[serde(rename = "opCacheFields")]
    pub op_cache_fields: i64,
    /// `splitLoadPattern`: for a load that crosses a 64-byte line in some iterations, whether it does in each iteration of a period
    /// (see `splitLoadCycles`); absent otherwise
    #[serde(rename = "splitLoadPattern", default, skip_serializing_if = "Option::is_none")]
    pub split_load_pattern: Option<Vec<bool>>,
    /// `storeCommitCycles`: for the first store of a loop, the cycles per iteration that all its stores need (see
    /// `storeCommitRule`); absent if there is no limit
    #[serde(rename = "storeCommitCycles", default, skip_serializing_if = "is_zero")]
    pub store_commit_cycles: f64,
    /// `isTakenBranchUopInstr`: the instruction with the uop of the loop branch (the one that is macro-fused with it, or the branch
    /// itself), only with `secondTakenBranchPort`; absent otherwise
    #[serde(rename = "isTakenBranchUopInstr", default, skip_serializing_if = "is_false")]
    pub is_taken_branch_uop_instr: bool,
    #[serde(rename = "isNextToLastInstr")]
    pub is_next_to_last_instr: bool,
    #[serde(rename = "isLastInstr")]
    pub is_last_instr: bool,
    #[serde(rename = "UopPropertiesList")]
    pub uop_properties_list: Vec<UopProperties>,
    #[serde(rename = "regMergeUopPropertiesList")]
    pub reg_merge_uop_properties_list: Vec<UopProperties>,
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

fn is_false(x: &bool) -> bool {
    !*x
}

impl Instr {
    /// uiCA's `Instr.isLastDecodedInstr`
    pub fn is_last_decoded_instr(&self) -> bool {
        (self.is_next_to_last_instr && self.macro_fused_with_next_instr) || self.is_last_instr
    }
}

impl Instr {
    /// the width in bits of the memory access: that of the string ([`crate::x64::mem_width`]), but 16 for a PUSH or POP of 16 bits (they
    /// move RSP by 2) and 64 for the return address that any CALL stores
    pub fn access_width(&self) -> Option<i64> {
        let s = &self.instr_str;
        if self.is_call() {
            Some(64)
        } else if self.implicit_rsp_change.abs() == 2 && (s.starts_with("PUSH") || s.starts_with("POP")) {
            Some(16)
        } else {
            crate::x64::mem_width(s)
        }
    }

    pub fn is_call(&self) -> bool {
        self.instr_str.starts_with("CALL")
    }

    /// the width in bits of the stored value, if memory renaming can give it to a load: a return address has no register
    pub fn renamable_store_width(&self) -> Option<i64> {
        if self.is_call() { None } else { self.access_width() }
    }
}

/// The instructions of the analyzed code with their operands.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstrList {
    pub operands: Vec<Operand>,
    pub instrs: Vec<Instr>,
}

impl InstrList {
    /// the displacement of a memory operand of instruction `i`; if it is relative to RIP, counted from the start of the block: two operands
    /// with equal displacements in different instructions have different addresses. (Displacement 0: a relocation that was not applied, so
    /// the address is not known; all such operands count as equal.)
    pub fn displacement(&self, i: usize, m: &MemAddr) -> Option<i64> {
        match m.disp {
            Some(d) if d != 0 && m.base.as_deref() == Some("RIP") => {
                Some(d + self.instrs[..=i].iter().map(|instr| instr.opcode.len() / 2).sum::<usize>() as i64)
            }
            d => d,
        }
    }

    /// Returns the same list with the operands numbered in the canonical order (see the module documentation), without
    /// operands that are not referred to.
    pub fn renumbered(&self) -> InstrList {
        let mut map: Vec<Option<OpId>> = vec![None; self.operands.len()];
        let mut operands = Vec::new();
        let mut id = |old: OpId, operands: &mut Vec<Operand>| -> OpId {
            *map[old as usize].get_or_insert_with(|| {
                operands.push(self.operands[old as usize].clone());
                (operands.len() - 1) as OpId
            })
        };
        let mut instrs = self.instrs.clone();
        for instr in &mut instrs {
            for list in [
                &mut instr.input_reg_operands,
                &mut instr.input_flag_operands,
                &mut instr.input_mem_operands,
                &mut instr.output_reg_operands,
                &mut instr.output_flag_operands,
                &mut instr.output_mem_operands,
                &mut instr.mem_addr_operands,
                &mut instr.agen_operands,
            ] {
                for o in list.iter_mut() {
                    *o = id(*o, &mut operands);
                }
            }
            for (i, o, _) in &mut instr.latencies {
                *i = id(*i, &mut operands);
                *o = id(*o, &mut operands);
            }
            for props in instr.uop_properties_list.iter_mut().chain(instr.reg_merge_uop_properties_list.iter_mut()) {
                for o in props.input_operands.iter_mut().chain(props.output_operands.iter_mut()) {
                    *o = id(*o, &mut operands);
                }
                for (o, _) in &mut props.latencies {
                    *o = id(*o, &mut operands);
                }
            }
        }
        InstrList { operands, instrs }
    }
}

#[cfg(test)]
mod tests {
    use super::port_name;

    #[test]
    fn port_names_are_their_characters() {
        for c in (' '..='~').chain(['\u{e9}']) {
            assert_eq!(port_name(c), c.to_string());
        }
    }
}
