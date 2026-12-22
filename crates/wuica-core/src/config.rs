//! Microarchitecture configurations (uiCA's `microArchConfigs.py`), loaded from `data/uarch.json` (made by `tools/export_data.py`).
//! The fields have the meaning of the attributes of uiCA's `MicroArchConfig` with the same (JSON) name.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

/// The number of move-elimination slots: a number or 'unlimited'.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Slots {
    Limited(i64),
    /// the string "unlimited"
    Unlimited(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UArchConfig {
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "XEDName")]
    pub xed_name: String,
    #[serde(rename = "IQWidth")]
    pub iq_width: i64,
    #[serde(rename = "DSBWidth")]
    pub dsb_width: i64,
    #[serde(rename = "IDQWidth")]
    pub idq_width: i64,
    #[serde(rename = "issueWidth")]
    pub issue_width: i64,
    #[serde(rename = "RBWidth")]
    pub rb_width: i64,
    #[serde(rename = "RSWidth")]
    pub rs_width: i64,
    #[serde(rename = "retireWidth")]
    pub retire_width: i64,
    #[serde(rename = "pop5CRequiresComplexDecoder")]
    pub pop5c_requires_complex_decoder: bool,
    #[serde(rename = "macroFusibleInstrCanBeDecodedAsLastInstr")]
    pub macro_fusible_instr_can_be_decoded_as_last_instr: bool,
    #[serde(rename = "branchCanBeLastInstrInCachedBlock")]
    pub branch_can_be_last_instr_in_cached_block: bool,
    #[serde(rename = "both32ByteBlocksMustBeCacheable")]
    pub both_32byte_blocks_must_be_cacheable: bool,
    #[serde(rename = "nDecoders")]
    pub n_decoders: i64,
    #[serde(rename = "preDecodeWidth")]
    pub pre_decode_width: i64,
    /// 16, or 32: the predecoder gets 32-byte blocks (only with a `DSBBlockSize` of 64)
    #[serde(rename = "preDecodeBlockSize")]
    pub pre_decode_block_size: i64,
    #[serde(rename = "predecodeDecodeDelay")]
    pub predecode_decode_delay: i64,
    #[serde(rename = "issueDispatchDelay")]
    pub issue_dispatch_delay: i64,
    #[serde(rename = "DSB_MS_Stall")]
    pub dsb_ms_stall: i64,
    #[serde(rename = "pop5CEndsDecodeGroup")]
    pub pop5c_ends_decode_group: bool,
    #[serde(rename = "high8RenamedSeparately")]
    pub high8_renamed_separately: bool,
    #[serde(rename = "movzxHigh8AliasCanBeEliminated")]
    pub movzx_high8_alias_can_be_eliminated: bool,
    #[serde(rename = "moveEliminationPipelineLength")]
    pub move_elimination_pipeline_length: i64,
    #[serde(rename = "moveEliminationGPRSlots")]
    pub move_elimination_gpr_slots: Slots,
    #[serde(rename = "moveEliminationSIMDSlots")]
    pub move_elimination_simd_slots: Slots,
    #[serde(rename = "moveEliminationGPRAllAliasesMustBeOverwritten")]
    pub move_elimination_gpr_all_aliases_must_be_overwritten: bool,
    #[serde(rename = "LSDEnabled")]
    pub lsd_enabled: bool,
    #[serde(rename = "LSDUnrolling")]
    pub lsd_unrolling: IndexMap<String, u32>,
    #[serde(rename = "fastPointerChasing")]
    pub fast_pointer_chasing: bool,
    #[serde(rename = "slow256BitMemAcc")]
    pub slow_256bit_mem_acc: bool,
    #[serde(rename = "DSBBlockSize")]
    pub dsb_block_size: i64,
    #[serde(rename = "simplePortAssignment")]
    pub simple_port_assignment: bool,
    #[serde(rename = "isAMD")]
    pub is_amd: bool,
    #[serde(rename = "loadPorts")]
    pub load_ports: String,
    #[serde(rename = "storeAddrPorts")]
    pub store_addr_ports: String,
    #[serde(rename = "storeDataPorts")]
    pub store_data_ports: String,
    #[serde(rename = "fusiblePorts")]
    pub fusible_ports: String,
    #[serde(rename = "dividerPort")]
    pub divider_port: String,
    /// if not empty: DIV and IDIV use an integer divider behind this port, which is separate from the divider behind `dividerPort`
    /// (`intDividerPort`)
    #[serde(rename = "intDividerPort", default)]
    pub int_divider_port: String,
    /// cycles for which a uop of the integer divider blocks its port with a 32-bit or 64-bit divisor (`intDividerPortCycles`)
    #[serde(rename = "intDividerPortCycles", default)]
    pub int_divider_port_cycles: i64,
    /// if not empty, instead of `intDividerPortCycles`: these cycles for a divisor of 8 or 16, of 32 and of 64 bits (0: a normal uop); the
    /// uop that uses the divider is then one of the uops of the divider's port (`intDividerPortCyclesBySize`)
    #[serde(rename = "intDividerPortCyclesBySize", default)]
    pub int_divider_port_cycles_by_size: Vec<i64>,
    /// ADC and SBB with a memory destination and a register source: uop 1 adds the loaded value and the register; uop 2 adds the carry and
    /// writes the store data; the uops of the store follow; uop 3 is the last one, has the inputs of uop 2 and writes the flags
    /// (`adcMemLateCarry`)
    #[serde(rename = "adcMemLateCarry", default)]
    pub adc_mem_late_carry: bool,
    #[serde(rename = "loadLatency")]
    pub load_latency: i64,
    #[serde(rename = "portNames")]
    pub port_names: IndexMap<String, String>,
    #[serde(rename = "experimental")]
    pub experimental: bool,
    #[serde(rename = "portAssignment")]
    pub port_assignment: Option<String>,
    #[serde(rename = "renameImmediateFolding")]
    pub rename_immediate_folding: bool,
    #[serde(rename = "takenBranchPort")]
    pub taken_branch_port: Option<String>,
    #[serde(rename = "memoryRenaming")]
    pub memory_renaming: Option<String>,
    #[serde(rename = "memRenamingWidths")]
    pub mem_renaming_widths: Option<Vec<u32>>,
    #[serde(rename = "memRenamingExcluded")]
    pub mem_renaming_excluded: Vec<String>,
    #[serde(rename = "memRenamingFoldedCheck")]
    pub mem_renaming_folded_check: bool,
    #[serde(rename = "storeForwardFailDelay")]
    pub store_forward_fail_delay: i64,
    #[serde(rename = "loadValueNumbering")]
    pub load_value_numbering: bool,
    #[serde(rename = "loadLineSlots")]
    pub load_line_slots: Option<u32>,
    #[serde(rename = "rmwForwardDelayOverride")]
    pub rmw_forward_delay_override: Option<i64>,
    #[serde(rename = "simpleRMWForwardDelay")]
    pub simple_rmw_forward_delay: i64,
    #[serde(rename = "storeForwardDelay")]
    pub store_forward_delay: i64,
    #[serde(rename = "storeLineRestrictedPorts")]
    pub store_line_restricted_ports: String,
    #[serde(rename = "vectorStoreDataPorts")]
    pub vector_store_data_ports: String,
    #[serde(rename = "narrowStorePenalty")]
    pub narrow_store_penalty: i64,
    /// (block size, unit, window, delay): the cycles per iteration in which the stores of a loop leave the store queue
    /// (`storeCommitRule`, see [`crate::store_commit`])
    #[serde(rename = "storeCommitRule", default)]
    pub store_commit_rule: Option<(i64, i64, i64, i64)>,
    /// with `storeCommitRule`: the loads of an iteration need cycles besides those in which a run waits that writes only a part of a unit
    /// (`storeCommitBlocksLoads`)
    #[serde(rename = "storeCommitBlocksLoads", default)]
    pub store_commit_blocks_loads: bool,
    #[serde(rename = "opCacheEntryOps")]
    pub op_cache_entry_ops: i64,
    #[serde(rename = "opCacheMaxFields")]
    pub op_cache_max_fields: i64,
    #[serde(rename = "opCacheEntryFields")]
    pub op_cache_entry_fields: i64,
    /// AMD: the number of sets of the op cache (None or 0: every loop fits; `opCacheSets`, see [`crate::sim`]'s `op_cache`)
    #[serde(rename = "opCacheSets", default)]
    pub op_cache_sets: Option<i64>,
    /// entries per set of the op cache (`opCacheWays`)
    #[serde(rename = "opCacheWays", default = "default_op_cache_ways")]
    pub op_cache_ways: i64,
    /// the number of op-cache entries that are written in an iteration after its first miss (`opCacheFillEntries`)
    #[serde(rename = "opCacheFillEntries", default)]
    pub op_cache_fill_entries: i64,
    /// code that misses the op cache: the instructions (`decodeInstrs`) and the bytes (`decodeBytes`) that are decoded per cycle; an
    /// instruction of more than `decodeLongInstrBytes` bytes is only decoded as the first one of a cycle
    #[serde(rename = "decodeInstrs", default = "default_decode_instrs")]
    pub decode_instrs: i64,
    #[serde(rename = "decodeBytes", default = "default_decode_bytes")]
    pub decode_bytes: i64,
    #[serde(rename = "decodeLongInstrBytes", default = "default_decode_long_instr_bytes")]
    pub decode_long_instr_bytes: i64,
    #[serde(rename = "dataFrom")]
    pub data_from: Option<String>,
    #[serde(rename = "sameRegMoveEliminated")]
    pub same_reg_move_eliminated: bool,
    #[serde(rename = "rmwForwardDelay")]
    pub rmw_forward_delay: i64,
    /// AMD op cache: an instruction with more macro-ops than this (if > 0) is microcoded (`microcodeOps`; 0 in data exported
    /// before the field existed)
    #[serde(rename = "microcodeOps", default)]
    pub microcode_ops: i64,
    /// macro-ops that the microcode sequencer delivers per cycle (`microcodeWidth`)
    #[serde(rename = "microcodeWidth", default)]
    pub microcode_width: i64,
    /// AMD: every instruction with more than `microcodeOps` macro-ops is dispatched alone, `microcodeWidth` macro-ops per cycle, and at
    /// least one cycle lies between two of them (`microcodeAlone`; `microcodeDispatch` has the exceptions)
    #[serde(rename = "microcodeAlone", default)]
    pub microcode_alone: bool,
    /// AMD: microcoded instructions that are dispatched alone: (prefixes of the instruction string, cycles in which only this
    /// instruction is dispatched, dispatch slots that it takes from the next cycle) (`microcodeDispatch`)
    #[serde(rename = "microcodeDispatch", default)]
    pub microcode_dispatch: Vec<(Vec<String>, i64, i64)>,
    /// loops with microcoded instructions that run from the uop cache: a taken branch ends the cycle; the block at its target is read in
    /// the next cycle, never as the second block of the same cycle (`dsbTakenBranchEndsCycle`)
    #[serde(rename = "dsbTakenBranchEndsCycle", default)]
    pub dsb_taken_branch_ends_cycle: bool,
    /// `lsdStackAndHigh8`: if true, the loop stream detector also takes loops with instructions that change RSP implicitly (PUSH, POP)
    /// and loops that write a high 8-bit register (AH); only microcode keeps a loop out of it
    #[serde(rename = "lsdStackAndHigh8", default)]
    pub lsd_stack_and_high8: bool,
    /// `memRenamingNotFromVector`: a load does not get its value at rename from a store that writes (a part of) a vector register
    #[serde(rename = "memRenamingNotFromVector", default)]
    pub mem_renaming_not_from_vector: bool,
    /// `storeForwardEarly`: a forwarded value is ready one cycle before `storeForwardDelay`, unless it goes from a vector store into a
    /// vector register or into a vector operation (a load that is a part of another instruction, or a load of 32 bytes)
    #[serde(rename = "storeForwardEarly", default)]
    pub store_forward_early: bool,
    /// a stored value that the renamer computed (add rax, 1) reaches only a 64-bit MOV, MOVBE or POP by memory renaming
    /// (`memRenamingFoldedOnlyMov`)
    #[serde(rename = "memRenamingFoldedOnlyMov", default)]
    pub mem_renaming_folded_only_mov: bool,
    /// microcoded instructions that hold the front end longer than their uops need: (prefix of the instruction string, extra cycles after
    /// the uop cache, extra cycles after the decoders) (`microcodeExtraCycles`)
    #[serde(rename = "microcodeExtraCycles", default)]
    pub microcode_extra_cycles: Vec<(String, i64, i64)>,
    /// (beginnings of the instruction string, latency, divider cycles): a DIV of these forms whose RDX is the remainder of a DIV of the
    /// same entry, also through register copies (division of a multiword number), has a full-size quotient: its latencies grow by the
    /// second value and it keeps the divider busy for the third (`divCarriedRemainder`)
    #[serde(rename = "divCarriedRemainder", default)]
    pub div_carried_remainder: Vec<(Vec<String>, i64, i64)>,
    /// > 0: at most this many branches are dispatched in one cycle; an instruction and the branch fused with it are one
    /// (`dispatchBranches`)
    #[serde(rename = "dispatchBranches", default)]
    pub dispatch_branches: i64,
    /// the second issue slot of `twoSlotIndexedMem` and `twoSlotFusedMem` is also one in the op-cache entry (`twoSlotOpCache`)
    #[serde(rename = "twoSlotOpCache", default)]
    pub two_slot_op_cache: bool,
    /// `renameImmediateFolding`: additional latency for a shift or rotate that reads a register whose value was computed by the
    /// renamer (`foldedShiftDelay`; 0 in data exported before the field existed)
    #[serde(rename = "foldedShiftDelay", default)]
    pub folded_shift_delay: i64,
    /// beginnings of the instruction strings (without a leading V) of further instructions that get a value computed by the renamer
    /// `foldedShiftDelay` cycles later (`foldedDelayInstrs`)
    #[serde(rename = "foldedDelayInstrs", default)]
    pub folded_delay_instrs: Vec<String>,
    /// the flags of an instruction whose register result the renamer computes (add rax, 1) are ready this many cycles after its input
    /// (`foldedFlagDelay`; 0: the flags are those of the instruction before)
    #[serde(rename = "foldedFlagDelay", default)]
    pub folded_flag_delay: i64,
    /// a store has a value computed by the renamer ready this many cycles later (`foldedStoreDataDelay`)
    #[serde(rename = "foldedStoreDataDelay", default)]
    pub folded_store_data_delay: i64,
    /// the L1 data cache has 16 banks of 4 bytes (address bits 2 to 5) with two reads per cycle each (`loadBanks`; replaces the static
    /// rule of `loadLineSlots`, see bank_limited_loads). 1: the start addresses of all streams have the same alignment (mod 64); 2: loads
    /// with different address registers never share a bank
    #[serde(rename = "loadBanks", default)]
    pub load_banks: u32,
    /// 'movzx r32, r8' from SPL, BPL, SIL, DIL and R12B to R15B is executed (`movzxLow4NotEliminated`)
    #[serde(rename = "movzxLow4NotEliminated", default)]
    pub movzx_low4_not_eliminated: bool,
    /// a compare of a register with an indexed memory operand that is macro-fused with a branch is not unlaminated
    #[serde(rename = "fusedCompareNotUnlaminated", default)]
    pub fused_compare_not_unlaminated: bool,
    /// 'mov r64, imm32' (sign-extended), 'add r64, imm32', 'sub r64, imm32' and 'lea r64, [base+disp32]' are done by the renamer if
    /// -N <= imm < N, and only then (0: 'mov', 'add' and 'sub' never, 'lea' always)
    #[serde(rename = "renamerImmediateLimit", default)]
    pub renamer_immediate_limit: i64,
    /// a 32-bit move or movzx of a register whose value was computed by the renamer ('add rax, 1') is executed
    #[serde(rename = "foldedNarrowMoveExecutes", default)]
    pub folded_narrow_move_executes: bool,
    /// store-forwarding delay for the loads of load-op instructions (other uops, no memory output), `loadOpForwardDelay` (None:
    /// `storeForwardDelay`; also in data exported before the field existed)
    #[serde(rename = "loadOpForwardDelay", default)]
    pub load_op_forward_delay: Option<i64>,
    /// store-forwarding delay for the loads of read-modify-write RCL and RCR, `rotateCarryRMWForwardDelay` (None:
    /// `rmwForwardDelay`; also in data exported before the field existed)
    #[serde(rename = "rotateCarryRMWForwardDelay", default)]
    pub rotate_carry_rmw_forward_delay: Option<i64>,
    /// if > 0: a load that crosses a 64-byte line occupies its load port for this many cycles, where the addresses of the loop make the
    /// crossing knowable (`splitLoadCycles`; 0 in data exported before the field existed)
    #[serde(rename = "splitLoadCycles", default)]
    pub split_load_cycles: i64,
    /// if != 0: the uops dispatched in one cycle read at most this many general-purpose registers from the register file; ports are
    /// served in the order ALU, load, store data, store address, and one whose oldest ready uop does not fit stays idle in this cycle
    /// (`gprReadPorts`). With `vecMemBudget`, the ports are served in the order of the budget. On a port of `wbConflictPorts`, too, the
    /// registers of the oldest ready uop count, whichever uop is dispatched
    #[serde(rename = "gprReadPorts", default)]
    pub gpr_read_ports: i64,
    /// a uop leaves the reorder buffer this many cycles later than its results are ready; a serializing instruction does not wait for this
    /// (`retireDelay`; ICX)
    #[serde(rename = "retireDelay", default)]
    pub retire_delay: i64,
    /// the second uop of a widening multiply (MUL, MULX, one-operand IMUL with one uop on port 1 and one on port 5) computes the high half
    /// from the same operands, with the latency of the high half (`mulHighSecondUop`)
    #[serde(rename = "mulHighSecondUop", default)]
    pub mul_high_second_uop: bool,
    /// the change from the uop cache to the microcode sequencer takes one more cycle if the uop cache was read in an odd number of cycles
    /// since the last microcoded instruction, one of these cycles joined the uops before and after a taken branch, and the last one delivered
    /// more than one uop (`microcodeAfterOddCycles`; ICX)
    #[serde(rename = "microcodeAfterOddCycles", default)]
    pub microcode_after_odd_cycles: bool,
    /// AMD: if > 0, at most this many uops for the ports `fpSchedulerPorts` wait in the FP scheduler; younger ones wait in order in the
    /// non-scheduling queue and are not dispatched before they enter it (`fpSchedulerSize`; 0 in data exported before the field existed)
    #[serde(rename = "fpSchedulerSize", default)]
    pub fp_scheduler_size: i64,
    #[serde(rename = "fpSchedulerPorts", default)]
    pub fp_scheduler_ports: String,
    /// AMD: the two FP schedulers, (ports, entries) of each (`fpSchedulers`; empty: one pool of `fpSchedulerSize`, also in data exported
    /// before the field existed). A uop is bound to a scheduler and to a port when it enters the scheduler: at dispatch by the parity of
    /// its dispatch slot, or later when it leaves the non-scheduling queue
    #[serde(rename = "fpSchedulers", default)]
    pub fp_schedulers: Vec<(String, i64)>,
    /// if > 0: additional latency when a vector instruction reads a value written by an instruction of another vector domain
    /// (integer, floating point, lane-crossing permutes; `domainBypassDelay`, 0 in data exported before the field existed)
    #[serde(rename = "domainBypassDelay", default)]
    pub domain_bypass_delay: i64,
    /// register files (None: no limit): at most this many fused uops that write a vector register (a name with 'MM') are in
    /// flight, from issue until their registers are free again (`vecRegFileSize`; None in data exported before the field existed)
    #[serde(rename = "vecRegFileSize", default)]
    pub vec_reg_file_size: Option<i64>,
    /// the same for general-purpose registers (`gprRegFileSize`)
    #[serde(rename = "gprRegFileSize", default)]
    pub gpr_reg_file_size: Option<i64>,
    /// a vector register freed at retirement can be allocated again this many cycles later (`vecRegFreeDelay`)
    #[serde(rename = "vecRegFreeDelay", default)]
    pub vec_reg_free_delay: i64,
    /// the same for general-purpose registers (`gprRegFreeDelay`)
    #[serde(rename = "gprRegFreeDelay", default)]
    pub gpr_reg_free_delay: i64,
    /// if true: a load whose first byte lies inside an older store with the same base, index and scale but another displacement
    /// reads from that store (a forwarding failure if it is wider than the rest of the store); otherwise such a load is independent
    /// of the store (`storeForwardOverlap`; false in data exported before the field existed)
    #[serde(rename = "storeForwardOverlap", default)]
    pub store_forward_overlap: bool,
    /// a loop that appends to a stream (load, merge into the loaded bytes, store more bytes to the same address, advance by a loaded
    /// amount): the load gets the value of the last such store to its stream, although the distance is unknown (`storeForwardAppend`;
    /// false in data exported before the field existed)
    #[serde(rename = "storeForwardAppend", default)]
    pub store_forward_append: bool,
    /// (xmm, ymm): additional forwarding delay when the load's instruction writes a vector register of at most 128 bits, or a 256-
    /// or 512-bit one (`vectorStoreForwardDelay`; a tuple in the reference, None: no delay)
    #[serde(rename = "vectorStoreForwardDelay", default)]
    pub vector_store_forward_delay: Option<Vec<i64>>,
    /// if > 0: the value of a load whose forwarding fails is ready no earlier than this many cycles after that of the previous such
    /// load (`storeForwardFailInterval`)
    #[serde(rename = "storeForwardFailInterval", default)]
    pub store_forward_fail_interval: i64,
    /// (visible, latency, repeat): if set, a load whose forwarding fails waits until the youngest store that wrote some of its bytes is
    /// written to the cache, and `storeForwardFailInterval` is not used. The stores are written to the cache in program order after they
    /// retire: one per cycle, or two neighbors to one line. A load dispatched `visible` or more cycles after that write takes its normal
    /// latency. The value of one dispatched before is ready `latency` cycles after the write, but no earlier than `repeat` cycles
    /// after it would have been ready without the store, and no earlier than `storeForwardDelay` + `storeForwardFailDelay` cycles after
    /// the data of the store (`storeForwardFailCommit`)
    #[serde(rename = "storeForwardFailCommit", default)]
    pub store_forward_fail_commit: Option<(i64, i64, i64)>,
    /// with `storeForwardFailCommit`: a store that is written to the cache in the cycle in which it retires, because no older store
    /// waits, is written alone (`firstStoreWrittenAlone`)
    #[serde(rename = "firstStoreWrittenAlone", default)]
    pub first_store_written_alone: bool,
    /// with `storeForwardFailCommit`: if set, only this many loads that wait for the same store are repeated when it is written; the values
    /// of the others are ready `repeat` cycles later (`storeForwardFailLoads`)
    #[serde(rename = "storeForwardFailLoads", default)]
    pub store_forward_fail_loads: Option<u32>,
    /// with `storeForwardFailCommit`: if set, a load of 2 to 8 bytes for general-purpose operands (not sign-extending), or of 16 bytes
    /// to an XMM register or operand, gets the bytes of a narrower youngest store that begins at its first byte (with 16 bytes: a store
    /// of at least 4) from the store, and the others from the cache. Its value is ready `storeForwardDelay` plus this many cycles after the
    /// data and address of the store. It waits for a write to the cache only if an older store wrote one of the other bytes: for the
    /// youngest of these stores (`storeForwardPartialDelay`)
    #[serde(rename = "storeForwardPartialDelay", default)]
    pub store_forward_partial_delay: Option<i64>,
    /// if set: a store-data uop can retire this many cycles after its dispatch, at least 1 (else 2, as every uop) (`storeDataFinish`)
    #[serde(rename = "storeDataFinish", default)]
    pub store_data_finish: Option<i64>,
    /// how much later a load has its value if it comes from a store of 32 bytes; the second value of `vectorStoreForwardDelay` is then not
    /// used (`wideStoreForwardDelay`)
    #[serde(rename = "wideStoreForwardDelay", default)]
    pub wide_store_forward_delay: i64,
    /// (block, unit, entries, latency, repeat, partial, visible, linger): if set, a load whose forwarding fails waits until the youngest
    /// store that wrote some of its bytes has entered the write buffer (`sim::write_buffer`); `storeForwardFailInterval` is not used, and
    /// `storeForwardFailCommit` must not be set. A load dispatched `visible` or more cycles after that takes its normal latency. The value
    /// of one dispatched before is ready `latency` cycles after the store has entered the buffer (the second pair of loads that wait for the
    /// same store one cycle later, and so on), but no earlier than `repeat` cycles after it would have been ready without the store, and
    /// `repeat` cycles later each time that its bytes are partly in the cache and partly in the buffer. Instructions that write vector
    /// registers get it later by the first value of `vectorStoreForwardDelay`; that does not delay the retirement of the load.
    /// (`storeWriteBuffer`)
    #[serde(rename = "storeWriteBuffer", default)]
    pub store_write_buffer: Option<(i64, i64, i64, i64, i64, i64, i64, i64)>,
    /// with `storeForwardFailCommit`: a store of more than 8 bytes does not forward to a load that crosses a multiple of 8 bytes, or of the
    /// bytes of the load if they are more, counted from the first byte of the store (`storeForwardWideCross`)
    #[serde(rename = "storeForwardWideCross", default)]
    pub store_forward_wide_cross: bool,
    /// with `storeForwardFailCommit`: the youngest store that wrote a byte of the load is also found behind a younger store to the same
    /// address that wrote none of them (`storeForwardHiddenStores`)
    #[serde(rename = "storeForwardHiddenStores", default)]
    pub store_forward_hidden_stores: bool,
    /// code with ZMM registers: when port 1 is taken from an entry of the port data, the entry keeps its place in the order (else it goes
    /// behind the others, and an instruction of two uops with different ports, as VCVTSI2SD, swaps the parts of its uops)
    /// (`zmmPortsKeepOrder`)
    #[serde(rename = "zmmPortsKeepOrder", default)]
    pub zmm_ports_keep_order: bool,
    /// if set: the ports of conditional and unconditional branches (their uops without a memory port), replacing those of the
    /// instruction data (`branchPorts`)
    #[serde(rename = "branchPorts", default)]
    pub branch_ports: Option<String>,
    /// AMD: if set, a fused pair whose first instruction writes a general-purpose register executes on these ports instead of the
    /// branch's (`fusedALUBranchPorts`)
    #[serde(rename = "fusedALUBranchPorts", default)]
    pub fused_alu_branch_ports: Option<String>,
    /// AMD: the branch-fusion rules for instructions with a memory operand (fusible unless RIP-relative, with an immediate and a
    /// displacement, or longer than 15 bytes with the branch; INC/DEC not with branches on CF); if false, instructions with a memory
    /// operand are not fused (`amdBranchFusionRules`)
    #[serde(rename = "amdBranchFusionRules", default)]
    pub amd_branch_fusion_rules: bool,
    /// positions in the issue (rename) group, counted from 0, in which an eliminable move is not eliminated
    /// (`moveElimBlockedSlots`; empty in data exported before the field existed)
    #[serde(rename = "moveElimBlockedSlots", default)]
    pub move_elim_blocked_slots: Vec<i64>,
    /// if true: the loop stream detector delivers a loop at most one 64-byte line per cycle: the next delivery is no earlier than one
    /// cycle per line that the bytes of the previous one touched (`lsdLineDelivery`)
    #[serde(rename = "lsdLineDelivery", default)]
    pub lsd_line_delivery: bool,
    /// with the ICL port assignment: a uop takes the port of rank r (in the order of the usage) with r = the number of uops with the same
    /// possible ports in the `portRankWindow` issue slots before it + the number of slots before those, all of which count as such uops.
    /// 0: r = the number of uops with the same possible ports issued before it in the cycle, with exceptions for slots 3 and 4
    #[serde(rename = "portRankWindow", default)]
    pub port_rank_window: usize,
    /// with `portRankWindow`: eliminated moves, zero idioms and instructions that the renamer computes count for the rank of the uops
    /// behind them as uops with the ports they would use if they were executed (NOPs do not count)
    #[serde(rename = "portRankEliminated", default)]
    pub port_rank_eliminated: bool,
    /// load buffer and store buffer (None: no limit): every load uop holds an entry of the first and every store one of the second from
    /// issue to retirement; no group is issued while the loads (stores) of the next `issueWidth` uops of the queue do not fit
    #[serde(rename = "loadBufferSize", default)]
    pub load_buffer_size: Option<i64>,
    #[serde(rename = "storeBufferSize", default)]
    pub store_buffer_size: Option<i64>,
    /// a load uop of a vector instruction that is issued on its own (an instruction without micro-fusion, or an unlaminated one)
    /// allocates a vector register for the loaded value (counts toward `vecRegFileSize`)
    #[serde(rename = "splitLoadAllocatesReg", default)]
    pub split_load_allocates_reg: bool,
    /// the same for the other uops of a vector instruction whose result is only used inside the instruction (e.g. the first uop of
    /// VPMULLD, or the two shuffles of VPHADDD)
    #[serde(rename = "internalUopAllocatesReg", default)]
    pub internal_uop_allocates_reg: bool,
    /// the vector register file as a map with reference counts: `vecRegFileSize` includes the 16 architectural registers. Each macro-op with
    /// a vector result takes a register, whether the program sees the result or not; eliminated moves and zeroing idioms take none; a
    /// register is free when the last register name that points to it has been overwritten and the overwriting instruction has
    /// retired (`vecRegMap`; replaces `splitLoadAllocatesReg` and `internalUopAllocatesReg`)
    #[serde(rename = "vecRegMap", default)]
    pub vec_reg_map: bool,
    /// scheduler queues: (ports, size); a uop that waits in the scheduler counts toward the first queue whose ports contain the port
    /// it was assigned at issue, and issue stops when a queue has no room for a full issue group (`schedulerQueues`)
    #[serde(rename = "schedulerQueues", default)]
    pub scheduler_queues: Vec<(String, i64)>,
    /// if != 0: an issue group ends before the instruction with which it would have more than this number of micro-ops for the load
    /// ports (loads and store addresses; a read-modify-write is one; `memOpsPerGroup`)
    #[serde(rename = "memOpsPerGroup", default)]
    pub mem_ops_per_group: i64,
    /// if true: some instructions of one fused micro-op without vector registers take two issue slots, both in the same cycle: those
    /// whose memory operand has a base and an index register, except loads by MOVZX and by 32- or 64-bit MOV, prefetches and NOP;
    /// read-modify-writes; and CMOVcc from memory (`twoSlotIndexedMem`)
    #[serde(rename = "twoSlotIndexedMem", default)]
    pub two_slot_indexed_mem: bool,
    /// if true: `twoSlotIndexedMem` also holds for an instruction that reads memory (any address) and is fused with a branch
    /// (`twoSlotFusedMem`)
    #[serde(rename = "twoSlotFusedMem", default)]
    pub two_slot_fused_mem: bool,
    /// if != 0: the entries of the load queue. A load takes one at issue and frees it `loadQueueHold` cycles after its micro-op was
    /// dispatched to a port (one more for an address that `complexAddressLoadDelay` delays); an issue group with more loads than
    /// free entries waits as a whole (`loadQueueSize`)
    #[serde(rename = "loadQueueSize", default)]
    pub load_queue_size: i64,
    #[serde(rename = "loadQueueHold", default)]
    pub load_queue_hold: i64,
    /// if true: the two micro-ops of an instruction that has exactly two are issued in the same cycle (`unsplitPairs`)
    #[serde(rename = "unsplitPairs", default)]
    pub unsplit_pairs: bool,
    /// AMD: the ALU slots that widening multiplies and moves from vector to general-purpose registers lose (`extraUops`) coincide with those
    /// of the instructions that `microcodeDispatch` dispatches for more than one cycle: one multiply or move for each such cycle
    /// (`aluSlotMicrocodeCovers`)
    #[serde(rename = "aluSlotMicrocodeCovers", default)]
    pub alu_slot_microcode_covers: bool,
    /// AMD, if true: of the moves from a general-purpose to a vector register (MOVD, MOVQ, PINSRx, CVTSI2Sx), only one per cycle is bound to
    /// a queue (`gprToVecOnePerCycle`, with `queueBinding`)
    #[serde(rename = "gprToVecOnePerCycle", default)]
    pub gpr_to_vec_one_per_cycle: bool,
    /// AMD, if true: the uop on FP2 of a move from a general-purpose to a vector register takes the pipe, but no entry in an FP scheduler
    /// (`gprToVecNoFpEntry`)
    #[serde(rename = "gprToVecNoFpEntry", default)]
    pub gpr_to_vec_no_fp_entry: bool,
    /// AMD, if true: an instruction that reads RSP behind PUSH, POP, CALL or RET gets no stack-synchronization uop (`noStackSyncUops`)
    #[serde(rename = "noStackSyncUops", default)]
    pub no_stack_sync_uops: bool,
    /// AMD, if not empty: the integer micro-ops of an issue group are bound to the four queues of `schedulerQueues` together, by the
    /// number of entries that each queue had some cycles earlier, at most one ALU micro-op per queue and cycle; see `sim::queue_binding`
    /// (`queueBinding`: lag in cycles, micro-ops that may wait for a queue before the issue stops, entries of a queue)
    #[serde(rename = "queueBinding", default)]
    pub queue_binding: Vec<i64>,
    /// if not empty: a micro-op whose ports are all load ports gets the one used least so far in its issue group, without regard to
    /// the micro-ops that already wait; this port wins a tie, then the one not used for the longest time (`aguGroupPort`)
    #[serde(rename = "aguGroupPort", default)]
    pub agu_group_port: String,
    /// if > 0: the result of a fast FP add/sub (ADDPS/PD/SS/SD, SUBPS/PD/SS/SD, also VEX) reaches a consumer that is not one of these
    /// this many cycles later (`fastAddBypassDelay`; None in ADL-E, which the reference only tests for truth, like 0)
    #[serde(rename = "fastAddBypassDelay", default)]
    pub fast_add_bypass_delay: Option<i64>,
    /// if != 0: a load whose address has an index with a scale above 1, or a base, an index and a non-zero displacement, takes this
    /// many cycles longer (the load uops of all instructions; `complexAddressLoadDelay`)
    #[serde(rename = "complexAddressLoadDelay", default)]
    pub complex_address_load_delay: i64,
    /// (key, prefixes of instruction strings): an instruction whose string starts with one of a key's prefixes gets that key as its
    /// `TPKey` (the last key that matches), so these instructions share one throughput limit (`sharedThroughputKeys`)
    #[serde(rename = "sharedThroughputKeys", default)]
    pub shared_throughput_keys: Vec<(String, Vec<String>)>,
    /// cycles added to an input of a vector uop when exactly one of producer and consumer is an AES round (AESENC, AESDEC and
    /// their LAST forms; `aesBypassDelay`)
    #[serde(rename = "aesBypassDelay", default)]
    pub aes_bypass_delay: i64,
    /// (instruction string, latency): every register-to-register latency of these forms (`regLatencyOverrides`)
    #[serde(rename = "regLatencyOverrides", default)]
    pub reg_latency_overrides: Vec<(String, i64)>,
    /// cycles added to the second source of SHA1RNDS4 when its producer is another instruction (`shaSrcBypassDelay`)
    #[serde(rename = "shaSrcBypassDelay", default)]
    pub sha_src_bypass_delay: i64,
    /// per-set capacity of the uop cache: the number of sets (None: no limit). A 64-byte block of the loop body goes to the set
    /// its block index selects, and its 6-uop entries count against `DSBSetWays` (`DSBSets`)
    #[serde(rename = "DSBSets", default)]
    pub dsb_sets: Option<i64>,
    /// entries per set of the uop cache (`DSBSetWays`)
    #[serde(rename = "DSBSetWays", default = "default_dsb_set_ways")]
    pub dsb_set_ways: i64,
    /// entries of an overfilled set that stay cached (`DSBSetRetain`)
    #[serde(rename = "DSBSetRetain", default)]
    pub dsb_set_retain: i64,
    /// ((producer domain, consumer domain, producer mnemonic prefix, cycles), ...): additional latency when a vector instruction
    /// of the consumer domain ('int', 'fp', 'xlane'; see `vectorDomain`) reads a value of another producer domain; the first
    /// matching entry applies, the prefix is matched on the first word of the producer's string without one leading 'V' (''
    /// matches every producer); separate from `domainBypassDelay` (`domainBypassDelayMap`)
    #[serde(rename = "domainBypassDelayMap", default)]
    pub domain_bypass_delay_map: Vec<(String, String, String, i64)>,
    /// mnemonics (first word of the instruction string) that, if they do not write every status flag, also read the flags they do
    /// not write and pass them on (latency 1), and whose two-uop register forms split into a register uop and a flags uop
    /// (`gmFlagMerge`)
    #[serde(rename = "gmFlagMerge", default)]
    pub gm_flag_merge: Vec<String>,
    /// mnemonics whose same-register forms take no execution port (`gmZeroIdiomNoPort`)
    #[serde(rename = "gmZeroIdiomNoPort", default)]
    pub gm_zero_idiom_no_port: Vec<String>,
    /// mnemonics or whole instruction strings whose register destination is also an input, with the largest latency into it
    /// (`gmDestFalseDep`)
    #[serde(rename = "gmDestFalseDep", default)]
    pub gm_dest_false_dep: Vec<String>,
    /// if != 0: legacy MOVSS/MOVSD between two vector registers read their destination with this latency (`movssMergeLatency`)
    #[serde(rename = "movssMergeLatency", default)]
    pub movss_merge_latency: i64,
    /// MOVSS/MOVSD between vector registers (legacy and VEX) are integer-domain operations for `domainBypassDelayMap`
    /// (`scalarMoveIntDomain`)
    #[serde(rename = "scalarMoveIntDomain", default)]
    pub scalar_move_int_domain: bool,
    /// ports with write-back conflicts: a uop is not dispatched on such a port in a cycle in which its result would arrive in the
    /// same cycle as that of an earlier uop of the port; the oldest ready uop without a conflict goes instead (`wbConflictPorts`)
    #[serde(rename = "wbConflictPorts", default)]
    pub wb_conflict_ports: String,
    /// cycles that a vector uop waits for values of another unit (`vecBypassCosts`): the largest entry over its inputs, except
    /// general-purpose registers, and the old value of its destination register, in the row of the uop ([`crate::sim::prep::vr`]) and the column of the value
    /// ([`crate::sim::prep::vc`]), counted from the last operand that does not come from memory; a value from memory only waits for its own
    /// entry; a result of the multiply-add unit or an AES round arrives one cycle earlier than its latency says
    #[serde(rename = "vecBypassCosts", default)]
    pub vec_bypass_costs: Option<[[i64; 6]; 7]>,
    /// instructions (first words without a leading V) whose vector source that the code never writes is taken to be set by a zeroing
    /// idiom before it (`zeroLiveInOperands`)
    #[serde(rename = "zeroLiveInOperands", default)]
    pub zero_live_in_operands: Vec<String>,
    /// only results of different classes conflict: FMA (VFM..., VFNM...) and other uops (`wbFmaOnly`)
    #[serde(rename = "wbFmaOnly", default)]
    pub wb_fma_only: bool,
    /// a third class: uops (not FMA) whose result arrives two or more cycles after dispatch (`wbLatClasses`)
    #[serde(rename = "wbLatClasses", default)]
    pub wb_lat_classes: bool,
    /// only uops with a general-purpose register result take part, with the latency of that result (`wbGprOnly`)
    #[serde(rename = "wbGprOnly", default)]
    pub wb_gpr_only: bool,
    /// with `wbGprOnly`: a uop that writes only flags (CMP, TEST) takes part too, with the latency of the flags (`wbFlags`)
    #[serde(rename = "wbFlags", default)]
    pub wb_flags: bool,
    /// a uop with two general-purpose results (MUL, MULX, one-operand IMUL) claims the cycle of the earlier one, not of the later
    /// one (`wbFirstResult`); without `wbGprOnly`: a uop claims the cycle of its earliest result with a latency above 0
    #[serde(rename = "wbFirstResult", default)]
    pub wb_first_result: bool,
    /// with `wbGprOnly`: the uop of the taken branch that closes the loop does not take part (`wbNoLoopBranch`)
    #[serde(rename = "wbNoLoopBranch", default)]
    pub wb_no_loop_branch: bool,
    /// if not empty: [budget, cap, load, store, operation with latency 1, with latency 2 or 3, with a higher latency, largest debt,
    /// 256-bit operation with latency 2 or 3, with a higher latency]. In a loop with a store, vector operations share a budget with
    /// loads and stores: each cycle adds `budget` to an account (at most `cap`); a load, store-data or operation uop subtracts its
    /// weight when it is dispatched, and an operation is only dispatched while the account is above 0. 256-bit operations with
    /// latency 1 use `vecMemBudget` instead (`vecStoreBudget`)
    #[serde(rename = "vecStoreBudget", default)]
    pub vec_store_budget: Vec<i64>,
    /// cycles by which the result of a uop is late if an input crosses between the multipliers (FP operations except additions, and vector
    /// integer multiplications) and the 1-cycle vector units: (1) a 1-cycle operation on port 0 or 1 that reads a result of a
    /// multiplier; (2) an FP operation of the multipliers that reads the result of a 1-cycle integer operation, or of a 1-cycle FP operation
    /// (logic, blend) that ran on port 0 or 1; twice the cycles for ROUND. Shuffles, FP additions and loads do not take part
    /// (`clusterBypassDelay`)
    #[serde(rename = "clusterBypassDelay", default)]
    pub cluster_bypass_delay: i64,
    /// the largest number of unlaminated uops that issue in a cycle (`unlaminatedPerCycle`; 0: no limit)
    #[serde(rename = "unlaminatedPerCycle", default)]
    pub unlaminated_per_cycle: i64,
    /// (instruction string, latency): the latencies between a general-purpose register operand and a vector register operand of
    /// these forms (`gprVecLatencyOverrides`)
    #[serde(rename = "gprVecLatencyOverrides", default)]
    pub gpr_vec_latency_overrides: Vec<(String, i64)>,
    /// memory operands are compared by their address, a sum of register values, not operand by operand (`canonicalAddresses`; see
    /// [`crate::canonical`]). Only the four newest CPUs use it: the 12 original Intel configurations stay as in uiCA.
    #[serde(rename = "canonicalAddresses", default)]
    pub canonical_addresses: bool,
    /// whether memory renaming applies to a load whose store only `canonicalAddresses` finds (`canonicalMatchRenamed`)
    #[serde(rename = "canonicalMatchRenamed", default = "default_true")]
    pub canonical_match_renamed: bool,
    /// the address forms for which memory renaming finds the store: 'all', 'noIndexedRMW' (not a load of a read-modify-write
    /// instruction with an index register) or 'baseDisp' (only a base register and a displacement, in load and store)
    /// (`memRenamingAddressForms`)
    #[serde(rename = "memRenamingAddressForms", default = "default_address_forms")]
    pub mem_renaming_address_forms: String,
    /// memory renaming only finds the last store of a store instruction (`memRenamingLatestStore`)
    #[serde(rename = "memRenamingLatestStore", default)]
    pub mem_renaming_latest_store: bool,
    /// if set: memory renaming only finds a store with at most this many stores between it and the load (`memRenamingMaxStores`)
    #[serde(rename = "memRenamingMaxStores", default)]
    pub mem_renaming_max_stores: Option<u64>,
    /// the three conditions above hold for every renamed load, not only for those whose store only `canonicalAddresses` finds
    /// (`memRenamingRulesForAll`)
    #[serde(rename = "memRenamingRulesForAll", default)]
    pub mem_renaming_rules_for_all: bool,
    /// a register operand that an instruction only writes (according to XED) is not an input if uops.info measured a latency of 0 from
    /// its old value to all outputs, unless the form merges under a mask: POPCNT, LZCNT and TZCNT of 32 and 64 bits, the mask blends
    /// (`zeroLatencyDestNotRead`; ZEN3's table has no such latencies)
    #[serde(rename = "zeroLatencyDestNotRead", default)]
    pub zero_latency_dest_not_read: bool,
    /// `wbConflictPorts`: if set, younger uops of the port overtake a ready uop whose result cycle is taken in at most this many
    /// cycles; after that, the port waits for it (None: no limit; `wbMaxOvertakes`)
    #[serde(rename = "wbMaxOvertakes", default)]
    pub wb_max_overtakes: Option<i64>,
    /// an instruction without a uop that writes flags (SUB or XOR of a register with itself; on ZEN3 also CMP, on ADL-P also CLC) gives them
    /// at once; else a reader waits for the flags of the instruction before it, as in uiCA (`idiomWritesFlags`). For ADD, SUB, INC and DEC
    /// that the renamer computes see `foldedFlagDelay`
    #[serde(rename = "idiomWritesFlags", default)]
    pub idiom_writes_flags: bool,
    /// `fastAddBypassDelay`: if true, a consumer that is not a fast FP add/sub gets all of its inputs that much later when any of its
    /// register inputs was written by one; if false, only the input that the add/sub wrote is late (`fastAddDelaysAllInputs`)
    #[serde(rename = "fastAddDelaysAllInputs", default)]
    pub fast_add_delays_all_inputs: bool,
    /// if > 0: a shift or rotate that reads a register whose value was computed by the renamer (`foldedShiftDelay`) occupies its port
    /// for this many cycles (`foldedShiftPortCycles`)
    #[serde(rename = "foldedShiftPortCycles", default)]
    pub folded_shift_port_cycles: i64,
    /// if > 0: a laminated uop of several fused-domain uops is only issued as one of the first this many entries of the instruction
    /// queue that are issued in a cycle; otherwise it starts the next issue group (`unlaminatedStartEntries`)
    #[serde(rename = "unlaminatedStartEntries", default)]
    pub unlaminated_start_entries: i64,
    /// loads, stores and the uops of the multiply-add unit share a budget: what each cycle adds to the account, the most that it holds,
    /// and what each of these uops takes. A uop of the multiply-add unit is only dispatched if the account holds its weight; loads and
    /// store-data uops take theirs without waiting. Empty: off (`fmaUnitBudget`)
    #[serde(rename = "fmaUnitBudget", default)]
    pub fma_unit_budget: Vec<i64>,
    /// loads and stores share a budget by their width: what each cycle adds to the account, and the most that it holds. A load or
    /// store-data uop is only dispatched while the account is above 0, and takes its weight. Empty: off (`accessBudget`)
    #[serde(rename = "accessBudget", default)]
    pub access_budget: Vec<i64>,
    /// the weights for `accessBudget` of accesses of up to 4, 8, 16, 32 and 64 bytes (a load counts by the vector register that its
    /// instruction uses); in code with 512-bit registers the second list (`accessWeights`)
    #[serde(rename = "accessWeights", default)]
    pub access_weights: Vec<[i64; 5]>,
    /// if > 0: 256-bit operations share a budget with loads and stores. Each cycle adds this to each of two accounts, which hold at
    /// most `vecMemBudgetCap`; a uop that waits for an account is only dispatched while it is above 0, and takes its weight (the
    /// account may become negative; see `Prep`'s `budget_cost`; `vecMemBudget`)
    #[serde(rename = "vecMemBudget", default)]
    pub vec_mem_budget: i64,
    #[serde(rename = "vecMemBudgetCap", default)]
    pub vec_mem_budget_cap: i64,
    /// what a uop takes from the first account without waiting for it: a 256-bit load, a narrower load, a 256-bit store, a narrower
    /// store (their store-data uops; `vecMemWeights`)
    #[serde(rename = "vecMemWeights", default)]
    pub vec_mem_weights: (i64, i64, i64, i64),
    /// what a 256-bit load and a 256-bit store take from the second account, for which they wait (`memBudgetWeights`)
    #[serde(rename = "memBudgetWeights", default)]
    pub mem_budget_weights: (i64, i64),
    /// if set (with `takenBranchPort`): of the loop branches issued in one cycle, the 2nd, 4th, ... use this port if fewer uops wait for
    /// it than for their own (`secondTakenBranchPort`)
    #[serde(rename = "secondTakenBranchPort", default)]
    pub second_taken_branch_port: Option<String>,
    /// if true: two stores at the heads of ports 4 and 9 write to the same line if their addresses, with the offsets that the renamer
    /// knows, are less than 64 bytes apart (e.g. through an index that a folded add advances); if false, only the displacements
    /// are compared, for equal registers (`storePairFoldedOffsets`)
    #[serde(rename = "storePairFoldedOffsets", default)]
    pub store_pair_folded_offsets: bool,
    /// read only by the reference's `convertXML.py`, which synthesizes the ports of the instruction table from these rules (ADL-E;
    /// kept so that a configuration is written back as it was read; `gmPortTable`)
    #[serde(rename = "gmPortTable", default, skip_serializing_if = "Option::is_none")]
    pub gm_port_table: Option<String>,
    /// read only by `convertXML.py`: 256-bit FP forms on both FP ports (ADL-E; `gmSplitWideAB`)
    #[serde(rename = "gmSplitWideAB", default, skip_serializing_if = "Option::is_none")]
    pub gm_split_wide_ab: Option<bool>,
}

