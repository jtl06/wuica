# Accuracy of the experimental models

wuica reproduces the Python uiCA of the fork [jtl06/uiCA](https://github.com/jtl06/uiCA) exactly at equal options, so these numbers
hold for both when both run with the same simulation window. wuica's default window is 1,000 cycles, uiCA's 500 (`-minCycles 500`
gives uiCA's default in wuica); each table says which window it was scored at ("The simulation window" below).
They cover the four models that the fork adds: **ZEN3** (AMD Zen 3), **ADL-P** (Alder Lake P-cores), **ICX** (Ice Lake
server) and, since round 15, **ADL-E** (Alder Lake E-cores, Gracemont). Each was measured on one machine. The rounds below do not change uiCA's original Intel models: their predictions on the
test corpus are identical before and after. Those models are not measured here. "Original uiCA" in the tables is the upstream
uiCA with its own instruction data, used as a reference.

Percentages are the share of loops whose predicted throughput is within 5, 10 or 20% of the measured one; MAPE is the mean absolute
percentage error. All tools are compared on the same loops (those for which every tool gives a prediction).

## Real hot loops

These are the numbers to judge the models by. The web page quotes the held-out "wuica" rows next to each prototype model. The
benchmark is 1,844 hot loops from 175 open-source libraries (hashes, codecs, string functions, math kernels and more;
hand-written intrinsics as well as auto-vectorized code), built in 11 configurations of gcc 15 and clang 22 from the x86-64
baseline to x86-64-v4, and measured in place with performance counters on the three machines below. The libraries are split in
two: a development part, which model rounds 11 to 16 worked from, and a held-out part. The held-out part was scored once for
round 11, after that round was finished, and once again for round 12, under the same rule (tune on the development part, score
the held-out part once after the model is frozen). For round 12 it is therefore a second use of the same loops, not a fresh test;
a further round needs loops from new libraries. Each share in the table is the share of loops predicted within 10 % of the measured cycles per iteration, at the
loop's own alignment, averaged per library so that a library with many loops counts once. The held-out rows of wuica were
scored at uiCA's default simulation window of 500 cycles, the development rows of wuica at wuica's default of 1,000 cycles.

| Split | Model | Tool | Loops | ≤10% |
|---|---|---|---:|---:|
| held out | ADL-P | wuica | 500 | 82.8% |
| | | llvm-mca 22, `alderlake` | 500 | 41.4% |
| | | upstream uiCA, `RKL` | 500 | 49.6% |
| held out | ICX | wuica | 579 | 77.1% |
| | | llvm-mca 22, `icelake-server` | 579 | 53.6% |
| | | upstream uiCA, `ICL` | 579 | 62.4% |
| held out | ZEN3 | wuica | 558 | 71.7% |
| | | llvm-mca 22, `znver3` | 558 | 45.2% |
| development | ADL-E | wuica | 829 | 75.7% |
| development | ADL-P | wuica | 874 | 89.0% |
| | | llvm-mca 22, `alderlake` | 874 | 54.6% |
| development | ICX | wuica | 1029 | 84.5% |
| | | llvm-mca 22, `icelake-server` | 1029 | 55.6% |
| development | ZEN3 | wuica | 961 | 77.4% |
| | | llvm-mca 22, `znver3` | 961 | 44.8% |

How to read it:

- **The window.** The held-out rows were scored at uiCA's default window of 500 cycles (the held-out part is scored only once per
  model, so they were not scored again). The development rows of wuica are at wuica's default window of 1,000 cycles, with the
  model of round 16. "The simulation window" below has the development rows at 500, 1,000 and 3,000 cycles.

- **The machines.** ADL-P: Core i7-12650H, P-core. ADL-E: the same chip, E-core. ICX: Xeon Gold 6314U. ZEN3: Ryzen 7 7735U, a Zen 3+ laptop chip; the model
  has not been checked on a desktop or server Zen 3.
- **llvm-mca** is LLVM 22 with `-mcpu` as shown and `-iterations=1000`, on the loop's own instructions.
- **Upstream uiCA** has no model for these CPUs. The rows show its nearest model (Rocket Lake for Alder Lake P-cores, Ice Lake
  client for Ice Lake server) as a reference for what the new models add; they say nothing about uiCA's accuracy on the CPUs it
  does model.
- **The original Intel models** are not in the table: the benchmark has only been measured on these three machines.
- **Noise.** Re-measuring loops and swapping the accepted measurement moves a share by about 1.5 points; treat differences under
  2 points as noise.
- **Round 12** changed only ZEN3. Its held-out share went from 64.2 to 71.7 % (per loop from 67.0 to 73.8 %), and its mean absolute
  error per library from 9.8 to 8.7 %. A paired bootstrap over the 63 held-out libraries gives +7.6 points, with a 95 % interval of
  +2.9 to +13.0. The development share went from 70.9 to 76.1 %. No prediction of ADL-P or ICX changed, so their rows are those of
  round 11.
- **Round 13** corrected three things in ZEN3 that probe loops showed to be wrong ("Round 13" in [ACCURACY-HISTORY.md](ACCURACY-HISTORY.md)), and no other model. The
  held-out part was not scored a third time, so the held-out ZEN3 row is that of round 12's model. On the development part, 89 of
  the 961 predictions changed: the share within 10 % stayed at 76.1 % (76.09 to 76.05; 10 loops in, 8 out), the loops within 5 % went
  from 538 to 552 and the mean absolute error per loop from 7.6 to 7.4 %.
- **Round 14** changed only ICX, with three mechanisms that probe loops on the Xeon Gold 6314U measured ("Round 14" in [ACCURACY-HISTORY.md](ACCURACY-HISTORY.md)). The
  held-out part was not scored again, so the held-out ICX row is that of round 11's model. On the development part the share went
  from 77.1 to 84.3 % (per loop from 76.8 to 83.5 %; 790 to 859 of the 1,029 loops, 91 in and 22 out) and the mean absolute error
  per loop from 7.5 to 6.2 %. A paired bootstrap over the 111 development libraries gives +7.2 points, with a 95 % interval of +3.8
  to +11.2. The development loops are the ones the round worked from, so this is not a test.
- **Round 15** added ADL-E and changed ADL-P ("Round 15" in [ACCURACY-HISTORY.md](ACCURACY-HISTORY.md)). The held-out part was not scored for either: ADL-E has no
  held-out row, and the held-out ADL-P row is that of round 11's model. The round itself was scored with `-minCycles 3000`, as the
  fork's round was: 76.0 % for ADL-E and 88.3 % for ADL-P (from 86.9 % with the model before the round, at 500 cycles as at 3,000; "Round 15"
  below).
  At wuica's default window of 1,000 cycles the same model gives 75.6 % and 88.9 %. ADL-E's development set is the
  829 of the 874 loops whose two measurement passes on the E-core agree within 3 %.
