# Accuracy of the experimental models: rounds 6 to 16

The results, changes and method of the model rounds before the current one, as they were written at the time. The current
numbers, the policy and the known errors are in [ACCURACY.md](ACCURACY.md).

## Round 16

"Before" is the fork's `improve-r15` at `8b49ef2` (branch `model-r15`), "after" is `addr-match` at `cc1d425` (branch
`model-r16`; not pushed yet). Round 16 changes ZEN3, ICX, ADL-P and ADL-E in one way: **a load finds the store it reads from by
the address, not by how the address is written.** Before, base, index, scale and displacement had to agree one by one, so a
chain through memory was missed when the pointer advances between store and load, when the stack frame moves, or when one of the
two uses a pointer computed by `lea`. Recognized now: constants added to a register and displacements (`add rdi, 8` between
`[rdi+8]` and `[rdi]`), `lea`, register copies, sums and differences of registers, 32-bit arithmetic, sign and zero extension,
`push`, `pop`, `call`, `ret`, and RIP-relative addresses.

Whether such a load is renamed (0 cycles) or forwarded comes from 457 probe loops on the four CPUs: ICX always forwards. ZEN3,
ADL-P and ADL-E rename only from the latest execution of the store instruction; ZEN3 also only with at most 15 stores in
between, ADL-P only with base + displacement addresses, ADL-E not for a read-modify-write with an index. On ZEN3 these
conditions hold for every load. Example, cycles per iteration of `mov rax, [rdi]; add rax, 1; mov [rdi+8], rax; add rdi, 8` with
a loop branch, on ICX: measured 6.6, before 1.4, now 6.0; with four adds instead of one: measured 9.0, before 2.0, now 9.0.

The probe loops within 10 % of the measurement (moving pointers, stack frames, widths; 148 per CPU):

| | ICX | ZEN3 | ADL-P | ADL-E |
|---|---:|---:|---:|---:|
| before | 32 | 57 | 65 | 41 |
| after | 73 | 101 | 106 | 62 |

Real loops rarely need it: 4 or 5 development loops per CPU have a load with a new store. At 1,000 cycles, at each loop's own
alignment (the rule for adopting the change was written before the first score):

| Model | Loops | Within 10 %, per library | 95 % interval of the difference | Loops in / out | Predictions changed |
|---|---:|---:|---:|---:|---:|
| ICX | 1029 | 84.41 -> 84.48 % | +0.00 to +0.23 | 1 / 0 | 1 |
| ZEN3 | 961 | 77.35 -> 77.35 % | 0 | 0 / 0 | 12 |
| ADL-P | 874 | 88.91 -> 89.00 % | +0.00 to +0.25 | 1 / 0 | 1 |
| ADL-E | 829 | 75.64 -> 75.72 % | +0.00 to +0.25 | 1 / 0 | 1 |

The loop that changes on every CPU is a PNG filter (spng `defilter_sub2`, GCC -O2): measured 2.96 / 3.11 / 3.72 / 3.50 cycles on
ICX / ZEN3 / ADL-P / ADL-E, before 1.44 / 1.27 / 1.00 / 1.46, now 3.00 / 4.50 / 3.50 / 3.50. The other 11 on ZEN3 come from the
limit of 15 stores: 7 move toward the measurement and 4 away. The development loops are the ones the change was scored on, so
this is not a test; the held-out split was not scored.

The numbers below are those of the accuracy gate (the held-out sets of rounds 9 and 10), which wuica reproduces exactly. Three
of the 22,905 predictions changed, all toward the measurement: a BHive block of OpenSSL (ZEN3 10 -> 20 cycles, measured 19.6;
ICX 11 -> 12, measured 12.7) and one of OpenBLAS (ZEN3 2 -> 13, measured 12.5). The gate's numbers were accepted with this
change.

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

## Real loops by round

What each round did to the shares of "Real hot loops" in [ACCURACY.md](ACCURACY.md#real-hot-loops), as written after round 16.

- **Round 12** changed only ZEN3. Its held-out share went from 64.2 to 71.7 % (per loop from 67.0 to 73.8 %), and its mean absolute
  error per library from 9.8 to 8.7 %. A paired bootstrap over the 63 held-out libraries gives +7.6 points, with a 95 % interval of
  +2.9 to +13.0. The development share went from 70.9 to 76.1 %. No prediction of ADL-P or ICX changed, so their rows are those of
  round 11.
- **Round 13** corrected three things in ZEN3 that probe loops showed to be wrong ("Round 13" below), and no other model. The held-out ZEN3 row is that of round 12's model: a first candidate of this
  round was scored on the held-out part (70.1 %, round 12's model 71.7 %) and dropped, and the model that was kept was not scored on it. On the development part, 89 of the 961 predictions changed: the share within 10
  % stayed at 76.1 % (76.09 to 76.05; 10 loops in, 8 out), the loops within 5 % went from 538 to 552 and the mean absolute error
  per loop from 7.6 to 7.4 %.
- **Round 14** changed only ICX, with three mechanisms that probe loops on the Xeon Gold 6314U measured ("Round 14" below). The held-out part was not scored again, so the held-out ICX row is that of round
  11's model. On the development part the share went from 77.1 to 84.3 % (per loop from 76.8 to 83.5 %; 790 to 859 of the 1,029
  loops, 91 in and 22 out) and the mean absolute error per loop from 7.5 to 6.2 %. A paired bootstrap over the 111 development
  libraries gives +7.2 points, with a 95 % interval of +3.8 to +11.2. The development loops are the ones the round worked from,
  so this is not a test.
- **Round 15** added ADL-E and changed ADL-P ("Round 15" below). The held-out part was
  not scored for either: ADL-E has no held-out row, and the held-out ADL-P row is that of round 11's model. The round itself was
  scored with `-minCycles 3000`, as the fork's round was: 76.0 % for ADL-E and 88.3 % for ADL-P (from 86.9 % with the model
  before the round, at 500 cycles as at 3,000; "Round 15" below). At wuica's default window of 1,000 cycles the same model gives
  75.6 % and 88.9 %. ADL-E's development set is the 829 of the 874 loops whose two measurement passes on the E-core agree within
  3 %.
- **Round 16** lets a load find its store by the address instead of the way it is written ("Round 16" above), on all four
  models. It matters for few real loops: on the development part one prediction changes on ICX, ADL-P and ADL-E and 12 on ZEN3.
  The held-out part was not scored again.
- **Earlier rounds' figures** in these notes (and in the sections of the rounds below) were scored at 500 cycles, the default of
  wuica then and of uiCA.
- **The other tools' rows** (llvm-mca and upstream uiCA) were not run again for rounds 12 to 16: they do not depend on the fork's
  model. There is no llvm-mca row for ADL-E (LLVM's `gracemont` uses the P-core's scheduling model).
- **Before round 11** the held-out shares were 76.1 % (ADL-P), 68.0 % (ICX) and 50.7 % (ZEN3). The mean absolute error per library
  went from 8.7 to 7.3 %, from 8.5 to 6.2 % and from 12.8 to 9.8 %.

## Known errors as of round 16

Two ZEN3 errors found in round 9 and studied in round 10 remain open; the symptoms below are given with the predictions of round
10, and the accuracy gate prints the current prediction of each dogfood loop. The loop benchmarks that reproduce them are in the
fork: `microbench/lb/r9a.txt`, `r9b.txt`, `r9c.txt` and `r10a.txt` to `r10d.txt`, built and measured with `microbench/lb/lb.py`
and predicted with `lb/lbpred.py`. Their measurements are in `microbench/measurements/lb/`, the comparison of the policies in
`microbench/measurements/lb/r10_policies.txt`, and the dogfood loops in `microbench/dogfood/`.

Round 12 fixed a third error (table-lookup chains, below) and modeled part of the second (lane-crossing instructions share a unit).
Its probe loops are in the fork's `microbench/pb` (`pbgen.py` and `pbgen2.py` write them, `pb.py` builds and measures them, `pp.py`
predicts them), with their measurements, including the per-queue dispatch-stall counters, in `microbench/measurements/pb/`.

### Table-lookup chains (fixed in round 12)

**Symptom.** The table-driven CRC steps of the real loops took 8.02, 7.98 and 7.00 cycles per iteration on the Ryzen 7 7735U and
were predicted at 7, 7 and 6. The diagnosis of the round-11 misses found 29 development loops of this kind.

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
- *ALU-port contention as the cause.* One more macro-op that needs no ALU makes the prefix sum as slow as one more ALU op: a
  `nop` 1.34, an eliminated `mov` 1.34, a `lea` 1.42, a load 1.37 (`r10a`: `q_ps_*`); two accumulators with one `nop` 1.53
  (`q_s2_nop`). Loops of 1-cycle chains without loads stay at 1.00 with 6 macro-ops (`q_c3n`, `q_c2n2`).
