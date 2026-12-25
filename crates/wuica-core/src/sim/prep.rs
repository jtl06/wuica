//! Static data derived from the instructions before the simulation starts: interned rename keys, uop properties with port
//! indices, the grouping of uops into fused and laminated uops (`computeUopGrouping`), and the string tests of the Python code
//! evaluated once per instruction.
//!
//! The simulation loop reads only this compact form (one small struct of plain integers per uop property and per instruction,
//! with the boolean attributes as bits), never the [`crate::model::Instr`] objects, which are only used to build it and for the outputs.
//!
//! This file has the tables themselves and the templates of the instances; [`builder`] fills the tables.

use super::{FxHashMap, Holds, LamCounts, SFused, SLam, SUop, NO_PORT, UNSET};
use super::idx;
use crate::decoded::MemAddr;
use crate::model::{InstrList, OpId};
use crate::substr::has;
use crate::x64::{canonical_reg_cow, is_gp_reg};

mod builder;
mod classes;
mod costs;
mod instr_info;
mod uop_props;

pub(crate) use classes::{domain_index, vc, vr, CL_AES, CL_FLOGIC, CL_FMUL, CL_IMUL, CL_INT};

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
    /// an output operand is a vector register (`'MM' in reg`): counts toward `vecRegFileSize` (see [`super::classes::reg_file_kind`])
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

/// `Scheduler.getBudgetCosts` (`vecMemBudget`): what a uop takes from the two accounts, and the account it waits for (None: it does
/// not wait)
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(crate) struct BudgetCost {
    pub cost: [i64; 2],
    pub waits_for: Option<u8>,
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
    /// [`classes::vec_class`] (without `vecBypassCosts`: not a vector instruction)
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
}