- **Round 16** lets a load find its store by the address instead of the way it is written ("Round 16" below), on all four models. It
  matters for few real loops: on the development part one prediction changes on ICX, ADL-P and ADL-E and 12 on ZEN3. The held-out part
  was not scored again.
- **Earlier rounds' figures** in these notes (and in the sections of the rounds below) were scored at 500 cycles, the default of
  wuica then and of uiCA.
- **The other tools' rows** (llvm-mca and upstream uiCA) were not run again for rounds 12 to 16: they do not depend on the fork's
  model. There is no llvm-mca row for ADL-E (LLVM's `gracemont` uses the P-core's scheduling model).
- **Before round 11** the held-out shares were 76.1 % (ADL-P), 68.0 % (ICX) and 50.7 % (ZEN3). The mean absolute error per library
  went from 8.7 to 7.3 %, from 8.5 to 6.2 % and from 12.8 to 9.8 %.
- **The data.** [wuica-calibrate](https://github.com/jtl06/wuica-calibrate) publishes the loops as prebuilt binaries (1,814 of
  them, from 173 of the libraries), the measurements from the three machines and wuica's predictions. It also runs the benchmark
  on any other x86-64 Linux machine. The llvm-mca and upstream uiCA predictions are not published yet.

## The simulation window

uiCA simulates at least 500 cycles by default (`-minCycles`) and takes the throughput from the iterations that retire within
them. Where that window ends matters: of the 1,180 development loops (counted with the model of round 15), the prediction at 500 cycles is more than 3 % from the one
at 6,000 cycles for 33 loops on SKL, 73 on ADL-E, 56 on ADL-P, 114 on ICX and 60 on ZEN3; at 1,000 cycles for 14, 30, 18, 64 and
11. wuica's default window is therefore 1,000 cycles, in every interface (the library, both command-line tools, the API and MCP
servers, the page; `DEFAULT_MIN_CYCLES` in `crates/wuica-core/src/sim/mod.rs` and `web/js/sim-window.js`). It is a choice of
wuica, not a change of the model: the output equals uiCA's at equal options, and `-minCycles 500` (`"minCycles": 500`) gives
uiCA's default window and its result. Every comparison with the reference (the fixtures, the accuracy gate, the fuzzer) runs at
the reference's window, 500 cycles unless the case names another. The simulation runs about twice as many cycles: predicting
the 1,180 loops on SKL with `batch_tp` took 2.9 s of CPU time instead of 2.5 s (on the development Mac, a `check-fast` build, the loading of the tables included).

