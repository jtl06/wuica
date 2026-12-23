//! Static data derived from the instructions before the simulation starts: interned rename keys, uop properties with port
//! indices, the grouping of uops into fused and laminated uops (`computeUopGrouping`), and the string tests of the Python code
//! evaluated once per instruction.
//!
//! The simulation loop reads only this compact form (one small struct of plain integers per uop property and per instruction,
//! with the boolean attributes as bits), never the [`Instr`] objects, which are only used to build it and for the outputs.

use super::{FxHashMap, Holds, LamCounts, SFused, SLam, SUop, SimError, NO_PORT, UNSET};
use super::idx;
use crate::config::{UArch, UArchConfig};
use crate::decoded::MemAddr;
use crate::model::{ExtraUops, Instr, InstrList, OpId, Operand, TpKey, UopProperties};
use crate::substr::has;
use crate::x64::{canonical_reg_cow, is_gp_reg, reg_size};

pub(crate) const NONE: u32 = u32::MAX;
/// index of 'div' in `blockedResources`; 'port' + p is at 1 + (index of p), the TP keys follow
pub(crate) const RES_DIV: usize = 0;

/// Key of the rename dictionaries: a canonical register, a group of flags, or `None` (key 0).
pub(crate) type Key = u32;
pub(crate) const KEY_NONE: Key = 0;

pub(crate) struct KeyInfo {
    /// `key in GPRegs`
    pub is_gpr: bool,
    /// `'MM' in key`
    pub has_mm: bool,
}

pub(crate) struct Keys {
    map: FxHashMap<String, Key>,
    /// register name -> key of its canonical register (memoizes `reg`)
    reg_map: FxHashMap<String, Key>,
    pub info: Vec<KeyInfo>,
}

impl Keys {
    fn new() -> Keys {
        Keys { map: FxHashMap::default(), reg_map: FxHashMap::default(), info: vec![KeyInfo { is_gpr: false, has_mm: false }] }
    }

    fn intern(&mut self, s: &str) -> Key {
        if let Some(&k) = self.map.get(s) {
            return k;
        }
        let k = self.info.len() as Key;
        self.info.push(KeyInfo { is_gpr: is_gp_reg(s), has_mm: has(s, "MM") });
        self.map.insert(s.to_string(), k);
        k
    }

    /// the key of a name, if it has one
    pub fn lookup(&self, s: &str) -> Option<Key> {
        self.map.get(s).copied()
    }

    /// the key of `getCanonicalReg(reg)`
    fn reg(&mut self, reg: &str) -> Key {
        if let Some(&k) = self.reg_map.get(reg) {
            return k;
        }
        let k = self.intern(&canonical_reg_cow(reg));
        self.reg_map.insert(reg.to_string(), k);
        k
    }
}

/// An address expression with the keys of its registers.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MemAddrInfo {
    pub base: Option<Key>,
    pub index: Option<Key>,
    pub scale: Option<i64>,
    pub disp: Option<i64>,
}

impl MemAddrInfo {
    /// an address that `complexAddressLoadDelay` delays
    pub fn is_complex(&self) -> bool {
        self.index.is_some() && (self.scale.is_some_and(|s| s > 1) || (self.base.is_some() && self.disp.is_some_and(|d| d != 0)))
    }
}

/// whether a MOV from memory writes an 8- or 16-bit register
fn is_narrow_load(s: &str) -> bool {
    s.contains("R8") || s.contains("R16")
}

/// `possiblePorts == [...]` tests of the port assignment
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PortList {
    Other,
    P23,
    P49,
    P78,
    P015,
}

pub(crate) struct InKey {
    pub op: OpId,
    pub is_pseudo: bool,
    pub key: Key,
}

pub(crate) struct OutKey {
    pub op: OpId,
    pub is_pseudo: bool,
    pub key: Key,
    pub is_reg: bool,
    /// `prop.latencies.get(op, 1)`
    pub lat: i64,
}

/// The attributes of a uop property ([`PropInfo::flags`]); the ones below `HAS_PORTS` are those of `UopProperties`, the
/// others combine them with attributes of the instruction.
pub(crate) mod pf {
    pub const LOAD: u32 = 1 << 0;
    pub const STORE_ADDR: u32 = 1 << 1;
    pub const STORE_DATA: u32 = 1 << 2;
    /// `isFirstUopOfInstr`
    pub const FIRST: u32 = 1 << 3;
    /// `isLastUopOfInstr`
    pub const LAST: u32 = 1 << 4;
    pub const REG_MERGE: u32 = 1 << 5;
    /// the property of a `StackSyncUop`
    pub const STACK_SYNC: u32 = 1 << 6;
    /// `possiblePorts` is not empty
    pub const HAS_PORTS: u32 = 1 << 7;
    /// `instr.isLoadSerializing`
    pub const LOAD_SERIALIZING: u32 = 1 << 8;
    /// `instr.isStoreSerializing`
    pub const STORE_SERIALIZING: u32 = 1 << 9;
    /// `instr.memRenaming`
    pub const MEM_RENAMING: u32 = 1 << 10;
    /// `instr.mayBeEliminated and not isRegMergeUop and not StackSyncUop`
    pub const ELIM_CANDIDATE: u32 = 1 << 11;
    /// `instr.uops or StackSyncUop`: renamed through its operand lists
    pub const RENAMED: u32 = 1 << 12;
    /// `isFirstUopOfInstr and instr.TP is not None`
    pub const FIRST_TP: u32 = 1 << 13;
    /// `isFirstUopOfInstr and instr.isSerializingInstr`
    pub const FIRST_SERIALIZING: u32 = 1 << 14;
    /// `isFirstUopOfInstr and instr.regMergeUopPropertiesList`
    pub const FIRST_MERGE: u32 = 1 << 15;
    /// `isLastUopOfInstr or isRegMergeUop or StackSyncUop`: the end of the renaming of an instruction
    pub const ENDS_INSTR: u32 = 1 << 16;
    /// `'M256' in instr.instrStr`
    pub const M256: u32 = 1 << 17;
    /// `FOLDED_SHIFT_RE.match(instr.instrStr)`: shifts and rotates, see `foldedShiftDelay`
    pub const FOLD_SHIFT: u32 = 1 << 18;
    /// an output operand is a vector register (`'MM' in reg`): counts toward `vecRegFileSize` (see [`super::reg_file_kind`])
    pub const WRITES_VEC: u32 = 1 << 19;
    /// an output operand is a general-purpose register in the sense of `gprRegFileSize`
    pub const WRITES_GPR: u32 = 1 << 20;
    /// `instr.instrStr.upper().startswith(('VFM', 'VFNM'))`: an FMA uop for `wbFmaOnly`
    pub const FMA: u32 = 1 << 21;
    /// a load or store with an address, if the renamer keeps [`super::super::store_search`] for it
    pub const TRACKED: u32 = 1 << 22;
    /// the end of an instruction that changes a register value in `CanonicalAddresses`
    pub const CANONICAL_EFFECT: u32 = 1 << 23;
    /// a load uop whose result is an internal operand of an instruction with a vector register operand (`splitLoadAllocatesReg`)
    pub const VEC_LOAD_PART: u32 = 1 << 24;
    /// a uop that is neither a load nor a store and writes no register and no flag, of an instruction with a vector register operand
    /// (`internalUopAllocatesReg`)
    pub const VEC_INTERNAL: u32 = 1 << 25;
    /// an instruction that reads 2 to 8 bytes for general-purpose operands and does not extend their sign (`storeForwardPartialDelay`)
    pub const PARTIAL_GPR: u32 = 1 << 26;
    /// an instruction with a 16-byte memory operand and XMM registers only (`storeForwardPartialDelay`)
    pub const PARTIAL_XMM: u32 = 1 << 27;
    /// `isFirstUopOfInstr and instr.storeCommitCycles`
    pub const FIRST_STORE_COMMIT: u32 = 1 << 28;
    /// `instr.isTakenBranchUopInstr` (see `secondTakenBranchPort`)
    pub const TAKEN_BRANCH: u32 = 1 << 29;
    /// `storeForwardEarly`: a load for general-purpose registers without sign extension
    pub const EARLY_FORWARD: u32 = 1 << 30;
    /// `storeForwardEarly`: a plain load of an XMM register: early if the store did not write a vector register
    pub const EARLY_FROM_GPR: u32 = 1 << 31;
    pub const STORE: u32 = STORE_ADDR | STORE_DATA;
}

/// `UopProperties`, with what the simulation needs to know about its instruction
pub(crate) struct PropInfo {
    /// [`pf`] bits
    pub flags: u32,
    pub instr: u32,
    /// the ports as a mask of port indices
    pub port_mask: u32,
    /// the ports in the order of `possiblePorts` (indices into the list of all ports): `Prep::port_lists[ports_start ..
    /// ports_start + n_ports]`
    pub ports_start: u32,
    pub n_ports: u8,
    /// the first of the ports (if there is one)
    pub port0: u8,
    pub port_list: PortList,
    /// `Prep::in_key_list[in_keys.0 .. in_keys.0 + in_keys.1]`
    pub in_keys: (u32, u32),
    /// bit i: input operand i is a register operand whose register is not the register of an output operand (the first 32
    /// inputs; see `shaSrcBypassDelay`)
    pub src_only_in: u32,
    /// `Prep::out_key_list[out_keys.0 .. out_keys.0 + out_keys.1]`
    pub out_keys: (u32, u32),
    /// index into `blockedResources` of `instr.TPKey`
    pub tp_res: u32,
    /// `instr.TP` (if `FIRST_TP`)
    pub tp: f64,
    pub div_cycles: i64,
    /// if not 0: the uop uses the integer divider (`intDividerPort`) and blocks its port for this number of cycles
    pub int_div: i64,
    pub forward_delay: i64,
    pub forward_fail_delay: i64,
    /// `memAddr`: index into `Prep::mem_addrs` or NONE
    pub mem_addr: u32,
    /// `max(prop.latencies.values())`, or NO_WB if the dict is empty (`wbConflictPorts`); with `wbFirstResult` (and without
    /// `wbGprOnly`) the smallest one that is not 0
    pub wb_lat: i64,
    /// the largest latency of the general-purpose register outputs in `prop.latencies`, or NO_WB if there is none (`wbGprOnly`)
    /// (`wbFlags`, `wbFirstResult` and `wbNoLoopBranch` change it)
    pub wb_gpr_lat: i64,
    /// `vecStoreBudget`: the weight, and whether the uop waits
    pub budget128: (i64, bool),
    /// whether an input can have a bypass delay (`getReadyForDispatchCycle`: the parameters with "Bypass" in their names)
    pub bypass: bool,
    /// gets a value computed by the renamer `foldedShiftDelay` cycles later: the uops of shifts, rotates and `foldedDelayInstrs` that
    /// neither load nor store
    pub fold_delay: bool,
    /// see `vecMemBudget`
    pub budget: BudgetCost,
    /// its dispatch has a further effect (`Sim::dispatch_effects`)
    pub dispatch_effects: bool,
    /// `gprToVecNoFpEntry`: the uop on FP2 of a move from a general-purpose to a vector register
    pub no_fp_entry: bool,
    /// see `vecRegMap`
    pub vreg: VecRegUse,
    /// what the uop takes from the accounts of `fmaUnitBudget` and `accessBudget`
    pub activity: [i64; 2],
}

/// what a uop does to the map of the vector registers (`vecRegMap`); `NO_VREG`: no register
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct VecRegUse {
    /// the register that it writes
    pub dest: u8,
    /// its first vector source (of a move that can be eliminated)
    pub src: u8,
    /// a zeroing idiom
    pub zero: bool,
    /// (first uop of an instruction) macro-ops of the instruction with a vector result that no register name gets
    pub internal: u8,
    /// it takes a register (not an idiom, and not a move that can be eliminated)
    pub takes: bool,
}
pub(crate) const NO_VREG: u8 = 255;
const FIRST_MMX: u8 = 32;
pub(crate) const N_VREGS: usize = 40;

impl VecRegUse {
    fn changes_map(&self) -> bool {
        self.dest != NO_VREG || self.internal != 0
    }
}

/// the number of an XMM, YMM or ZMM register; those behind [`FIRST_MMX`] are the MMX registers, which have names of their own
fn vec_reg_number(reg: &str) -> u8 {
    let number = |s: &str| s.parse().ok();
    match (reg.strip_prefix("MM"), reg.get(1..3)) {
        (Some(n), _) => number(n).map(|n: u8| FIRST_MMX + n),
        (None, Some("MM")) => reg.get(3..).and_then(number),
        _ => None,
    }
    .unwrap_or(NO_VREG)
}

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

/// `Scheduler.getBudgetCosts` (`vecMemBudget`): what a uop takes from the two accounts, and the account it waits for (None: it does
/// not wait)
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(crate) struct BudgetCost {
    pub cost: [i64; 2],
    pub waits_for: Option<u8>,
}