fn default_dsb_set_ways() -> i64 {
    6
}

fn default_op_cache_ways() -> i64 {
    8
}

fn default_decode_instrs() -> i64 {
    4
}

fn default_decode_bytes() -> i64 {
    16
}

fn default_decode_long_instr_bytes() -> i64 {
    8
}

fn default_true() -> bool {
    true
}

fn default_address_forms() -> String {
    "all".to_string()
}

impl UArchConfig {
    /// The ports of this microarchitecture (one character each), from `allPorts` in `uarch.json`.
    pub fn ports<'a>(&self, uarch: &'a UArch) -> &'a [String] {
        &uarch.all_ports[&self.name]
    }
}

/// The content of `data/uarch.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UArch {
    /// name of the instruction table (`UArchConfig::name`) -> ports
    #[serde(rename = "allPorts")]
    pub all_ports: IndexMap<String, Vec<String>>,
    /// name of the instruction table -> ports of the ALUs
    #[serde(rename = "ALUPorts")]
    pub alu_ports: IndexMap<String, Vec<String>>,
    /// configuration key (the value of `-arch`, e.g. `SKL` or `CLX_noLSD`) -> configuration; several configurations can share
    /// an instruction table (`name`)
    pub configs: IndexMap<String, UArchConfig>,
}