The development loops at three windows (the model of round 16; within 10 %, averaged per library, and in loops):

| Model | Loops | 500 cycles | 1,000 cycles (default) | 3,000 cycles |
|---|---:|---:|---:|---:|
| ADL-E | 829 | 74.2% (610) | 75.7% (620) | 76.1% (622) |
| ADL-P | 874 | 88.3% (777) | 89.0% (781) | 88.4% (777) |
| ICX | 1029 | 84.4% (860) | 84.5% (862) | 85.2% (870) |
| ZEN3 | 961 | 76.1% (719) | 77.4% (732) | 76.7% (729) |

The predictions come from `crates/wuica/examples/batch_tp.rs` (`DATA_DIR ARCH [MIN_CYCLES]`; without `MIN_CYCLES`, the default
window) at each loop's own alignment. The accuracy gate and the tables of the older test sets below stay at 500 cycles: they
compare with predictions the reference made at its default.

The rounds below are scored on the older test sets (random loops and BHive blocks). These sets are easier than real loops and
are now a guard against regressions.

## Policy and the accuracy gate

The random held-out sets no longer discriminate between model variants: in rounds 7 to 10 the model changes moved them by tenths of a
point (round 10: ZEN3 holdout8 85.6 -> 85.7 %, no other held-out set moved). Further model work therefore starts from measured
real loops and an identified mechanism, isolated by a loop benchmark as in "Known errors" below, and not from tuning against the
random sets. The random sets remain the guard against regressions.

The guard is automatic. `crates/wuica/tests/accuracy_gate.rs` (suite `wuica:accuracy_gate` of `scripts/check.sh`, and so of CI)
predicts the 7,925 measured loops of `fixtures/generated/accuracy.jsonl.gz` and compares, per set and CPU, the share within
5/10/20 % and the MAPE with `crates/wuica/tests/accuracy_expected.json`. The loops are the held-out sets of rounds 9 and 10 for
ZEN3, ADL-P and ICX and the 21 dogfood loops, with their machine code and measured cycles; the fork's
`microbench/accuracy_export.py` generates the file, which is in the CI data asset. The gate reproduces the tables of this
document exactly: the same loops, and the throughput rounded to 2 decimals as the command-line tool prints it. It fails when a
share moves by more than 0.1 point (2 loops in about 1,900) or the MAPE by more than 0.02 point, in either direction. An intended
change is accepted with `WUICA_ACCURACY_ACCEPT=1 cargo test --release -p wuica --test accuracy_gate`. The dogfood loops are
printed loop by loop but not gated. The gate takes about 2 s (22,905 predictions on all cores of the development Mac).

## Known errors and what was ruled out

Two ZEN3 errors found in round 9 and studied in round 10 remain open; the symptoms below are given with the predictions of round
10, and the accuracy gate prints the current prediction of each dogfood loop. The loop benchmarks that reproduce them are in the fork:
`microbench/lb/r9a.txt`, `r9b.txt`, `r9c.txt` and `r10a.txt` to `r10d.txt`, built and measured with `microbench/lb/lb.py` and predicted
with `lb/lbpred.py`. Their measurements are in `microbench/measurements/lb/`, the comparison of the policies in
`microbench/measurements/lb/r10_policies.txt`, and the dogfood loops in `microbench/dogfood/`.

Round 12 fixed a third error (table-lookup chains, below) and modeled part of the second (lane-crossing instructions share a unit).
Its probe loops are in the fork's `microbench/pb` (`pbgen.py` and `pbgen2.py` write them, `pb.py` builds and measures them, `pp.py`
predicts them), with their measurements, including the per-queue dispatch-stall counters, in `microbench/measurements/pb/`.

### Table-lookup chains (fixed in round 12)

**Symptom.** The table-driven CRC steps of the real loops took 8.02, 7.98 and 7.00 cycles per iteration on the Ryzen 7 7735U and were
predicted at 7, 7 and 6. The diagnosis of the round-11 misses found 29 development loops of this kind.