/// [`BudgetCost`] of a uop with the [`pf`] bits `flags` and the largest latency `lat` (NO_WB: none); `only_p015`: it has ports, all of
/// them among 0, 1 and 5
fn budget_cost(config: &UArchConfig, instr_str: &str, flags: u32, div_cycles: i64, lat: i64, only_p015: bool) -> BudgetCost {
    if config.vec_mem_budget == 0 {
        return BudgetCost::default();
    }
    let (w, m) = (&config.vec_mem_weights, &config.mem_budget_weights);
    let wide = flags & pf::M256 != 0;
    let cost = |first: i64, second: i64, waits_for: Option<u8>| BudgetCost { cost: [first, second], waits_for };
    if flags & pf::LOAD != 0 {
        if wide { cost(w.0, m.0, Some(1)) } else { cost(w.1, 0, None) }
    } else if flags & pf::STORE_DATA != 0 {
        if wide { cost(w.2, m.1, Some(1)) } else { cost(w.3, 0, None) }
    } else if flags & pf::STORE_ADDR == 0
        && div_cycles == 0
        && has(instr_str, "YMM")
        && only_p015
        && ((if lat == NO_WB { 1 } else { lat }) <= 1 || is_budget_op(instr_str))
    {
        // isBudgetVecOp
        cost(100, 0, Some(0))
    } else {
        BudgetCost::default()
    }
}

/// what a uop takes from the accounts of `fmaUnitBudget` and `accessBudget`; `wide_code`: the code uses 512-bit registers
fn activity_cost(cfg: &UArchConfig, instr_str: &str, access_width: impl Fn() -> Option<i64>, p: &UopProperties, wide_code: bool) -> [i64; 2] {
    let mut cost = [0, 0];
    let access = p.is_load_uop || p.is_store_data_uop;
    if let &[_, _, w] = &cfg.fma_unit_budget[..] {
        if access || (!p.is_store_address_uop && uses_fma_unit(instr_str, p)) {
            cost[0] = w;
        }
    }
    if access && !cfg.access_budget.is_empty() {
        if let Some(w) = cfg.access_weights.get(wide_code as usize) {
            // (a load counts by the widest vector register of its instruction, also when it reads fewer bytes, as a broadcast, VPMOVZX
            // or VINSERTI128 does; a store by what it writes, one element for a store of a scatter; a prefetch, which brings nothing to a register, has the smallest weight)
            let reg = [("ZMM", 512), ("YMM", 256), ("XMM", 128)].iter().find(|r| has(instr_str, r.0)).map_or(0, |r| r.1);
            let mem = if instr_str.starts_with("PREFETCH") { Some(8) } else { access_width() };
            let bits = match mem {
                Some(m) if p.is_load_uop => reg.max(m),
                Some(m) => m,
                None if p.is_store_data_uop && instr_str.contains("SCATTER") => scatter_element_width(instr_str),
                None if reg == 0 => 64,
                None => reg,
            };
            cost[1] = w[match bits {
                ..=32 => 0,
                ..=64 => 1,
                ..=128 => 2,
                ..=256 => 3,
                _ => 4,
            }];
        }
    }
    cost
}

/// the width of the elements that a scatter (VPSCATTERDD, VSCATTERQPD, ...) writes
fn scatter_element_width(instr_str: &str) -> i64 {
    let m = bare_mnemonic(instr_str);
    if m.ends_with("PS") || m.ends_with("DD") || m.ends_with("QD") { 32 } else { 64 }
}

/// `fmaUnitBudget`: a uop of the multiply-add unit (FP arithmetic, minimum, maximum, compare, conversion, integer multiply, VPLZCNT,
/// PHMINPOSUW), an AES round, GF2P8 or PCLMULQDQ. Not UCOMIS and COMIS, not the shuffles of these instructions, and no divide
fn uses_fma_unit(instr_str: &str, p: &UopProperties) -> bool {
    let m = bare_mnemonic(instr_str);
    if p.is_load_uop || p.is_store_data_uop || p.div_cycles != 0 || m.starts_with("UCOMI") || m.starts_with("COMI") {
        return false;
    }
    if m.starts_with("PCLMUL") {
        return true;
    }
    matches!(vec_class(instr_str).0, vc::FMA | vc::AES) && p.possible_ports.as_deref().unwrap_or(&[]).iter().any(|q| q == "0")
}

/// `BUDGET_OP_RE`: operations of [`budget_cost`]'s class whose latency in the tables is above 1: tests and moves of masks to
/// general-purpose registers, and single-source operations whose memory form has only an upper bound in the data
pub(crate) fn is_budget_op(instr_str: &str) -> bool {
    const OPS: [&str; 17] = [
        "VPABSB", "VPABSW", "VPABSD", "VPSHUFD", "VPSHUFHW", "VPSHUFLW", "VPERMILPS", "VPERMILPD", "VMOVSHDUP", "VMOVSLDUP", "VMOVDDUP", "VPTEST",
        "VTESTPS", "VTESTPD", "VPMOVMSKB", "VMOVMSKPS", "VMOVMSKPD",
    ];
    OPS.iter().any(|m| mnemonic_is(instr_str, m))
}

/// [`PropInfo::wb_lat`] for a uop without a result cycle (`wbCycle = None`)
pub(crate) const NO_WB: i64 = i64::MIN;

impl PropInfo {
    #[inline(always)]
    pub fn has(&self, flag: u32) -> bool {
        self.flags & flag != 0
    }
}

/// `__computeAbstractValue`: what an instruction does to the abstract value of its first input register
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum AvKind {
    Copy,
    Add(i64),
    Sub(i64),
    Inc,
    Dec,
    Fresh,
}

/// The attributes of an instruction ([`InstrInfo::flags`]).
pub(crate) mod inf {
    pub const MACRO_FUSED_PREV: u32 = 1 << 0;
    pub const MACRO_FUSED_NEXT: u32 = 1 << 1;
    pub const BRANCH: u32 = 1 << 2;
    pub const JCC_ERRATUM: u32 = 1 << 3;
    pub const LCP_STALL: u32 = 1 << 4;
    pub const COMPLEX_DECODER: u32 = 1 << 5;
    /// `isLastDecodedInstr()`
    pub const LAST_DECODED: u32 = 1 << 6;
    /// `macroFusibleWith` is not empty
    pub const MACRO_FUSIBLE: u32 = 1 << 7;
    /// `canBeUsedByLSD()`
    pub const CAN_BE_USED_BY_LSD: u32 = 1 << 8;
    /// `getDSBBlocks`: the immediate requires an extra entry
    pub const DSB_EXTRA_ENTRY: u32 = 1 << 9;
    /// the instruction string is in the list of `latReducedDueToFastPtrChasing`
    pub const FAST_PTR_CHASING_SOURCE: u32 = 1 << 10;
    /// `'I64' in instrStr`
    pub const I64: u32 = 1 << 11;
    /// `instr.uops == 0`
    pub const NO_UOPS: u32 = 1 << 12;
    /// `getRegSize(outputRegOperands[0].reg) == 32`
    pub const OUT_REG0_IS_32: u32 = 1 << 13;
    /// an explicit input or address register is RSP
    pub const READS_RSP_EXPLICITLY: u32 = 1 << 14;
    pub const WRITES_RSP: u32 = 1 << 15;
    pub const HAS_INPUT_MEM: u32 = 1 << 16;
    pub const HAS_OUTPUT_MEM: u32 = 1 << 17;
    /// `vectorDomain(instrStr)` (see `domainBypassDelay`): 'int', 'fp' or 'xlane' (none of them: no domain)
    pub const DOMAIN_INT: u32 = 1 << 18;
    pub const DOMAIN_FP: u32 = 1 << 19;
    pub const DOMAIN_XLANE: u32 = 1 << 20;
    pub const DOMAINS: u32 = DOMAIN_INT | DOMAIN_FP | DOMAIN_XLANE;
    /// `isFastAdd(instrStr)` (see `fastAddBypassDelay`)
    pub const FAST_ADD: u32 = 1 << 21;
    /// `isAES(instrStr)` (see `aesBypassDelay`)
    pub const AES: u32 = 1 << 22;
    /// `isVecOp(instrStr)` (see `aesBypassDelay`)
    pub const VEC_OP: u32 = 1 << 23;
    /// `instrStr.startswith('SHA1RNDS4')` (see `shaSrcBypassDelay`)
    pub const SHA1RNDS4: u32 = 1 << 24;
}

/// `isScalarVecMove`: MOVSS/MOVSD (legacy or VEX) between vector registers (the first word without one leading 'V', without the
/// suffix of an encoding variant; no memory operand)
pub(crate) fn is_scalar_vec_move(instr_str: &str) -> bool {
    let m = instr_str.split(' ').next().unwrap_or("");
    let m = m.strip_prefix('V').unwrap_or(m);
    matches!(m.split('_').next().unwrap_or(""), "MOVSS" | "MOVSD") && !(has(instr_str, "(M") || has(instr_str, ", M"))
}

/// `instrStr.upper().startswith(('VFM', 'VFNM'))`: an FMA uop for `wbFmaOnly`
pub(crate) fn is_fma(instr_str: &str) -> bool {
    let upper = instr_str.to_uppercase();
    upper.starts_with("VFM") || upper.starts_with("VFNM")
}

/// the [`inf`] bit of a domain name of `domainBypassDelayMap` (0: none)
fn domain_bit(name: &str) -> u32 {
    match name {
        "int" => inf::DOMAIN_INT,
        "fp" => inf::DOMAIN_FP,
        "xlane" => inf::DOMAIN_XLANE,
        _ => 0,
    }
}

/// index of a single [`inf`] domain bit in [`InstrInfo::map_delay`]
#[inline]
pub(crate) fn domain_index(bit: u32) -> usize {
    match bit {
        inf::DOMAIN_INT => 0,
        inf::DOMAIN_FP => 1,
        _ => 2,
    }
}

/// `isAES`: `re.match(r'^V?AES(ENC|DEC)(LAST)?[ _]', instrStr)` (a string that starts with 'V' cannot also match without it)
pub(crate) fn is_aes(instr_str: &str) -> bool {
    let m = instr_str.strip_prefix('V').unwrap_or(instr_str);
    let Some(rest) = m.strip_prefix("AESENC").or_else(|| m.strip_prefix("AESDEC")) else { return false };
    let rest = rest.strip_prefix("LAST").unwrap_or(rest);
    rest.starts_with(' ') || rest.starts_with('_')
}

/// `isVecOp`: the instruction string names an XMM, YMM or ZMM operand
pub(crate) fn is_vec_op(instr_str: &str) -> bool {
    has(instr_str, "XMM") || has(instr_str, "YMM") || has(instr_str, "ZMM")
}

/// units of [`cluster`]
pub(crate) const CL_IMUL: u8 = 1;
pub(crate) const CL_FMUL: u8 = 2;
pub(crate) const CL_INT: u8 = 3;
pub(crate) const CL_FLOGIC: u8 = 4;
pub(crate) const CL_AES: u8 = 5;

/// The unit of a vector instruction for `clusterBypassDelay`: vector integer multiplications, FP operations of 4 cycles, 1-cycle
/// integer operations (also PSADBW and the VEX forms of BLENDVPS, BLENDVPD and PBLENDVB, which have three uops), 1-cycle FP operations
/// (logic and other blends, also PBLENDD, the legacy PBLENDVB and MOVSS/MOVSD between registers), AES
/// rounds (only as consumers); 0 for all others.
pub(crate) fn cluster(instr_str: &str) -> u8 {
    if !(has(instr_str, "XMM") || has(instr_str, "YMM")) {
        return 0;
    }
    let m = instr_str.split(' ').next().unwrap_or("");
    let m = m.strip_prefix('V').unwrap_or(m);
    let m = m.split('_').next().unwrap_or("");
    let fp = ["PS", "PD", "SS", "SD"].iter().any(|s| m.ends_with(s));
    let starts = |l: &[&str]| l.iter().any(|p| m.starts_with(p));
    if starts(&["PMUL", "PMADD"]) {
        CL_IMUL
    } else if starts(&["FMADD", "FMSUB", "FNMADD", "FNMSUB", "FMADDSUB", "FMSUBADD", "CVTDQ2PS", "CVTPS2DQ", "CVTTPS2DQ"])
        || fp && starts(&["MUL", "MAX", "MIN", "CMP", "DIV", "SQRT", "RCP", "RSQRT", "ROUND"])
    {
        CL_FMUL
    } else if instr_str.starts_with("VBLENDV") || instr_str.starts_with("VPBLENDVB") {
        CL_INT
    } else if fp && starts(&["AND", "OR", "XOR", "BLEND"]) || m == "PBLENDD" || m == "PBLENDVB" || is_scalar_vec_move(instr_str) {
        CL_FLOGIC
    } else if m == "PSLLDQ" || m == "PSRLDQ" || m == "PCMPGTQ" {
        0
    } else if starts(&["PAND", "POR", "PXOR", "PADD", "PSUB", "PCMPEQ", "PCMPGT", "PMIN", "PMAX", "PAVG", "PABS", "PSLL", "PSRL", "PSRA", "PSIGN", "PSADBW"])
        || m == "MOVQ" && instr_str.ends_with("(XMM, XMM)") {
        CL_INT
    } else if is_aes(instr_str) {
        CL_AES
    } else {
        0
    }
}