impl UArch {
    pub fn from_json(json: &str) -> Result<UArch, serde_json::Error> {
        serde_json::from_str(json)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::UArchConfig;
    use serde_json::json;

    /// SKL with only the parameters that all exported data have
    const SKL: &str = r#"{
        "name": "SKL", "XEDName": "SKYLAKE", "IQWidth": 25, "DSBWidth": 6, "IDQWidth": 64, "issueWidth": 4, "RBWidth": 224,
        "RSWidth": 97, "retireWidth": 4, "pop5CRequiresComplexDecoder": true, "macroFusibleInstrCanBeDecodedAsLastInstr": true,
        "branchCanBeLastInstrInCachedBlock": false, "both32ByteBlocksMustBeCacheable": true, "nDecoders": 4, "preDecodeWidth": 5,
        "preDecodeBlockSize": 16, "predecodeDecodeDelay": 3, "issueDispatchDelay": 5, "DSB_MS_Stall": 2, "pop5CEndsDecodeGroup": false,
        "high8RenamedSeparately": true, "movzxHigh8AliasCanBeEliminated": false, "moveEliminationPipelineLength": 2,
        "moveEliminationGPRSlots": 4, "moveEliminationSIMDSlots": 4, "moveEliminationGPRAllAliasesMustBeOverwritten": true,
        "LSDEnabled": false, "LSDUnrolling": {}, "fastPointerChasing": true, "slow256BitMemAcc": false, "DSBBlockSize": 32,
        "simplePortAssignment": false, "isAMD": false, "loadPorts": "23", "storeAddrPorts": "78", "storeDataPorts": "49",
        "fusiblePorts": "237", "dividerPort": "0", "loadLatency": 5, "portNames": {}, "experimental": false, "portAssignment": null,
        "renameImmediateFolding": false, "takenBranchPort": null, "memoryRenaming": null, "memRenamingWidths": null,
        "memRenamingExcluded": [], "memRenamingFoldedCheck": false, "storeForwardFailDelay": 0, "loadValueNumbering": false,
        "loadLineSlots": null, "rmwForwardDelayOverride": null, "simpleRMWForwardDelay": 0, "storeForwardDelay": 4,
        "storeLineRestrictedPorts": "", "vectorStoreDataPorts": "", "narrowStorePenalty": 0, "opCacheEntryOps": 0,
        "opCacheMaxFields": 0, "opCacheEntryFields": 0, "dataFrom": null, "sameRegMoveEliminated": false, "rmwForwardDelay": 4
    }"#;

