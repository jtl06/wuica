# The reference in model rounds 7 to 16

What each earlier model round added to the reference and where it is ported, as written at the time. The current reference
(round 17) is described in [DESIGN.md](DESIGN.md#reference). Round 16's was the fork's branch `addr-match` at `cc1d425`: loads find
their store by the canonical address (`119c286`, `aafa9da`, `cc1d425`; [DESIGN.md](DESIGN.md#canonical-addresses-round-16)).

On the branch `model-r7`, the reference is the fork's branch `improve-r7`, with the model at `f4a7868`: the model changes of
round 7 (see docs/ACCURACY.md) on top of `improve-r6` (`21b0b17`), which merged the round-6 model with `crash-fixes`. Its data
and fixtures are exported with `tools/export_all.sh`. The sources in `reference/uiCA/` are still those of `8f24bd3`; the model
changes since then are in `uiCA.py` (`FrontEnd`: `microcodeBusyCycles`; `Renamer`/`Scheduler`: `foldedInputs`,
`getFoldedInputDelay`; load uops: `loadOpForwardDelay`), `microArchConfigs.py` (`microcodeOps`, `microcodeWidth`,
`foldedShiftDelay`, `loadOpForwardDelay`; ADL-P `storeForwardDelay`) and the instruction data (`convertXML.py`: ZEN3
vector-to-GPR moves, `INSTR_CORRECTIONS`).

On the branch `model-r8`, the reference is the fork's branch `improve-r8` (model at `c899be7`: the changes of round 8 on top of
`improve-r7`). New since round 7: `FrontEnd.afterMicrocode` with `microcodeNextEntryOps` (ZEN3: the first op-cache entry after a
microcoded instruction holds at most 4 macro-ops), `rotateCarryRMWForwardDelay` (ICX: store-forwarding delay for the loads of
read-modify-write RCL/RCR) and, in the instruction data, `AMD_NARROW_RMW_MEM_LATENCY` (ZEN3: ADC/SBB on 8/16-bit memory).

On the branch `model-r9`, the reference is the fork's branch `improve-r9` (the changes of round 9 on top of `improve-r8`). New since
round 8, in `instructions.py`: `registerVersions` / `addressLineKey` give the values of the address registers within an iteration
as a version and an offset, and ZEN3's store-line rule `storeLineRestrictedPorts` now compares these instead of the register names.
`splitLoadPatterns` with `splitLoadCycles` (ZEN3 2, ADL-P 3, ICX 2) cover a load that crosses a 64-byte line in some iterations:
where the loop's addresses make this knowable, the load blocks its load port for that many cycles in those iterations
(`Instr.splitLoadPattern`, exported in the instruction fixtures only when set). New in `uiCA.py` is the FP non-scheduling queue
(`fpSchedulerSize` 56 and `fpSchedulerPorts` for ZEN3): at most `fpSchedulerSize` uops for the FP ports wait in the scheduler,
and younger ones wait in order and are not dispatched before they enter the scheduler. Ported in `instr_builder.rs`
(`register_versions`, `address_line_key`, `split_load_patterns`) and `sim/scheduler.rs`.

On the branch `model-r10`, the reference is the fork's branch `improve-r10` (the changes of round 10 on top of `improve-r9`). New
since round 9, in `uiCA.py`: `vectorDomain` and `domainBypassDelay` (ZEN3: 1). When a vector instruction of the integer domain
(P...), the floating-point domain (...PS/PD/SS/SD, FMA) or the lane-crossing domain (VPERM2I128/VPERM2F128) reads a register
written by an instruction of another domain (not a load), it gets the value `domainBypassDelay` cycles later; store-data uops are
exempt. Ported in `sim/prep.rs` (`vector_domain`, the instruction flags `DOMAIN_*`) and `sim/scheduler.rs`
(`get_ready_for_dispatch_cycle`).

On the branch `model-r11`, the reference is the fork's branch `improve-r11` at `5429430` (the changes of round 11 on top of
`improve-r10`; pushed). Every new behavior is a configuration parameter whose default keeps the old one; ZEN3, ICX and ADL-P switch
them on, and the original Intel models are unchanged. New since round 10:
- register files (`vecRegFileSize`, `gprRegFileSize`, `vecRegFreeDelay`, `gprRegFreeDelay`; `ReorderBuffer`): fused uops that write a
  vector or general-purpose register are counted at issue and freed at retirement plus a delay; issue stops when a full group would
  not fit. `sim/frontend.rs` (`RegFiles`, `rob_is_full`, `rob_cycle`; per uop property `pf::WRITES_VEC` / `WRITES_GPR` in `sim/prep.rs`);
- store forwarding (`storeForwardOverlap`, `vectorStoreForwardDelay`, `storeForwardFailInterval`): a load reads from the most recent
  store with the same base, index and scale whose bytes contain the load's first byte. Forwarding fails if the load is wider than
  the rest of the store, and failing loads are serialized through one shared cell (`failSerial`) when their ready cycle is first
  computed. Loads into xmm/ymm get an extra forwarding delay. `sim/renamer.rs` (`StoresByBase`), `sim/mod.rs`
  (`compute_ready_cycle`), `instr_builder.rs` (`compute_uop_properties`);
- branch units and AMD fusion (`branchPorts`, `fusedALUBranchPorts`, `amdBranchFusionRules`; `fusibleMemForm` in `instructions.py`):
  `instr_builder.rs` (`known_instr`, `fusible_mem_form`, `get_instructions`);
- `moveElimBlockedSlots` (`sim/renamer.rs`), `lsdLineDelivery` (`sim/frontend.rs`), `schedulerQueues` and `fastAddBypassDelay`
  (`isFastAdd`; `sim/scheduler.rs`, `sim/prep.rs`);
- in the data (`convertXML.py`): ZEN3's branch unit `q` in `allPorts` (`BR` in `portNames`), memory forms of CMP/TEST and the non-RMW ALU instructions
  marked fusible on AMD, table corrections for ZEN3, ICX and ADL-P (also the keys `lat_SR` and `divC`), and ICX's 512-bit FP
  instructions on ports 0 and 5. The binary tables need no new format: the keys and port strings already exist (`WUICATBL` 1).
The parameters are checked one at a time in `crates/wuica/tests/model_r11.rs`.

On the branch `model-r12`, the reference is the fork's branch `improve-r12` at `aee92a7` (the changes of round 12 on top of
`improve-r11`, model at `377cf6a`). As in round 11, every new behavior is a configuration parameter whose default keeps
the old one; only ZEN3 switches them on. New since round 11:
- `complexAddressLoadDelay` (`computeUopProperties` in `uiCA.py`): a load uop whose address has an index and either a scale above 1
  or a base and a non-zero displacement gets this many cycles more latency on each output. `instr_builder.rs`
  (`compute_uop_properties`), where the load uops are built;