/// `isFastAdd`: `re.match(r'^V?(ADD|SUB)(PS|PD|SS|SD)[ _]', instrStr)` (a string that starts with 'V' cannot also match without it)
pub(crate) fn is_fast_add(instr_str: &str) -> bool {
    let m = instr_str.strip_prefix('V').unwrap_or(instr_str);
    let Some(rest) = m.strip_prefix("ADD").or_else(|| m.strip_prefix("SUB")) else { return false };
    ["PS", "PD", "SS", "SD"].iter().any(|t| rest.strip_prefix(t).is_some_and(|r| r.starts_with(' ') || r.starts_with('_')))
}

/// Shuffles, unpacks and immediate blends of floating-point vectors that are integer-domain operations on Zen 3 (mnemonics without a
/// leading V; `INT_DOMAIN_FP_SHUFFLES`). BLENDPD and the variable blends are floating-point operations.
const INT_DOMAIN_FP_SHUFFLES: [&str; 13] =
    ["SHUFPS", "SHUFPD", "UNPCKLPS", "UNPCKHPS", "UNPCKLPD", "UNPCKHPD", "BLENDPS", "MOVLHPS", "MOVHLPS", "MOVSHDUP", "MOVSLDUP", "MOVDDUP", "INSERTPS"];

/// `vectorDomain`: the domain of a vector instruction for the bypass delay (`domainBypassDelay`): XLANE for VPERM2I128/VPERM2F128,
/// INT for vector integer instructions (P..., VP...), for MOVQ between two vector registers and for the shuffles of floating-point
/// vectors in [`INT_DOMAIN_FP_SHUFFLES`]; FP for floating-point operations (...PS/PD/SS/SD, FMA) and for MOVSS/MOVSD between vector
/// registers (a merge into the destination); 0 for others (the other moves, broadcasts, extracts, inserts, conversions, and
/// instructions without XMM/YMM operands). The tests are the reference's, in its order.
pub(crate) fn vector_domain(instr_str: &str) -> u32 {
    if !(has(instr_str, "XMM") || has(instr_str, "YMM")) {
        return 0;
    }
    let m = instr_str.split(' ').next().unwrap_or("");
    let m = m.strip_prefix('V').unwrap_or(m);
    let name = m.split('_').next().unwrap_or(""); // without the suffix of an encoding variant (MOVQ_0F7E, VSHUFPS_EVEX)
    if m.starts_with("MOVQ") && instr_str.ends_with("(XMM, XMM)") {
        inf::DOMAIN_INT
    } else if INT_DOMAIN_FP_SHUFFLES.contains(&name) {
        inf::DOMAIN_INT
    } else if (name == "MOVSS" || name == "MOVSD") && !(has(instr_str, "(M") || has(instr_str, ", M")) {
        inf::DOMAIN_FP
    } else if ["MOV", "BROADCAST", "EXTRACT", "INSERT", "CVT"].iter().any(|p| m.starts_with(p)) {
        0
    } else if m.starts_with("PERM2") {
        inf::DOMAIN_XLANE
    } else if m.starts_with('P') {
        inf::DOMAIN_INT
    } else if ["PS", "PD", "SS", "SD"].iter().any(|s| m.ends_with(s)) || ["FMADD", "FMSUB", "FNMADD", "FNMSUB"].iter().any(|p| m.starts_with(p)) {
        inf::DOMAIN_FP
    } else {
        0
    }
}

/// where a vector value comes from: the columns of `vecBypassCosts`
pub(crate) mod vc {
    /// memory, or never written by the code
    pub const LOAD: u8 = 0;
    /// a shuffle, a move from a general-purpose register, or a uop of another kind that ran on port 5
    pub const OTHER: u8 = 1;
    /// integer arithmetic, shift or logic; also FP logic and blends that ran on port 0 or 1
    pub const INT: u8 = 2;
    /// the multiply-add unit: FP arithmetic, minimum, maximum, compare, conversion, division, square root, integer multiply, leading zeros
    pub const FMA: u8 = 3;
    /// AES round or GF2P8
    pub const AES: u8 = 4;
    /// zeroing idiom
    pub const ZERO: u8 = 5;
}

/// the uop that reads the value: the rows of `vecBypassCosts`
pub(crate) mod vr {
    /// integer, logic, shuffle and other uops on port 5, or that cannot use port 0
    pub const PORT5: u8 = 0;
    /// those that can use port 0, on port 0 or 1, except moves to general-purpose registers and tests
    pub const PORT01: u8 = 1;
    /// those that cannot use port 0, on port 1 (shuffles)
    pub const SHUFFLE1: u8 = 2;
    /// FP addition, subtraction, multiplication, fused multiply-add
    pub const FP_ADD_MUL: u8 = 3;
    /// other FP uops of the multiply-add unit, and those with integer operands and a latency of 4 (VPLZCNT, PHMINPOSUW)
    pub const FP_OTHER: u8 = 4;
    /// integer multiplies
    pub const INT_MUL: u8 = 5;
    pub const AES: u8 = 6;
    /// not a vector instruction
    pub const NONE: u8 = 255;
}

/// [`vc`] class of the result and [`vr`] row (PORT5 for all that depend on the port) of an instruction string
pub(crate) fn vec_class(instr_str: &str) -> (u8, u8) {
    if !is_vec_op(instr_str) {
        return (vc::LOAD, vr::NONE);
    }
    let m = bare_mnemonic(instr_str);
    let any = |l: &[&str]| l.iter().any(|p| m.starts_with(p));
    let fp_type = ["PS", "PD", "SS", "SD"].iter().any(|t| m.ends_with(t));
    if is_aes(instr_str) || any(&["GF2P8"]) {
        (vc::AES, vr::AES)
    } else if (fp_type && any(&["ADD", "SUB", "MUL", "HADD", "HSUB"])) || any(&["FMADD", "FMSUB", "FNMADD", "FNMSUB"]) {
        (vc::FMA, vr::FP_ADD_MUL)
    } else if (fp_type && any(&["DIV", "SQRT", "MIN", "MAX", "CMP", "ROUND", "RNDSCALE", "UCOMI", "COMI", "RCP", "RSQRT", "DP", "GET", "SCALEF", "FIXUPIMM", "RANGE", "REDUCE"]))
        || any(&["CVT", "PLZCNT", "PHMINPOS"])
    {
        (vc::FMA, vr::FP_OTHER)
    } else if any(&["PMUL", "PMADD", "PDP"]) && !m.starts_with("PMULTISHIFT") {
        (vc::FMA, vr::INT_MUL)
    } else if any(&[
        "PADD", "PSUB", "PAND", "POR", "PXOR", "PMIN", "PMAX", "PABS", "PAVG", "PSIGN", "PSAD", "PTERNLOG", "PROL", "PROR", "MOVDQ", "PCLMUL", "PHADD", "PHSUB", "PSHLD",
        "PSHRD",
    ]) || (m == "MOVQ" && !instr_str.contains("R64"))
        || (any(&["PSLL", "PSRL", "PSRA"]) && !m.ends_with("DQ"))
        || (any(&["PCMPEQ", "PCMPGT"]) && !m.ends_with("GTQ"))
    {
        (vc::INT, vr::PORT5)
    } else {
        (vc::OTHER, vr::PORT5)
    }
}

/// the first word of an instruction string, without a leading V and without what follows an underscore
fn bare_mnemonic(instr_str: &str) -> &str {
    let m = instr_str.split(' ').next().unwrap_or("");
    m.strip_prefix('V').unwrap_or(m).split('_').next().unwrap_or("")
}

pub(crate) struct InstrInfo {
    /// [`inf`] bits
    pub flags: u32,
    /// length in bytes
    pub len: i64,
    pub uops_mite: i64,
    pub uops_ms: i64,
    pub pos_nominal_opcode: i64,
    pub op_cache_fields: i64,
    /// issue slots besides those of the fused uops (`twoSlotIndexedMem`)
    pub extra_issue_slots: i64,
    /// `microcodeDispatch`: (cycles, slots of the next cycle); (0, 0): not dispatched alone
    pub microcode_dispatch: (i64, i64),
    /// cycles that the front end is held longer than the microcode uops need, after the uop cache and after the decoders
    /// (`microcodeExtraCycles`)
    pub microcode_extra_cycles: (i64, i64),
    /// `unsplitPairs`: the instruction has two issue slots, which are taken in the same cycle
    pub is_unsplit_pair: bool,
    /// XCHG of two registers without a uop: they swap their renamed operands (XCHG of a register with itself keeps its dependency)
    pub swaps_names: bool,
    /// the flags that the renamer writes for an instruction without a uop (KEY_NONE: none): `foldedFlagDelay` if it has a
    /// `folded_input_reg`, else `idiomWritesFlags`
    pub renamer_flags: [Key; 2],
    /// a widening multiply (`extraUops`), an instruction with FP micro-ops that reads no general-purpose register, or one with more ALU
    /// micro-ops than issue slots (BSF): its ALU micro-ops (other than those of ALU1) stand for result slots or for lost cycles and have no
    /// place in an integer queue (`queueBinding`)
    pub has_unqueued_uops: bool,
    /// moves a general-purpose to a vector register (`gprToVecOnePerCycle`, `gprToVecNoFpEntry`)
    pub gpr_to_vec: bool,
    /// takes two op slots in an op-cache entry whatever its number of macro-ops, and its 32-bit fields there (`opCacheSets`)
    pub op_cache_two_slots: bool,
    pub op_cache_miss_fields: i64,
    pub n_available_simple_decoders: Option<i64>,
    pub implicit_rsp_change: i64,
    pub first_prop: u32,
    pub n_props: u32,
    pub first_merge_prop: u32,
    pub n_merge_props: u32,
    pub stack_sync_prop: u32,
    /// the grouping of the uops (`computeUopGrouping`): the numbers of fused-domain uops of the laminated-domain uops are
    /// `Prep::group_lams[grouping.0 .. grouping.0 + grouping.1]`; the numbers of uops of the fused-domain uops are at
    /// `Prep::group_fused[grouping.2 ..]`
    pub grouping: (u32, u32, u32),
    /// the uops, fused uops and laminated uops of a new instance (`Prep::tmpl_*`): start indices and counts
    pub tmpl_uops: (u32, u32),
    pub tmpl_fused: (u32, u32),
    pub tmpl_lams: (u32, u32),
    /// key of `inputRegOperands[0]`
    pub in_reg0: Option<Key>,
    /// (key, `getRegSize`) of `outputRegOperands`: `Prep::out_reg_list[out_regs.0 .. out_regs.0 + out_regs.1]`
    pub out_regs: (u32, u32),
    /// keys of `inputRegOperands`: `Prep::in_reg_list[in_regs.0 .. in_regs.0 + in_regs.1]`
    pub in_regs: (u32, u32),
    pub folded_input_reg: Option<Key>,
    /// MOV, MOVBE, PUSH or POP (`memRenamingFoldedOnlyMov`)
    pub is_plain_mov: bool,
    /// MOV or PUSH: a value of the renamer that it stores is still one (a MOVBE stores another value)
    pub stores_plain: bool,
    /// `Instr::access_width`, `Instr::renamable_store_width`
    pub mem_width: Option<i64>,
    pub renamable_store_width: Option<i64>,
    pub mov_store_width: Option<i64>,
    pub mov_load_width: Option<i64>,
    /// `inputMemOperands[0].memAddr`: index into `Prep::mem_addrs` or NONE
    pub in_mem0: u32,
    pub av_kind: AvKind,
    /// `getDSBBlocks`
    pub dsb_required_entries: i64,
    /// `domainBypassDelayMap`: the domain of the instruction as a producer and as a consumer (`vectorDomain`, or INT for a scalar
    /// move with `scalarMoveIntDomain`; an [`inf`] domain bit or 0)
    pub map_domain: u32,
    /// `cluster` (see `clusterBypassDelay`)
    pub cluster: u8,
    /// ROUND: `clusterBypassDelay` counts twice for its inputs
    pub round: bool,
    /// `domainBypassDelayMap`: the delay of an input of this instruction (as the producer) read by an instruction of each other
    /// domain ([`domain_index`]): the first matching entry
    pub map_delay: [i64; 3],
    /// [`vec_class`] (without `vecBypassCosts`: not a vector instruction)
    pub vec_class: (u8, u8),
    /// has a vector destination
    pub vec_out: bool,
    /// one of `zeroLiveInOperands`
    pub zero_live_in: bool,
    /// the old value of the vector destination counts for `vecBypassCosts` (not for the variable blends of two uops)
    pub old_dest_counts: bool,
}

impl InstrInfo {
    #[inline(always)]
    pub fn has(&self, flag: u32) -> bool {
        self.flags & flag != 0
    }
}