    /// a configuration with the parameters `set` besides those that all exported data have
    pub(crate) fn config_with(set: serde_json::Value) -> UArchConfig {
        let mut config: serde_json::Value = serde_json::from_str(SKL).unwrap();
        config.as_object_mut().unwrap().extend(set.as_object().unwrap().clone());
        serde_json::from_value(config).unwrap()
    }

    #[test]
    fn a_parameter_that_the_data_do_not_have_is_off() {
        let config = serde_json::to_value(config_with(json!({}))).unwrap();
        let first = json!({
            "memOpsPerGroup": 0, "aguGroupPort": "", "twoSlotIndexedMem": false, "twoSlotFusedMem": false, "twoSlotOpCache": false,
            "unsplitPairs": false, "loadQueueSize": 0, "loadQueueHold": 0, "microcodeDispatch": [], "dispatchBranches": 0,
            "divCarriedRemainder": [], "storeForwardAppend": false, "portRankWindow": 0, "portRankEliminated": false,
            "splitLoadAllocatesReg": false, "internalUopAllocatesReg": false, "loadBufferSize": null, "storeBufferSize": null,
            "gprReadPorts": 0, "wbFlags": false, "wbFirstResult": false, "wbNoLoopBranch": false, "loadBanks": 0,
            "movzxLow4NotEliminated": false, "foldedNarrowMoveExecutes": false, "fusedCompareNotUnlaminated": false,
            "renamerImmediateLimit": 0, "storeForwardFailCommit": null, "firstStoreWrittenAlone": false,
            "storeForwardFailLoads": null, "storeForwardPartialDelay": null, "intDividerPort": "", "intDividerPortCycles": 0,
            "vecStoreBudget": [], "clusterBypassDelay": 0, "unlaminatedPerCycle": 0, "storeCommitBlocksLoads": false,
            "fpSchedulers": [], "vecBypassCosts": null, "zeroLiveInOperands": []
        });
        let second = json!({
            "microcodeAlone": false, "vecRegMap": false, "storeWriteBuffer": null, "wideStoreForwardDelay": 0, "storeDataFinish": null,
            "queueBinding": [], "aluSlotMicrocodeCovers": false, "gprToVecOnePerCycle": false, "gprToVecNoFpEntry": false,
            "idiomWritesFlags": false, "storeForwardWideCross": false, "storeForwardHiddenStores": false, "dsbTakenBranchEndsCycle": false,
            "microcodeExtraCycles": [], "lsdStackAndHigh8": false, "memRenamingNotFromVector": false, "storeForwardEarly": false,
            "foldedDelayInstrs": [], "foldedFlagDelay": 0, "foldedStoreDataDelay": 0, "memRenamingFoldedOnlyMov": false,
            "adcMemLateCarry": false, "fmaUnitBudget": [], "accessBudget": [], "accessWeights": [], "retireDelay": 0,
            "microcodeAfterOddCycles": false, "intDividerPortCyclesBySize": [], "mulHighSecondUop": false,
            "noStackSyncUops": false, "zmmPortsKeepOrder": false
        });
        for (name, value) in first.as_object().unwrap().iter().chain(second.as_object().unwrap()) {
            assert_eq!(config.get(name), Some(value), "{name}");
        }
    }

