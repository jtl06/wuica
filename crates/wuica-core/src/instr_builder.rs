//! The instruction builder: from decoded instructions to instruction objects. A port of, in this order, `getInstructions`
//! (uiCA's `instructions.py`) with `xed.matchXMLAttributes`, and `adjustLatenciesAndAddMergeUops` and `computeUopProperties`
//! (`uiCA.py`). The statements follow the Python code, including its quirks; see "Rules for an exact port" in docs/DESIGN.md.
//!
//! Where the parts of the Python code are:
//!
//! | Python | Rust |
//! |---|---|
//! | `getInstructions`: the loop over the code, macro-fusion, JCC erratum | `instr_builder/get_instructions.rs` |
//! | the loop body for an instruction that is in the table: `uops`, `portData`, `latData`, ... | `instr_builder/known_instr.rs` |
//! | in this loop body: the operands and `latencies` | `instr_builder/instr_operands.rs` |
//! | the rules after the loop: load and store lines, narrow stores, taken branches | `instr_builder/block_rules.rs` |
//! | what these need to know about addresses: `lineAndOffset`, `registerVersions`, `loadBanks`, `splitLoadPatterns` | `instr_builder/addresses.rs` |
//! | `adjustLatenciesAndAddMergeUops` | this file |
//! | `computeUopProperties` | `instr_builder/uop_properties.rs` |
//!
//! Two properties of the Python code shape this port:
//!
//! - `portData` of an instruction is, to begin with, the dict *object* of the instruction table. Every rule that changes it makes a
//!   copy first (until model round 17 the rule for code that uses ZMM registers did not, and changed the port usage of all
//!   instructions that share the table entry). [`port_dicts::PortDicts`] models the dict objects of one call.

mod addresses;
mod block_rules;
mod get_instructions;
mod instr_operands;
mod known_instr;
mod port_dicts;
mod uop_properties;

use self::get_instructions::get_instructions;
use self::uop_properties::{compute_uop_properties, uop_properties};
use crate::config::{UArch, UArchConfig};
use crate::data::ArchData;
use crate::decoded::{DecodedInstr, MemAddr};
use crate::model::{Instr, InstrList, OpId, Operand};
use crate::x64::{canonical_reg_cow, gp_reg_index, is_high8_reg, reg_size};

/// Builds the instruction objects for decoded code: `getInstructions`, `adjustLatenciesAndAddMergeUops` and
/// `computeUopProperties`. `data` must be the instruction table of `config` (`config.name`).
///
/// # Panics
///
/// Where the Python code raises an exception (which needs table data or decoded records that do not occur in practice), e.g. a
/// macro-fused branch without port data, or an instruction without retire slots and uops.
pub fn build_instructions(
    decoded: &[DecodedInstr],
    config: &UArchConfig,
    uarch: &UArch,
    data: &ArchData,
    alignment_offset: i64,
    no_micro_fusion: bool,
    no_macro_fusion: bool,
) -> InstrList {
    match try_build_instructions(decoded, config, uarch, data, alignment_offset, no_micro_fusion, no_macro_fusion, usize::MAX) {
        Ok(list) => list,
        Err(_) => unreachable!("no budget"),
    }
}

/// [`build_instructions`] with a work budget: `Err(n)` before the uops are expanded if the block has more than `max_uops`
/// uops per iteration ([`expanded_uops`]), so that a block like `wbinvd` (about 10^6 uops) fails at once instead of
/// running for minutes or exhausting the memory (docs/DEVIATIONS.md; `analyze::MAX_UOPS_PER_ITERATION`).
#[allow(clippy::too_many_arguments)]
pub fn try_build_instructions(
    decoded: &[DecodedInstr],
    config: &UArchConfig,
    uarch: &UArch,
    data: &ArchData,
    alignment_offset: i64,
    no_micro_fusion: bool,
    no_macro_fusion: bool,
    max_uops: usize,
) -> Result<InstrList, usize> {
    let mut operands = Vec::new();
    let settings = Settings { config, uarch, no_micro_fusion, no_macro_fusion };
    let mut instrs = get_instructions(decoded, settings, data, alignment_offset, &mut operands);
    let n = expanded_uops(&instrs);
    if n > max_uops {
        return Err(n);
    }
    if let Some(rule) = config.store_commit_rule {
        // (the reference does this at the end of getInstructions; here after the budget)
        let mut list = InstrList { operands, instrs };
        if let Some(first) = list.instrs.iter().position(|i| !i.output_mem_operands.is_empty()) {
            let blocks_loads = config.store_commit_blocks_loads;
            list.instrs[first].store_commit_cycles =
                crate::store_commit::cycles_per_iteration(&list, rule, blocks_loads, alignment_offset);
        }
        InstrList { operands, instrs } = list;
    }
    adjust_latencies_and_add_merge_uops(&mut instrs, &mut operands, config);
    if !config.div_carried_remainder.is_empty() {
        lengthen_divisions_with_carried_remainder(&mut instrs, &operands, config);
    }
    compute_uop_properties(&mut instrs, &mut operands, config);
    Ok(InstrList { operands, instrs })
}