- `sharedThroughputKeys` (`getInstructions` in `instructions.py`): an instruction whose string starts with one of a key's prefixes
  gets the key as its `TPKey` (the last key that matches). The key is a string like an instruction string (`TpKey::InstrStr`); a key
  named 'div' or 'port' + p is the resource of that name in `blockedResources`, as in the reference. `instr_builder.rs`
  (`get_instructions`), `sim/prep.rs` (the resource of a TP key), `sim/scheduler.rs`;
- ZEN3's `schedulerQueues`, a parameter of round 11: four queues of 26 entries (the port code has no limit on the number of queues);
- no change in the data: the instruction tables are identical to those of round 11, and `uarch.json` has the two new fields in every
  configuration and the new values in ZEN3.
The parameters are checked one at a time in `crates/wuica/tests/model_r12.rs` (those of round 11 in `model_r11.rs`).

On the branch `model-r13`, the reference is the fork's branch `improve-r13` at `ba47b19` (the changes of round 13 on top of
`improve-r12`, model at `a28292c`). Round 13 adds no parameter. It corrects two things for ZEN3, both measured with
probe loops on the Ryzen 7 7735U (`docs/ACCURACY.md`, "Round 13"):
- `vectorDomain` (`uiCA.py`), which `domainBypassDelay` reads (ZEN3: 1; 0 in every other configuration, so no other configuration
  can change): `MOVQ` between two vector registers is an integer-domain operation; so are the shuffles, unpacks and immediate blends
  of floating-point vectors listed by mnemonic in `INT_DOMAIN_FP_SHUFFLES` (`SHUFPS`, `SHUFPD`, `UNPCK*PS/PD`, `BLENDPS`, `MOVLHPS`,
  `MOVHLPS`, `MOVSHDUP`, `MOVSLDUP`, `MOVDDUP`, `INSERTPS`, with or without the leading V); `MOVSS` and `MOVSD` between two vector
  registers are floating-point operations. `sim/prep.rs` (`vector_domain`, with the same tests in the same order); its unit test
  compares it with the reference's function on every instruction string of every instruction table
  (`crates/wuica-core/tests/vector_domain.txt.gz`, written by `tools/export_vector_domains.py`);