/// `possiblePorts == [...]` tests
fn port_list_of<S: AsRef<str>>(names: &[S]) -> PortList {
    let eq = |l: &[&str]| names.len() == l.len() && names.iter().zip(l).all(|(a, b)| a.as_ref() == *b);
    if eq(&["2", "3"]) {
        PortList::P23
    } else if eq(&["4", "9"]) {
        PortList::P49
    } else if eq(&["7", "8"]) {
        PortList::P78
    } else if eq(&["0", "1", "5"]) {
        PortList::P015
    } else {
        PortList::Other
    }
}

pub(crate) struct Prep {
    /// the ports 0, 1 and 5, as a mask of port indices
    pub p015: u32,
    /// the order of the ports of `vecMemBudget` (the memory ports first) is needed: a uop waits for one of its accounts or for the one of
    /// `vecStoreBudget`
    pub uses_budget: bool,
    /// `fmaUnitBudget` and `accessBudget`: a uop of the code takes something
    pub uses_activity: bool,
    /// `memOpsPerGroup`: the mask of the load ports (0 without that rule)
    pub mem_ops_mask: u32,
    /// `splitLoadAllocatesReg`, `internalUopAllocatesReg`
    split_load_allocates_reg: bool,
    internal_uop_allocates_reg: bool,
    /// the most load uops and store-data uops of a laminated uop
    pub max_lam_loads: i64,
    pub max_lam_stores: i64,
    /// the most general-purpose registers that a uop reads
    pub max_gpr_in: i64,
    /// whether an instruction has `microcodeDispatch`
    pub any_microcode_dispatch: bool,
    /// whether a uop may be eliminated
    pub any_elim_candidate: bool,
    /// the masks of port 0 and of ports 0 and 1
    pub p0_mask: u32,
    pub p01_mask: u32,
    /// the ports of the FP scheduler (`fpSchedulerSize`, `fpSchedulerPorts`)
    pub fp_scheduler_mask: u32,
    /// see `InstrInfo::grouping`
    pub group_lams: Vec<u32>,
    pub group_fused: Vec<u32>,
    /// the lists of ports, input keys and output keys of the uop properties (see `PropInfo`)
    pub port_lists: Vec<u8>,
    pub in_key_list: Vec<InKey>,
    /// the number of operands of the listing (larger than every `InKey::op` and `OutKey::op` of a pseudo operand)
    pub n_operands: usize,
    pub out_key_list: Vec<OutKey>,
    /// see `InstrInfo::out_regs` and `InstrInfo::in_regs`
    pub out_reg_list: Vec<(Key, i64)>,
    pub in_reg_list: Vec<Key>,
    /// the address expressions of the uop properties and instructions
    pub mem_addrs: Vec<MemAddrInfo>,
    pub keys: Keys,
    pub props: Vec<PropInfo>,
    pub info: Vec<InstrInfo>,
    /// the ports as characters
    pub ports: Vec<u8>,
    /// character -> index into `ports`
    pub port_idx: [u8; 256],
    /// `int(port, 16)` (-1 for ports that are not hex digits)
    pub port_hex: Vec<i64>,
    pub n_resources: usize,
    /// index of 'storeCommit' in `blockedResources`, and `storeCommitCycles` of the first store
    pub store_commit_res: usize,
    pub store_commit_cycles: f64,
    /// whether the TP key of an instruction is the name of a port's resource ('port' + p), which then also blocks the port
    pub tp_key_blocks_port: bool,
    /// templates for the uops of a new instruction instance: indices are relative to the first uop / fused uop / laminated
    /// uop of the instance; `instr_instance` is not set
    pub tmpl_uops: Vec<SUop>,
    pub tmpl_fused: Vec<SFused>,
    pub tmpl_lams: Vec<SLam>,
}

fn mem_addr_info(keys: &mut Keys, m: &MemAddr, disp: Option<i64>) -> MemAddrInfo {
    MemAddrInfo {
        base: m.base.as_deref().map(|r| keys.reg(r)),
        index: m.index.as_deref().map(|r| keys.reg(r)),
        scale: m.scale,
        disp,
    }
}

fn invalid(msg: impl Into<String>) -> SimError {
    SimError::InvalidInput(msg.into())
}

/// the combinations of parameters that the simulator cannot run
fn check_parameters(c: &UArchConfig, alu_ports: &[impl AsRef<str>]) -> Result<(), SimError> {
    if !c.queue_binding.is_empty() {
        if c.queue_binding.len() != 3 || !(0..8).contains(&c.queue_binding[0]) {
            return Err(invalid("queueBinding needs three values, the first one from 0 to 7"));
        }
        let has_queue = |p: &str| c.scheduler_queues.iter().any(|q| q.0.contains(p));
        if c.scheduler_queues.len() != 4 || !alu_ports.iter().all(|p| has_queue(p.as_ref())) || !c.load_ports.chars().all(|p| has_queue(p.encode_utf8(&mut [0; 4]))) {
            return Err(invalid("queueBinding needs four schedulerQueues with all ALU and load ports"));
        }
    }
    // (the registers with a name keep theirs: 16, and the 8 MMX registers when they were written)
    if c.vec_reg_map && c.vec_reg_file_size.is_some_and(|n| n < 24 + c.issue_width) {
        return Err(invalid("vecRegMap needs a vecRegFileSize of at least 24 + issueWidth"));
    }
    Ok(())
}

/// whether the uop of `instr` includes the branch that closes the loop (`wbNoLoopBranch`)
fn closes_loop(instr: &Instr) -> bool {
    (instr.is_last_instr && instr.is_branch_instr) || (instr.is_next_to_last_instr && instr.macro_fused_with_next_instr)
}

/// `computeUopGrouping`. The uops of a fused-domain uop and the fused-domain uops of a laminated-domain uop are consecutive, so
/// the grouping is described by sizes: appends the number of uops of each fused-domain uop to `fused_sizes`, and the number of
/// fused-domain uops of each laminated-domain uop to `lam_sizes`.
fn compute_uop_grouping(instr: &Instr, props: &[UopProperties], config: &UArchConfig, fused_sizes: &mut Vec<u32>, lam_sizes: &mut Vec<u32>) {
    let is_fusible = |p: &UopProperties| match &p.possible_ports {
        Some(ports) => ports.iter().any(|p| config.fusible_ports.contains(&**p)),
        None => false,
    };
    let n = props.len();
    // the fused-domain uops: (first uop, number of uops)
    let mut fused: Vec<(usize, usize)> = Vec::new();
    let mut next = 0; // the front of `unfusedDomainUops`
    for i in 0..(instr.retire_slots - 1).max(0) {
        if next == n {
            break;
        }
        let uop = next;
        next += 1;
        if is_fusible(&props[uop]) && (n - next) as i64 >= instr.retire_slots - i {
            next += 1;
            fused.push((uop, 2));
        } else {
            fused.push((uop, 1));
        }
    }
    fused.push((next, n - next));

    let n_laminated = (instr.uops_mite + instr.uops_ms).min(fused.len() as i64);
    let mut pos = 0; // the front of `fusedDomainUops`
    for i in 0..(n_laminated - 1).max(0) {
        let f = fused[pos];
        pos += 1;
        if f.1 == 1 && is_fusible(&props[f.0]) && (fused.len() - pos) as i64 >= n_laminated - i {
            pos += 1;
            lam_sizes.push(2);
        } else {
            lam_sizes.push(1);
        }
    }
    lam_sizes.push((fused.len() - pos) as u32);
    fused_sizes.extend(fused.iter().map(|f| f.1 as u32));
}

/// The register file that an output register operand counts toward (`ReorderBuffer.addUops`): [`pf::WRITES_VEC`] if `'MM' in reg`
/// (also TMM), else [`pf::WRITES_GPR`] unless the name starts with K, ST or TMM or is RFLAGS, RIP, MXCSR or an x87 control
/// register; the tests on the names are those of the reference, literally.
pub(crate) fn reg_file_kind(reg: &str) -> u32 {
    if has(reg, "MM") {
        pf::WRITES_VEC
    } else if !(reg.starts_with('K') || reg.starts_with("ST") || reg.starts_with("TMM"))
        && !matches!(reg, "RFLAGS" | "RIP" | "MXCSR" | "X87CONTROL" | "X87STATUS" | "X87TAG")
    {
        pf::WRITES_GPR
    } else {
        0
    }
}

