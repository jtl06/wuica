# wuica design

## Goal

uiCA's predictions, bit for bit, from a Rust core that runs natively and as WebAssembly in a browser.
"Bit for bit" means that for the same machine code and microarchitecture, wuica gives the same throughput and the same
detailed results (port usage per instruction, bottlenecks, cycle-by-cycle events) as the Python reference.

## Reference

The reference ("oracle") is the Python uiCA of the fork [jtl06/uiCA](https://github.com/jtl06/uiCA). The commit whose model and
data wuica ships is written in one place, the `uica_commit` line of `ci/data-asset.txt` (at the time of writing `cc1d425` on the
branch `addr-match`). `wuica --version -json` and `GET /api/version` report this commit, and `docs/PORTING.md` ("The
reference") lists the branches it builds on.

History: the first reference was the branch `perf`, commit `8f24bd3`, with the fixes for the inputs on which it raised an
exception, in the branch `crash-fixes` (`docs/DEVIATIONS.md`, `docs/PORTING.md`). `8f24bd3` is improve-r4 `a5ef6c2` plus the
determinism fix `9b69d9d`. The port depends on that fix: before it, the scheduler iterated over a set of objects, so results could
differ between runs. The current fixtures are exported from the shipped reference above.

**Model round 17** (branch `model-r17-all`): the reference is the fork at `912906a` (branch `r17-all-ref`, not pushed): `6925a99`, the merge
of the fork's branches `r17-zen3`, `r17-adlp` and `r17-icx` on top of `cc1d425`, and one commit for the two parameters that no configuration sets.
Every table, fixture and case file comes from this commit. ZEN3, ADL-P, ADL-E and ICX change; the 12 original Intel models do not. It was ported
in three parts: ZEN3's first commits (here), ADL-P and ADL-E, and the second part (both below).

ZEN3's first commits (up to `761a4b3`). New parameters, off by default:

- `opCacheSets` (ZEN3: 64), `opCacheWays` (8), `opCacheFillEntries` (127), `decodeInstrs` (4), `decodeBytes` (16),
  `decodeLongInstrBytes` (8): **a loop that does not fit in the op cache** (`fa42ad4`; `crates/wuica-core/src/sim/op_cache.rs`). An
  iteration runs from the op cache up to the first entry that misses, and from the decoders behind it. The point of the first miss
  follows a pattern over the iterations, which is worked out before the simulation; the throughput is measured over whole periods
  of it, and at least 2 periods + 4 iterations are simulated. The front end creates the first round of a loop in its setup, whether
  the loop fits or not: the numbers of the uops depend on that order.
- `storeCommitRule` (ZEN3: 32, 4, 5, 4): **the cycles in which the stores of a loop leave the store queue** (`761a4b3`;
  `crates/wuica-core/src/store_commit.rs`), one run of stores to an aligned 32-byte block per cycle. It is computed once from the
  canonical addresses (always with `initPolicy` `diff` and value numbering) and limits the first store of the loop like a
  throughput of its own, but does not delay its retirement (`Instr::store_commit_cycles`). It replaces `storeLineRestrictedPorts` and
  `narrowStorePenalty`, which no configuration sets now; the code for them stays and `wuica:model_r17` tests it.
- ZEN3's table (`50f0b9c`): POPCNT, LZCNT and TZCNT do not wait for their destination, and conversions wait 3 cycles for it.
- The rule for ZMM registers changes a copy of the port data (`bcdd442`) instead of the table entry that instructions share. No fixture
  and no measured loop changes its result.

How the port differs without changing a result: the queue of stores keeps the runs of the last few cycles instead of a table of all
writes, and the search over alignments stops when a lower bound shows that no better one is possible and leaves out alignments
that split and join the stores like one it has tried.

On the branch `model-r16`, the reference is the fork's branch `addr-match` at `cc1d425` (not pushed yet), on top of `improve-r15`
(`8b49ef2`): the mechanism (`119c286`), its use in the four models (`aafa9da`) and a fix for constants written to 8- and 16-bit
registers with the entry in `CHANGES.md` (`cc1d425`). **A load finds the store it reads from by the address, not by how the address
is written.** Before, a load was matched to an earlier store only if base, index, scale and displacement agreed one by one, so
`mov rax, [rdi]; add rax, 1; mov [rdi+8], rax; add rdi, 8` had no chain through memory (`docs/ACCURACY.md`, "Round 16"). New
parameters, off by default; the 12 original Intel configurations leave all of them off, on purpose:

| Parameter | ICX | ZEN3 | ADL-P | ADL-E | Meaning |
|---|---|---|---|---|---|
| `canonicalAddresses` | on | on | on | on | loads find their store by the canonical address, in the simulation and in the dependency graph |
| `canonicalMatchRenamed` (default on) | | | | | off: a load that only the canonical address matches is always forwarded, never memory-renamed |
| `memRenamingLatestStore` | | on | on | on | renamed only if the store is the latest execution of its instruction |
| `memRenamingMaxStores` | | 15 | | | renamed only with at most this many other stores in between |
| `memRenamingAddressForms` | | | `'baseDisp'` | `'noIndexedRMW'` | renamed only if load and store are base + displacement (no index, not RIP-relative); or not for a read-modify-write with an index |
| `memRenamingRulesForAll` | | on | | | the three conditions hold for every load, not only for those that the canonical address adds |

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

**ADL-P and ADL-E in round 17**: the fork's branch `r17-adlp` (up to `55cce5a`). New parameters, off by default and set only in ADL-P; ADL-E has the first one:

| Parameter | ADL-P | Meaning | Fork |
|---|---|---|---|
| `zeroLatencyDestNotRead` | on | a register that an instruction only writes, with a latency of 0 to all outputs in the tables, is not an input (POPCNT, LZCNT, TZCNT). ZEN3 has the same fix in its table (`50f0b9c`) | `b92b243` |
| `wbMaxOvertakes` | 16 | at a write-back conflict, younger uops overtake a ready one in at most this many cycles | `b92b243` |
| `fastAddDelaysAllInputs` | on | the delay behind a fast FP add applies to all inputs of the consumer | `c61a1bf` |
| `foldedShiftPortCycles` | 2 | a shift of a value that the renamer computed occupies its port this long | `ad4bf2b` |
| `unlaminatedStartEntries` | 3 | an unlaminated uop is one of the first three queue entries of its issue group | `7336e67` |
| `vecMemBudget`, `vecMemBudgetCap`, `vecMemWeights`, `memBudgetWeights` | 327, 500, (100, 50, 65, 40), (100, 120) | 256-bit operations share a budget with loads and stores | `42cb679` |
| `secondTakenBranchPort` | `'0'` | the 2nd, 4th, ... loop branch issued in a cycle can use this port | `d16ac81` |
| `storePairFoldedOffsets` | on | two stores of a cycle are paired by their distance, with the offsets that the renamer folded | `98aff42` |

Values of older parameters, which needed no code: `aesBypassDelay` 1 (`41ccf96`), `LSDUnrolling` 9 for up to 8 uops (`d16ac81`),
`DSBSets` 64, `DSBSetWays` 7, `DSBSetRetain` 1, `IQWidth` 70, `preDecodeWidth` 8. `preDecodeBlockSize` 32 (`a8fa5b5`) did need code: the
front end hands the predecoder blocks of the predecoder's size, and "crosses the block" and the place of the opcode are relative to it.

**The budget** (`sim/prep.rs`, `budget_cost`; `sim/scheduler.rs`): two accounts get `vecMemBudget` per cycle, up to the cap. Loads and
store-data uops take their weight from the first without waiting; a 256-bit operation of the class (ports 0, 1, 5 only, latency 1 or one of
17 mnemonics) takes 100 and waits while the account is not above 0. 256-bit loads and stores wait for the second account in the same way. A
waiting uop lets younger ones of its port pass. The memory ports are served before 0, 1 and 5, each group by the age of the oldest ready
uop. The port computes the cost of a uop once per block, and leaves all of this out if no uop of the block waits for an account: the
accounts then decide nothing, and the order of the ports has no effect (with `gprReadPorts` it has one, so the budget code then always
runs). A cycle in which no uop is ready only refills the accounts; the ports are skipped, on every CPU. The page names the new holds for an idle port (`web/js/trace-idle.js`).

Every instruction table is byte-identical to round 15's, and `uarch.json` differs only in the six new keys (in every configuration).
No configuration other than the four above changes its result.

The references of round 15 (the ADL-E model, the ADL-P write-back conflicts), round 14 (ICX: `aesBypassDelay`, `shaSrcBypassDelay`,
`regLatencyOverrides`, the uop cache per set), round 13 (ZEN3's vector domains and prefetches) and
round 12 are in [DESIGN-HISTORY.md](DESIGN-HISTORY.md), with the rounds before them.

Not ported:

- the `CLX_SimplePorts*` configurations (they use Python's `random.choice`; they are ablation variants of the uiCA paper);
- `-graph` and `-depGraph` output (plotly, graphviz);
- IACA markers (the input is the code to analyze);
- `convertXML.py` and `setup.sh`: the instruction tables are still generated by the Python tools and exported to JSON.

**Model round 17, second part**: the later ZEN3 commits of the fork's `r17-zen3` (`b4c9f86`, `33c5e6b`, `4f58dc1`,
`207c124`) and the ICX commits of `r17-icx` (`58a79fa`, `e528743`).

- `extraUops`, a field of ZEN3's table: **uops that only occupy ports** (`remove_extra_uops` in `instr_builder.rs`). `mul` (`b4c9f86`): MUL,
  MULX and the one-operand IMUL with 32 and 64 bits have four such uops, without inputs. `move`: a move from a vector to a general-purpose
  register loses its integer uops, for as many moves of the loop as there are such multiplies, the first ones. `imul` (`207c124`): the other
  integer multiplies, CRC32, PDEP and PEXT have a second uop on any ALU, which waits for the inputs; the loop loses it if its other uops on the
  integer ALUs and branch units are at most four times those on ALU1. Both rules see the whole loop, so they run once, before the uops are made.
- ZEN3's table: TZCNT can use any ALU (`33c5e6b`); loads that extend the sign or write an 8- or 16-bit register take an ALU slot (`4f58dc1`).
- ICX, `LSDUnrolling` (`58a79fa`): loops of 5 to 70 uops are unrolled more often in the buffer. ICX's table: ADC and SBB to memory wait
  6 cycles for the carry flag (`e528743`).

Two mechanisms were proposed for ICX and are off there; the measurements were not decided on when they were ported:

- `gprReadPorts`: the uops dispatched in one cycle read at most this many general-purpose registers (ICX: 8 was proposed). The ports are
  served in the order ALU, load, store data, store address; a uop that does not fit leaves its port idle. Values from the bypass and
  zero idioms are not read. As in the reference, a uop that reads more registers than the limit is never dispatched; tested with limits of
  4 to 10. No configuration has both this limit and ADL-P's `vecMemBudget`; with both, the ports are served in the order of the budget, and the
  read check looks at the oldest ready uop of each port, before the budget and the write-back rule choose which uop the port dispatches.
- `zeroLatencyDestNotRead` (on in ADL-P and ADL-E, see above): a destination register that the instruction does not read is not an input if
  its latencies are 0 (POPCNT, the mask blends), except where the instruction merges under a mask. The exception matters only for six AVX-512 conversions
  of ICX's table. It was a parameter of its own, `unreadDestNoDep`, until the branches were merged; on every CPU both give the same results.

Two more changes concern only ICX's table and are options of `tools/export_data.py` (`--with icx-indexed-rmw,icx-gathers`), off by default.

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