**Found and modeled.** The address-chain probes (sets `t_*` and `u_*`) load through an address that depends on the previous load or
ALU operation. With `[base]`, `[base+disp]` or `[base+index]` the chain takes 4 cycles per step; with `[base+index*2]`, `*4`, `*8`,
`[base+index+disp]` or `[base+index*2+disp]` it takes 5, whichever address register carries the dependency. The cycle is there for
plain loads, load-op instructions (`xor` 5 -> 6, `popcnt` 5 -> 6, `imul` 7 -> 8), sign-extending loads and vector loads. Round 12
models it as one more cycle of load latency for such addresses (`complexAddressLoadDelay`). All 34 probes of the first batch are
within 5 % (14 before), and 31 of the 42 of the second (17 before); most of the rest are round trips through a vector register,
measured at 9 cycles and predicted at 11 before and after. The CRC steps are now predicted at 8, 8 and 7, and all 29 table-lookup
loops of the diagnosis are within 10 %.

### Scalar chains that share the ALUs (prefix sum, sum reduction)

**Symptom.** `add edx, [rdi+rax*4]; mov [rsi+rax*4], edx; inc rax; cmp rcx, rax; jne` (prefix sum) runs at 1.00 cycles per
iteration on the Ryzen 7 7735U and is predicted at 1.36, with bottleneck "unknown". The reduction without the store: 1.07
measured, 1.55 predicted; with two accumulators (`q_s2`): 1.00 measured, 1.80 predicted. In the model, the index chain (`inc rax`)
loses ALU ports to the older accumulator chain, which waits for the loads, so the loads come late.

**Tested and ruled out.**
- *ALU-port contention as the cause.* One more macro-op that needs no ALU makes the prefix sum as slow as one more ALU op: a `nop` 1.34,
  an eliminated `mov` 1.34, a `lea` 1.42, a load 1.37 (`r10a`: `q_ps_*`); two accumulators with one `nop` 1.53 (`q_s2_nop`). Loops of
  1-cycle chains without loads stay at 1.00 with 6 macro-ops (`q_c3n`, `q_c2n2`).
- *Loads or stores taking ALU issue slots.* 3 loads + 3 adds + `dec; jne`: 1.17; 2 stores + 3 adds: 1.00 (`q_l3a3`, `q_s2a3`).
- *Fused CMP/TEST + Jcc on an ALU.* It takes no ALU slot (3 adds + `inc` + `cmp; jne`: 1.00, `b_a3cmp`), but all branches share two
  branch units, fused DEC + Jcc included (`r9c`). Moving the fused pairs to their own two ports fixed the first and broke loops with
  several branches (round 9, reverted); with a limit of two branch uops per cycle the prefix sum is still 1.25.
