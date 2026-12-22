# wuica design

## Goal

uiCA's predictions, bit for bit, from a Rust core that runs natively and as WebAssembly in a browser.
"Bit for bit" means that for the same machine code and microarchitecture, wuica gives the same throughput and the same
detailed results (port usage per instruction, bottlenecks, cycle-by-cycle events) as the Python reference.

## Reference

The reference ("oracle") is the Python uiCA of the fork [jtl06/uiCA](https://github.com/jtl06/uiCA). The commit whose model and
data wuica ships is written in one place, the `uica_commit` line of `ci/data-asset.txt` (TODO-R17: name the commit here; the
file still says `cc1d425`, round 16). `wuica --version -json` and `GET /api/version` report this commit, and `docs/PORTING.md`
("The reference") lists the branches it builds on.

History: the first reference was the branch `perf`, commit `8f24bd3`, with the fixes for the inputs on which it raised an
exception, in the branch `crash-fixes` (`docs/DEVIATIONS.md`, `docs/PORTING.md`). `8f24bd3` is improve-r4 `a5ef6c2` plus the
determinism fix `9b69d9d`. The port depends on that fix: before it, the scheduler iterated over a set of objects, so results could
differ between runs. The current fixtures are exported from the shipped reference above.

### Model round 17

ZEN3, ADL-P and ICX change in most parts of the pipeline, ADL-E in one parameter. The reference is the fork's round-17 branch
(TODO-R17: commit of the final Python version). The Rust and the Python were written separately from the same rules
(`docs/PORTING.md`, "Round 17: two programs from one set of rules"); what the round is worth is in `docs/ACCURACY.md`, "Round 17".

Every new parameter is off by default, and `config.rs` has the exact rule of each one. "Fit" marks numbers or rules that reproduce
measurements without a known cause; the others were read from probe loops. A dash: off, or as before.

**Issue, registers and queues**

| Parameter | ZEN3 | ADL-P | ICX | Meaning |
|---|---|---|---|---|
| `memOpsPerGroup` | 3 | - | - | an issue group has at most this many uops for the load ports |
| `twoSlotIndexedMem` | on | - | - | read-modify-writes, CMOVcc from memory and most integer instructions with an indexed address take two issue slots |
| `microcodeAlone`, `microcodeDispatch` | on, list | - | - | microcoded instructions are dispatched alone; the list has the short ones (SHLD, BSF, CMPXCHG, BTS m, DPPS ...) with their cycles and the slots they take from the next cycle |
| `noStackSyncUops` | on | - | - | no stack-synchronization uop behind PUSH, POP, CALL, RET |
| `unlaminatedPerCycle` | - | 2 | - | unlaminated uops issued per cycle |
| `unlaminatedStartEntries` | - | 3 | - | a laminated uop of several fused uops starts in the first three queue entries of its issue group |
| `fusedCompareNotUnlaminated` | - | on | - | a compare with an indexed operand stays one uop if it is fused with a branch |
| `loadQueueSize`, `loadQueueHold` | 44, 9 | - | - | a load holds an entry until 9 cycles after its dispatch |
| `loadBufferSize`, `storeBufferSize` | - | 192, 112 | 128, 72 | loads and stores hold an entry from issue to retirement |
| `vecRegFileSize` | 156 | 292 | 192 | physical vector registers (ZEN3's fits together with `vecRegFreeDelay` 6; ICX's `vecRegFreeDelay` is 7, a fit) |
| `vecRegMap` | on | - | - | the file is a map from names to registers with reference counts; eliminated moves and zeroing idioms take none |
| `splitLoadAllocatesReg`, `internalUopAllocatesReg` | - | on | on | values that only pass between the uops of one instruction take a vector register too |
| `retireDelay` | - | - | 7 | a uop retires this many cycles after its results are ready |
| `storeDataFinish` | 1 | - | - | a store-data uop can retire one cycle after its dispatch |

**What the renamer does by itself**

| Parameter | ZEN3 | ADL-P | ICX | Meaning |
|---|---|---|---|---|
| `renamerImmediateLimit` | - | 1024 | - | MOV, ADD, SUB and LEA of 64 bits with an immediate from -1024 to 1023 need no execution |
| `foldedDelayInstrs`, `foldedStoreDataDelay`, `foldedFlagDelay` | - | list, 1, 1 | - | who gets such a value late (`foldedShiftDelay` for the shifts and the listed instructions, 1 cycle for store data and for the flags of the instruction itself) |
| `foldedNarrowMoveExecutes`, `movzxLow4NotEliminated` | - | on | - | a 32-bit copy of such a value, and MOVZX from SPL ... R15B, are executed |
| `foldedShiftPortCycles` | - | 2 | - | a shift of such a value holds its port for two cycles |
| `idiomWritesFlags` | on | on | on | flags of an instruction without a uop (`xor eax, eax`) are ready at once |
| `zeroLatencyDestNotRead` | table | on | on | POPCNT, LZCNT, TZCNT and the mask blends do not wait for their destination (also ADL-E; ZEN3's table says so itself) |
| `gmZeroIdiomNoPort` | list | - | - | vector zeroing idioms that take no execution port |

**Ports and dispatch**

| Parameter | ZEN3 | ADL-P | ICX | Meaning |
|---|---|---|---|---|
| `queueBinding` | 3, 3, 24 | - | - | the integer uops of a group are bound together to the four queues, by the entries each queue had 3 cycles earlier (`sim/queue_binding.rs`) |
| `aguGroupPort` | `i` | - | - | loads are spread over the load ports within their group only |
| `fusedALUBranchPorts` | `adq` | - | - | a fused ALU-and-branch pair runs on ALU0, or on ALU3 with the second branch unit |
| `gprToVecOnePerCycle`, `gprToVecNoFpEntry` | on | - | - | moves from general-purpose to vector registers: one per cycle, no entry in an FP scheduler |
| `fpSchedulers` | `kmo` 32, `lnp` 32 | - | - | two FP schedulers; a uop goes to one by the parity of its dispatch slot. Uops that waited in the queue in front go to the emptier one (fit) |
| `portRankWindow`, `portRankEliminated` | - | 2, on | 2, on | a uop takes the port of its rank among the like uops of the last issue slots; eliminated ones count |
| `zmmPortsKeepOrder` | - | - | on | the order of the uops of an instruction stays when code with ZMM registers loses port 1 |
| `gprReadPorts` | - | - | 8 | registers read per cycle; a port whose oldest ready uop does not fit stays idle |
| `wbConflictPorts` | `b` | `1` | `015` | two results of one port cannot arrive in the same cycle |
| `wbMaxOvertakes` | 4 | 16 (fit) | 71 | how often younger uops overtake one that waits for a free result cycle |
| `wbFirstResult` | on | on | on | a uop with two results claims the cycle of the earlier one |
| `wbGprOnly`, `wbFlags` | - | on, - | on, on | only results in general-purpose registers count; `wbFlags`: and flags |
| `wbNoLoopBranch` | - | - | on (fit) | the uop with the loop branch does not take part |
| `secondTakenBranchPort` | - | `0` | - | every second loop branch issued in a cycle can use this port |

**Shared units (accounts that each cycle fills)**

| Parameter | ADL-P | ICX | Meaning |
|---|---|---|---|
| `vecMemBudget`, `vecMemBudgetCap`, `vecMemWeights`, `memBudgetWeights` | 327, 500, (100, 50, 65, 40), (100, 120) | - | 256-bit operations with loads and stores (fit) |
| `vecStoreBudget` | ten numbers | - | the same for the other vector operations, in loops with a store (fit) |
| `accessBudget`, `accessWeights` | - | (1000, 5000), two lists | loads and stores by their width; the second list for code with ZMM registers |
| `fmaUnitBudget` | - | 9, 300, 2 | the multiply-add units with loads and stores (fit) |

**Delays between units, dividers, multiplies, microcode**

| Parameter | ZEN3 | ADL-P | ICX | Meaning |
|---|---|---|---|---|
| `vecBypassCosts` | - | - | 7 x 6 | cycles a vector uop waits for a value of another unit; replaces `aesBypassDelay` |
| `clusterBypassDelay` | - | 1 | - | crossing between the multipliers and the 1-cycle units |
| `fastAddDelaysAllInputs`, `aesBypassDelay`, `movssMergeLatency` | - | on, 1, 1 | - | the delay behind a fast FP add holds for all inputs; the one behind an AES round; legacy MOVSS and MOVSD between registers read their destination |
| `zeroLiveInOperands` | - | - | list | PUNPCK* and PSADBW: a source that the loop never writes counts as zeroed before it (a guess about the code in front of the loop) |
| `intDividerPort`, `intDividerPortCycles` | - | `1`, 2 | `1`, by size | the integer divider is a unit of its own (ICX: `intDividerPortCyclesBySize` 0, 0, 1) |
| `divCarriedRemainder` | list | - | - | a DIV whose high half is the remainder of the one before takes longer |
| `mulHighSecondUop`, `adcMemLateCarry` | - | - | on | the high half of a multiply comes from its second uop; ADC and SBB to memory add the carry in a second step |
| `microcodeExtraCycles` | - | list | list | extra cycles of AESKEYGENASSIST and, on ICX, SHA256MSG1/2 and SHA1MSG2 |
| `microcodeAfterOddCycles` | - | - | on | one more cycle to the microcode sequencer in certain loops |
| `sharedThroughputKeys` | as before | SHA rounds | SHA rounds | SHA256RNDS2 and SHA1RNDS4 share one unit |
| `aluSlotMicrocodeCovers` | on (fit) | - | - | ALU slots lost to multiplies and moves coincide with those of microcoded instructions |

**Memory**

| Parameter | ZEN3 | ADL-P | ICX | Meaning |
|---|---|---|---|---|
| `storeForwardFailCommit` | - | 7, 14, 7 | 7, 16, 7 | a load whose forwarding fails waits until its store is written to the cache; stores are written in order after they retire |
| `storeWriteBuffer` | 8 numbers | - | - | the same for ZEN3, whose stores go through a write buffer (`sim/write_buffer.rs`) |
| `storeForwardFailDelay` | 0 | 13 | 13 | the least delay behind the store's data (ZEN3: not needed) |
| `firstStoreWrittenAlone`, `storeForwardFailLoads`, `storeForwardPartialDelay`, `storeForwardWideCross` | - | on, 2, 14, on | - | details of the same: a store that finds the queue empty; loads repeated together; a load that gets part of its bytes from the store; which bytes of a wide store forward |
| `storeForwardHiddenStores` | - | on | on | the store that matters is found behind a younger one to the same address that wrote other bytes |
| `storeForwardAppend` | on | on | - | a loop that appends to a bit or byte stream reads what it wrote last (`sim/store_search.rs`, `Append`) |
| `storeForwardEarly` | - | on | - | a forwarded value is ready one cycle earlier, with exceptions for vectors |
| `wideStoreForwardDelay` | 1 | - | - | one more cycle behind a store of 32 bytes |
| `storeCommitRule`, `storeCommitBlocksLoads` | (32, 4, 5, 4), on | - | - | cycles in which the stores of a loop leave the store queue, and the loads that cannot start in them |
| `storePairFoldedOffsets` | - | on | - | two stores of a cycle are compared by their addresses with the offsets that the renamer knows |
| `loadBanks` | - | 1 | - | 16 banks of 4 bytes, two reads each per cycle; streams are taken to have equal alignment; a gather counts as one load at its base |
| `memRenamingExcluded` | as before | longer list | none | ADC, SBB, CMOVcc and the BMI instructions do not get a stored value at rename |
| `memRenamingFoldedOnlyMov`, `memRenamingNotFromVector` | - | on | none | conditions on the stored value |

**Front end**

| Parameter | ZEN3 | ADL-P | ICX | Meaning |
|---|---|---|---|---|
| `opCacheSets`, `opCacheWays`, `opCacheFillEntries`, `decodeInstrs`, `decodeBytes`, `decodeLongInstrBytes` | 64, 8, 127, 4, 16, 8 | - | - | a loop that does not fit in the op cache |
| `LSDUnrolling` | - | new table | new table | copies of a loop in the loop buffer |
| `lsdStackAndHigh8` | - | on | - | PUSH, POP and writes of AH do not keep a loop out of the loop buffer |
| `dsbTakenBranchEndsCycle` | - | on | - | a taken branch ends the cycle, in loops with microcode |
| `DSBSets`, `DSBSetWays`, `DSBSetRetain`, `IQWidth`, `preDecodeWidth`, `preDecodeBlockSize` | - | 64, 7, 1, 70, 8, 32 | - | the uop cache per set; the predecoder |

Replaced: `microcodeNextEntryOps` is gone; `fpSchedulers` is used instead of ZEN3's `fpSchedulerSize`, `vecBypassCosts` instead
of ICX's `aesBypassDelay`; ZEN3 and ADL-P no longer set `storeForwardFailInterval`, nor ZEN3 `storeLineRestrictedPorts` and
`narrowStorePenalty` (only tests use these two). `twoSlotFusedMem`, `twoSlotOpCache`, `unsplitPairs` and `dispatchBranches` were
tried and not adopted: no configuration sets them.

**Rules without a parameter**, on every CPU:

- **Operands relative to RIP are compared by their real address** (`InstrList::displacement`), in the simulation and in the
  dependency graph. uiCA compares the displacements, so it takes `[rip+0x100]` in two instructions for one address, and a store
  and a load of the same variable, whose displacements differ, for two. A displacement of 0, as in code that is not linked,
  stays one unknown address.
- CALL stores 64 bits, PUSH and POP with 16-bit operands access 16, and POPCNT reads the width of its operand.
- For `loadBanks` and split loads, PUSH, POP, CALL and RET move RSP by a constant.

The first changes the prediction of some code with RIP-relative operands on **the 12 original Intel models** too, and so does a
correction in the tables of ICL, TGL and RKL: RET has no store uop. None of the 7,925 loops of the accuracy gate changes on these
twelve. `docs/DEVIATIONS.md` lists both.

**The tables.**

- ZEN3: MUL, MULX and one-operand IMUL carry `extraUops` `mul`: four uops without inputs that only occupy ALUs. Moves from a
  vector to a general-purpose register carry `move`: a loop loses their ALU uops for as many of them, the first ones, as it has
  such multiplies (both fits; `remove_extra_uops` in `instr_builder.rs`). `nop [m]`, and XOR, SUB and CMP of a 32- or 64-bit
  register with itself, take no uop. XCHG of two such registers takes two slots and swaps the names (`swap_names` in
  `sim/renamer.rs`). Moves from general-purpose to vector registers have a uop on FP2.
- ICX: gathers are not microcoded, indexed read-modify-writes, GPR-vector moves, KMOV and the integer DIV follow measurements,
  ADC and SBB to memory wait 6 cycles for the carry.
- Compared with round 16, 157 instruction forms of ZEN3 differ, 184 of ADL-P and 234 of ICX (TODO-R17: count again with the
  final tables), and the two of RET in ICL, TGL and RKL.

**The op cache** (`sim/op_cache.rs`). An iteration of a loop that does not fit runs from the op cache up to the first entry that
misses, and from the decoders behind it. The point of the first miss follows a pattern over the iterations, which is worked out
before the simulation; the throughput is measured over whole periods of it, and at least 2 periods + 4 iterations are simulated.
The front end creates the first round of a loop in its setup, whether the loop fits or not: the numbers of the uops depend on
that order.

**The store queue** (`store_commit.rs`). One run of stores to an aligned 32-byte block leaves per cycle, and a run that writes
part of a 4-byte unit can wait. The cycles are computed once per loop from the canonical addresses (always with `initPolicy`
`diff` and value numbering) and limit the first store like a throughput of its own; they do not delay its retirement
(`Instr::store_commit_cycles`).

**The accounts** (`budget_cost`, `budget128` and `activity_cost` in `sim/prep.rs`; `sim/scheduler.rs`). Each cycle adds to an
account up to its cap; a uop takes its weight when it is dispatched. A uop that has to wait lets younger ones of its port pass;
only a load or store that waits for `accessBudget` holds its port. `vecMemBudget` also sets the order of the ports: memory
before 0, 1 and 5, each group by the age of the oldest ready uop. It is left out if no uop of the block waits for it. The page
names a hold by `vecMemBudget` for an idle port (`web/js/trace-idle.js`).

### Canonical addresses (round 16)

**A load finds the store it reads from by the address, not by how the address is written.** uiCA matches a load to an earlier store
only if base, index, scale and displacement agree one by one, so `mov rax, [rdi]; add rax, 1; mov [rdi+8], rax; add rdi, 8` has no
chain through memory. Parameters, off by default; the 12 original Intel configurations leave all of them off, on purpose:

| Parameter | ICX | ZEN3 | ADL-P | ADL-E | Meaning |
|---|---|---|---|---|---|
| `canonicalAddresses` | on | on | on | on | loads find their store by the canonical address, in the simulation and in the dependency graph |
| `canonicalMatchRenamed` (default on) | | | | | off: a load that only the canonical address matches is always forwarded, never memory-renamed |
| `memRenamingLatestStore` | | on | on | on | renamed only if the store is the latest execution of its instruction |
| `memRenamingMaxStores` | | 15 | | | renamed only with at most this many other stores in between |
| `memRenamingAddressForms` | | | `'noIndex'` | `'noIndexedRMW'` | renamed only if neither address has an index or is relative to RIP; or not for a read-modify-write with an index (`'baseDisp'`, round 16's value of ADL-P, also asks for a base) |
| `memRenamingRulesForAll` | | on | on | | the three conditions hold for every load, not only for those that the canonical address adds |

ICX has no memory renaming, so its loads are always forwarded.

**The canonical address** (`crates/wuica-core/src/canonical/`, `CanonicalAddresses` in the fork's `utils.py`) is a linear form: symbols
for unknown values with coefficients, plus an offset. Two addresses are the same if the forms are equal. The rules per instruction
(`canonical/rules.rs`): MOV, LEA, ADD, SUB, INC, DEC, zero idioms, 32-bit results, `movsxd`, `cdqe`, `movzx`, `movsx`, MOV of an
immediate to an 8- or 16-bit register, the implicit changes of RSP, and on the models with `loadValueNumbering` a value that is
stored and loaded again. Every other instruction gives its destination a new symbol. Around it: `mem_rename.rs` (the conditions of
memory renaming, for the simulator and the graph), `sim/store_search.rs` (the store to each address, the order of the stores),
`sim/renamer.rs` (`find_store`) and `facile.rs` (the graph runs 8 rounds instead of 2 before it reads the writes, and an edge
names how many iterations back its store is).

How the port differs from the reference without changing a result:
- *Terms* are nodes of a shared binary trie, so that equal sets have equal numbers (`canonical/terms.rs`). The reference compares sorted
  tuples; a pointer to which a new unknown value is added in every iteration makes those as long as the simulation.
- *Offsets* are unbounded in the reference and are reduced only where an address is formed (modulo 2^64) and where a constant is
  truncated (modulo 2^32); a doubling loop makes them thousands of digits long. The unreduced value is visible: it is part of the
  key of `movzx`, `movsx` and of the 8- and 16-bit constants. The port keeps two residues, modulo 2^64 and modulo the prime
  2^64 - 1469 (`canonical/offset.rs`). They are exact for sums and products; two different offsets compare equal only if
  their difference is a multiple of the product of the moduli, which is about 2^128. That is the one place where equality with the
  reference is not a proof for every input: it would take register values that differ by such a multiple.
- *Only values that can reach an address are followed*: a backward pass over the block finds, for each instruction, the registers whose
  value is needed afterwards. A stored value is followed only if a load whose value is needed has the same width and may read that
  address. In most blocks most instructions then have no effect.
- *The store table* groups addresses by 64-byte line (`canonical/lines.rs`), 8 bytes per entry and its value. Entries never expire, as
  in the reference: a load finds a store however long ago it was.
- *Positions in the code* are counted from the start of the block instead of from the alignment offset: only differences of code
  addresses are visible.

Python's dictionary order does not matter in this change: its dictionaries are looked up and never iterated, except where the
result is sorted (the terms) or a maximum over unique store numbers. The numbers of the symbols are only compared for equality.

One property of the reference that looks like a mistake is copied. When the operand-by-operand comparison and the canonical address
find the same store, the reference keeps the distance between the two addresses from the operand-by-operand comparison. That comparison
does not see implicit changes of RSP, so after a push or pop the distance can be wrong, and with it the forwarding or the failure
of forwarding (the blocks `spill_wrong_operands` and `spill_wrong_operands2` of `tools/address_blocks.py`).

wuica's own part: an edge of the critical path over two or more iterations names the number (`CriticalEdge.iterations`; "2 iterations
before"), and the memory-chain line of the report (`memchain.rs`) names the chains that the canonical addresses add.

The references of round 15 (the ADL-E model, the ADL-P write-back conflicts), round 14 (ICX: `aesBypassDelay`, `shaSrcBypassDelay`,
`regLatencyOverrides`, the uop cache per set), round 13 (ZEN3's vector domains and prefetches) and
round 12 are in [DESIGN-HISTORY.md](DESIGN-HISTORY.md), with the rounds before them.

Not ported:

- the `CLX_SimplePorts*` configurations (they use Python's `random.choice`; they are ablation variants of the uiCA paper);
- `-graph` and `-depGraph` output (plotly, graphviz);
- IACA markers (the input is the code to analyze);
- `convertXML.py` and `setup.sh`: the instruction tables are still generated by the Python tools and exported to JSON.

## Architecture

```
machine code ──► wuica-xed ──► DecodedInstr ──► wuica-core::instructions ──► Instr ──► wuica-core::sim ──► Result ──► JSON
                 (XED, C)       (= Python dict)   (= instructions.py)         │        (= uiCA.py)                 (= -json)
                                                        ▲                     │
                                  arch data (JSON) ─────┘       uarch config (= microArchConfigs.py)
```

- `crates/wuica-xed`: the pinned XED decoder plus a C shim that produces the same records as uiCA's Python `xed` module. Done.
- `crates/wuica-core`: no C, no I/O. Data model, instruction builder, simulator, bottleneck analysis, result serialization.
- `crates/wuica-cli`: native command-line tool, for comparing with the reference and for general use.
- `crates/wuica-wasm`: the WebAssembly interface (plain exports; JavaScript reads and writes the module's memory).
- `web/`: a static page (its parts and layout: [SPEC.md](SPEC.md), section 4).
- `tools/`: Python scripts that run against a uiCA checkout: data export and fixture export.

### Data layout in the simulator

The Python simulator is a web of small heap objects (uop → properties → instruction; uop → fused uop → laminated uop; renamed
operand → producing uop). The port uses flat arrays indexed by integer ids instead: one `Vec` per kind of entity (instruction
instances, laminated/fused/unfused uops, renamed operands, store-buffer entries), with `u32` indices where Python has references.
All entities of a simulation live until its end (the results need them), so nothing is ever freed individually.

## Fixtures: the three boundaries

Each stage is checked on its own, so that a difference is found where it is introduced. Corpus: 329 files (random loops, BHive
basic blocks, all microbench microbenchmarks, blocks of 10/100/1000 instructions).

| Boundary | Fixture | Exported by | Checked by |
|---|---|---|---|
| decoder output | `fixtures/decode_fixtures.jsonl.gz` (file × XED chip: hex, list of dicts) | `tools/export_decode_fixtures.py` | `crates/wuica-xed/tests/fixtures.rs`, `tests-js/decode_fixtures.mjs` |
| instruction objects | `fixtures/generated/instr_fixtures.jsonl.gz` (8480 cases: file × configuration × options that affect them): every field of every `Instr` after `getInstructions`, `adjustLatenciesAndAddMergeUops` and `computeUopProperties`; the JSON form of `wuica_core::model::InstrList` | `tools/export_fixtures.py` | `crates/wuica-core/tests/model_fixtures.rs` (the model holds everything), builder test |
| simulation result | `fixtures/generated/sim_fixtures.jsonl.gz` (10,420 cases: file × configuration, and 8 option variants for 24 files): throughput and the detailed text output; the `-json` output for 1180 cases (and 1460 of the 13,140 cases of the extra set, `docs/PORTING.md`) | `tools/export_fixtures.py` | simulator test |

The fixtures in `fixtures/generated/` and the tables in `data/` are large, so they are generated rather than committed: run
`tools/export_data.py` and `tools/export_fixtures.py` against a uiCA installation. No case has an `error` field. The unfixed
reference raised an exception on four cases: two in the `-json` output for ADL-P/ICX, where a fractional throughput limit makes a
cycle number a float, and two in stock uiCA for SNB/IVB. Since the fixes of `docs/DEVIATIONS.md`, these four have results.

wuica and the reference always get the same raw bytes (the hex string in the fixture).

## Rules for an exact port

These are the places where a straightforward translation gives different results:

1. **Iteration order.** Python dicts iterate in insertion order, and the code relies on it (`portData`, `regOperands`, `rw`,
   `latencies`, the rename dictionaries). Use `Vec` of pairs or `IndexMap`; never iterate over a `HashMap`/`HashSet`. The
   hash maps of the core (the simulator's `FxHashMap`/`FxHashSet`, `FastMap`, the binary tables' string index, the loaded tables
   of `crates/wuica`) are `fasthash::LookupMap`/`LookupSet`, newtypes without `iter`, `keys`, `values`, `into_iter`, `drain` or
   `retain`, so the compiler checks this rule. (When they were introduced, no code iterated one.)
   Python *sets* that are iterated must be given a defined order that matches the reference (after `9b69d9d`, the only such
   place, `pendingUops`, is sorted by uop index).
2. **Integer division and modulo.** `//` and `%` round toward negative infinity (`disp // 64` with a negative displacement);
   Rust's `/` and `%` truncate. Use `div_euclid`/`rem_euclid` (for positive divisors).
3. **`min`/`max`/`sorted`.** `min` and `max` return the *first* of equal elements; `sorted` is stable; `heapq` with `(idx, uop)`
   tuples orders by `idx`. Rust's `Iterator::max_by_key` returns the *last* maximum: write these out explicitly.
4. **Numbers.** Latencies and throughput limits can be fractions (`TP`, `blockedResources`): Python mixes `int` and `float`
   freely. Keep the order of floating-point operations, and use `f64` where the Python value can be a float. The final
   throughput is `round(x, 2)`: Python rounds half to even on the exact binary value; check against the fixtures. The
   rounding is done by one helper, `facile::py_round2`, which is checked against CPython for every `k / n`, `n <= 1000`,
   `k <= 3n` (`crates/wuica-core/tests/round2.rs`, `fixtures/round2.bin.gz`, `tools/export_round2_fixture.py`). Python's
   integers are unbounded; the table below lists where a fixed width meets a user-controlled size.
5. **Strings as data.** Much logic tests substrings of names (`'MM' in reg`, `'MOV' in instrStr`, `'I64' in instrStr`).
   Port these tests literally first; replace them with enums only where the fixture tests cover the difference.
6. **Identity vs. equality.** Operands (`RegOperand('RAX')`) are compared and used as dict keys by *identity* in Python: two
   operands for the same register are different keys. Give operands ids; do not key by register name where Python keys by object.
7. **Known quirks are part of the reference.** For example, `getRegSize` (fixed in `a100889`) and the `% 16`/`% 32` block
   splitting. If something looks like a bug, port it as it is, and report it; fixes go into the Python reference first.

### Integer widths against Python's `int`

| Place | Type | What bounds it |
|---|---|---|
| `minIterations`, `minCycles` (`SimOptions`) | `i64` | compared with `rnd` and `clock` only; the capacity estimate clamps them to 2^30 before multiplying (`minCycles × issueWidth`), then to 2^20 rounds |
| `clock`, `rnd`, cycle stamps (`issued`, `executed`, `retired`) | `i64` | the simulation stops after 10^8 cycles ("the simulation does not terminate"); a huge `minIterations` hits that limit |
| entity ids (uops, fused and laminated uops, instruction instances, renamer values and lists, store-buffer entries, dependency nodes) | `u32` | created per cycle at a bounded rate (issue width, operands per uop), so at most a few 10^9 in 10^8 cycles; `sim::idx` panics past 2^32 (an error natively, a trap in WebAssembly) instead of wrapping. Unreachable in WebAssembly (4 GiB of memory) and below the work budget |
| operands per uop (`n_in`, `n_out`) | `u16` | a uop with more than 65,535 operands is rejected ("too many operands") |
| ports (`actual_port`, port lists) | `u8` | the configurations (`uarch.json`): far fewer than 255 ports |
| offsets of canonical addresses (`canonical/offset.rs`) | two residues in `u64` | nothing in the reference (never reduced there); exact as long as two compared offsets differ by less than about 2^128 ("Reference" above). Coefficients of symbols are reduced modulo 2^64 in the reference too: `u64` |
| symbols and term sets of canonical addresses | `u32` (30 bits) | created at most once or twice per instruction instance; panics past the range like the entity ids |
| `alignmentOffset`, instruction addresses | `i64` | addresses are the offset plus code offsets (below 2^35 for 1 MiB of code over 10^8 cycles); offsets beyond ±2^62 are refused (`analyze::MAX_ALIGNMENT_OFFSET`; docs/DEVIATIONS.md). Before, i64::MAX wrapped silently |
| `decodeErrors`, instruction counts, table indices | `u32`/`usize` | the input (at most 1 MiB of machine code in the hosts) and the tables |

## Work packages

After the decoder, the port splits into pieces with fixture-defined boundaries:

1. **Data export and loader**: `tools/export_data.py` (per architecture: `instrData`, `attrData`, `perfData`, `uArchInfo`; the
   `MicroArchConfig` objects) and the Rust types and loader. The `lat` dictionaries have tuple keys; sets must be sorted.
2. **Instruction builder**: `instructions.py::getInstructions` and `xed.matchXMLAttributes`, plus
   `adjustLatenciesAndAddMergeUops` and `computeUopProperties` from `uiCA.py`. Checked at the second boundary.
3. **Simulator**: front end (predecoder, decoder, DSB, LSD, microcode sequencer, op cache), renamer, scheduler, reorder buffer,
   the main loop and the throughput computation. Tightly coupled: one piece of work. Checked at the third boundary.
4. **Results**: the uop table data, `-json` output, bottleneck analysis (`facile.py`'s limits and the latency graph).
5. **Front ends**: CLI, WebAssembly interface, web page.

Packages 1 and 2 define the input of 3; 4 and 5 only consume its output.

## Open questions

- **Input.** Settled: assembly text is assembled in the browser by LLVM's assembler compiled to WebAssembly (`assembler/`).
- **uops.info data.** The tables are derived from uops.info data via uiCA and generated locally; the repository does not state
  a license for them.
- **Size.** The analyzer module (XED and the simulator) is 4.31 MB (0.92 MB gzipped, 0.63 MB brotli); the instruction tables
  are 0.46–1.77 MB of JSON per table, loaded per table on demand (`docs/SPEC.md`, "Sizes of what ships").