/// the [`pf`] bits that the string of an instruction gives to all its properties
fn string_flags(instr_str: &str) -> u32 {
    let mut f = partial_forward_kind(instr_str);
    if is_fma(instr_str) {
        f |= pf::FMA;
    }
    if has(instr_str, "M256") {
        f |= pf::M256;
    }
    if is_folded_shift(instr_str) {
        f |= pf::FOLD_SHIFT;
    }
    f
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

/// `intDividerPort`: the cycles for which a uop of the integer divider blocks its port (one for 8-bit and 16-bit divisors); 0 for all other uops
fn int_div(cfg: &UArchConfig, instr_str: &str, div_cycles: i64) -> i64 {
    let Some(divisor) = instr_str.strip_prefix('I').unwrap_or(instr_str).strip_prefix("DIV (") else { return 0 };
    if div_cycles == 0 || cfg.int_divider_port.is_empty() {
        0
    } else if let &[small, r32, r64] = &cfg.int_divider_port_cycles_by_size[..] {
        // (1: the port is only taken in the cycle of the uop itself)
        let is = |sizes: &[&str]| sizes.iter().any(|p| divisor.starts_with(p));
        (if is(&["R8", "M8", "R16", "M16"]) { small } else if is(&["R32", "M32"]) { r32 } else { r64 }) + 1
    } else if ["R8", "M8", "R16", "M16"].iter().any(|p| divisor.starts_with(p)) {
        1
    } else {
        cfg.int_divider_port_cycles.max(1)
    }
}

/// `vecStoreBudget`: the weight of a uop, and whether it waits for the account
fn budget128(cfg: &UArchConfig, instr: &Instr, p: &crate::model::UopProperties) -> (i64, bool) {
    let &[_, _, load, store, op1, op3, op4, _, op3_256, op4_256] = &cfg.vec_store_budget[..] else { return (0, false) };
    if p.is_load_uop {
        return (load, false);
    }
    if p.is_store_data_uop {
        return (store, false);
    }
    let s = &instr.instr_str;
    let ports = p.possible_ports.as_deref().unwrap_or(&[]);
    // (the 16-bit multipliers do not take part)
    if p.is_store_address_uop || p.div_cycles != 0 || !(s.contains("XMM") || s.contains("YMM")) || ports.is_empty()
        || ports.iter().any(|q| !["0", "1", "5"].contains(&&**q))
        || ["PMULL", "PMULH", "PMADD"].iter().any(|m| s.strip_prefix('V').unwrap_or(s).starts_with(m))
    {
        return (0, false);
    }
    let lat = p.latencies.iter().map(|&(_, l)| l).max().unwrap_or(1);
    // (256-bit operations with latency 1 use the accounts of vecMemBudget)
    match (s.contains("YMM"), lat) {
        (true, ..=1) => (0, false),
        (true, 2..=3) => (op3_256, op3_256 != 0),
        (true, _) => (op4_256, op4_256 != 0),
        (false, ..=1) => (op1, true),
        (false, 2..=3) => (op3, true),
        (false, _) => (op4, true),
    }
}

/// whether a load of the instruction can get some bytes from a store and the others from the cache (`storeForwardPartialDelay`):
/// [`pf::PARTIAL_GPR`], [`pf::PARTIAL_XMM`] or 0
fn partial_forward_kind(s: &str) -> u32 {
    match crate::x64::mem_width(s) {
        Some(128) if has(s, "XMM") && !has(s, "YMM") && !has(s, "ZMM") => pf::PARTIAL_XMM,
        // (F and K: x87 and mask registers)
        Some(16..=64) if !has(s, "MM") && !["MOVSX", "F", "K"].iter().any(|p| s.starts_with(p)) => pf::PARTIAL_GPR,
        _ => 0,
    }
}

/// the first word of a uops.info string ends with ' ' or '_' (e.g. 'SHL (R64, I8)', 'SHL_D1 (R64, 1)')
fn mnemonic_is(s: &str, m: &str) -> bool {
    s.strip_prefix(m).map_or(false, |r| r.starts_with(' ') || r.starts_with('_'))
}

/// `re.match(r'^(SHL|SHR|SAR|SAL|ROL|ROR|SHLX|SHRX|SARX|RORX)[ _]', instrStr)`
fn is_folded_shift(s: &str) -> bool {
    ["SHL", "SHR", "SAR", "SAL", "ROL", "ROR", "SHLX", "SHRX", "SARX", "RORX"].iter().any(|m| mnemonic_is(s, m))
}

/// sets `PropInfo::bypass`: false only if no bypass delay can apply to the uop, whatever wrote its inputs
fn set_bypass(props: &mut [PropInfo], info: &[InstrInfo], in_key_list: &[InKey], keys: &Keys, cfg: &UArchConfig) {
    let fast_add = cfg.fast_add_bypass_delay.is_some_and(|d| d != 0);
    for p in props {
        let i = &info[p.instr as usize];
        let store_data = p.has(pf::STORE_DATA);
        let reads_vec = || {
            in_key_list[p.in_keys.0 as usize..(p.in_keys.0 + p.in_keys.1) as usize]
                .iter()
                .any(|k| k.key == KEY_NONE || keys.info[k.key as usize].has_mm)
        };
        p.bypass = cfg.sha_src_bypass_delay != 0 && i.has(inf::SHA1RNDS4)
            || cfg.vec_bypass_costs.is_some() && i.vec_class.1 != vr::NONE
            || !store_data
                && (cfg.domain_bypass_delay != 0 && i.flags & inf::DOMAINS != 0
                    || !cfg.domain_bypass_delay_map.is_empty() && i.map_domain != 0
                    || cfg.cluster_bypass_delay != 0
                        && !p.has(pf::LOAD)
                        && matches!(i.cluster, CL_IMUL | CL_FMUL | CL_INT | CL_FLOGIC | CL_AES)
                    || cfg.aes_bypass_delay != 0 && i.has(inf::VEC_OP)
                    || fast_add && !i.has(inf::FAST_ADD) && reads_vec());
    }
}

/// whether the instruction string without a leading V begins with one of `prefixes`
fn starts_with_one_of(instr_str: &str, prefixes: &[impl AsRef<str>]) -> bool {
    let s = instr_str.strip_prefix('V').unwrap_or(instr_str);
    prefixes.iter().any(|p| s.starts_with(p.as_ref()))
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

impl Prep {
    /// whether a uop only stands for result slots or lost cycles ([`InstrInfo::has_unqueued_uops`]); `agu_mask`: the load ports
    pub fn is_unqueued(&self, prop: &PropInfo, agu_mask: u32) -> bool {
        self.info[prop.instr as usize].has_unqueued_uops
            && prop.port_mask & agu_mask == 0
            && !(prop.n_ports == 1 && self.ports[prop.port0 as usize] == b'b')
    }

    /// a new `Uop(prop, instrI)` (without `instr_instance`)
    pub fn new_uop(&self, prop: u32) -> SUop {
        SUop {
            prop,
            instr_instance: NONE,
            fused_uop: NONE,
            ren: 0,
            store_buffer_entry: NONE,
            n_in: 0,
            n_out: 0,
            actual_port: NO_PORT,
            eliminated: false,
            mem_renaming_blocked: false,
            renamed_from: NONE,
            forward_fails: false,
            partial_forward: false,
            early_forward: false,
            older_store: NONE,
            queue: super::queue_binding::NO_QUEUE,
            lat_reduced_due_to_fast_ptr_chasing: false,
            folded_in: 0,
            old_dest: NONE,
            ready_for_dispatch: UNSET,
            dispatched: UNSET,
            executed: f64::NAN,
        }
    }

    /// [`LamCounts`] of a laminated uop with the uops `uops`
    pub fn lam_counts(&self, uops: &[SUop]) -> LamCounts {
        let mut c = LamCounts::default();
        for u in uops {
            let prop = &self.props[u.prop as usize];
            c.loads += prop.has(pf::LOAD) as u16;
            c.stores += prop.has(pf::STORE_DATA) as u16;
            c.mem_ops += (prop.port_mask & self.mem_ops_mask != 0) as u16;
            c.takes_vec |= prop.vreg.takes;
        }
        if let Some(prop) = uops.first().map(|u| &self.props[u.prop as usize]).filter(|p| p.has(pf::FIRST) && !p.has(pf::STACK_SYNC)) {
            let info = &self.info[prop.instr as usize];
            c.extra_slots = info.extra_issue_slots as u8;
            c.pair = info.is_unsplit_pair;
        }
        c
    }

    /// [`Holds`] of a fused uop with the uops `uops`: a register of each kind that one of its uops that is not eliminated writes
    pub fn fused_holds(&self, uops: &[SUop]) -> Holds {
        let mut h = Holds::default();
        let mut n = 0;
        let mut load_part = false;
        let mut internal = false;
        for u in uops {
            let prop = &self.props[u.prop as usize];
            h.loads += prop.has(pf::LOAD) as u16;
            h.stores += prop.has(pf::STORE_DATA) as u16;
            // (vecRegMap: also an eliminated move changes the map)
            h.vec |= prop.vreg.changes_map() as u8;
            if u.eliminated {
                continue;
            }
            n += 1;
            load_part |= prop.has(pf::VEC_LOAD_PART);
            internal |= prop.has(pf::VEC_INTERNAL);
            h.vec |= prop.has(pf::WRITES_VEC) as u8;
            h.gpr |= prop.has(pf::WRITES_GPR) as u8;
        }
        if load_part && n == 1 && self.split_load_allocates_reg || internal && self.internal_uop_allocates_reg {
            h.vec = 1;
        }
        h
    }

    /// the templates of the uops of an instance (the structure that `InstrInstance.__init__` creates)
    fn build_templates(&mut self) {
        for ii in 0..self.info.len() {
            let (first_prop, n_props) = (self.info[ii].first_prop, self.info[ii].n_props);
            let (u0, f0, l0) = (idx(self.tmpl_uops.len()), idx(self.tmpl_fused.len()), idx(self.tmpl_lams.len()));
            for p in first_prop..first_prop + n_props {
                let u = self.new_uop(p);
                self.tmpl_uops.push(u);
            }
            let mut uop = 0u32;
            let mut n_fused_total = 0u32;
            let mut n_lams = 0u32;
            let (lam_start, n_lam_groups, fused_start) = self.info[ii].grouping;
            let mut next_fused = fused_start as usize;
            for lg in lam_start..lam_start + n_lam_groups {
                let n_fused_in_lam = self.group_lams[lg as usize] as usize;
                let lam_group = &self.group_fused[next_fused..next_fused + n_fused_in_lam];
                next_fused += n_fused_in_lam;
                let lam = n_lams;
                let first_fused = n_fused_total;
                let lam_first_uop = uop;
                for &n in lam_group {
                    let fused = n_fused_total;
                    let holds = self.fused_holds(&self.tmpl_uops[(u0 + uop) as usize..(u0 + uop + n) as usize]);
                    self.tmpl_fused.push(SFused { first_uop: uop, n_uops: n, laminated_uop: lam, issued: UNSET, retired: UNSET, retire_idx: UNSET, holds });
                    for u in uop..uop + n {
                        self.tmpl_uops[(u0 + u) as usize].fused_uop = fused;
                    }
                    uop += n;
                    n_fused_total += 1;
                }
                let counts = self.lam_counts(&self.tmpl_uops[(u0 + lam_first_uop) as usize..(u0 + uop) as usize]);
                self.max_lam_loads = self.max_lam_loads.max(counts.loads as i64);
                self.max_lam_stores = self.max_lam_stores.max(counts.stores as i64);
                self.tmpl_lams.push(SLam {
                    first_fused_uop: first_fused,
                    n_fused_uops: idx(lam_group.len()),
                    first_uop: lam_first_uop,
                    n_uops: uop - lam_first_uop,
                    added_to_idq: UNSET,
                    uop_source: None,
                    counts,
                });
                n_lams += 1;
            }
            let info = &mut self.info[ii];
            info.tmpl_uops = (u0, n_props);
            info.tmpl_fused = (f0, n_fused_total);
            info.tmpl_lams = (l0, n_lams);
        }
    }

    /// (number of uops, number of output operands) of the uops of one round (without merge and stack-sync uops); a hint for
    /// the capacity of arrays
    pub fn props_per_round(&self) -> (usize, usize) {
        let mut n_uops = 0;
        let mut n_ops = 0;
        for info in &self.info {
            n_uops += info.n_props as usize;
            for p in &self.props[info.first_prop as usize..(info.first_prop + info.n_props) as usize] {
                n_ops += (p.out_keys.1 as usize).max(1);
            }
        }
        (n_uops.max(1), n_ops.max(1))
    }

    /// the address expression `i` (an index from `PropInfo::mem_addr` or `InstrInfo::in_mem0`), if it is not NONE
    #[inline]
    pub fn mem_addr(&self, i: u32) -> Option<&MemAddrInfo> {
        self.mem_addrs.get(i as usize)
    }

    /// `memAddr` of the uop property `prop`, with the register names as written
    pub fn written_mem_addr<'l>(&self, list: &'l InstrList, prop: usize) -> Option<&'l MemAddr> {
        if self.props[prop].mem_addr == NONE {
            return None;
        }
        let instr = self.props[prop].instr as usize;
        let info = &self.info[instr];
        let i = prop as u32 - info.first_prop;
        let instr = &list.instrs[instr];
        // (the properties of an instruction are in the order: uops, merge uops, stack-sync uop)
        let (i, uops) = (i as usize, &instr.uop_properties_list);
        let p = uops.get(i).or_else(|| instr.reg_merge_uop_properties_list.get(i - uops.len()))?;
        p.mem_addr.as_ref()
    }

    pub fn new(list: &InstrList, config: &UArchConfig, uarch: &UArch) -> Result<Prep, SimError> {
        let has_store = list.instrs.iter().any(|i| i.uop_properties_list.iter().any(|p| p.is_store_data_uop));
        let wide_code = !config.access_budget.is_empty() && list.instrs.iter().any(|i| has(&i.instr_str, "ZMM"));
        let all_ports = uarch.all_ports.get(&config.name).ok_or_else(|| invalid("no ports for this configuration"))?;
        let alu_ports = uarch.alu_ports.get(&config.name).ok_or_else(|| invalid("no ALU ports for this configuration"))?;
        check_parameters(config, alu_ports)?;
        let mut ports = Vec::new();
        let mut port_idx = [u8::MAX; 256];
        let mut port_hex = Vec::new();
        for (i, p) in all_ports.iter().enumerate() {
            if p.len() != 1 || i >= 32 {
                return Err(invalid("port names must be single characters"));
            }
            let c = p.as_bytes()[0];
            ports.push(c);
            port_idx[c as usize] = i as u8;
            port_hex.push((c as char).to_digit(16).map_or(-1, |d| d as i64));
        }
        let port_of = |p: &str| -> Result<u8, SimError> {
            let i = if p.len() == 1 { port_idx[p.as_bytes()[0] as usize] } else { u8::MAX };
            if i == u8::MAX {
                Err(invalid(format!("unknown port {p}")))
            } else {
                Ok(i)
            }
        };

        // the ports 0, 1 and 5, as a mask of port indices
        let p015 = b"015".iter().map(|&c| port_idx[c as usize]).filter(|&i| i != u8::MAX).fold(0u32, |m, i| m | 1 << i);

        let mut keys = Keys::new();
        let rsp = keys.intern("RSP");
        let mut props: Vec<PropInfo> = Vec::new();
        let mut info = Vec::new();
        // blockedResources: 'div', 'port' + p, 'storeCommit', and the TP keys
        let store_commit_res = 1 + ports.len();
        let mut tp_res: FxHashMap<&TpKey, usize> = FxHashMap::default();
        let mut n_resources = 1 + store_commit_res;

        let mut port_lists: Vec<u8> = Vec::new();
        let mut group_lams: Vec<u32> = Vec::new();
        let mut group_fused: Vec<u32> = Vec::new();
        let mut in_key_list: Vec<InKey> = Vec::new();
        let mut out_key_list: Vec<OutKey> = Vec::new();
        let mut out_reg_list: Vec<(Key, i64)> = Vec::new();
        let mut in_reg_list: Vec<Key> = Vec::new();
        let mut mem_addrs: Vec<MemAddrInfo> = Vec::new();
        #[allow(clippy::too_many_arguments)]
        let convert = |p: &UopProperties,
                       instr: &Instr,
                       from_string: u32,
                       ii: u32,
                       res: usize,
                       keys: &mut Keys,
                       port_lists: &mut Vec<u8>,
                       in_key_list: &mut Vec<InKey>,
                       out_key_list: &mut Vec<OutKey>,
                       mem_addrs: &mut Vec<MemAddrInfo>|
         -> Result<PropInfo, SimError> {
            let ports_start = idx(port_lists.len());
            let mut mask = 0u32;
            for port in p.possible_ports.iter().flatten() {
                let i = port_of(port)?;
                port_lists.push(i);
                mask |= 1 << i;
            }
            let n_ports = idx(port_lists.len()) - ports_start;
            if n_ports > u8::MAX as u32 {
                return Err(invalid("too many ports"));
            }
            if n_ports == 0 {
                // slotPorts: only for the rank of the uops behind it (portRankWindow)
                for port in instr.slot_ports.iter().flat_map(|s| s.chars()) {
                    mask |= 1 << port_of(&port.to_string())?;
                }
            }
            let port0 = if n_ports > 0 { port_lists[ports_start as usize] } else { 0 };
            let port_list = port_list_of(p.possible_ports.as_deref().unwrap_or(&[]));
            let mut key_of = |op: OpId| -> Result<(bool, Key, bool), SimError> {
                match list.operands.get(op as usize) {
                    Some(Operand::Reg { reg, .. }) => Ok((false, keys.reg(reg), true)),
                    Some(Operand::Flag { flags }) => Ok((false, keys.intern(flags), false)),
                    Some(Operand::Mem { .. }) => Ok((false, KEY_NONE, false)),
                    Some(Operand::Pseudo) => Ok((true, KEY_NONE, false)),
                    None => Err(invalid("operand index out of range")),
                }
            };
            // (the numbers of renamed operands of a uop are stored as u16; a uop of an instruction with many load uops, e.g. WBINVD,
            // has one input operand per load uop, more than 255 on some CPUs; no instruction in the tables has 65535 uops)
            if p.input_operands.len() > u16::MAX as usize || p.output_operands.len() > u16::MAX as usize {
                return Err(invalid("too many operands"));
            }
            let in_start = idx(in_key_list.len());
            for &op in &p.input_operands {
                let (is_pseudo, key, _) = key_of(op)?;
                in_key_list.push(InKey { op, is_pseudo, key });
            }
            // isinstance(inp, RegOperand) and all(getattr(o, 'reg', None) != inp.reg for o in prop.outputOperands)
            let mut src_only_in = 0u32;
            for (i, &op) in p.input_operands.iter().enumerate().take(32) {
                if let Some(Operand::Reg { reg, .. }) = list.operands.get(op as usize) {
                    let is_output = p
                        .output_operands
                        .iter()
                        .any(|&o| matches!(list.operands.get(o as usize), Some(Operand::Reg { reg: r, .. }) if r == reg));
                    if !is_output {
                        src_only_in |= 1 << i;
                    }
                }
            }
            let out_start = idx(out_key_list.len());
            let mut reg_files = 0;
            for &op in &p.output_operands {
                if let Some(Operand::Reg { reg, .. }) = list.operands.get(op as usize) {
                    reg_files |= reg_file_kind(reg);
                }
                let (is_pseudo, key, is_reg) = key_of(op)?;
                let lat = p.latencies.iter().find(|(o, _)| *o == op).map_or(1, |(_, l)| *l);
                out_key_list.push(OutKey { op, is_pseudo, key, is_reg, lat });
            }
            // wbConflictPorts: the result cycle from the static latencies (all of them, or those of the GPR outputs)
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
            let mem_addr = match &p.mem_addr {
                Some(m) => {
                    mem_addrs.push(mem_addr_info(keys, m, list.displacement(ii as usize, m)));
                    idx(mem_addrs.len()) - 1
                }
                None => NONE,
            };
            // (the operands of this instruction: `list.operands` holds those of the whole loop)
            let is_vec = |&o: &OpId| matches!(list.operands.get(o as usize), Some(Operand::Reg { reg, .. }) if reg_file_kind(reg) == pf::WRITES_VEC);
            let vec_part = (config.split_load_allocates_reg || config.internal_uop_allocates_reg)
                && reg_files == 0
                && n_ports > 0
                && !(p.is_store_address_uop || p.is_store_data_uop)
                && (instr.output_reg_operands.iter().any(is_vec) || instr.input_reg_operands.iter().any(is_vec));
            let early = config.store_forward_early && p.is_load_uop && instr.output_mem_operands.is_empty();
            let vec_load_part = vec_part && p.is_load_uop;
            let vec_internal = vec_part
                && !p.is_load_uop
                && !p.output_operands.iter().any(|&o| matches!(list.operands.get(o as usize), Some(Operand::Flag { .. } | Operand::Reg { .. })));
            let mut flags = 0;
            for (b, f) in [
                (vec_load_part, pf::VEC_LOAD_PART),
                (early && !is_vec_op(&instr.instr_str) && !instr.instr_str.starts_with("MOVSX"), pf::EARLY_FORWARD),
                (early && instr.uops == 1 && is_vec_op(&instr.instr_str) && !instr.instr_str.contains("YMM"), pf::EARLY_FROM_GPR),
                (vec_internal, pf::VEC_INTERNAL),
                (p.is_load_uop, pf::LOAD),
                (p.is_store_address_uop, pf::STORE_ADDR),
                (p.is_store_data_uop, pf::STORE_DATA),
                (p.is_first_uop_of_instr, pf::FIRST),
                (p.is_last_uop_of_instr, pf::LAST),
                (p.is_reg_merge_uop, pf::REG_MERGE),
                (n_ports > 0, pf::HAS_PORTS),
            ] {
                if b {
                    flags |= f;
                }
            }
            let flags = instr_prop_flags(instr, from_string, flags) | reg_files;
            let only_p015 = mask != 0 && mask & !p015 == 0;
            Ok(PropInfo {
                flags,
                instr: ii,
                port_mask: mask,
                ports_start,
                n_ports: n_ports as u8,
                port0,
                port_list,
                in_keys: (in_start, idx(in_key_list.len()) - in_start),
                src_only_in,
                out_keys: (out_start, idx(out_key_list.len()) - out_start),
                tp_res: res as u32,
                tp: instr.tp.unwrap_or(0.0),
                div_cycles: p.div_cycles,
                int_div: int_div(config, &instr.instr_str, p.div_cycles),
                forward_delay: p.forward_delay,
                forward_fail_delay: p.forward_fail_delay,
                mem_addr,
                wb_lat,
                wb_gpr_lat,
                budget128: if has_store { budget128(config, instr, p) } else { (0, false) },
                bypass: false,
                fold_delay: (config.folded_store_data_delay != 0 && p.is_store_data_uop)
                    || (config.folded_shift_delay != 0
                        && flags & (pf::LOAD | pf::STORE) == 0
                        && (flags & pf::FOLD_SHIFT != 0 || starts_with_one_of(&instr.instr_str, &config.folded_delay_instrs))),
                budget: budget_cost(config, &instr.instr_str, flags, p.div_cycles, wb_lat, only_p015),
                dispatch_effects: (p.is_load_uop && config.load_queue_size != 0)
                    || (p.is_load_uop && config.split_load_cycles != 0 && instr.split_load_pattern.is_some())
                    || (config.folded_shift_port_cycles != 0 && flags & pf::FOLD_SHIFT != 0)
                    || (config.slow_256bit_mem_acc && flags & pf::M256 != 0)
                    || (!config.queue_binding.is_empty() && port_idx[b'd' as usize] != u8::MAX && mask >> port_idx[b'd' as usize] & 1 != 0),
                no_fp_entry: false,
                vreg: vec_reg_use(config, list, instr, p),
                activity: activity_cost(config, &instr.instr_str, || instr.access_width(), p, wide_code),
            })
        };

        // the properties of stack-sync uops: UopProperties(instr, ALUPorts, [RSP], [RSP], {RSP: 1}, isFirstUopOfInstr=True)
        let alu_ports_start = idx(port_lists.len());
        let mut alu_mask = 0;
        for p in alu_ports {
            let i = port_of(p)?;
            port_lists.push(i);
            alu_mask |= 1 << i;
        }
        let n_alu_ports = idx(port_lists.len()) - alu_ports_start;
        if n_alu_ports > u8::MAX as u32 {
            return Err(invalid("too many ports"));
        }
        let alu_port0 = if n_alu_ports > 0 { port_lists[alu_ports_start as usize] } else { 0 };
        let alu_port_list = port_list_of(alu_ports);
        let rsp_in = idx(in_key_list.len());
        in_key_list.push(InKey { op: NONE, is_pseudo: false, key: rsp });
        let rsp_out = idx(out_key_list.len());
        out_key_list.push(OutKey { op: NONE, is_pseudo: false, key: rsp, is_reg: true, lat: 1 });

        let mut tp_key_blocks_port = false;
        for (ii, instr) in list.instrs.iter().enumerate() {
            let n = tp_res.len();
            let res = *tp_res.entry(&instr.tp_key).or_insert_with(|| {
                // blockedResources also holds 'div', 'port' + p and 'storeCommit': a key of sharedThroughputKeys with one of these names is that
                // resource (an instruction string never is)
                if let TpKey::InstrStr(s) = &instr.tp_key {
                    if s == "div" {
                        return RES_DIV;
                    }
                    if s == "storeCommit" {
                        return store_commit_res;
                    }
                    let port = s.strip_prefix("port").filter(|p| p.len() == 1).and_then(|p| ports.iter().position(|&c| c == p.as_bytes()[0]));
                    if let Some(i) = port {
                        tp_key_blocks_port = true;
                        return 1 + i;
                    }
                }
                1 + store_commit_res + n
            });
            n_resources = n_resources.max(res + 1);

            let first_prop = idx(props.len());
            let from_string = string_flags(&instr.instr_str);
            for p in &instr.uop_properties_list {
                props.push(convert(p, instr, from_string, ii as u32, res, &mut keys, &mut port_lists, &mut in_key_list, &mut out_key_list, &mut mem_addrs)?);
            }
            let first_merge_prop = idx(props.len());
            for p in &instr.reg_merge_uop_properties_list {
                props.push(convert(p, instr, from_string, ii as u32, res, &mut keys, &mut port_lists, &mut in_key_list, &mut out_key_list, &mut mem_addrs)?);
            }
            let stack_sync_prop = idx(props.len());
            // (the stack-sync uop writes RSP)
            let mut ss_flags = pf::FIRST | pf::STACK_SYNC | reg_file_kind("RSP");
            if n_alu_ports > 0 {
                ss_flags |= pf::HAS_PORTS;
            }
            let ss_flags = instr_prop_flags(instr, from_string, ss_flags);
            props.push(PropInfo {
                flags: ss_flags,
                instr: ii as u32,
                port_mask: alu_mask,
                ports_start: alu_ports_start,
                n_ports: n_alu_ports as u8,
                port0: alu_port0,
                port_list: alu_port_list,
                in_keys: (rsp_in, 1),
                // (RSP is also the output)
                src_only_in: 0,
                out_keys: (rsp_out, 1),
                tp_res: res as u32,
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
                bypass: false,
                fold_delay: false,
                budget: budget_cost(config, &instr.instr_str, ss_flags, 0, 1, alu_mask != 0 && alu_mask & !p015 == 0),
                dispatch_effects: !config.queue_binding.is_empty(),
                no_fp_entry: false,
                vreg: VecRegUse { dest: NO_VREG, src: NO_VREG, zero: false, internal: 0, takes: false },
                activity: [0, 0],
            });

            let (lam_start, fused_start) = (idx(group_lams.len()), idx(group_fused.len()));
            if !instr.uop_properties_list.is_empty() {
                compute_uop_grouping(instr, &instr.uop_properties_list, config, &mut group_fused, &mut group_lams);
            }
            let grouping = (lam_start, idx(group_lams.len()) - lam_start, fused_start);

            let mut regs = |ops: &[OpId]| -> Result<Vec<(Key, i64, bool, bool)>, SimError> {
                ops.iter()
                    .map(|&op| match list.operands.get(op as usize) {
                        Some(Operand::Reg { reg, is_implicit_stack_operand }) => {
                            let k = keys.reg(reg);
                            Ok((k, reg_size(reg), *is_implicit_stack_operand, crate::x64::is_high8_reg(reg)))
                        }
                        _ => Err(invalid("register operand expected")),
                    })
                    .collect()
            };
            let in_regs = regs(&instr.input_reg_operands)?;
            let out_regs = regs(&instr.output_reg_operands)?;
            let addr_regs = regs(&instr.mem_addr_operands)?;
            let s = instr.instr_str.as_str();
            let av_kind = if has(s, "MOV") && !has(s, "CMOV") {
                AvKind::Copy
            } else if has(s, "ADD") && instr.immediate.is_some() {
                AvKind::Add(instr.immediate.unwrap())
            } else if has(s, "SUB") && instr.immediate.is_some() {
                AvKind::Sub(instr.immediate.unwrap())
            } else if has(s, "INC") {
                AvKind::Inc
            } else if has(s, "DEC") {
                AvKind::Dec
            } else {
                AvKind::Fresh
            };
            // movWidth: re.match(r'MOV \(M(32|64), R(32|64)\)') with equal widths
            let mov_store_width = if s.starts_with("MOV (M32, R32)") {
                Some(32)
            } else if s.starts_with("MOV (M64, R64)") {
                Some(64)
            } else {
                None
            };
            let mov_load_width = if s.starts_with("MOV (R32, M32)") {
                Some(32)
            } else if s.starts_with("MOV (R64, M64)") {
                Some(64)
            } else {
                None
            };
            let in_mem0 = match instr.input_mem_operands.first().map(|&op| list.operands.get(op as usize)) {
                Some(Some(Operand::Mem { mem_addr })) => {
                    mem_addrs.push(mem_addr_info(&mut keys, mem_addr, list.displacement(ii, mem_addr)));
                    idx(mem_addrs.len()) - 1
                }
                Some(_) => return Err(invalid("memory operand expected")),
                None => NONE,
            };
            let requires_extra_entry = match instr.immediate {
                Some(imm) => {
                    !(-(1i64 << 31)..(1i64 << 31)).contains(&imm)
                        || (!(-(1i64 << 15)..(1i64 << 15)).contains(&imm) && !instr.mem_addr_operands.is_empty())
                }
                None => false,
            };
            let mut flags = 0;
            for (b, f) in [
                (instr.macro_fused_with_prev_instr, inf::MACRO_FUSED_PREV),
                (instr.macro_fused_with_next_instr, inf::MACRO_FUSED_NEXT),
                (instr.is_branch_instr, inf::BRANCH),
                (instr.cannot_be_in_dsb_due_to_jcc_erratum, inf::JCC_ERRATUM),
                (instr.lcp_stall, inf::LCP_STALL),
                (instr.complex_decoder, inf::COMPLEX_DECODER),
                (instr.is_last_decoded_instr(), inf::LAST_DECODED),
                (!instr.macro_fusible_with.is_empty(), inf::MACRO_FUSIBLE),
                (
                    !(instr.uops_ms != 0 || !config.lsd_stack_and_high8 && (instr.implicit_rsp_change != 0 || out_regs.iter().any(|r| r.3))),
                    inf::CAN_BE_USED_BY_LSD,
                ),
                (requires_extra_entry, inf::DSB_EXTRA_ENTRY),
                (
                    ["MOV (R64, M64)", "MOV (RAX, M64)", "MOV (R32, M32)", "MOV (EAX, M32)", "MOVSXD (R64, M32)", "POP (R64)"].contains(&s),
                    inf::FAST_PTR_CHASING_SOURCE,
                ),
                (has(s, "I64"), inf::I64),
                (instr.uops == 0, inf::NO_UOPS),
                (out_regs.first().is_some_and(|r| r.1 == 32), inf::OUT_REG0_IS_32),
                (in_regs.iter().chain(addr_regs.iter()).any(|r| r.0 == rsp && !r.2), inf::READS_RSP_EXPLICITLY),
                (out_regs.iter().any(|r| r.0 == rsp), inf::WRITES_RSP),
                (!instr.input_mem_operands.is_empty(), inf::HAS_INPUT_MEM),
                (!instr.output_mem_operands.is_empty(), inf::HAS_OUTPUT_MEM),
            ] {
                if b {
                    flags |= f;
                }
            }
            flags |= vector_domain(s);
            if is_fast_add(s) {
                flags |= inf::FAST_ADD;
            }
            if is_aes(s) {
                flags |= inf::AES;
            }
            if is_vec_op(s) {
                flags |= inf::VEC_OP;
            }
            if s.starts_with("SHA1RNDS4") {
                flags |= inf::SHA1RNDS4;
            }
            let mut map_domain = 0;
            let mut map_delay = [0i64; 3];
            if !config.domain_bypass_delay_map.is_empty() {
                map_domain = flags & inf::DOMAINS;
                if map_domain != 0 && config.scalar_move_int_domain && is_scalar_vec_move(s) {
                    map_domain = inf::DOMAIN_INT;
                }
                if map_domain != 0 {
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
                }
            }
            let mut extra_issue_slots = 0;
            let has_mem = !(instr.input_mem_operands.is_empty() && instr.output_mem_operands.is_empty());
            if config.two_slot_indexed_mem && instr.retire_slots <= 1 && has_mem {
                let is_vector = in_regs.iter().chain(out_regs.iter()).any(|r| keys.info[r.0 as usize].has_mm);
                // MOVZX and 32- and 64-bit MOV only load; MOVSX, MOVSXD and 8- and 16-bit MOV also have the ALU part of a load-op
                let plain_load = instr.output_mem_operands.is_empty()
                    && (s.starts_with("MOVZX") || (s.starts_with("MOV ") || s.starts_with("MOV_")) && !is_narrow_load(s));
                let base_and_index = instr.input_mem_operands.iter().chain(&instr.output_mem_operands).any(|&op| {
                    let given = |r: &Option<String>| r.as_deref().is_some_and(|r| !r.is_empty());
                    matches!(list.operands.get(op as usize), Some(Operand::Mem { mem_addr }) if given(&mem_addr.base) && given(&mem_addr.index))
                });
                let rmw = !instr.input_mem_operands.is_empty() && !instr.output_mem_operands.is_empty();
                let fused = config.two_slot_fused_mem && instr.macro_fused_with_next_instr;
                // (NOP and prefetches with an index are one slot)
                let one_slot = is_vector || plain_load || s.starts_with("NOP") || s.starts_with("PREFETCH");
                extra_issue_slots = i64::from(!one_slot && (base_and_index || rmw || s.starts_with("CMOV") || fused));
            }
            let mut renamer_flags = [KEY_NONE; 2];
            let folded = instr.folded_input_reg.is_some();
            if folded && config.folded_flag_delay != 0 || !folded && config.idiom_writes_flags && instr.uops == 0 {
                for (key, &op) in renamer_flags.iter_mut().zip(&instr.output_flag_operands) {
                    if let Some(Operand::Flag { flags }) = list.operands.get(op as usize) {
                        *key = keys.intern(flags);
                    }
                }
            }
            let out_regs_start = idx(out_reg_list.len());
            out_reg_list.extend(out_regs.iter().map(|r| (r.0, r.1)));
            let in_regs_start = idx(in_reg_list.len());
            in_reg_list.extend(in_regs.iter().map(|r| r.0));
            let vec_class = if config.vec_bypass_costs.is_some() { vec_class(s) } else { (vc::LOAD, vr::NONE) };
            info.push(InstrInfo {
                vec_class,
                vec_out: s.split_once(" (").is_some_and(|(m, ops)| !m.contains("TEST") && ops.starts_with(['X', 'Y', 'Z'])),
                zero_live_in: vec_class.1 != vr::NONE && config.zero_live_in_operands.iter().any(|x| x == bare_mnemonic(s)),
                old_dest_counts: vec_class.1 != vr::NONE && !bare_mnemonic(s).starts_with("BLENDV") && !bare_mnemonic(s).starts_with("PBLENDV"),
                flags,
                len: (instr.opcode.len() / 2) as i64,
                uops_mite: instr.uops_mite,
                uops_ms: instr.uops_ms,
                pos_nominal_opcode: instr.pos_nominal_opcode,
                op_cache_fields: instr.op_cache_fields,
                extra_issue_slots,
                microcode_dispatch: config
                    .microcode_dispatch
                    .iter()
                    .find(|e| e.0.iter().any(|p| s.starts_with(p.as_str())))
                    .map(|e| (e.1, e.2))
                    .unwrap_or_else(|| {
                        // microcodeAlone
                        let (n, width) = (instr.retire_slots, config.microcode_width);
                        if config.microcode_alone && n > config.microcode_ops { ((n + width - 1).div_euclid(width), 0) } else { (0, 0) }
                    }),
                microcode_extra_cycles: config.microcode_extra_cycles.iter().find(|e| s.starts_with(e.0.as_str())).map_or((0, 0), |e| (e.1, e.2)),
                gpr_to_vec: (config.gpr_to_vec_one_per_cycle || config.gpr_to_vec_no_fp_entry) && moves_gpr_to_vec(list, instr),
                has_unqueued_uops: !config.queue_binding.is_empty() && has_unqueued_uops(config, list, instr),
                is_unsplit_pair: config.unsplit_pairs && instr.retire_slots == 2 && instr.uops_ms == 0,
                renamer_flags,
                swaps_names: s.starts_with("XCHG (") && instr.uops == 0 && out_regs.len() == 2,
                op_cache_two_slots: super::op_cache::takes_two_slots(list, instr),
                op_cache_miss_fields: super::op_cache::fields(instr),
                n_available_simple_decoders: instr.n_available_simple_decoders,
                implicit_rsp_change: instr.implicit_rsp_change,
                first_prop,
                n_props: idx(instr.uop_properties_list.len()),
                first_merge_prop,
                n_merge_props: idx(instr.reg_merge_uop_properties_list.len()),
                stack_sync_prop,
                grouping,
                tmpl_uops: (0, 0),
                tmpl_fused: (0, 0),
                tmpl_lams: (0, 0),
                in_reg0: in_regs.first().map(|r| r.0),
                out_regs: (out_regs_start, idx(out_regs.len())),
                in_regs: (in_regs_start, idx(in_regs.len())),
                folded_input_reg: instr.folded_input_reg.as_deref().map(|r| keys.intern(r)),
                stores_plain: mnemonic_is(s, "MOV") || mnemonic_is(s, "PUSH"),
                is_plain_mov: mnemonic_is(s, "MOV") || mnemonic_is(s, "MOVBE") || mnemonic_is(s, "POP") || mnemonic_is(s, "PUSH"),
                mem_width: instr.access_width(),
                renamable_store_width: instr.renamable_store_width(),
                mov_store_width,
                mov_load_width,
                in_mem0,
                av_kind,
                dsb_required_entries: instr.uops_mite.max(1),
                map_domain,
                cluster: cluster(s),
                round: s.strip_prefix('V').unwrap_or(s).starts_with("ROUND"),
                map_delay,
            });
        }
        let mask_of = |names: &[u8]| (0..ports.len()).filter(|&p| names.contains(&ports[p])).fold(0u32, |m, p| m | 1 << p);
        set_bypass(&mut props, &info, &in_key_list, &keys, config);
        let n_gpr_in = |p: &PropInfo| {
            let inputs = &in_key_list[p.in_keys.0 as usize..(p.in_keys.0 + p.in_keys.1) as usize];
            inputs.iter().filter(|k| keys.info[k.key as usize].is_gpr).count() as i64
        };
        let max_gpr_in = props.iter().map(n_gpr_in).max().unwrap_or(0);
        let mut prep = Prep {
            p015,
            // (if no uop waits for an account, the budget changes nothing, except with gprReadPorts: the budget's order of the ports then
            // decides whose registers are read)
            uses_budget: config.vec_mem_budget != 0
                && (config.gpr_read_ports != 0 || props.iter().any(|p| p.budget.waits_for.is_some() || p.budget128.1)),
            uses_activity: props.iter().any(|p| p.activity != [0, 0]),
            group_lams,
            group_fused,
            port_lists,
            in_key_list,
            n_operands: list.operands.len(),
            mem_ops_mask: if config.mem_ops_per_group != 0 { mask_of(config.load_ports.as_bytes()) } else { 0 },
            split_load_allocates_reg: config.split_load_allocates_reg,
            internal_uop_allocates_reg: config.internal_uop_allocates_reg,
            max_lam_loads: 0,
            max_lam_stores: 0,
            max_gpr_in,
            any_microcode_dispatch: info.iter().any(|i| i.microcode_dispatch.0 > 0),
            any_elim_candidate: props.iter().any(|p| p.has(pf::ELIM_CANDIDATE)),
            p0_mask: mask_of(b"0"),
            p01_mask: mask_of(b"01"),
            fp_scheduler_mask: if config.fp_scheduler_size != 0 { mask_of(config.fp_scheduler_ports.as_bytes()) } else { 0 },
            out_key_list,
            out_reg_list,
            in_reg_list,
            mem_addrs,
            keys,
            props,
            info,
            ports,
            port_idx,
            port_hex,
            n_resources,
            store_commit_res,
            store_commit_cycles: list.instrs.iter().map(|i| i.store_commit_cycles).find(|&c| c != 0.0).unwrap_or(0.0),
            tp_key_blocks_port,
            tmpl_uops: Vec::new(),
            tmpl_fused: Vec::new(),
            tmpl_lams: Vec::new(),
        };
        for i in 0..prep.props.len() {
            let p = &prep.props[i];
            let on_fp2 = p.n_ports == 1 && prep.ports[p.port0 as usize] == b'm';
            let no_fp_entry = config.gpr_to_vec_no_fp_entry && on_fp2 && prep.info[p.instr as usize].gpr_to_vec;
            let no_result = !config.queue_binding.is_empty() && prep.is_unqueued(p, 0);
            let p = &mut prep.props[i];
            p.no_fp_entry = no_fp_entry;
            if no_result {
                (p.wb_lat, p.wb_gpr_lat) = (NO_WB, NO_WB);
            }
        }
        prep.build_templates();
        Ok(prep)
    }
}

