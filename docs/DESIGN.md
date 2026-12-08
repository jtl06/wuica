# wuica design

## Goal

uiCA's predictions, bit for bit, from a Rust core that runs natively and as WebAssembly in a browser.
"Bit for bit" means that for the same machine code and microarchitecture, wuica gives the same throughput and the same
detailed results (port usage per instruction, bottlenecks, cycle-by-cycle events) as the Python reference.

## Reference

The reference ("oracle") is the Python uiCA of the fork [jtl06/uiCA](https://github.com/jtl06/uiCA). The commit whose model and
data wuica ships is written in one place, the `uica_commit` line of `ci/data-asset.txt` (at the time of writing `8b49ef2` on the
branch `improve-r15`). `wuica --version -json` and `GET /api/version` report this commit, and `docs/PORTING.md` ("The
reference") lists the branches it builds on.

History: the first reference was the branch `perf`, commit `8f24bd3`, with the fixes for the inputs on which it raised an
exception, in the branch `crash-fixes` (`docs/DEVIATIONS.md`, `docs/PORTING.md`). `8f24bd3` is improve-r4 `a5ef6c2` plus the
determinism fix `9b69d9d`. The port depends on that fix: before it, the scheduler iterated over a set of objects, so results could
differ between runs. The current fixtures are exported from the shipped reference above.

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

The references of round 14 (ICX: `aesBypassDelay`, `shaSrcBypassDelay`, `regLatencyOverrides`, the uop cache per set), round 13 (ZEN3's vector domains and prefetches) and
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
- `web/`: a static page.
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
| instruction objects | `fixtures/generated/instr_fixtures.jsonl.gz` (8056 cases: file × configuration × options that affect them): every field of every `Instr` after `getInstructions`, `adjustLatenciesAndAddMergeUops` and `computeUopProperties`; the JSON form of `wuica_core::model::InstrList` | `tools/export_fixtures.py` | `crates/wuica-core/tests/model_fixtures.rs` (the model holds everything), builder test |
| simulation result | `fixtures/generated/sim_fixtures.jsonl.gz` (9899 cases: file × configuration, and 8 option variants for 24 files): throughput and the detailed text output; the `-json` output for 1121 cases (and 1083 of the 9747 cases of the extra set, `docs/PORTING.md`) | `tools/export_fixtures.py` | simulator test |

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