- the instruction data (`convertXML.py`): the six ZEN3 prefetch forms are one load uop, without the ALU uop they had. No code of the
  port changes for it. Every other table and `uarch.json` are byte-identical to those of round 12.

On the branch `model-r14`, the reference is the fork's branch `improve-r14` at `2af510d` (the changes of round 14 on top of
`improve-r13`, model at `aced137`). Round 14 changes only ICX, with mechanisms measured by probe loops on the Xeon Gold 6314U
(`docs/ACCURACY.md`, "Round 14"). Six new parameters, off by default, and one value:
- `schedulerQueues` for ICX (the parameter of round 11): ALU and vector uops 84, loads and store-address uops 46, store-data uops
  38. Data only;
- `aesBypassDelay` (ICX: 1): an input of a vector uop gets that many cycles when exactly one of producer and consumer is an AES
  round (`AESENC`, `AESDEC` and their `LAST` forms, legacy and VEX), unless the producer is a load uop or the consumer a store-data
  uop. `shaSrcBypassDelay` (ICX: 2): the second source of `SHA1RNDS4` gets that many cycles when its producer is another
  instruction and not a load uop. Both in `Scheduler.getReadyForDispatchCycle`; `sim/scheduler.rs` (`get_ready_for_dispatch_cycle`),
  with the classes of an instruction string in `sim/prep.rs` (`is_aes`, `is_vec_op`; their unit test compares them with the
  reference's `isAES` and `isVecOp` on every instruction string of every table, `crates/wuica-core/tests/instr_classes.txt.gz`,
  written by `tools/export_instr_classes.py`) and the inputs that are not also outputs in `PropInfo::src_only_in`;
- `regLatencyOverrides` (ICX: `SHA1RNDS4 (XMM, XMM, I8)` 6): every register-to-register latency of an instruction string, applied
  to the latency data before the same-register data replace them (`instructions.py`); `instr_builder.rs` (`known_instr`);
- `DSBSets`, `DSBSetWays`, `DSBSetRetain` (ICX: 64, 6, 4): the uop cache holds a loop body per set. A 64-byte block goes to the set
  that the line of its last instruction selects; in a set that needs more entries than `DSBSetWays`, only the first blocks up to
  `DSBSetRetain` entries stay cached, and from the first block that is not cached on, the body is decoded (the model returns to the
  uop cache only at the loop branch). In `FrontEnd.__init__`, for bodies that run from the uop cache (not the loop stream detector,
  not the simple front end); `sim/frontend.rs` (`apply_dsb_sets`).

Every instruction table is byte-identical to round 13's; `uarch.json` differs in the six new keys (in every configuration) and in
ICX's `schedulerQueues`. No configuration other than ICX changes its result.

On the branch `model-r15`, the reference is the fork's branch `improve-r15` at `8b49ef2` (the changes of round 15 on top of
`improve-r14`; the model at `ea69a4a`, `8b49ef2` only adds the entry in `CHANGES.md`). Round 15 adds a configuration, **ADL-E**
(Alder Lake E-cores, Gracemont), and changes ADL-P; both were measured with probe loops on the Core i7-12650H (`docs/ACCURACY.md`,
"Round 15"). ADL-E is a deep copy of ADL-P with Gracemont's back end: 15 ports (`0`-`9`, `A`-`E`; ALU `0 1 5 6`, loads `2 3`, store
address `7 8`, store data `4 9`, vector `A B C`, taken branches `D`), issue width 5, ROB 256, scheduler queues of 44 (ALU), 44
(loads) and 91 (vector) entries, an FP queue of 26 and a vector register file of 189 (parameters of earlier rounds), and an
instruction table whose ports the fork's `convertXML.py` synthesizes (uops.info's ADL-E data has none; `gmPortTable`,
`gmSplitWideAB`, read only there). New parameters, off by default:
- `domainBypassDelayMap` (ADL-E: floating-point to integer 2 after `MULP*`, 0 after `AND*`, `OR*`, `XOR*`, 3 otherwise) with
  `scalarMoveIntDomain` (ADL-E): when a vector instruction of one domain (`vectorDomain`) reads the value of an instruction of
  another, the first entry for the two domains whose prefix starts the producer's mnemonic (without one leading V) adds its cycles;
  not for a load uop as producer or a store-data uop as consumer. With `scalarMoveIntDomain`, `MOVSS` / `MOVSD` between vector
  registers count as integer-domain operations. Separate from `domainBypassDelay` (ZEN3). `sim/prep.rs` (the domain and the
  delays per instruction, `InstrInfo::map_domain` and `map_delay`; `is_scalar_vec_move`), `sim/scheduler.rs`
  (`get_ready_for_dispatch_cycle`);