#[cfg(test)]
mod tests {
    use super::{activity_cost, starts_with_one_of, uses_fma_unit, vec_reg_number, UopProperties, NO_VREG};
    use super::{bare_mnemonic, cluster, int_div, is_narrow_load, partial_forward_kind, vec_class, MemAddrInfo};
    use super::{inf, is_aes, is_fma, is_scalar_vec_move, is_vec_op, pf, vc, vector_domain, vr, Key};
    use super::{CL_AES, CL_FLOGIC, CL_FMUL, CL_IMUL, CL_INT};
    use crate::config::tests::config_with;
    use crate::x64::mem_width;
    use std::io::{BufRead, BufReader};

    /// `vecBypassCosts`: the column of the result and the row of the uop
    #[test]
    fn classes_of_vector_uops() {
        for (s, class) in [
            ("VPADDD (YMM, YMM, YMM)", (vc::INT, vr::PORT5)),
            ("PSHUFB (XMM, XMM)", (vc::OTHER, vr::PORT5)),
            ("PSRLDQ (XMM, I8)", (vc::OTHER, vr::PORT5)),
            ("PCMPGTQ (XMM, XMM)", (vc::OTHER, vr::PORT5)),
            ("VANDPS (YMM, YMM, YMM)", (vc::OTHER, vr::PORT5)),
            ("MOVQ (XMM, XMM)", (vc::INT, vr::PORT5)),
            ("MOVQ (XMM, R64)", (vc::OTHER, vr::PORT5)),
            ("VFMADD231PS (YMM, YMM, YMM)", (vc::FMA, vr::FP_ADD_MUL)),
            ("ADDSD (XMM, XMM)", (vc::FMA, vr::FP_ADD_MUL)),
            ("CVTDQ2PS (XMM, XMM)", (vc::FMA, vr::FP_OTHER)),
            ("MINPS (XMM, XMM)", (vc::FMA, vr::FP_OTHER)),
            ("PMULLW (XMM, XMM)", (vc::FMA, vr::INT_MUL)),
            ("AESENC (XMM, XMM)", (vc::AES, vr::AES)),
            ("ADD (R64, R64)", (vc::LOAD, vr::NONE)),
        ] {
            assert_eq!(vec_class(s), class, "{s}");
        }
        assert_eq!(bare_mnemonic("VPUNPCKLBW (XMM, XMM, XMM)"), "PUNPCKLBW");
        assert_eq!(bare_mnemonic("MOV_89 (R64, R64)"), "MOV");
    }