/// The microarchitecture and the options of the caller.
#[derive(Clone, Copy)]
struct Settings<'a> {
    config: &'a UArchConfig,
    uarch: &'a UArch,
    no_micro_fusion: bool,
    no_macro_fusion: bool,
}

impl Settings<'_> {
    /// `''.join(ALUPorts[uArchConfig.name])`
    fn alu_ports(&self) -> String {
        self.uarch.alu_ports[&self.config.name].concat()
    }
}

/// `divCarriedRemainder`
fn lengthen_divisions_with_carried_remainder(instrs: &mut [Instr], operands: &[Operand], config: &UArchConfig) {
    let reg = |op: &OpId| match operands.get(*op as usize) {
        Some(Operand::Reg { reg, .. }) => Some(canonical_reg_cow(reg).to_string()),
        _ => None,
    };
    // the entry of the parameter whose forms an instruction has
    let entry = |i: &Instr| config.div_carried_remainder.iter().position(|e| e.0.iter().any(|p| i.instr_str.starts_with(p.as_str())));
    let is_copy = |i: &Instr| i.instr_str.starts_with("MOV") && (i.instr_str.ends_with("(R64, R64)") || i.instr_str.ends_with("(R32, R32)"));
    let n = instrs.len();
    let changes: Vec<_> = (0..n)
        .filter_map(|i| {
            let e = entry(&instrs[i])?;
            // the instruction that computed RDX: the last writer before this instruction (the code is a loop), through register copies
            let (mut at, mut r) = (i, "RDX".to_string());
            for _ in 0..=n {
                at = (1..=n).map(|d| (at + n - d) % n).find(|&j| instrs[j].output_reg_operands.iter().any(|op| reg(op).as_ref() == Some(&r)))?;
                if !is_copy(&instrs[at]) {
                    break;
                }
                r = instrs[at].input_reg_operands.first().and_then(reg)?;
            }
            (entry(&instrs[at]) == Some(e) && r == "RDX").then_some((i, e))
        })
        .collect();
    for (i, e) in changes {
        let (_, latency, cycles) = config.div_carried_remainder[e];
        instrs[i].latencies.iter_mut().for_each(|l| l.2 += latency);
        instrs[i].div_cycles = cycles;
    }
}

/// The uops of one iteration as `computeUopProperties` will make them, from the port data and the retire slots (what
/// `getInstructions` gives): per instruction that is not macro-fused into the one before, the uops of its port data or its
/// retire slots, whichever is more. (The merge and stack-synchronization uops the renamer adds come on top: at most a few
/// per instruction.)
pub fn expanded_uops(instrs: &[Instr]) -> usize {
    instrs
        .iter()
        .filter(|i| !i.macro_fused_with_prev_instr)
        .map(|i| {
            let ports: i64 = i.port_data.iter().map(|(_, n)| (*n).max(0)).fold(0i64, i64::saturating_add);
            usize::try_from(ports.max(i.retire_slots).max(0)).unwrap_or(usize::MAX)
        })
        .fold(0usize, usize::saturating_add)
}