- *Port-assignment policies* (simulated against all loops of `r9a`, `r9b`, `r10a`): least occupancy as now (occupancy updated per
  uop within the dispatch cycle, a slot freed one cycle after dispatch, ties to the least recently used port); the slot freed at
  issue, visible to the next cycle (the reviewer's H1); ties to the lowest port (H2); round robin per port set or over all ALUs; by
  issue slot; least occupancy at the start of the cycle; dispatch to any free ALU (round 9: random sets -1.4 to -2.4 points); steering
  a uop to its producer's port (-20 points). None reproduces both the 1.00 of the prefix sum and the 1.34 with a `nop`.
- *Store-queue backpressure* (the reviewer's reading of "without the store it is slower"): with the store's data taken off the chain
  (`mov [rsi+rax*4], r12d`) the loop stays at 1.00 (`q_ps_sti`). Adding a `nop` to the store-less reduction does not change its
  speed (1.09 -> 1.07, `q_s_nop1`), so the cause is not the number of macro-ops per dispatch cycle either.

**Unexplained.** What makes a loop with one or two load-op accumulator chains slow down by a third when it gets a fifth macro-op that
does not execute. On Intel the same loops really are slow on the Xeon Gold 6314U (sum 1.39, prefix sum 1.43, two accumulators
1.72 cycles per iteration; original uiCA ICL predicts 1.48, 1.61, 1.89) and run at 0.97-1.00 on the Core i7-12650H (ADL-P
predicts 1.00).

### FP mixes and lane-crossing permutes

**Symptom.** Shuffle-heavy vector loops are 13-29 % optimistic: dogfood `fir8_s` 5.20 measured / 4.51 predicted, `fir8_s2` 6.66 /
5.41, `udiv_v` 7.31 / 5.33, `udiv_v2` 2.69 / 2.24, `psum_v2` 4.22 / 3.32. The model ranks the three FIR variants `fir8_s` <
`fir8_s2` < `fir8`; the measured order is `fir8_s` < `fir8` < `fir8_s2`. Single-instruction latencies and port counts match the
measurements.

**Found and modeled.** A bypass delay of one cycle between the vector integer, floating-point and lane-crossing-permute domains
(round 10: chains 4.0 -> 8.0 cycles, measured 8.0). It changes the predictions for the dogfood loops above by less than 0.15
cycles.

**Found and modeled in round 12.** The lane-crossing and ymm-widening instructions share one unit (probe set `l_*`, independent
instances). Each kind alone runs as the instruction data says (2 `vextracti128` 2.00 cycles, 2 `vpmovzxbw` ymm 2.54, 2 `vpermq`
2.55), but two of one kind and two of another take the sum of their times: `vextracti128` + `vinserti128` 4.00, `vextracti128` +
`vpmovzxbw` 4.49, `vinserti128` + `vpermq` 4.58, `vpmovzxbw` + `vpermq` 5.23, three kinds 6.39 and 7.22. They were predicted at 2.0
to 3.3 cycles before and at 4.0 to 7.0 now (`sharedThroughputKeys`: `vextracti128`/`f128`, `vinserti128`/`f128`, `vperm2i128`/`f128`,
`vpermq`, `vpermpd`, `vpermd` and `vpermps` ymm, the ymm broadcasts, `vpmovzx*` and `vpmovsx*` ymm). 42 of the 58 probes of the set
are within 5 % (30 before). Not reproduced: `vpmovzxbw` and `vpermq` take 1.0 cycle each, not 1.27, when other vector work lies
between them (2 of them and 4 `vpaddw`: 2.00 cycles, predicted 2.51 before and now), and `vpermd`, which has no throughput limit in
the data, costs 1.34 cycles beside the others.

**Corrected in round 13.** Which instructions belong to which domain (probe loops: a carried chain of the instruction and one add).
`movq xmm, xmm` is an integer-domain operation in all four encodings: 6.00 cycles with `addps` or `addpd`, 2.00 with `paddd` (the
model had no domain for moves: 4.00 and 2.00). The shuffles of floating-point vectors are integer-domain operations too: `shufps`,
`shufpd`, `unpcklps`, `unpckhps`, `unpcklpd`, `unpckhpd`, `blendps`, `movlhps`, `movhlps`, `movshdup`, `movsldup`, `movddup` and
`insertps` take 6.00 cycles with `addps` or `addpd` and 2.00 with `paddd`, in their xmm, ymm and memory-source forms, legacy and VEX
(the model took them for floating-point operations by their mnemonic, or gave them no domain). `blendpd` and `vblendvps` measure as
floating-point operations and stay so. `movss` and `movsd` between two vector registers are floating-point operations (4.00 with
`addps`, 4.01 with `paddd`; they had no domain). Of the 233 probes of this set, 223 are within 5 % (122 before); of the 16 `movq`
probes, 16 (8 before).

**Tested and ruled out or not supported.**
- *A perfectly balancing unified FP scheduler* (the model): 8 `vmulps` + 6 `vpalignr` take 5.58 cycles, not 4.67 (`f_mix`).
- *Pipe choice independent of order:* the same mix takes 5.58 grouped, 5.22 interleaved, 5.59 with the shuffles first (`m_mix_*`), so
  the pipes are chosen when the uops enter the scheduler (supports the reviewer's H3 in part). Mixes of 8-10 uops balance perfectly
  (4 `vmulps` + 6 `vpalignr`: 3.35, `m_m4p6`), so a split structure that saturates one shuffle pipe early is not supported at moderate
  pressure. Round robin per uop type or globally predicts 7.0 and is ruled out (`r10_policies.txt`).
- *A flat throughput limit for `vpermd`* (tried in round 9): 1, 2, 4, 8 in a row take 1.00, 2.65, 5.35, 10.64 cycles, but 2 and 4 with
  `vaddps` between them take 2.00 and 3.91 (`r10d`).
- *A dispatch burst of `vpermd`* (the reviewer's H4): `nop`s between them do not help (4 with `nop`s: 5.35).
- *The FP non-scheduling-queue window as the main cause*: it explains long FMA chains (round 9) but moves the predictions for
  the dogfood loops above by tenths.

**Unexplained.** Why lane-crossing permutes cost more in mixes than their port data says: `udiv_v` without its two `vperm2i128` takes
5.74 instead of 7.33 cycles, and the model predicts 5.00 instead of 5.20 (`r10c`); 2 `vperm2i128` + 4 `vpshufd` take 2.41
(model 2.00). The shared unit of round 12 explains mixes of lane-crossing instructions with each other, not these mixes with other
shuffles.

### Measured in round 12 and not modeled

The probes of round 12 measured several other mechanisms. They are recorded in the fork's `CHANGES.md` and are not part of the
model:

- **Fusion by operand form.** The retired macro-ops of the probes (`e_*`) and of the real loops agree: `cmp m, imm`, `test m, imm`
  and `cmp m, r` are not fused with a following Jcc (`cmp r, m`, `test m, r`, the register forms and `add r, m` are), and a Jcc that
  starts a 64-byte line is fused like any other. As a rule it cost 0.9 points on the development loops (1 loop in, 10 out): nine
  one-cycle loops of the strlen, memchr and memcmp shape become 1.3 to 1.5 cycles in the model, while the hardware keeps them at 1.00
  with the extra macro-op. The rule is right; it exposes the model's error on small loops (the scalar chains above).
- **Fused register-writing pairs on two units.** Five `inc` + `jz` pairs per iteration take 2.50 cycles and four `add` + `jnz` 4.00
  (the chain): two per cycle, on scheduler 0 (ALU0) or scheduler 3 (ALU3 with the branch unit). As a port set of ALU0 or ALU3 the
  model runs five branches in two cycles (measured 2.50), and the development share drops by 0.1 points. It needs a uop that
  occupies two units.
- **How an operation gets its scheduler.** The schedulers receive up to six macro-ops per cycle, at most two per scheduler, and
  each serves one ALU and one AGU or the branch unit (AMD's software optimization guide for family 19h, 2.10.1). The model assigns
  each uop to the least-loaded port, and these probes are not reproduced: ALU mixes with an instruction that has one port (1 `imul`
  + 4 `add`: 1.75 cycles, model 1.25; 4 `imul` + 4 `rorx` + 4 `add`: 6.50, model 4.00, though 4 + 4 without the adds take 4.00); 12
  `imul` fillers before or after 48 `lea` fill the queue of ALU1 (77 cycles measured, 60 predicted: the model splits a run of
  any-ALU operations evenly, also into a full queue), but spread among 72 `lea` they do not; and a second never-taken fused branch
  beside five adds costs a full cycle. No rule was found; the probe sets `a_*`, `m_*` and `w_*` are the data for one.
- **Memory-port throughput.** Memory operations run at 2.4 per cycle, where the model has 3, when four loads come before two stores
  (2.50 cycles against 2.00; the order load-load-store reaches 3.0 per cycle). The real loops `defilter_up`, `xorbuf2` and `xorbuf3`
  show the same, and the probes reproduce them. Window fillers that are loads slow the window from 48 fillers on, with load-queue
  stalls.
- **Not followed up:** `vpermd` beside other lane-crossing instructions, `vpmovzx*` and `vpermq` ymm between other vector work (both
  above), and the front-end probes (`f_*`), which used a NOP with a displacement that the op-cache field rule counts, so they say
  nothing.

### Measured in round 13 and not modeled

- **Scalar moves in the instruction data.** Legacy `movss xmm, xmm` and `movsd xmm, xmm` have no dependency on the destination
  register in the data (two in a row: 2.00 cycles measured, 1.00 predicted); the entry is the same for every CPU and in upstream
  uiCA. `vmovss xmm, xmm, xmm` has latency 0 from its first source (measured 1).
- **Multiplies with an indexed memory operand.** `mul` and `mulx` with an indexed memory operand have a third macro-op (two per
  iteration: 4.00 cycles against 2.00). Five development loops have the form; all are predicted too fast.
- **One multiply beside other ALU work.** A `mul` beside `cmov` or `imul` adds exactly 1.00 cycle, and beside n `lea` or `add` the
  loop takes (n + 6) / 4 cycles with the queue of one scheduler stalling. No rule reproduced the probes and the real loops together;
  like the scheduler choice of round 12 above, it is open.


### Measured in round 14 and not modeled (ICX)

- **Stores that alternate.** Data-waiting and address-waiting stores slow each other at 24 + 24. A limit per store port reproduces
  the store-address side (onset 48 measured, 52 modeled) and not the store-data side (56 to 60 measured; 52 with a limit of 30, 68
  without).
- **Zero idioms.** An integer vector operation that reads a register last written by a zero idiom (`pxor x, x`) takes about 4
  cycles on its other input, however long ago the idiom ran (shuffles 2.5 on average). A rule reproduces 103 of 115 such probes,
  but the three development loops it gains are on paths the probes do not cover.
- **Uop cache.** A block with more than 18 uops in a 32-byte half is not cached. Bodies of 7-byte NOPs run 9 % slower from the uop
  cache than predicted; bodies of 7-byte `mov` do not.
- **Microcoded SHA instructions** (`sha256msg1`, `sha256msg2`, `sha1msg2`) are 5 to 33 % too fast in the model; one alone costs a
  cycle more. No setting of the microcode stall reproduces the probes.
- **Taken branches** alternating between ports 6 and 0 fail the guard sets. **4K aliasing** explains none of the 27 loops the
  diagnosis had put in that class, and it cannot be predicted from the code.
- **ADL-P.** The hardware runs two taken loop branches per cycle when no chain holds the loop (a 3-uop loop takes 0.56 cycles,
  the model 1.00). A candidate gives +0.3 points on ADL-P's development loops with an interval that spans zero; it is not in.

### Measured in round 15 and not modeled

- **ADL-E.** Lane-crossing permutes beside flexible fillers run 8 to 21 % slower on the chip than predicted (the chip binds the
  flexible uops worse than least-loaded assignment). FMA chains headed by an xmm FP operation are about 13 % fast. In saturated
  independent mixes the class rule binds some 1-cycle uops to ports A and B (8 `vaddps` + 4 `vpaddd`: 5.07 cycles, measured 4.00).
  Short microcoded forms (`phaddd`, `vblendvps` xmm, `vhaddps`) cost 3 cycles each plus 0.5 per iteration on the chip. `mulss` and
  `mulsd` feed integer operations with a delay of 2; the map gives 3. The development loops predicted too fast are mostly byte and
  word vector-integer code.
- **ADL-P.** The write-back rule is about 0.3 cycles short with two 3-cycle uops beside a chain, and too slow when 3-cycle uops
  already saturate port 1.

### Measured in round 16 and not modeled

- **Pointers whose relation is set outside the loop.** With `lea rdi, [rsi+8]` before the loop, or with two pointers loaded from memory,
  the model cannot know that `[rdi]` and `[rsi+8]` are the same address, and treats them as different. A stride in a register that is
  set outside the loop is an unknown number too: after `add rdi, rcx` with 8 in `rcx`, `[rdi]` is not recognized as the `[rdi+8]` of the
  iteration before.
- **8- and 16-bit register writes** other than a constant (`mov cl, dl`, `add cl, 1`) give an unknown value.
- **ADL-P** renames a store and a load that are written with the same index: the chip does not (`mov [rsi+rcx*8], rax` and its reload with
  four adds: measured 9.0, predicted 4.0). **ADL-E**: the same for a read-modify-write with an index (measured 7.0, predicted 1.0 to
  2.0). A switch (`memRenamingRulesForAll`) fixes both, but no development loop changes with it, so it is off there.
- **ICX**: a short chain through memory takes about 1.5 cycles more than forwarding explains (one add: measured 7.5, predicted 6.0).

## Round 16 (current model)

"Before" is the fork's `improve-r15` at `8b49ef2` (branch `model-r15`), "after" is `addr-match` at `cc1d425` (branch `model-r16`; not
pushed yet). Round 16 changes ZEN3, ICX, ADL-P and ADL-E in one way: **a load finds the store it reads from by the address, not by how the
address is written.** Before, base, index, scale and displacement had to agree one by one, so a chain through memory was missed when
the pointer advances between store and load, when the stack frame moves, or when one of the two uses a pointer computed by `lea`.
Recognized now: constants added to a register and displacements (`add rdi, 8` between `[rdi+8]` and `[rdi]`), `lea`, register copies,
sums and differences of registers, 32-bit arithmetic, sign and zero extension, `push`, `pop`, `call`, `ret`, and RIP-relative addresses.

Whether such a load is renamed (0 cycles) or forwarded comes from 457 probe loops on the four CPUs: ICX always forwards. ZEN3, ADL-P and ADL-E
rename only from the latest execution of the store instruction; ZEN3 also only with at most 15 stores in between, ADL-P only with
base + displacement addresses, ADL-E not for a read-modify-write with an index. On ZEN3 these conditions hold for every load.
Example, cycles per iteration of `mov rax, [rdi]; add rax, 1; mov [rdi+8], rax; add rdi, 8` with a loop branch, on ICX: measured 6.6,
before 1.4, now 6.0; with four adds instead of one: measured 9.0, before 2.0, now 9.0.

The probe loops within 10 % of the measurement (moving pointers, stack frames, widths; 148 per CPU):

| | ICX | ZEN3 | ADL-P | ADL-E |
|---|---:|---:|---:|---:|
| before | 32 | 57 | 65 | 41 |
| after | 73 | 101 | 106 | 62 |

Real loops rarely need it: 4 or 5 development loops per CPU have a load with a new store. At 1,000 cycles, at each loop's own alignment
(the rule for adopting the change was written before the first score):

| Model | Loops | Within 10 %, per library | 95 % interval of the difference | Loops in / out | Predictions changed |
|---|---:|---:|---:|---:|---:|
| ICX | 1029 | 84.41 -> 84.48 % | +0.00 to +0.23 | 1 / 0 | 1 |
| ZEN3 | 961 | 77.35 -> 77.35 % | 0 | 0 / 0 | 12 |
| ADL-P | 874 | 88.91 -> 89.00 % | +0.00 to +0.25 | 1 / 0 | 1 |
| ADL-E | 829 | 75.64 -> 75.72 % | +0.00 to +0.25 | 1 / 0 | 1 |

The loop that changes on every CPU is a PNG filter (spng `defilter_sub2`, GCC -O2): measured 2.96 / 3.11 / 3.72 / 3.50 cycles on ICX / ZEN3 /
ADL-P / ADL-E, before 1.44 / 1.27 / 1.00 / 1.46, now 3.00 / 4.50 / 3.50 / 3.50. The other 11 on ZEN3 come from the limit of 15 stores: 7
move toward the measurement and 4 away. The development loops are the ones the change was scored on, so this is not a test; the
held-out split was not scored.

The numbers below are those of the accuracy gate (the held-out sets of rounds 9 and 10), which wuica reproduces exactly. Three of the
22,905 predictions changed, all toward the measurement: a BHive block of OpenSSL (ZEN3 10 -> 20 cycles, measured 19.6; ICX 11 -> 12,
measured 12.7) and one of OpenBLAS (ZEN3 2 -> 13, measured 12.5). The gate's numbers were accepted with this change.

### ZEN3 — measured on a Ryzen 7 7735U (Zen 3+)

| Set | Loops | Tool | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---|---:|---:|---:|---:|
| real-code blocks (bhive6) | 1895 | uiCA ZEN3, before | 85.9% | 89.6% | 93.4% | 3.7% |
|  |  | uiCA ZEN3, after | 85.9% | 89.7% | 93.5% | 3.7% |
| real-code blocks (bhive5) | 1941 | uiCA ZEN3, before | 85.7% | 88.6% | 93.8% | 3.7% |
|  |  | uiCA ZEN3, after | 85.7% | 88.7% | 93.8% | 3.6% |
| random loops (holdout8), unchanged | 1956 | uiCA ZEN3 | 77.1% | 86.4% | 94.9% | 3.7% |
| random loops (holdout7), unchanged | 1960 | uiCA ZEN3 | 76.2% | 85.6% | 94.9% | 3.9% |

The 21 dogfood loops (ZEN3, not gated) are unchanged: within 10 % 81.0 % (MAPE 5.1 %).

### ICX and ADL-P

ICX changes by one block of bhive5 (1,726 to 1,727 of 1,928 loops within 10 %). ADL-P's numbers are those of round 15.

| Set | ICX: loops | ≤5% | ≤10% | ≤20% | MAPE | ADL-P: loops | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| random loops (holdout8) | 1867 | 70.9% | 86.0% | 98.3% | 3.6% | 1923 | 83.9% | 90.9% | 97.0% | 2.6% |
| real-code blocks (bhive6) | 1869 | 81.6% | 88.3% | 96.3% | 3.3% | 1837 | 89.3% | 92.1% | 94.2% | 3.5% |
| random loops (holdout7) | 1879 | 71.0% | 85.8% | 97.8% | 3.9% | 1933 | 83.1% | 91.1% | 96.9% | 2.8% |
| real-code blocks (bhive5) | 1928 | 82.1% | 89.6% | 97.0% | 3.0% | 1896 | 89.2% | 93.5% | 95.3% | 3.9% |

## Rounds 6 to 15

The results, changes and method of each earlier round are in [ACCURACY-HISTORY.md](ACCURACY-HISTORY.md).

## Limits

- These are prototype models of the fork, not models by the authors of uiCA. Their parameters were fitted to measurements; the
  instruction data comes from [uops.info](https://uops.info) (for ICX: Rocket Lake data, with a few corrections; for ADL-E:
  uops.info's ADL-E data, whose ports the fork synthesizes from rules read from throughput probes).
- Each model was measured on a single machine (one Zen 3+ laptop CPU, one Alder Lake laptop CPU for both ADL-P and ADL-E, one Ice
  Lake-SP server CPU).
  Other CPUs of the same microarchitecture can differ (clock domains, microcode, memory).
- The loops are small, run from the caches, and have no branches inside the loop body. Throughput under cache misses, branch
  mispredictions or frequency changes is not modeled.
- Random loops do not represent typical code; the real-code blocks are closer to it but come from one benchmark collection.