    /// `clusterBypassDelay`
    #[test]
    fn units_of_the_cluster_bypass() {
        for (s, unit) in [
            ("PMULLW (XMM, XMM)", CL_IMUL),
            ("VPMADDWD (YMM, YMM, YMM)", CL_IMUL),
            ("VFNMADD213PD (YMM, YMM, YMM)", CL_FMUL),
            ("ROUNDSD (XMM, XMM, I8)", CL_FMUL),
            ("ADDPS (XMM, XMM)", 0),
            ("VPADDD (YMM, YMM, YMM)", CL_INT),
            ("VBLENDVPS (XMM, XMM, XMM, XMM)", CL_INT),
            ("PBLENDVB (XMM, XMM)", CL_FLOGIC),
            ("XORPS (XMM, XMM)", CL_FLOGIC),
            ("PSLLDQ (XMM, I8)", 0),
            ("PSLLQ (XMM, I8)", CL_INT),
            ("AESDEC (XMM, XMM)", CL_AES),
            ("IMUL (R64, R64)", 0),
        ] {
            assert_eq!(cluster(s), unit, "{s}");
        }
    }

    /// `intDividerPort`
    #[test]
    fn port_cycles_of_the_integer_divider() {
        let on = config_with(serde_json::json!({"intDividerPort": "1", "intDividerPortCycles": 2}));
        let off = config_with(serde_json::json!({}));
        for (s, div_cycles, cycles) in [
            ("DIV (R64)", 10, 2),
            ("IDIV (M32)", 6, 2),
            ("DIV (R16)", 6, 1),
            ("IDIV (M8)", 6, 1),
            ("DIV (R64)", 0, 0), // (a uop that does not use the divider)
            ("DIVPS (XMM, XMM)", 3, 0),
        ] {
            assert_eq!(int_div(&on, s, div_cycles), cycles, "{s}");
            assert_eq!(int_div(&off, s, div_cycles), 0, "{s}");
        }
        let by_size = config_with(serde_json::json!({"intDividerPort": "1", "intDividerPortCyclesBySize": [0, 1, 5]}));
        for (s, div_cycles, cycles) in [("DIV (R16)", 6, 1), ("IDIV (M32)", 6, 2), ("DIV (R64)", 10, 6), ("DIV (R64)", 0, 0)] {
            assert_eq!(int_div(&by_size, s, div_cycles), cycles, "{s}");
        }
    }