- *Loads or stores taking ALU issue slots.* 3 loads + 3 adds + `dec; jne`: 1.17; 2 stores + 3 adds: 1.00 (`q_l3a3`, `q_s2a3`).
- *Fused CMP/TEST + Jcc on an ALU.* It takes no ALU slot (3 adds + `inc` + `cmp; jne`: 1.00, `b_a3cmp`), but all branches share two
  branch units, fused DEC + Jcc included (`r9c`). Moving the fused pairs to their own two ports fixed the first and broke loops with
  several branches (round 9, reverted); with a limit of two branch uops per cycle the prefix sum is still 1.25.
- *Port-assignment policies* (simulated against all loops of `r9a`, `r9b`, `r10a`): least occupancy as now (occupancy updated
  per uop within the dispatch cycle, a slot freed one cycle after dispatch, ties to the least recently used port); the slot
  freed at issue, visible to the next cycle (the reviewer's H1); ties to the lowest port (H2); round robin per port set or over
  all ALUs; by issue slot; least occupancy at the start of the cycle; dispatch to any free ALU (round 9: random sets -1.4 to
  -2.4 points); steering a uop to its producer's port (-20 points). None reproduces both the 1.00 of the prefix sum and the 1.34
  with a `nop`.
- *Store-queue backpressure* (the reviewer's reading of "without the store it is slower"): with the store's data taken off the chain
  (`mov [rsi+rax*4], r12d`) the loop stays at 1.00 (`q_ps_sti`). Adding a `nop` to the store-less reduction does not change its
  speed (1.09 -> 1.07, `q_s_nop1`), so the cause is not the number of macro-ops per dispatch cycle either.

**Unexplained.** What makes a loop with one or two load-op accumulator chains slow down by a third when it gets a fifth macro-op
that does not execute. On Intel the same loops really are slow on the Xeon Gold 6314U (sum 1.39, prefix sum 1.43, two
accumulators 1.72 cycles per iteration; original uiCA ICL predicts 1.48, 1.61, 1.89) and run at 0.97-1.00 on the Core i7-12650H
(ADL-P predicts 1.00).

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
`vpmovzxbw` 4.49, `vinserti128` + `vpermq` 4.58, `vpmovzxbw` + `vpermq` 5.23, three kinds 6.39 and 7.22. They were predicted at
2.0 to 3.3 cycles before and at 4.0 to 7.0 now (`sharedThroughputKeys`: `vextracti128`/`f128`, `vinserti128`/`f128`,
`vperm2i128`/`f128`, `vpermq`, `vpermpd`, `vpermd` and `vpermps` ymm, the ymm broadcasts, `vpmovzx*` and `vpmovsx*` ymm). 42 of
the 58 probes of the set are within 5 % (30 before). Not reproduced: `vpmovzxbw` and `vpermq` take 1.0 cycle each, not 1.27,
when other vector work lies between them (2 of them and 4 `vpaddw`: 2.00 cycles, predicted 2.51 before and now), and `vpermd`,
which has no throughput limit in the data, costs 1.34 cycles beside the others.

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
- *Pipe choice independent of order:* the same mix takes 5.58 grouped, 5.22 interleaved, 5.59 with the shuffles first
  (`m_mix_*`), so the pipes are chosen when the uops enter the scheduler (supports the reviewer's H3 in part). Mixes of 8-10
  uops balance perfectly (4 `vmulps` + 6 `vpalignr`: 3.35, `m_m4p6`), so a split structure that saturates one shuffle pipe early
  is not supported at moderate pressure. Round robin per uop type or globally predicts 7.0 and is ruled out
  (`r10_policies.txt`).
- *A flat throughput limit for `vpermd`* (tried in round 9): 1, 2, 4, 8 in a row take 1.00, 2.65, 5.35, 10.64 cycles, but 2 and
  4 with `vaddps` between them take 2.00 and 3.91 (`r10d`).
- *A dispatch burst of `vpermd`* (the reviewer's H4): `nop`s between them do not help (4 with `nop`s: 5.35).
- *The FP non-scheduling-queue window as the main cause*: it explains long FMA chains (round 9) but moves the predictions for
  the dogfood loops above by tenths.

**Unexplained.** Why lane-crossing permutes cost more in mixes than their port data says: `udiv_v` without its two `vperm2i128`
takes 5.74 instead of 7.33 cycles, and the model predicts 5.00 instead of 5.20 (`r10c`); 2 `vperm2i128` + 4 `vpshufd` take 2.41
(model 2.00). The shared unit of round 12 explains mixes of lane-crossing instructions with each other, not these mixes with
other shuffles.

### Measured in round 12 and not modeled

The probes of round 12 measured several other mechanisms. They are recorded in the fork's `CHANGES.md` and are not part of the
model:

- **Fusion by operand form.** The retired macro-ops of the probes (`e_*`) and of the real loops agree: `cmp m, imm`, `test m,
  imm` and `cmp m, r` are not fused with a following Jcc (`cmp r, m`, `test m, r`, the register forms and `add r, m` are), and a
  Jcc that starts a 64-byte line is fused like any other. As a rule it cost 0.9 points on the development loops (1 loop in, 10
  out): nine one-cycle loops of the strlen, memchr and memcmp shape become 1.3 to 1.5 cycles in the model, while the hardware
  keeps them at 1.00 with the extra macro-op. The rule is right; it exposes the model's error on small loops (the scalar chains
  above).
- **Fused register-writing pairs on two units.** Five `inc` + `jz` pairs per iteration take 2.50 cycles and four `add` + `jnz` 4.00
  (the chain): two per cycle, on scheduler 0 (ALU0) or scheduler 3 (ALU3 with the branch unit). As a port set of ALU0 or ALU3 the
  model runs five branches in two cycles (measured 2.50), and the development share drops by 0.1 points. It needs a uop that
  occupies two units.
- **How an operation gets its scheduler.** The schedulers receive up to six macro-ops per cycle, at most two per scheduler, and
  each serves one ALU and one AGU or the branch unit (AMD's software optimization guide for family 19h, 2.10.1). The model assigns
  each uop to the least-loaded port, and these probes are not reproduced: ALU mixes with an instruction that has one port (1
  `imul` + 4 `add`: 1.75 cycles, model 1.25; 4 `imul` + 4 `rorx` + 4 `add`: 6.50, model 4.00, though 4 + 4 without the adds take 4.00); 12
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

- **Pointers whose relation is set outside the loop.** With `lea rdi, [rsi+8]` before the loop, or with two pointers loaded from
  memory, the model cannot know that `[rdi]` and `[rsi+8]` are the same address, and treats them as different. A stride in a
  register that is set outside the loop is an unknown number too: after `add rdi, rcx` with 8 in `rcx`, `[rdi]` is not
  recognized as the `[rdi+8]` of the iteration before.
- **8- and 16-bit register writes** other than a constant (`mov cl, dl`, `add cl, 1`) give an unknown value.
- **ADL-P** renames a store and a load that are written with the same index: the chip does not (`mov [rsi+rcx*8], rax` and its
  reload with four adds: measured 9.0, predicted 4.0). **ADL-E**: the same for a read-modify-write with an index (measured 7.0,
  predicted 1.0 to 2.0). A switch (`memRenamingRulesForAll`) fixes both, but no development loop changes with it, so it is off
  there.
- **ICX**: a short chain through memory takes about 1.5 cycles more than forwarding explains (one add: measured 7.5, predicted 6.0).

## Round 15

"Before" is the fork's `improve-r14` at `2af510d` (branch `model-r14`), "after" is `improve-r15` at `8b49ef2` (branch `model-r15`),
whose model is that of `ea69a4a`: `8b49ef2` only adds the entry in `CHANGES.md`. Round 15 adds ADL-E and changes ADL-P; ZEN3 and
ICX are unchanged. Each mechanism was measured with probe loops on the Core i7-12650H and checked on a batch of random loops
generated after it was frozen; the fork's commit messages and `CHANGES.md` have the measurements. The development split was
scored with `-minCycles 3000` (from `084ced3` on): with write-back conflicts the default window of 500 cycles can end in a
transient. The reference's default stays 500; wuica's default window became 1,000 cycles after the round ("The simulation
window").

**ADL-E** (on an E-core; the 829 development loops whose two measurement passes agree within 3 %, 111 libraries):

| Step (cumulative) | Fork commit | Within 10 %, per library | per loop | MAPE |
|---|---|---:|---:|---:|
| ADL-P's configuration as is | | 17.8 % | 15.9 % | 29.7 % |
| back end from throughput probes (ports synthesized from the operands; least-loaded port assignment) | `27366e1` | 58.7 % | 56.8 % | 12.2 % |
| vector queue, scheduler, register file, ymm FP split, domain-crossing delays per direction | `6de47d2` | 67.6 % | 66.5 % | 8.5 % |
| FP logic operations without the crossing delay; GPR-vector crossing latencies | `80cf4ea` | 67.3 % | 67.3 % | 8.2 % |
| flags renamed as one unit; vector zero idioms take no port | `9f26f27` | 69.9 % | 69.1 % | 7.9 % |
| round forms read their destination; FMA and other results conflict on ports A and B | `66e9311` | 70.9 % | 70.3 % | 7.8 % |
| the same at 3,000 cycles | `66e9311` | 71.9 % | 70.9 % | 7.7 % |
| `vpermq` / `vpermpd` and legacy `movss` / `movsd` read their destination; scalar moves are integer-domain; three write-back classes; at 3,000 cycles | `084ced3` | 76.0 % | 74.9 % | 7.1 % |

**ADL-P** (874 development loops, at 3,000 cycles): write-back conflicts on port 1 for uops with a general-purpose register result
(`ea69a4a`): within 10 % per library 86.9 to 88.3 % (766 to 776 loops; 95 % interval of the gain +0.0 to +3.4 points), within 5 %
636 to 653 loops, MAPE 5.0 to 4.7 %.

The development loops are the ones the round worked from, so these are not tests; the held-out split was not scored for ADL-E or
again for ADL-P. ADL-E has no set in the accuracy gate (it was not measured on the random loops).

The numbers below are those of the accuracy gate (the held-out sets of rounds 9 and 10), which wuica reproduces exactly; 146 of
the 7,589 ADL-P predictions changed. The shares within 10 % and within 5 % rise or stay on all four sets: the gate's numbers were
accepted with this change.

### ADL-P — measured on a Core i7-12650H (P-core)

| Set | Loops | Tool | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---|---:|---:|---:|---:|
| random loops (holdout8) | 1923 | uiCA ADL-P, before | 83.7% | 90.8% | 97.0% | 2.6% |
|  |  | uiCA ADL-P, after | 83.9% | 90.9% | 97.0% | 2.6% |
| real-code blocks (bhive6) | 1837 | uiCA ADL-P, before | 89.3% | 92.1% | 94.2% | 3.5% |
|  |  | uiCA ADL-P, after | 89.3% | 92.1% | 94.2% | 3.5% |
| random loops (holdout7) | 1933 | uiCA ADL-P, before | 82.9% | 90.9% | 96.8% | 2.8% |
|  |  | uiCA ADL-P, after | 83.1% | 91.1% | 96.9% | 2.8% |
| real-code blocks (bhive5) | 1896 | uiCA ADL-P, before | 89.2% | 93.4% | 95.3% | 3.9% |
|  |  | uiCA ADL-P, after | 89.2% | 93.5% | 95.3% | 3.9% |

### ZEN3 and ICX

Round 15 changed no prediction of these models: ZEN3's numbers are those of round 13, ICX's those of round 14.

| Set | ZEN3: loops | ≤5% | ≤10% | ≤20% | MAPE | ICX: loops | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| random loops (holdout8) | 1956 | 77.1% | 86.4% | 94.9% | 3.7% | 1867 | 70.9% | 86.0% | 98.3% | 3.6% |
| real-code blocks (bhive6) | 1895 | 85.9% | 89.6% | 93.4% | 3.7% | 1869 | 81.6% | 88.3% | 96.3% | 3.3% |
| random loops (holdout7) | 1960 | 76.2% | 85.6% | 94.9% | 3.9% | 1879 | 71.0% | 85.8% | 97.8% | 3.9% |
| real-code blocks (bhive5) | 1941 | 85.7% | 88.6% | 93.8% | 3.7% | 1928 | 82.1% | 89.5% | 97.0% | 3.0% |

The 21 dogfood loops (ZEN3, not gated): within 10 % 81.0 % (MAPE 5.1 %).

## Round 14

"Before" is the fork's `improve-r13` at `ba47b19` (branch `model-r13`), "after" is `improve-r14` at `2af510d` (branch `model-r14`),
whose model is that of `aced137`: `2af510d` only adds the entry in `CHANGES.md`. Round 14 changed only ICX. Each mechanism was
measured with probe loops on the Xeon Gold 6314U and kept because it reproduces them; the fork's commit messages and `CHANGES.md`
have the measurements. The three mechanisms, with the development split (1,029 loops) after each:

| Step (cumulative) | Fork commit | Within 10 %, per library | Loops within 10 % | within 5 % | MAPE |
|---|---|---:|---:|---:|---:|
| round 13 | `ba47b19` | 77.1 % | 790 | 579 | 7.5 % |
| three scheduler queues: ALU and vector uops 84, loads and store-address uops 46, store-data uops 38 | `c421e94` | 81.0 % | 837 | 633 | 6.6 % |
| an AES round next to another vector operation takes a cycle more in each direction; `sha1rnds4` has latency 6 and 2 cycles more on its second source | `6f4722f` | 82.8 % | 850 | 641 | 6.4 % |
| the uop cache holds a loop body per set: 64 sets of 6 entries, an overfilled set keeps 4 | `aced137` | 84.3 % | 859 | 652 | 6.2 % |

- **Scheduler queues.** Window probes (two independent multiply chains separated by N uops that wait for the first; 717 loops): the
  slowdown starts at 64 waiting ALU or vector uops, 48 loads, 48 store-address uops and 36 store-data uops, and the kinds do not
  share one pool. The model had one pool of 160. Probes with waiting uops within 5 %: 184 to 446 of 507. A side effect is not
  understood: 191 development predictions get faster (the model picks other ports at issue when issue stops earlier), 136 of them
  away from the measurement.
- **AES and SHA chains.** 14 of the 78 missed core-bound loops have their error in the carried chain, all with AES rounds or
  `sha1rnds4`. AES and SHA chain probes within 5 %: 23 to 52 of 56.
- **Uop cache.** Bodies larger than the uop cache were 8 to 48 % too fast (SHA-256, Keccak, chacha20). The capacity is per set:
  three 64-byte blocks 4 KiB apart overflow with 9 entries in all, two do not. On a batch of 54 bodies of real instruction mixes
  that was predicted before it was measured, 52 are within 5 % (11 before). The line written in advance asked for 10 of the 11
  bodies of 360 to 439 entries; 9 are within 5 % (two at -5.2 and -5.5 %), so that group missed it by one loop. The rule was taken
  with this known: 12 of the 13 development loops it changes have 440 entries or more, where 35 of 35 probes are within 5 %, and the
  hardware counters put 64 to 85 % of their uops on the legacy decoders. The 13th (blake3's SSE4.1 kernel, a smaller body that
  overfills a set) moves by +0.9 %; the counters put 2 % of its uops there.

The numbers below are those of the accuracy gate (the held-out sets of rounds 9 and 10), which wuica reproduces exactly; 957 of
the 7,543 ICX predictions changed. The share within 10 % falls by 0.2 to 0.3 points on three of the four sets and the share within
5 % rises on all four: the gate's numbers were accepted with this change.

### ICX — measured on a Xeon Gold 6314U (Ice Lake-SP)

| Set | Loops | Tool | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---|---:|---:|---:|---:|
| random loops (holdout8) | 1867 | uiCA ICX, before | 70.8% | 86.0% | 98.5% | 3.6% |
|  |  | uiCA ICX, after | 70.9% | 86.0% | 98.3% | 3.6% |
| real-code blocks (bhive6) | 1869 | uiCA ICX, before | 81.3% | 88.6% | 96.3% | 3.3% |
|  |  | uiCA ICX, after | 81.6% | 88.3% | 96.3% | 3.3% |
| random loops (holdout7) | 1879 | uiCA ICX, before | 70.7% | 85.9% | 98.0% | 3.9% |
|  |  | uiCA ICX, after | 71.0% | 85.8% | 97.8% | 3.9% |
| real-code blocks (bhive5) | 1928 | uiCA ICX, before | 81.8% | 89.8% | 96.8% | 3.0% |
|  |  | uiCA ICX, after | 82.1% | 89.5% | 97.0% | 3.0% |

### ZEN3 and ADL-P

Round 14 changed no prediction of these models: ZEN3's numbers are those of round 13, ADL-P's those of round 11.

| Set | ZEN3: loops | ≤5% | ≤10% | ≤20% | MAPE | ADL-P: loops | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| random loops (holdout8) | 1956 | 77.1% | 86.4% | 94.9% | 3.7% | 1923 | 83.7% | 90.8% | 97.0% | 2.6% |
| real-code blocks (bhive6) | 1895 | 85.9% | 89.6% | 93.4% | 3.7% | 1837 | 89.3% | 92.1% | 94.2% | 3.5% |
| random loops (holdout7) | 1960 | 76.2% | 85.6% | 94.9% | 3.9% | 1933 | 82.9% | 90.9% | 96.8% | 2.8% |
| real-code blocks (bhive5) | 1941 | 85.7% | 88.6% | 93.8% | 3.7% | 1896 | 89.2% | 93.4% | 95.3% | 3.9% |

The 21 dogfood loops (ZEN3, not gated): within 10 % 81.0 % (MAPE 5.1 %).

## Round 13

"Before" is the fork's `improve-r12` at `aee92a7` (branch `model-r12`), "after" is `improve-r13` at `ba47b19` (branch `model-r13`),
whose model is that of `a28292c`: `ba47b19` only adds the entry in `CHANGES.md`. Round 13 changed only ZEN3 and added no parameter.
Each correction was measured with probe loops on the Ryzen 7 7735U and kept because the model was wrong on them, not for a score;
the fork's commit messages and `CHANGES.md` have the measurements. The three corrections:

- A prefetch is one load, without the ALU uop the generated data gave it (`d30a604`; three `add` and k prefetches run at 1.00 cycle
  for k up to 2 and at 2.00 for k = 4 and 6; 25 of 25 probes within 5 %, 10 before).
- `movq` between two vector registers is an integer-domain operation (`9ce2ba9`).
- The shuffles of floating-point vectors are integer-domain operations, and `movss` and `movsd` between two vector registers are
  floating-point operations (`a28292c`; both under "FP mixes and lane-crossing permutes" above).

On the development split (961 loops), 89 predictions changed, 51 of them toward the measurement (their mean error went from 7.6 to
5.7 %). The share within 10 % per library stayed at 76.1 % (76.09 to 76.05; per loop 74.6 to 74.8 %, 10 loops in and 8 out), the
loops within 5 % went from 538 to 552 and the MAPE from 7.6 to 7.4 %. The loops that left the 10 % band are integer code that
shuffles with `shufps` (random123 philox, blake3 sse2) and loops with a prefetch beside a multiply (abseil lowlevelhash): they were
predicted too fast before, and the corrections remove a delay or an ALU uop that the hardware does not have. The held-out split of
the real hot loops was not scored again. The numbers below are those of the accuracy gate (the held-out sets of rounds 9 and 10,
the dogfood loops), which wuica reproduces exactly; 15 of their ZEN3 predictions changed (10 in bhive6, 5 in bhive5).

### ZEN3 — measured on a Ryzen 7 7735U (Zen 3+)

| Set | Loops | Tool | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---|---:|---:|---:|---:|
| random loops (holdout8) | 1956 | uiCA ZEN3, before | 77.1% | 86.4% | 94.9% | 3.7% |
|  |  | uiCA ZEN3, after | 77.1% | 86.4% | 94.9% | 3.7% |
| real-code blocks (bhive6) | 1895 | uiCA ZEN3, before | 85.6% | 89.4% | 93.2% | 3.8% |
|  |  | uiCA ZEN3, after | 85.9% | 89.6% | 93.4% | 3.7% |
| random loops (holdout7) | 1960 | uiCA ZEN3, before | 76.2% | 85.6% | 94.9% | 3.9% |
|  |  | uiCA ZEN3, after | 76.2% | 85.6% | 94.9% | 3.9% |
| real-code blocks (bhive5) | 1941 | uiCA ZEN3, before | 85.6% | 88.5% | 93.7% | 3.7% |
|  |  | uiCA ZEN3, after | 85.7% | 88.6% | 93.8% | 3.7% |

The 21 dogfood loops (ZEN3, not gated): within 10 % 81.0 % before and after (MAPE 5.1 %).

### ADL-P and ICX

Rounds 12 and 13 changed no prediction of these models; their numbers were those of round 11.

| Set | ADL-P: loops | ≤5% | ≤10% | ≤20% | MAPE | ICX: loops | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| random loops (holdout8) | 1923 | 83.7% | 90.8% | 97.0% | 2.6% | 1867 | 70.8% | 86.0% | 98.5% | 3.6% |
| real-code blocks (bhive6) | 1837 | 89.3% | 92.1% | 94.2% | 3.5% | 1869 | 81.3% | 88.6% | 96.3% | 3.3% |
| random loops (holdout7) | 1933 | 82.9% | 90.9% | 96.8% | 2.8% | 1879 | 70.7% | 85.9% | 98.0% | 3.9% |
| real-code blocks (bhive5) | 1896 | 89.2% | 93.4% | 95.3% | 3.9% | 1928 | 81.8% | 89.8% | 96.8% | 3.0% |

## Round 12

"Before" is the fork's `improve-r11` at `5429430` (branch `model-r11`), "after" is `improve-r12` at `aee92a7` (branch `model-r12`),
whose model is that of `377cf6a`: `a42d97a` and `aee92a7` only add the probe loops and `CHANGES.md`. Round 12 changed only ZEN3. It
worked from the development split of the real hot loops and from probe loops measured on the Ryzen 7 7735U ("Known errors as of
round 16" above);
the fork's `CHANGES.md` lists the probes, the development numbers of each change and what was measured and not kept. The three
changes:

- Loads whose address has a scaled index (scale 2, 4 or 8), or a base, an index and a displacement, take one cycle more
  (`complexAddressLoadDelay`, `f900acd`).
- Four integer scheduler queues of 26 entries, one per ALU with its AGU or with the branch unit; issue stops when a queue has no room
  for a full issue group (`schedulerQueues`, a parameter of round 11, `34f5a2c`). The size is the one that puts the slowdowns of the
  window probes where they were measured (AMD documents 24 entries).
- The lane-crossing and ymm-widening instructions share one throughput limit (`sharedThroughputKeys`, `377cf6a`).

On the development split (961 loops), the share within 10 % per library went from 70.9 to 76.1 % (per loop from 68.8 to 74.6 %, MAPE
from 8.6 to 7.6 %). The numbers below are those of the accuracy gate (the held-out sets of rounds 9 and 10, the dogfood loops), which
wuica reproduces exactly.

### ZEN3 — measured on a Ryzen 7 7735U (Zen 3+)

| Set | Loops | Tool | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---|---:|---:|---:|---:|
| random loops (holdout8) | 1956 | uiCA ZEN3, before | 76.9% | 86.3% | 95.2% | 3.7% |
|  |  | uiCA ZEN3, after | 77.1% | 86.4% | 94.9% | 3.7% |
| real-code blocks (bhive6) | 1895 | uiCA ZEN3, before | 85.9% | 89.1% | 93.0% | 3.8% |
|  |  | uiCA ZEN3, after | 85.6% | 89.4% | 93.2% | 3.8% |
| random loops (holdout7) | 1960 | uiCA ZEN3, before | 75.9% | 85.5% | 95.0% | 4.0% |
|  |  | uiCA ZEN3, after | 76.2% | 85.6% | 94.9% | 3.9% |
| real-code blocks (bhive5) | 1941 | uiCA ZEN3, before | 85.8% | 88.3% | 93.5% | 3.8% |
|  |  | uiCA ZEN3, after | 85.6% | 88.5% | 93.7% | 3.7% |

The 21 dogfood loops (ZEN3, not gated): within 10 % 81.0 % before and after (MAPE 5.3 % before, 5.1 % after).

### ADL-P and ICX

Round 12 changed no prediction of these models; their numbers are those of round 11.

| Set | ADL-P: loops | ≤5% | ≤10% | ≤20% | MAPE | ICX: loops | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| random loops (holdout8) | 1923 | 83.7% | 90.8% | 97.0% | 2.6% | 1867 | 70.8% | 86.0% | 98.5% | 3.6% |
| real-code blocks (bhive6) | 1837 | 89.3% | 92.1% | 94.2% | 3.5% | 1869 | 81.3% | 88.6% | 96.3% | 3.3% |
| random loops (holdout7) | 1933 | 82.9% | 90.9% | 96.8% | 2.8% | 1879 | 70.7% | 85.9% | 98.0% | 3.9% |
| real-code blocks (bhive5) | 1896 | 89.2% | 93.4% | 95.3% | 3.9% | 1928 | 81.8% | 89.8% | 96.8% | 3.0% |

## Round 11

"Before" is the fork's `improve-r10` at `7301b04` (branch `model-r10`), "after" is `improve-r11` at `5429430` (branch
`model-r11`). The predictions of `5429430` are those of `7b8f800`, which only lacked the name of ZEN3's port `q`.
The fork's round 11 worked from the development split of the real hot loops and from microbenchmarks; the fork's `CHANGES.md`
lists the mechanisms, their sources and the development numbers. The numbers below are those of the accuracy gate (the held-out
sets of rounds 9 and 10, the dogfood loops), which wuica reproduces exactly.

### ZEN3 — measured on a Ryzen 7 7735U (Zen 3+)

| Set | Loops | Tool | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---|---:|---:|---:|---:|
| random loops (holdout8) | 1956 | uiCA ZEN3, before | 76.4% | 85.7% | 94.8% | 3.8% |
|  |  | uiCA ZEN3, after | 76.9% | 86.3% | 95.2% | 3.7% |
| real-code blocks (bhive6) | 1895 | uiCA ZEN3, before | 85.6% | 88.8% | 92.8% | 3.9% |
|  |  | uiCA ZEN3, after | 85.9% | 89.1% | 93.0% | 3.8% |
| random loops (holdout7) | 1960 | uiCA ZEN3, before | 75.1% | 84.6% | 93.9% | 4.2% |
|  |  | uiCA ZEN3, after | 75.9% | 85.5% | 95.0% | 4.0% |
| real-code blocks (bhive5) | 1941 | uiCA ZEN3, before | 85.0% | 87.7% | 93.4% | 3.9% |
|  |  | uiCA ZEN3, after | 85.8% | 88.3% | 93.5% | 3.8% |

### ADL-P — measured on a Core i7-12650H (P-core)

| Set | Loops | Tool | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---|---:|---:|---:|---:|
| random loops (holdout8) | 1923 | uiCA ADL-P, before | 83.8% | 90.7% | 97.0% | 2.6% |
|  |  | uiCA ADL-P, after | 83.7% | 90.8% | 97.0% | 2.6% |
| real-code blocks (bhive6) | 1837 | uiCA ADL-P, before | 89.2% | 91.5% | 94.1% | 3.6% |
|  |  | uiCA ADL-P, after | 89.3% | 92.1% | 94.2% | 3.5% |
| random loops (holdout7) | 1933 | uiCA ADL-P, before | 83.2% | 90.9% | 96.8% | 2.8% |
|  |  | uiCA ADL-P, after | 82.9% | 90.9% | 96.8% | 2.8% |
| real-code blocks (bhive5) | 1896 | uiCA ADL-P, before | 89.1% | 92.6% | 95.3% | 3.2% |
|  |  | uiCA ADL-P, after | 89.2% | 93.4% | 95.3% | 3.9% |

### ICX — measured on a Xeon Gold 6314U

| Set | Loops | Tool | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---|---:|---:|---:|---:|
| random loops (holdout8) | 1867 | uiCA ICX, before | 70.4% | 85.6% | 98.2% | 3.7% |
|  |  | uiCA ICX, after | 70.8% | 86.0% | 98.5% | 3.6% |
| real-code blocks (bhive6) | 1869 | uiCA ICX, before | 82.0% | 88.2% | 96.2% | 3.3% |
|  |  | uiCA ICX, after | 81.3% | 88.6% | 96.3% | 3.3% |
| random loops (holdout7) | 1879 | uiCA ICX, before | 70.5% | 85.8% | 97.8% | 3.9% |
|  |  | uiCA ICX, after | 70.7% | 85.9% | 98.0% | 3.9% |
| real-code blocks (bhive5) | 1928 | uiCA ICX, before | 82.7% | 89.7% | 96.9% | 3.0% |
|  |  | uiCA ICX, after | 81.8% | 89.8% | 96.8% | 3.0% |

The 21 dogfood loops (ZEN3, not gated): within 10 % 57.1 % before, 81.0 % after (MAPE 5.3 %).

## Round 10

"Before" is the fork's `improve-r9` at `640e40e` (branch `model-r9`), "after" is `improve-r10` at `7301b04` (branch `model-r10`).
With loop benchmarks on the Ryzen (`microbench/lb/r10a.txt` to `r10d.txt`), the round looked for the scheduler behavior behind two
ZEN3 errors left open in round 9: the scalar prefix sum and the shuffle-heavy vector loops. One mechanism was found and modeled (a
bypass delay between vector domains); the two errors themselves are not fixed.

### ZEN3 — measured on a Ryzen 7 7735U (Zen 3+)

| Set | Loops | Tool | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---|---:|---:|---:|---:|
| random loops (holdout8) | 1956 | uiCA ZEN3, before | 76.3% | 85.6% | 94.7% | 3.9% |
|  |  | uiCA ZEN3, after | 76.4% | 85.7% | 94.8% | 3.8% |
|  |  | llvm-mca `znver3` | 43.3% | 56.0% | 75.9% | 17.0% |
| real-code blocks (bhive6) | 1895 | uiCA ZEN3, before | 85.6% | 88.8% | 92.8% | 3.9% |
|  |  | uiCA ZEN3, after | 85.6% | 88.8% | 92.8% | 3.9% |
|  |  | llvm-mca `znver3` | 67.4% | 71.3% | 80.7% | 11.6% |
| dogfood loops (gcc -O3, measured in the dogfood runs) | 21 | uiCA ZEN3, before |  | 57.1% |  |  |
|  |  | uiCA ZEN3, after |  | 57.1% |  |  |

### ADL-P — measured on a Core i7-12650H (P-core)

| Set | Loops | Tool | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---|---:|---:|---:|---:|
| random loops (holdout8) | 1923 | uiCA ADL-P, before | 83.8% | 90.7% | 97.0% | 2.6% |
|  |  | uiCA ADL-P, after | 83.8% | 90.7% | 97.0% | 2.6% |
|  |  | uiCA RKL (original uiCA) | 43.4% | 48.0% | 67.2% | 17.6% |
|  |  | llvm-mca `alderlake` | 29.3% | 33.8% | 44.4% | 35.2% |
| real-code blocks (bhive6) | 1837 | uiCA ADL-P, before | 89.2% | 91.5% | 94.1% | 3.6% |
|  |  | uiCA ADL-P, after | 89.2% | 91.5% | 94.1% | 3.6% |
|  |  | uiCA RKL (original uiCA) | 68.0% | 70.4% | 75.7% | 12.2% |
|  |  | llvm-mca `alderlake` | 63.7% | 66.2% | 72.8% | 20.3% |

### ICX — measured on a Xeon Gold 6314U (Ice Lake-SP)

| Set | Loops | Tool | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---|---:|---:|---:|---:|
| random loops (holdout8) | 1867 | uiCA ICX, before | 70.4% | 85.6% | 98.2% | 3.7% |
|  |  | uiCA ICX, after | 70.4% | 85.6% | 98.2% | 3.7% |
|  |  | uiCA ICL (original uiCA) | 65.1% | 78.7% | 93.1% | 6.3% |
|  |  | llvm-mca `icelake-server` | 42.2% | 54.7% | 71.0% | 22.5% |
| real-code blocks (bhive6) | 1869 | uiCA ICX, before | 82.0% | 88.2% | 96.2% | 3.3% |
|  |  | uiCA ICX, after | 82.0% | 88.2% | 96.2% | 3.3% |
|  |  | uiCA ICL (original uiCA) | 79.3% | 84.8% | 92.8% | 5.0% |
|  |  | llvm-mca `icelake-server` | 64.9% | 70.1% | 77.0% | 12.0% |

ADL-P and ICX are unchanged by construction (the change is in the ZEN3 configuration only).

### Change in round 10

- ZEN3: a vector value arrives one cycle later (`domainBypassDelay`) when it passes between the integer domain (`vpaddd`,
  `vpalignr`, shifts, blends, `vpmuludq`, ...), the floating-point domain (`vmulps`, `vmaxps`, `vandps`, FMA, ...) and the
  lane-crossing permutes `vperm2i128`/`vperm2f128`. Measured: 4-op chains alternating `vpaddd`/`vmaxps`, `vpalignr`/`vmaxps` or
  `vpalignr`/`vandps` take 8.0 cycles per iteration (predicted 4.0 before, 8.0 now), `vperm2i128`/`vpaddd` twice 12.95
  (8.0 -> 12.0); chains within one domain stay at 4.0. Development sets: dev13, dev11 and holdout5 +0.1 point each (7 loops
  fixed, none broken).

### Not fixed

The scalar prefix sum and the shuffle-heavy loops: see "Known errors as of round 16" above.

Dogfood loops (ZEN3, measured / before / after): `fir8_s` 5.20 / 4.51 / 4.51, `fir8_s2` 6.66 / 5.26 / 5.41, `udiv_v` 7.31 / 5.20 /
5.33, `udiv_v2` 2.69 / 2.24 / 2.24, `psum_v2` 4.22 / 3.35 / 3.32, `psum` 1.00 / 1.36 / 1.36.

### Method of round 10

- **Held out**: random loops `holdout8` (`microbench/fuzz/fuzz_gen.py`, profile `mem`, seed 15, 2000 loops) and BHive blocks `bhive6`
  (seed 6, 250 per program, none in `bhive1`-`bhive5`), generated and measured on all three machines at the start of the round, scored
  once at the end. Measurement as in round 7.
- **Development**: loop benchmarks measured for this round (`microbench/lb/r10a.txt`-`r10d.txt`, loops called from C on buffers, the
  slope per iteration from perf cycles) and the dogfood loops. The bypass delay was checked against the earlier development and
  check sets (`dev13`, `dev11`, `holdout5`, the development half of `bhive1`, `bhive3`) and hand-written sets; none got worse.

## Round 9

"Before" is the fork's `improve-r8` at `c899be7` (the model of the previous wuica data, branch `model-r8`), "after" is `improve-r9`
at `640e40e` (the model of the branch `model-r9`). This round fixed bugs that two dogfood runs of wuica found by measuring real loops
on the Ryzen. The held-out sets check that nothing else got worse; the dogfood loops and new loop benchmarks measure the fixes.

### ZEN3 — measured on a Ryzen 7 7735U (Zen 3+)

| Set | Loops | Tool | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---|---:|---:|---:|---:|
| random loops (holdout7) | 1960 | uiCA ZEN3, before | 74.8% | 84.4% | 93.7% | 4.2% |
|  |  | uiCA ZEN3, after | 74.8% | 84.4% | 93.7% | 4.2% |
|  |  | llvm-mca `znver3` | 42.9% | 55.2% | 75.3% | 18.0% |
| real-code blocks (bhive5) | 1941 | uiCA ZEN3, before | 85.0% | 87.7% | 93.4% | 3.9% |
|  |  | uiCA ZEN3, after | 85.0% | 87.7% | 93.4% | 3.9% |
|  |  | llvm-mca `znver3` | 68.4% | 71.8% | 80.8% | 12.1% |
| dogfood loops (gcc -O3, measured in the dogfood runs) | 21 | uiCA ZEN3, before |  | 47.6% |  |  |
|  |  | uiCA ZEN3, after |  | 57.1% |  |  |

### ADL-P — measured on a Core i7-12650H (P-core)

| Set | Loops | Tool | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---|---:|---:|---:|---:|
| random loops (holdout7) | 1933 | uiCA ADL-P, before | 83.2% | 90.9% | 96.8% | 2.8% |
|  |  | uiCA ADL-P, after | 83.2% | 90.9% | 96.8% | 2.8% |
|  |  | uiCA RKL (original uiCA) | 42.7% | 47.1% | 66.3% | 16.8% |
|  |  | llvm-mca `alderlake` | 27.8% | 32.3% | 42.9% | 35.9% |
| real-code blocks (bhive5) | 1896 | uiCA ADL-P, before | 89.1% | 92.6% | 95.3% | 3.2% |
|  |  | uiCA ADL-P, after | 89.1% | 92.6% | 95.3% | 3.2% |
|  |  | uiCA RKL (original uiCA) | 68.6% | 71.3% | 77.1% | 13.6% |
|  |  | llvm-mca `alderlake` | 66.1% | 68.8% | 75.1% | 18.4% |

### ICX — measured on a Xeon Gold 6314U (Ice Lake-SP)

| Set | Loops | Tool | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---|---:|---:|---:|---:|
| random loops (holdout7) | 1879 | uiCA ICX, before | 70.5% | 85.8% | 97.8% | 3.9% |
|  |  | uiCA ICX, after | 70.5% | 85.8% | 97.8% | 3.9% |
|  |  | uiCA ICL (original uiCA) | 63.3% | 78.4% | 92.5% | 6.3% |
|  |  | llvm-mca `icelake-server` | 41.0% | 53.0% | 71.4% | 22.5% |
| real-code blocks (bhive5) | 1928 | uiCA ICX, before | 82.7% | 89.7% | 96.9% | 3.0% |
|  |  | uiCA ICX, after | 82.7% | 89.7% | 96.9% | 3.0% |
|  |  | uiCA ICL (original uiCA) | 79.5% | 85.6% | 93.4% | 4.8% |
|  |  | llvm-mca `icelake-server` | 65.5% | 69.5% | 77.7% | 11.9% |

On the held-out sets no share changed: no prediction of holdout7 changed, and 20 ZEN3 predictions of bhive5 changed without moving
a block across the 10 % line. The random loops load from size-aligned addresses, store through registers that are not rewritten
between the stores and have no long FP dependency chains, so this round's rules do not apply to them.

### Changes in round 9

- ZEN3: the store-line rule (two stores per cycle only to the same cache line) compares the values of the address registers within an
  iteration (a version per register and an offset from added immediates), not their names. A byte histogram with 8
  `inc dword ptr [rsp+rdx*4+D]` and `movzx edx, ...` between them (dogfood `hist_c`): 8.00 cycles per iteration measured, predicted
  6.08 before (both store-data ports), 8.00 now.
- ZEN3, ADL-P, ICX: loads that cross a 64-byte line block their load port for 2, 3 and 2 cycles (`splitLoadCycles`). The rule
  applies where the loop's addresses make the crossing knowable: for loads whose address registers only change by adding
  immediates, the offsets and the stride are known, and the start address is assumed to have the alignment with the fewest
  crossings. gcc's 8-tap FIR (8 unaligned ymm loads, of which 3.7 cross a line per iteration as counted by
  `ls_misal_loads.ma64`): 5.85 measured, 4.10 -> 5.71; the same loads from a 64-byte aligned pointer: ZEN3 6.00 (4.00 -> 5.78),
  ADL-P 5.07 (2.67 -> 5.02), ICX 6.00 (4.00 -> 6.00). The three FIR variants are now ranked with the right winner (the
  2-aligned-loads + shuffle variant). Loads at constant addresses are not modeled, and neither is the longer latency of crossing
  loads (+1 cycle on the Ryzen, +6 to +7 on the Intel CPUs). The original Intel models are unchanged.
- ZEN3: at most 56 uops for the FP pipes wait in the FP scheduler; younger ones wait in order in the non-scheduling queue and cannot be
  dispatched before they enter it (`fpSchedulerSize`). A chain of 16 / 24 FMAs per iteration: 10.09 / 18.86 cycles measured,
  8.33 / 12.00 -> 9.12 / 18.27. Dogfood: AVX2 prefix sum 4.22 measured, 3.04 -> 3.35; vectorized division 7.31, 5.02 -> 5.20.

Not fixed (measured, see the fork's `microbench/lb/` and `microbench/measurements/lb/`):

- The scalar prefix sum (`add edx, [rdi+rax*4]; mov [rsi+rax*4], edx; inc rax; cmp rcx, rax; jne`): 1.00 measured, 1.36 predicted;
  a sum reduction without the store: 1.07, 1.55. In the model, the index chain (`inc rax`) loses ALU ports to the older accumulator
  chain, which falls behind by the load latency, so the loads come late. Measured: a fused CMP/TEST + Jcc takes no ALU slot (3 adds +
  `inc` + `cmp; jne`: 1.00 cycles, predicted 1.50), but all branches share two branch units, fused DEC + Jcc included. Moving fused
  CMP/TEST pairs to two branch ports fixed the first and broke loops with several branches (reverted); dispatching ALU uops to any free
  ALU (not bound at issue) fixed the prefix sums but lowered the random loops by 1.4 to 2.4 points; steering a uop to the port of its
  producer lowered them by 20 points.
- Shuffle-heavy vector loops are still 13–29% optimistic (dogfood `fir8_s`, `fir8_s2`, `udiv_v`, `udiv_v2`, `psum_v2`). Measured:
  8 `vmulps` + 6 `vpalignr` take 5.58 cycles (the model balances them over FP0-FP2 perfectly: 4.67); `vpermd` costs 1.33 cycles when
  two or more are in a loop, 1.00 alone, and less next to `vpaddd` (a throughput limit fit the loops with two or more and broke the
  others; not kept).

### Method of round 9

- **Held out**: random loops `holdout7` (`microbench/fuzz/fuzz_gen.py`, profile `mem`, seed 14, 2000 loops) and BHive blocks `bhive5`
  (seed 5, 250 per program, none in `bhive1`-`bhive4`), generated and measured on all three machines before any model change, scored
  once at the end.
- **Development**: the 21 dogfood loops (`microbench/dogfood/`, measured by the dogfood runs) and three sets of small loop benchmarks
  measured for this round (`microbench/lb/r9a.txt`, `r9b.txt`, `r9c.txt`: loops called from C on buffers, the slope per iteration from
  perf cycles); every change was checked against the earlier development and check sets (`dev13`, `dev11`, `holdout5`, the
  development half of `bhive1`, `bhive3`) and the hand-written sets, and kept only if none got worse.

## Round 8

"Before" is the fork's `improve-r7` at `f4a7868` (the model of the previous wuica data, branch `model-r7`), "after" is `improve-r8`
at `c899be7` (the model of the branch `model-r8`).

### ZEN3 — measured on a Ryzen 7 7735U (Zen 3+)

| Set | Loops | Tool | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---|---:|---:|---:|---:|
| random loops (holdout6) | 1968 | uiCA ZEN3, before | 73.3% | 83.7% | 94.1% | 4.4% |
|  |  | uiCA ZEN3, after | 73.8% | 84.0% | 94.7% | 4.2% |
|  |  | llvm-mca `znver3` | 42.0% | 54.0% | 73.6% | 18.5% |
| real-code blocks (bhive4) | 1939 | uiCA ZEN3, before | 86.0% | 89.0% | 93.7% | 3.7% |
|  |  | uiCA ZEN3, after | 86.0% | 89.1% | 93.7% | 3.7% |
|  |  | llvm-mca `znver3` | 69.8% | 72.8% | 82.4% | 10.8% |

### ADL-P — measured on a Core i7-12650H (P-core)

| Set | Loops | Tool | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---|---:|---:|---:|---:|
| random loops (holdout6) | 1922 | uiCA ADL-P, before | 83.2% | 90.5% | 96.5% | 2.7% |
|  |  | uiCA ADL-P, after | 83.2% | 90.5% | 96.5% | 2.7% |
|  |  | uiCA RKL (original uiCA) | 44.2% | 48.5% | 66.9% | 17.0% |
|  |  | llvm-mca `alderlake` | 28.2% | 32.8% | 44.6% | 35.2% |
| real-code blocks (bhive4) | 1884 | uiCA ADL-P, before | 90.5% | 93.7% | 95.9% | 2.9% |
|  |  | uiCA ADL-P, after | 90.5% | 93.7% | 95.9% | 2.9% |
|  |  | uiCA RKL (original uiCA) | 69.2% | 71.8% | 76.9% | 13.2% |
|  |  | llvm-mca `alderlake` | 68.2% | 71.5% | 77.7% | 17.5% |

### ICX — measured on a Xeon Gold 6314U (Ice Lake-SP)

| Set | Loops | Tool | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---|---:|---:|---:|---:|
| random loops (holdout6) | 1855 | uiCA ICX, before | 69.8% | 84.4% | 97.4% | 4.0% |
|  |  | uiCA ICX, after | 70.1% | 84.6% | 97.5% | 4.0% |
|  |  | uiCA ICL (original uiCA) | 63.9% | 77.8% | 92.3% | 6.4% |
|  |  | llvm-mca `icelake-server` | 42.3% | 54.2% | 71.0% | 22.7% |
| real-code blocks (bhive4) | 1895 | uiCA ICX, before | 83.1% | 89.8% | 96.9% | 3.0% |
|  |  | uiCA ICX, after | 83.1% | 89.8% | 96.9% | 3.0% |
|  |  | uiCA ICL (original uiCA) | 80.4% | 86.4% | 93.7% | 4.7% |
|  |  | llvm-mca `icelake-server` | 69.9% | 74.5% | 81.4% | 10.1% |

Within 10% on the random loops: ZEN3 +0.3, ICX +0.2 points, ADL-P unchanged (no ADL-P change in this round); on the real-code
blocks ZEN3 +0.1, the others unchanged (the changes concern microcoded instructions and read-modify-write forms that are rare in
BHive). These are new sets, so the "before" numbers differ from round 7's "after" numbers on holdout5 and bhive3. On the development
set (dev13, not held out) the changes gave ZEN3 83.2 -> 84.2 %, ICX 86.5 -> 86.9 %. On the earlier random sets they gave ZEN3
dev11 81.7 -> 82.9, holdout5 83.1 -> 83.4, holdout4 84.6 -> 85.0, ICX dev11 87.2 -> 87.5, holdout4 85.8 -> 86.1. The fork's ICL
model (the original Intel model with the fork's instruction data) gives identical results before and after.

### Changes in round 8

- ZEN3: after a microcoded instruction (more than two macro-ops), the next op-cache entry delivers at most 4 macro-ops
  (`microcodeNextEntryOps`). Measured: 'vphaddw ymm4, ymm11, ymm13' (3 macro-ops) with K independent 'add r, 1' and dec/jnz takes
  2.00 cycles per iteration for K = 2-3, 2.67 for 4, 3.00 for 5-8 and 4.00 for 9-12; the same with NOPs or vector instructions instead
  of the adds, so the limit is the number of macro-ops, not the integer ALUs (`microbench/mb/mc8.txt`). Before, the model predicted
  2.00 up to K = 5.
- ZEN3: ADC and SBB on 8- or 16-bit memory form chains through memory of at least 7 cycles (uops.info: 5; measured 7.6 alone, 6.3-7.0
  in random loops).
- ICX: the loads of read-modify-write RCL and RCR get a store-forwarding delay of 4 instead of 5 ('rcl qword ptr [rsi+6656], cl' in a
  random loop: 11.1 cycles per iteration, predicted 13 before, 12 now).

Tried and not kept: the 7-cycle chain also for shifts and rotates on 8/16-bit memory on ZEN3, and the shorter forwarding delay for
all shifts and rotates on memory on ICX. Both helped the random loops of dev13 (ZEN3 +0.4, ICX +0.5 points) but made the hand-written
read-modify-write loops worse (ZEN3 82.9 -> 65.9 %, ICX 79.1 -> 58.9 % within 10 %), because alone or in short loops these chains
are longer than in random loops (on ICX the forwarding latency depends on timing, see round 4). Also tried: a limit of 3 or 5
macro-ops after microcode (dev13 83.3 / 83.6 % instead of 84.0 %), 8 cycles for the narrow chains, forwarding delay 3 for RCL/RCR
on ICX, and a lower latency through memory for ZEN3 CMPXCHG, CMPXCHG8B and CMPXCHG16B (measured 9.1-9.3, 9.7 and 14.5 cycles per
iteration, predicted 12, 11 and 18). For these CMPXCHG forms, lowering uops.info's memory latency by 3 or 4 changed no prediction,
so the chain that the model builds for them comes from elsewhere; this round did not find where. This round also found no ADL-P
change in the time it had: the mispredicted ADL-P loops of dev13 are spread thinly over many instructions.
`microbench/fuzz/ablate.py` was not run.

### Method of round 8

- **Random loops**: `microbench/fuzz/fuzz_gen.py` of the fork (profile `mem`), held-out set `holdout6` (seed 12, 2000 loops).
- **Real-code blocks**: BHive basic blocks (`microbench/real/bhive_gen.py`, seed 4, 250 blocks from each of 10 programs, none of
  them in the earlier sets `bhive1`-`bhive3`), held-out set `bhive4`.
- **Measurement**: as in round 7 (`perf stat`, user-mode cycles, pinned to one core, best of three runs, nothing else running on the
  machine, each run under an exclusive lease of the machine; unstable loops excluded).
- **Held out**: both sets were generated before any model change of this round, measured during the round without being looked at,
  and scored once, at the end (before and after), after the model was frozen. The changes were made on the development set
  `dev13` (seed 13), by grouping its mispredicted loops by probe instruction, and with hand-written loops
  (`microbench/mb/mc8.txt`). Each change was checked on the earlier random sets (`dev11`, `dev9`, `fresh`, `holdout4`,
  `holdout5`), the development half of `bhive1`, `bhive2`, `bhive3` and the hand-written sets (`clean3.py` read-modify-write sets,
  `mb/*.txt`). The full tables and reports are in the fork: `microbench/measurements/fuzz/{holdout6,bhive4}_table_r8.txt`.

## Round 7

"Before" is the fork's `improve-r6` at `21b0b17` (the model of the previous wuica data, branch `model-r6`), "after" is `improve-r7`
at `f4a7868` (the model of the branch `model-r7`).

### ZEN3 — measured on a Ryzen 7 7735U (Zen 3+)

| Set | Loops | Tool | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---|---:|---:|---:|---:|
| random loops (holdout5) | 1954 | uiCA ZEN3, before | 72.9% | 82.8% | 92.7% | 4.6% |
|  |  | uiCA ZEN3, after | 72.9% | 83.0% | 93.1% | 4.5% |
|  |  | llvm-mca `znver3` | 41.4% | 54.5% | 74.8% | 18.1% |
| real-code blocks (bhive3) | 1931 | uiCA ZEN3, before | 85.8% | 88.7% | 92.5% | 4.0% |
|  |  | uiCA ZEN3, after | 85.9% | 88.8% | 92.7% | 4.0% |
|  |  | llvm-mca `znver3` | 67.5% | 70.6% | 80.5% | 11.5% |

### ADL-P — measured on a Core i7-12650H (P-core)

| Set | Loops | Tool | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---|---:|---:|---:|---:|
| random loops (holdout5) | 1912 | uiCA ADL-P, before | 83.3% | 91.0% | 95.8% | 3.0% |
|  |  | uiCA ADL-P, after | 84.0% | 92.0% | 96.9% | 2.7% |
|  |  | uiCA RKL (original uiCA) | 41.0% | 45.0% | 63.7% | 18.2% |
|  |  | llvm-mca `alderlake` | 28.1% | 33.3% | 44.5% | 34.6% |
| real-code blocks (bhive3) | 1884 | uiCA ADL-P, before | 88.5% | 91.8% | 94.7% | 3.8% |
|  |  | uiCA ADL-P, after | 88.6% | 91.9% | 94.6% | 3.8% |
|  |  | uiCA RKL (original uiCA) | 66.1% | 68.9% | 75.1% | 14.6% |
|  |  | llvm-mca `alderlake` | 66.0% | 69.0% | 75.1% | 17.9% |

### ICX — measured on a Xeon Gold 6314U (Ice Lake-SP)

| Set | Loops | Tool | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---|---:|---:|---:|---:|
| random loops (holdout5) | 1863 | uiCA ICX, before | 70.5% | 85.9% | 97.4% | 4.0% |
|  |  | uiCA ICX, after | 70.3% | 86.5% | 98.0% | 3.9% |
|  |  | uiCA ICL (original uiCA) | 65.6% | 80.0% | 93.7% | 6.1% |
|  |  | llvm-mca `icelake-server` | 41.9% | 53.9% | 71.8% | 21.8% |
| real-code blocks (bhive3) | 1906 | uiCA ICX, before | 81.2% | 88.3% | 95.5% | 3.7% |
|  |  | uiCA ICX, after | 81.2% | 88.4% | 95.5% | 3.7% |
|  |  | uiCA ICL (original uiCA) | 78.0% | 84.4% | 92.4% | 5.6% |
|  |  | llvm-mca `icelake-server` | 64.4% | 69.6% | 77.0% | 14.1% |

Within 10% on the random loops: ZEN3 +0.2, ADL-P +1.0, ICX +0.6 points; on the real-code blocks +0.1 for each model (the
changes concern instructions and patterns that are rare in BHive). On the development set (dev11, not held out) the same changes
gave ZEN3 81.0 -> 81.7%, ADL-P 89.4 -> 90.4%, ICX 86.3 -> 87.2%. The fork's ICL model (the original Intel model with the fork's
instruction data) gives identical results before and after.

### Changes in round 7

- ADL-P: when the renamer computed a register's value (immediate folding: 64-bit add/sub with an 8-bit immediate, inc, dec, lea
  with base and displacement), a shift or rotate (also SHLX, SHRX, SARX, RORX) gets that register two cycles later
  (`foldedShiftDelay`). Measured: 'add r13, 2; shl r13, 5' takes 3 cycles per iteration, 'add r13, 2; and r13, r8' 1.
- ICX: store-to-load forwarding into the load of a load-op instruction ('add rdx, [rsi]') takes 5 cycles instead of 4
  (`loadOpForwardDelay`).
- ZEN3: a move from a vector to a general-purpose register (pmovmskb, pextr*, cvt*2si, movd/movq r, xmm, ...) uses three more slots
  of the integer ALUs.
- Single instructions, measured as loops of one instruction: AESKEYGENASSIST, CMPXCHG8B, CMPXCHG16B throughput (ADL-P, ICX),
  SHA256RNDS2 and SHA256MSG1 latency (ADL-P, ICX), ROUNDSS/ROUNDSD latency through the destination and CVTPI2PD throughput (ZEN3).

Tried and not kept (development set dev11 or the checks did not improve): an extra cycle when the result of a fast FP add on ADL-P
goes to another kind of instruction (measured: 'addps xmm5, xmm1; maxps xmm5, xmm5' 7 cycles, predicted 6; no loop of dev11 changed),
merge latency 2 for setcc r8 / cmov r16 on ADL-P, PHADD/PHSUB latency 3 on ADL-P, a longer front-end hold after microcoded ZEN3
instructions, other delays for the folded values (CMOVcc/ADC +1, every consumer +1), load-op forwarding delay 6 on ICX, 1, 2 or 4
additional ALU slots for ZEN3 vector-to-GPR moves.

### Method of round 7

- **Random loops**: `microbench/fuzz/fuzz_gen.py` of the fork (profile `mem`), held-out set `holdout5` (seed 10, 2000 loops).
- **Real-code blocks**: BHive basic blocks (`microbench/real/bhive_gen.py`, seed 3, 250 blocks from each of 10 programs, none of
  them in the earlier sets `bhive1` and `bhive2`), held-out set `bhive3`.
- **Measurement**: as in round 6 (`perf stat`, user-mode cycles, pinned to one core, best of three runs, nothing else running on the
  machine; unstable loops excluded).
- **Held out**: both sets were generated and measured before any model change of this round and scored once, at the end (before and
  after). The changes were made on the development set `dev11` (seed 11), found by grouping its mispredicted loops by probe
  instruction and with `microbench/fuzz/ablate.py`, and confirmed with hand-written loops (`microbench/mb/instr7.txt`, `fold7.txt`).
  Each change was checked on the earlier random sets (`dev9`, `fresh`, `holdout2`-`holdout4`), the development half of `bhive1`,
  `bhive2` and the hand-written sets. The full tables and reports are in the fork:
  `microbench/measurements/fuzz/{holdout5,bhive3}_table_r7.txt`.

## Round 6

"Before" is the fork at `adf62ae` (the model of the earlier wuica data), "after" is `improve-r6` at `9bed908` (the model of
the branch `model-r6`). The merge of `9bed908` with the crash fixes, `21b0b17`, gives the same predictions on all these loops.

### ZEN3 — measured on a Ryzen 7 7735U (Zen 3+)

| Set | Loops | Tool | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---|---:|---:|---:|---:|
| random loops (holdout4) | 1960 | uiCA ZEN3, before | 71.3% | 81.6% | 91.5% | 5.2% |
| | | uiCA ZEN3, after | 73.5% | 83.8% | 93.4% | 4.7% |
| | | llvm-mca `znver3` | 43.5% | 54.8% | 72.4% | 18.6% |
| real-code blocks (bhive2) | 1973 | uiCA ZEN3, before | 85.6% | 88.7% | 92.7% | 4.1% |
| | | uiCA ZEN3, after | 85.6% | 88.7% | 92.7% | 4.1% |
| | | llvm-mca `znver3` | 69.2% | 72.7% | 82.1% | 11.1% |

### ADL-P — measured on a Core i7-12650H (P-core)

| Set | Loops | Tool | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---|---:|---:|---:|---:|
| random loops (holdout4) | 1916 | uiCA ADL-P, before | 81.5% | 89.0% | 95.3% | 3.2% |
| | | uiCA ADL-P, after | 82.5% | 89.8% | 96.1% | 3.0% |
| | | uiCA RKL (original uiCA) | 43.1% | 47.9% | 67.2% | 17.1% |
| | | llvm-mca `alderlake` | 27.9% | 33.7% | 43.2% | 36.2% |
| real-code blocks (bhive2) | 1908 | uiCA ADL-P, before | 89.3% | 92.1% | 95.3% | 3.3% |
| | | uiCA ADL-P, after | 89.4% | 92.3% | 95.3% | 3.3% |
| | | uiCA RKL (original uiCA) | 68.0% | 70.9% | 76.2% | 14.0% |
| | | llvm-mca `alderlake` | 66.0% | 68.7% | 74.9% | 18.1% |

### ICX — measured on a Xeon Gold 6314U (Ice Lake-SP)

| Set | Loops | Tool | ≤5% | ≤10% | ≤20% | MAPE |
|---|---:|---|---:|---:|---:|---:|
| random loops (holdout4) | 1873 | uiCA ICX, before | 69.7% | 83.8% | 96.7% | 4.1% |
| | | uiCA ICX, after | 70.7% | 84.7% | 96.7% | 4.0% |
| | | uiCA ICL (original uiCA) | 64.4% | 79.4% | 93.2% | 6.2% |
| | | llvm-mca `icelake-server` | 41.3% | 53.4% | 69.0% | 23.8% |
| real-code blocks (bhive2) | 1936 | uiCA ICX, before | 82.8% | 89.6% | 96.8% | 3.2% |
| | | uiCA ICX, after | 82.8% | 89.6% | 96.8% | 3.2% |
| | | uiCA ICL (original uiCA) | 79.8% | 85.5% | 93.2% | 4.9% |
| | | llvm-mca `icelake-server` | 65.5% | 71.2% | 78.8% | 11.7% |

### Changes in round 6

- ZEN3: an instruction with more than two macro-ops is microcoded; it ends its op-cache entry, and the front end delivers nothing
  else while the microcode sequencer delivers its macro-ops (4 per cycle).
- ADL-P: uops.info's port data for indexed memory operands lacks the non-memory uops of about 3200 instruction forms; for these
  forms the ports of the non-indexed form are used instead. Store-to-load forwarding into loads that are not memory-renamed takes 5
  cycles instead of 4.
- ICX: measured latencies on the Xeon for horizontal add/subtract (+1 cycle) and dot products (DPPS +2, DPPD +1).

### Method of round 6

- **Random loops**: generated by `microbench/fuzz/fuzz_gen.py` of the fork (profile `mem`, seed 8): a few integer instructions,
  one or two probe instructions that cycle through all usable mnemonics, loads, stores and store/reload pairs, and a loop branch.
- **Real-code blocks**: basic blocks of the [BHive](https://github.com/ithemal/bhive) benchmark (`microbench/real/bhive_gen.py`,
  seed 2, 250 blocks from each of 10 programs, none of them in the earlier set), each run as the body of a loop with registers
  pointing into mapped memory. Blocks that crash, and prologue/epilogue blocks whose stack pointer moves every iteration, are
  excluded.
- **Measurement**: cycles per iteration with `perf stat` (user-mode cycles), pinned to one core, best of three runs, with nothing
  else running on the machine; loops whose two fastest runs differ by more than 2% or whose instruction count is off are excluded.
- **Held out**: both sets were generated and measured before any model change of this round and scored exactly twice, before and
  after. The changes were made on other sets (development set: seed 9; checks: earlier random sets and half of the earlier
  real-code set).
- All tools are compared on the same loops (those for which every tool gives a prediction). The full tables and reports are in the
  fork: `microbench/measurements/fuzz/{holdout4,bhive2}_table_*.txt`.