    #[test]
    fn the_compound_parameters_are_read() {
        let costs = json!([[0, 0, 0, 1, 2, 3], [0, 0, 0, 2, 2, 3], [0, 0, 0, 1, 2, 0], [0, 0, 1, 1, 2, 1], [0, 0, 1, 1, 2, 2], [0, 0, 0, 1, 1, 0], [1, 1, 1, 3, 1, 4]]);
        let config = config_with(json!({
            "fpSchedulers": [["kmo", 32], ["lnp", 32]], "microcodeDispatch": [[["SHLD (R", "SHRD (R"], 1, 1]], "storeForwardFailCommit": [7, 14, 7],
            "divCarriedRemainder": [[["DIV (R64"], 9, 12]], "vecBypassCosts": costs, "zeroLiveInOperands": ["PSADBW"],
            "storeWriteBuffer": [32, 4, 5, 17, 7, 2, 7, 5], "microcodeExtraCycles": [["XCHG (M", 9, 1]], "queueBinding": [3, 3, 24],
            "accessWeights": [[1, 2, 3, 4, 5], [6, 7, 8, 9, 10]],
        }));
        assert_eq!(config.fp_schedulers, [("kmo".to_string(), 32), ("lnp".to_string(), 32)]);
        assert_eq!(config.microcode_dispatch, [(vec!["SHLD (R".to_string(), "SHRD (R".to_string()], 1, 1)]);
        assert_eq!(config.div_carried_remainder, [(vec!["DIV (R64".to_string()], 9, 12)]);
        assert_eq!(config.store_forward_fail_commit, Some((7, 14, 7)));
        assert_eq!(config.vec_bypass_costs.unwrap()[6], [1, 1, 1, 3, 1, 4]);
        assert_eq!(config.zero_live_in_operands, ["PSADBW"]);
        assert_eq!(config.store_write_buffer, Some((32, 4, 5, 17, 7, 2, 7, 5)));
        assert_eq!(config.microcode_extra_cycles, [("XCHG (M".to_string(), 9, 1)]);
        assert_eq!(config.queue_binding, [3, 3, 24]);
        assert_eq!(config.access_weights, [[1, 2, 3, 4, 5], [6, 7, 8, 9, 10]]);
    }
}