/// `adjustLatenciesAndAddMergeUops`
fn adjust_latencies_and_add_merge_uops(instructions: &mut [Instr], operands: &mut Vec<Operand>, config: &UArchConfig) {
    if !config.high8_renamed_separately {
        return;
    }
    const REGS: [&str; 4] = ["RAX", "RBX", "RCX", "RDX"];
    /// the index in REGS of `getCanonicalReg(reg)` (RAX, RBX, RCX, RDX are the first four 64-bit registers of
    /// `gp_reg_index`; the canonical register of any other register is none of them)
    fn abcd(reg: &str) -> Option<usize> {
        gp_reg_index(reg).filter(|&i| i < REGS.len())
    }
    fn reg_of(operands: &[Operand], op: OpId) -> Option<&str> {
        match &operands[op as usize] {
            Operand::Reg { reg, .. } => Some(reg),
            _ => None,
        }
    }
    let mut high8_reg_clean = [true; 4];

    fn process_instr_reg_outputs(instr: &Instr, operands: &[Operand], high8_reg_clean: &mut [bool; 4]) {
        for &op in instr.input_reg_operands.iter().chain(&instr.mem_addr_operands).chain(&instr.output_reg_operands) {
            let reg = reg_of(operands, op).expect("register operand");
            match abcd(reg) {
                Some(i) if reg_size(reg) > 8 => high8_reg_clean[i] = true,
                _ => {
                    if is_high8_reg(reg) && instr.output_reg_operands.contains(&op) {
                        let i = abcd(reg).expect("high-8 register");
                        high8_reg_clean[i] = false;
                    }
                }
            }
        }
    }

    for instr in instructions.iter() {
        process_instr_reg_outputs(instr, operands, &mut high8_reg_clean);
    }
    for instr in instructions.iter_mut() {
        for (in_op, _, lat) in instr.latencies.iter_mut() {
            if let Some(reg) = reg_of(operands, *in_op) {
                if is_high8_reg(reg) && high8_reg_clean[abcd(reg).expect("high-8 register")] {
                    *lat += 1;
                }
            }
        }

        // instr.inputRegOperands + instr.memAddrOperands
        let n_in = instr.input_reg_operands.len() + instr.mem_addr_operands.len();
        for k in 0..n_in {
            let in_op = if k < instr.input_reg_operands.len() {
                instr.input_reg_operands[k]
            } else {
                instr.mem_addr_operands[k - instr.input_reg_operands.len()]
            };
            let reg = reg_of(operands, in_op).expect("register operand");
            if let Some(i) = abcd(reg) {
                if reg_size(reg) > 8 && !high8_reg_clean[i] {
                    // the canonical register is REGS[i]
                    let canonical_in_op = new_reg(operands, REGS[i]);
                    let canonical_out_op = new_reg(operands, REGS[i]);
                    let mut props = uop_properties(Some(vec!["1".into(), "5".into()]), vec![canonical_in_op], vec![canonical_out_op]);
                    props.latencies = vec![(canonical_out_op, 1)];
                    props.is_reg_merge_uop = true;
                    instr.reg_merge_uop_properties_list.push(props);
                }
            }
        }

        process_instr_reg_outputs(instr, operands, &mut high8_reg_clean);
    }
}

fn new_operand(operands: &mut Vec<Operand>, op: Operand) -> OpId {
    operands.push(op);
    (operands.len() - 1) as OpId
}

fn new_reg(operands: &mut Vec<Operand>, reg: &str) -> OpId {
    new_operand(operands, Operand::Reg { reg: reg.to_string(), is_implicit_stack_operand: false })
}

/// `int(s)` for the decoder's numeric strings
fn py_int(s: &str) -> i64 {
    s.trim().parse().unwrap_or_else(|_| panic!("ValueError: invalid literal for int(): {s:?}"))
}

/// `instrD['rw'][name]`
fn rw<'a>(d: &'a DecodedInstr, name: &str) -> &'a str {
    // a search of the few entries instead of a lookup by hash (the keys are unique)
    d.rw.iter()
        .find(|(k, _)| k.as_str() == name)
        .map(|(_, v)| v.as_str())
        .unwrap_or_else(|| panic!("KeyError: no rw entry for operand {name} of {:?}", d.asm))
}

/// `iform.split('_')[0]`
fn iclass_of_iform(iform: &str) -> &str {
    iform.split('_').next().unwrap_or("")
}

fn reg_of(operands: &[Operand], id: OpId) -> &str {
    match &operands[id as usize] {
        Operand::Reg { reg, .. } => reg,
        other => panic!("not a register operand: {other:?}"),
    }
}

fn mem_addr_of(operands: &[Operand], id: OpId) -> &MemAddr {
    match &operands[id as usize] {
        Operand::Mem { mem_addr } => mem_addr,
        other => panic!("not a memory operand: {other:?}"),
    }
}