    /// a uop of the kind 'load', 'store' (its data) or another one, on port 0
    fn uop(kind: &str) -> UopProperties {
        UopProperties {
            possible_ports: Some(vec!["0".into()]),
            input_operands: Vec::new(),
            output_operands: Vec::new(),
            latencies: Vec::new(),
            div_cycles: 0,
            is_load_uop: kind == "load",
            forward_delay: 0,
            forward_fail_delay: 0,
            is_store_address_uop: false,
            mem_addr: None,
            is_store_data_uop: kind == "store",
            is_first_uop_of_instr: true,
            is_last_uop_of_instr: true,
            is_reg_merge_uop: false,
        }
    }

    /// `fmaUnitBudget`, `accessBudget`
    #[test]
    fn weights_of_uops_for_the_budgets() {
        let on = config_with(serde_json::json!({
            "fmaUnitBudget": [10, 100, 7], "accessBudget": [10, 100], "accessWeights": [[1, 2, 3, 4, 5], [6, 7, 8, 9, 10]]
        }));
        let off = config_with(serde_json::json!({}));
        for (s, kind, wide_code, cost) in [
            ("MOV (R64, M64)", "load", false, [7, 2]),
            ("MOVZX (R32, M16)", "load", false, [7, 1]),
            ("VMOVUPS (YMM, M256)", "load", false, [7, 4]),
            ("VMOVUPS (YMM, M256)", "load", true, [7, 9]),
            ("VPBROADCASTD (YMM, M32)", "load", false, [7, 4]), // (the register counts)
            ("PREFETCHT0 (M8)", "load", false, [7, 1]),
            ("MOVQ (M64, XMM)", "store", false, [7, 2]), // (the bytes count)
            ("VMOVUPS (M512, ZMM)", "store", true, [7, 10]),
            ("VFMADD231PS (YMM, YMM, YMM)", "", false, [7, 0]),
            ("ADD (R64, R64)", "", false, [0, 0]),
        ] {
            assert_eq!(activity_cost(&on, s, || mem_width(s), &uop(kind), wide_code), cost, "{s}");
            assert_eq!(activity_cost(&off, s, || mem_width(s), &uop(kind), wide_code), [0, 0], "{s}");
        }
    }

    /// `fmaUnitBudget`
    #[test]
    fn uops_of_the_multiply_add_unit() {
        for (s, uses) in [
            ("MULPS (XMM, XMM)", true),
            ("VPMULLW (YMM, YMM, YMM)", true),
            ("AESENC (XMM, XMM)", true),
            ("PCLMULQDQ (XMM, XMM, I8)", true),
            ("UCOMISD (XMM, XMM)", false),
            ("PADDD (XMM, XMM)", false),
            ("IMUL (R64, R64)", false),
        ] {
            assert_eq!(uses_fma_unit(s, &uop("")), uses, "{s}");
            assert!(!uses_fma_unit(s, &uop("load")), "{s}");
        }
        assert!(!uses_fma_unit("DIVPS (XMM, XMM)", &UopProperties { div_cycles: 3, ..uop("") }));
    }

    #[test]
    fn names_of_registers_and_instructions() {
        for (reg, number) in [("XMM0", 0), ("YMM15", 15), ("ZMM31", 31), ("MM1", 33), ("MM7", 39), ("RAX", NO_VREG), ("K1", NO_VREG)] {
            assert_eq!(vec_reg_number(reg), number, "{reg}");
        }
        // foldedDelayInstrs, gprToVecOnePerCycle
        assert!(starts_with_one_of("VMOVD (XMM, R32)", &["MOVQ ", "MOVD "]));
        assert!(!starts_with_one_of("MOVDQA (XMM, XMM)", &["MOVQ ", "MOVD "]));
    }

    /// `storeForwardPartialDelay`
    #[test]
    fn loads_that_a_narrower_store_can_serve_in_part() {
        for (s, kind) in [
            ("MOV (R64, M64)", pf::PARTIAL_GPR),
            ("MOVZX (R32, M16)", pf::PARTIAL_GPR),
            ("ADD (R32, M32)", pf::PARTIAL_GPR),
            ("MOVSX (R32, M16)", 0),
            ("MOVZX (R32, M8)", 0),
            ("MOVDQU (XMM, M128)", pf::PARTIAL_XMM),
            ("VMOVDQU (YMM, M256)", 0),
            ("MOVQ (XMM, M64)", 0),
            ("ADD (R64, R64)", 0),
        ] {
            assert_eq!(partial_forward_kind(s), kind, "{s}");
        }
    }

    /// `twoSlotIndexedMem`, `loadQueueHold`
    #[test]
    fn forms_of_loads() {
        assert!(is_narrow_load("MOV (R16, M16)") && is_narrow_load("MOV (R8l, M8)") && !is_narrow_load("MOV (R32, M32)"));
        let address = |base, index, scale, disp| MemAddrInfo { base, index, scale: Some(scale), disp: Some(disp) };
        let r: Option<Key> = Some(1);
        assert!(!address(r, None, 1, 8).is_complex());
        assert!(!address(r, r, 1, 0).is_complex());
        assert!(address(r, r, 1, 8).is_complex());
        assert!(address(None, r, 4, 0).is_complex());
    }

    /// `vector_domain` against the reference's `vectorDomain` for every instruction string of every instruction table
    /// (`tests/vector_domain.txt.gz`: the domain, a tab, the string; written by `tools/export_vector_domains.py`)
    #[test]
    fn vector_domain_is_the_reference_s_for_every_instruction_string() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vector_domain.txt.gz");
        let file = std::fs::File::open(path).expect("crates/wuica-core/tests/vector_domain.txt.gz");
        let mut count = [0usize; 4]; // none, int, fp, xlane
        let mut wrong = Vec::new();
        for line in BufReader::new(flate2::read::GzDecoder::new(file)).lines() {
            let line = line.unwrap();
            let (domain, instr_str) = line.split_once('\t').expect("domain, tab, instruction string");
            let (i, expected) = match domain {
                "-" => (0, 0),
                "int" => (1, inf::DOMAIN_INT),
                "fp" => (2, inf::DOMAIN_FP),
                "xlane" => (3, inf::DOMAIN_XLANE),
                other => panic!("unknown domain {other:?}"),
            };
            count[i] += 1;
            let got = vector_domain(instr_str);
            if got != expected {
                let name = |d: u32| [(inf::DOMAIN_INT, "int"), (inf::DOMAIN_FP, "fp"), (inf::DOMAIN_XLANE, "xlane")].iter().find(|x| x.0 == d).map_or("-", |x| x.1);
                wrong.push(format!("{instr_str}: {} (reference: {domain})", name(got)));
            }
        }
        println!("{} instruction strings: {} without a domain, {} int, {} fp, {} xlane", count.iter().sum::<usize>(), count[0], count[1], count[2], count[3]);
        assert!(wrong.is_empty(), "{} of {} strings differ:\n  {}", wrong.len(), count.iter().sum::<usize>(), wrong.join("\n  "));
        // the file is the whole list (15,990 strings in round 13), and every domain occurs in it
        assert!(count.iter().sum::<usize>() >= 15_990 && count.iter().all(|&n| n > 0), "{count:?}");
    }

    /// `is_aes`, `is_vec_op`, `is_scalar_vec_move` and `is_fma` against the reference's `isAES`, `isVecOp`, `isScalarVecMove` and its
    /// test for an FMA uop (`wbFmaOnly`) for every instruction string of every instruction table (`tests/instr_classes.txt.gz`: 'a'
    /// for an AES round, 'v' for a vector operation, 's' for a scalar move between vector registers, 'f' for an FMA, in this order,
    /// or '-', a tab, the string; written by `tools/export_instr_classes.py`)
    #[test]
    fn the_instruction_classes_are_the_reference_s_for_every_instruction_string() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/instr_classes.txt.gz");
        let file = std::fs::File::open(path).expect("crates/wuica-core/tests/instr_classes.txt.gz");
        let mut n = 0usize;
        let mut count = [0usize; 4]; // AES, vector, scalar move, FMA
        let mut wrong = Vec::new();
        for line in BufReader::new(flate2::read::GzDecoder::new(file)).lines() {
            let line = line.unwrap();
            let (class, instr_str) = line.split_once('\t').expect("class, tab, instruction string");
            assert!(class == "-" || (!class.is_empty() && class.chars().all(|c| "avsf".contains(c))), "unknown class {class:?}");
            let expected = ['a', 'v', 's', 'f'].map(|c| class.contains(c));
            let got = [is_aes(instr_str), is_vec_op(instr_str), is_scalar_vec_move(instr_str), is_fma(instr_str)];
            n += 1;
            for (k, &e) in expected.iter().enumerate() {
                count[k] += e as usize;
            }
            if got != expected {
                wrong.push(format!("{instr_str}: AES, vector, scalar move, FMA {got:?} (reference: {class})"));
            }
        }
        println!("{n} instruction strings: {} AES rounds, {} vector operations, {} scalar moves, {} FMAs", count[0], count[1], count[2], count[3]);
        assert!(wrong.is_empty(), "{} of {n} strings differ:\n  {}", wrong.len(), wrong.join("\n  "));
        // the file is the whole list (15,990 strings in rounds 14 and 15), with every class in it
        assert!(n >= 15_990 && count.iter().all(|&c| c > 0) && count[1] > count[0], "{n} {count:?}");
    }
}