- `gprVecLatencyOverrides` (ADL-E: `MOVQ`, `MOVD`, `PINSRD`, `PEXTRD`, `CVTSI2SS` and others): the latency between a
  general-purpose register operand and a vector register operand of these instruction strings (the last entry for a string
  counts); `instr_builder.rs`, with `regLatencyOverrides`;
- `gmFlagMerge` (ADL-E: `INC`, `DEC`, `ROL`, `ROR`, `BT`, `CLC`, `STC`, `CMC`, `SAHF`, `ADCX`, `ADOX`): the flags are renamed as one
  unit, so these instructions, where they do not write every status flag, also read the flags they leave and pass them on (1
  cycle); their registers reach the new flag group with their latency to the flags. Their two-uop register forms split into a
  register uop and a flags uop. `instr_builder.rs` (the operands and latencies; the split in `compute_uop_properties`);
- `gmZeroIdiomNoPort` (ADL-E: `XORPS`, `PXOR`, `PSUB*` and their VEX forms): the same-register forms take no port;
  `gmDestFalseDep` (ADL-E: `ROUNDPS`/`PD` and the register-source `VPERMQ` / `VPERMPD`): the destination is also an input, with
  the largest latency into it; `movssMergeLatency` (ADL-E: 1): legacy `MOVSS` / `MOVSD` between registers read their destination
  with that latency (the destination becomes the last input). All in `instr_builder.rs`;
- `wbConflictPorts` (ADL-E `AB`, ADL-P `1`) with `wbFmaOnly`, `wbLatClasses` (ADL-E) and `wbGprOnly` (ADL-P): on these ports a
  uop is not dispatched in a cycle in which its result would arrive in the same cycle as that of an earlier uop of the port; the
  oldest ready uop without a conflict goes instead (from the sorted ready queue, or the divider's). The result cycle is the
  dispatch cycle plus the largest latency of the uop (with `wbGprOnly`: of its general-purpose register results only; a uop
  without one takes part in no conflict). With `wbFmaOnly`, only results of different classes conflict: FMA uops (`VFM*`,
  `VFNM*`) and the others, and with `wbLatClasses` the others split into 1-cycle and longer results. A stack-sync uop has a
  1-cycle result. The claims of earlier cycles are dropped every 64 cycles. `sim/prep.rs` (`PropInfo::wb_lat`, `wb_gpr_lat`;
  `is_fma`), `sim/scheduler.rs` (`dispatch_uops`);
- `portAssignment` `'leastLoaded'` (ADL-E): the least-loaded port at issue, the policy of ZEN3; `sim/scheduler.rs` takes the
  same path.

Where ADL-E needed code beyond the parameters: its `fastAddBypassDelay` is `null` in `uarch.json` (the reference tests it only for
truth), so the field is an `Option` in `config.rs`; `gmPortTable` and `gmSplitWideAB` are kept in the configuration so that it is
written back as read. Everywhere the other configurations are listed by hand, ADL-E is added: the menus and names
(`web/js/archs.js`, `packages/wuica/lib/archs.js`: "Alder Lake E-core", 2021, after ADL-P), the extensions it lacks
(`caveats.js`: AMX, AVX-512, TSX, as ADL-P), llvm-mca's CPU (`web/js/mca.js`: `gracemont`, which uses LLVM's Alder Lake P-core
model), the fuzzers' CPU lists and the tests that count the CPUs (16 now). The accuracy gate has no ADL-E sets (it was not
measured on the gate's random loops).

Every instruction table of round 14 is byte-identical in round 15; ADL-E's table is new, and `uarch.json` differs in the new keys
(in every configuration), the new ADL-E configuration and ADL-P's two write-back values. No configuration other than ADL-E and
ADL-P changes its result.
