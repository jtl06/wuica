# Accuracy of the experimental models

wuica reproduces the Python uiCA of the fork [jtl06/uiCA](https://github.com/jtl06/uiCA) exactly at equal options, so these
numbers hold for both when both run with the same simulation window. wuica's default window is 1,000 cycles, uiCA's 500
(`-minCycles 500` gives uiCA's default in wuica); each table says which window it was scored at ("The simulation window" below).
They cover the four models that the fork adds: **ZEN3** (AMD Zen 3), **ADL-P** (Alder Lake P-cores), **ICX** (Ice Lake server)
and, since round 15, **ADL-E** (Alder Lake E-cores, Gracemont). Each was measured on one machine. uiCA's original Intel models
are not measured here. Round 17 changes them only where uiCA or its instruction data has a mistake, in RIP-relative operands and RET
([DEVIATIONS.md](DEVIATIONS.md)): no loop of the sets below is affected. "Original uiCA" in the tables is the upstream uiCA with
its own instruction data, used as a reference.

Percentages are the share of loops whose predicted throughput is within 5, 10 or 20% of the measured one; MAPE is the mean absolute
percentage error. All tools are compared on the same loops (those for which every tool gives a prediction).

## Real hot loops

These are the numbers to judge the models by. The web page quotes the held-out column of the third set (below) next to each
prototype model. The first two sets are 1,844 hot loops from 175 open-source libraries (hashes, codecs, string functions, math
kernels and more; hand-written intrinsics as well as auto-vectorized code), built in 11 configurations of gcc 15 and clang 22
from the x86-64 baseline to x86-64-v4, and measured in place with performance counters on the three machines below. The
libraries are split in two: a development part, which model rounds 11 to 18 worked from, and a held-out part. The held-out part
was scored once for round 11, after that round was finished, and once again for round 12, under the same rule (tune on the
development part, score the held-out part once after the model is frozen). The rows below are therefore those of older models:
ZEN3 of round 12, ADL-P and ICX of round 11. For round 17 there is a third set of new libraries (below). Each share in the table
is the share of loops predicted within 10 % of the measured cycles per iteration, at the loop's own alignment, averaged per
library so that a library with many loops counts once. The held-out rows of wuica were scored at uiCA's default simulation
window of 500 cycles, the development rows of wuica at wuica's default of 1,000 cycles.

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
| development | ADL-E | wuica | 829 | 76.0% |
| development | ADL-P | wuica | 874 | 96.6% |
| | | llvm-mca 22, `alderlake` | 874 | 54.6% |
| development | ICX | wuica | 1029 | 93.4% |
| | | llvm-mca 22, `icelake-server` | 1029 | 55.6% |
| development | ZEN3 | wuica | 961 | 88.7% |
| | | llvm-mca 22, `znver3` | 961 | 44.8% |

The development rows of wuica are of the current model (round 18 and the two sections after it below).

**The third set** has 1,895 loops of 149 other libraries, measured on the same machines in December 2026 and split in the same way
([PORTING.md](PORTING.md#the-third-set-of-real-loops)). Its held-out half was scored on December 23, 2026, after the models of
round 17 were frozen. Round 18, "Fewer rules" and the new weights of ADL-P's limiter (below) changed the models afterwards; they were not scored on these loops, so
the held-out column is that of round 17, and the development column that of the current model. All at the default window of 1,000 cycles.

| Model | Development loops | Within 10 % | Held-out loops | Within 10 % |
|---|---:|---:|---:|---:|
| ADL-P | 719 | 97.3% | 768 | 95.4% |
| ICX | 825 | 95.8% | 912 | 94.5% |
| ZEN3 | 791 | 87.7% | 816 | 85.7% |

Counting every held-out loop once instead of every library:

| Model | Within 5 % | Within 10 % | Within 20 % | MAPE |
|---|---:|---:|---:|---:|
| ADL-P | 85.7% | 95.2% | 98.0% | 2.8% |
| ICX | 79.9% | 94.2% | 98.6% | 3.1% |
| ZEN3 | 70.0% | 85.3% | 95.0% | 5.0% |

The held-out loops with llvm-mca 22 (`-mcpu=alderlake`, `icelake-server`, `znver3`) next to wuica, averaged per library. Both
tools give a prediction for every loop:

| Model | Tool | Within 1 % | Within 5 % | Within 10 % | Within 20 % |
|---|---|---:|---:|---:|---:|
| ADL-P | wuica | 53.1% | 86.4% | 95.4% | 98.2% |
| | llvm-mca | 17.5% | 36.0% | 50.3% | 70.0% |
| ICX | wuica | 43.3% | 80.4% | 94.5% | 98.6% |
| | llvm-mca | 20.3% | 41.8% | 61.1% | 83.0% |
| ZEN3 | wuica | 39.5% | 70.1% | 85.7% | 95.2% |
| | llvm-mca | 20.0% | 32.7% | 45.9% | 72.2% |

This table comes from a second run over the held-out loops, later on the same day, with the same models: the first had not
recorded the shares within 1 %, and llvm-mca had not been run. It gave the same shares within 10 % and, like the first, showed
shares only. No model was changed after either run.

How exact the measurements are, from the development loops: the medians of two halves of a loop's nine runs differ by more than
1 % for about 2 % of the loops, and by more than 2 % for less than 1 %. Measuring with an `LFENCE` between the calls, a choice
that should not matter, moves 5 to 7 % of the loops by more than 1 %, about 2 % by more than 2 %, and under 1 % by more than 5 %.

The accuracy gate checks the development column (`real_loops_expected.json`).

How to read them:

- **The window.** The held-out rows of the first table were scored at uiCA's default window of 500 cycles (the held-out part is
  scored only once per model, so they were not scored again). Everything else of wuica is at its default window of 1,000 cycles.
- **Development and held out.** The models were made with the development loops in view, so those shares are better than what to
  expect on other code. From round 16 to 17 they rose from 89.0 to 96.4 % (ADL-P), 84.5 to 93.6 % (ICX) and 77.4 to 87.1 %
  (ZEN3) on the older set.

- **The machines.** ADL-P: Core i7-12650H, P-core. ADL-E: the same chip, E-core. ICX: Xeon Gold 6314U. ZEN3: Ryzen 7 7735U, a Zen 3+ laptop chip; the model
  has not been checked on a desktop or server Zen 3.
- **llvm-mca** is LLVM 22 with `-mcpu` as shown and `-iterations=1000`, on the loop's own instructions.
- **Upstream uiCA** has no model for these CPUs. The rows show its nearest model (Rocket Lake for Alder Lake P-cores, Ice Lake
  client for Ice Lake server) as a reference for what the new models add; they say nothing about uiCA's accuracy on the CPUs it
  does model.
- **The original Intel models** are not in the table: the benchmark has only been measured on these three machines.
- **Noise.** Re-measuring loops and swapping the accepted measurement moves a share by about 1.5 points; treat differences under
  2 points as noise.
- **What each round changed**, with its scores: "Real loops by round" in
  [ACCURACY-HISTORY.md](ACCURACY-HISTORY.md#real-loops-by-round). The other tools' rows do not depend on the fork's model and
  were run once. There is no llvm-mca row for ADL-E (LLVM's `gracemont` uses the P-core's scheduling model).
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

The development loops of the first table at three windows (within 10 %, averaged per library, and in loops; the current model):

| Model | Loops | 500 cycles | 1,000 cycles (default) | 3,000 cycles |
|---|---:|---:|---:|---:|
| ADL-E | 829 | 74.6% (615) | 76.0% (624) | 76.3% (625) |
| ADL-P | 874 | 96.6% (838) | 96.6% (840) | 96.6% (838) |
| ICX | 1029 | 93.0% (951) | 93.4% (956) | 93.9% (962) |
| ZEN3 | 961 | 88.4% (837) | 88.7% (846) | 87.5% (833) |

The predictions come from `crates/wuica/examples/batch_tp.rs` (`DATA_DIR ARCH [MIN_CYCLES]`; without `MIN_CYCLES`, the default
window) at each loop's own alignment. The accuracy gate and the tables of the older test sets below stay at 500 cycles: they
compare with predictions the reference made at its default.

The rounds below are scored on the older test sets (random loops and BHive blocks). These sets are easier than real loops and
are now a guard against regressions.

## Policy and the accuracy gate

The random held-out sets no longer discriminate between model variants: in rounds 7 to 10 the model changes moved them by tenths of a
point (round 10: ZEN3 holdout8 85.6 -> 85.7 %, no other held-out set moved). Further model work therefore starts from measured
real loops and an identified mechanism, isolated by probe loops, and not from tuning against the
random sets. The random sets remain the guard against regressions.

The guard is automatic. `crates/wuica/tests/accuracy_gate.rs` (suite `wuica:accuracy_gate` of `scripts/check.sh`, and so of CI)
predicts the 7,925 measured loops of `fixtures/generated/accuracy.jsonl.gz` and compares, per set and CPU, the share within
5/10/20 % and the MAPE with `crates/wuica/tests/accuracy_expected.json`. The loops are the held-out sets of rounds 9 and 10 for
ZEN3, ADL-P and ICX and the 21 dogfood loops, with their machine code and measured cycles; the fork's
`microbench/accuracy_export.py` generates the file, which is in the CI data asset. The gate reproduces the tables of this
document exactly: the same loops, and the throughput rounded to 2 decimals as the command-line tool prints it. It fails when a
share moves by more than 0.1 point (2 loops in about 1,900) or the MAPE by more than 0.02 point, in either direction. An
intended change is accepted with `WUICA_ACCURACY_ACCEPT=1 cargo test --release -p wuica --test accuracy_gate`. The dogfood loops
are printed loop by loop but not gated. A second test does the same for the development half of the third set of real loops, at
1,000 cycles, with `real_loops_expected.json`. The gate takes about 2 s (22,905 predictions on all cores of the development
Mac).

## The power limiter of ADL-P, measured again

After "Fewer rules", the weights of ADL-P's limiter were measured again: 1,130 loops that stop, of every kind of uop and width, and a
linear fit (mean error 1.4 %). A running cycle turned out to cost nothing, and code without 256-bit operations to have the same rate as
the rest, so the parameter `activityPerCycle` and one of the three rates are gone.

| Random loops that stop, made after the fit (3,000 cycles) | Count | Mean error before | after |
|---|---:|---:|---:|
| 256-bit code | 127 | 2.3% | 2.2% |
| with a raised power license | 5 | 8.1% | 2.3% |
| 128-bit and scalar code | 10 | 7.9% | 3.7% |

The trigger, 1.06, was picked with these loops. On the 719 development loops of the third set, 97.3 % are within 10 % (97.1 %
before; average of the libraries); 10 loops get better by more than a point and 6 worse. Without the limiter it is 95.7 %. No
held-out loop was scored.

## Fewer rules

After round 18, 41 parameters of the four models were taken out and 157 are left ([DESIGN.md](DESIGN.md#model-round-17) lists them
and says how they were chosen). Two were added or moved: ADL-P's loads with an index or RIP in the address are not renamed
(`memRenamingSimpleAddress`), and ADL-E has the same rule for loads that fail to forward as ADL-P and ICX, with values measured on
the E-core instead of two copied from the P-core. One stays as a behavior without a parameter: a load finds the store that has its
bytes behind a younger, narrower one. Different from the original Intel models are now:

| | ADL-P | ZEN3 | ICX | ADL-E |
|---|---:|---:|---:|---:|
| parameters, before | 84 | 70 | 54 | 40 |
| parameters, after | 63 | 58 | 42 | 36 |
| both sets of real loops, development, within 10 %, before | 96.9% | 88.7% | 94.1% | 75.7% |
| after | 96.8% | 88.5% | 94.1% | 76.0% |

The guard sets of the accuracy gate move by up to 0.7 points within 10 % (ICX, `holdout8`: 90.7 to 90.0 %), most by 0.1 or less. No
held-out loop was scored.

**What it gave up.** Some of these rules were seen clearly in probes, but hardly any real loop needs them. Without them these loops
are predicted worse (the mean error of the probe loops that the rule changes by more than 5 %, before and after):

| Rule | Model | Probe loops | Before | After |
|---|---|---:|---:|---:|
| two branches at most in a dispatch group | ZEN3 | 74 | 3% | 18% |
| a DIV whose high half is the remainder of the one before takes longer | ZEN3 | 96 | 6% | 30% |
| a cycle more behind a store of 32 bytes | ZEN3 | 67 | 4% | 13% |
| store data can retire a cycle after its dispatch | ZEN3 | 59 | 1% | 16% |
| ALU slots lost twice next to microcode count once | ZEN3 | 50 | 5% | 20% |
| a cycle more to the microcode sequencer in some loops | ICX | 152 | 2% | 12% |
| the integer divider is busy longer, by size | ICX, ADL-P | 69 | 2% | 9% |
| loads that wait for the same store delay each other | ADL-P | 23 | 3% | 27% |

## Round 18: rules seen in the hardware instead of fitted ones

Round 17 had four accounts, in ADL-P and ICX, whose numbers were fitted to throughputs. Round 18 looked at the cycles instead (edge
counters of empty cycles, branch records, the counters of the power licenses) and found one mechanism behind them on both CPUs:
the core runs dense code at full speed and stops it once per window (72 cycles on ADL-P, 128 on ICX) until the average activity is
down to a fixed rate. The rule replaces the accounts ([DESIGN.md](DESIGN.md#model-round-17) has the parameters).

| Random loops that this rule slows | Count | Within 2 %: before | after | Within 5 %: before | after |
|---|---:|---:|---:|---:|---:|
| ICX, probes that the values come from | 135 | 71.9% | 93.3% | 95.6% | 99.3% |
| ICX, made and measured afterwards | 39 | 51.3% | 97.4% | 76.9% | 100% |
| ICX, a second set made afterwards | 20 | 75% | 95% | | |

ZEN3 has no such limiter. Its missed probes led to a rule about the 64-byte lines of the code: the op cache's entries are filled
across lines, but the front end takes one new line per cycle, and a dispatch group has instructions of at most two lines and at
most two branches (the branches were taken out again, see "Fewer rules"). On 444 random loops at different offsets, predicted before
they were measured, the share within 5 % goes from
63.5 to 84.9 %, and the mean error from 8.7 to 2.1 %; on the 791 development loops of the third set within 5 % from 69.0 to 72.6
%, although 74 of them get worse and 116 better. The older sets of random loops and BHive blocks gain up to 0.7 points within 10
%. Known to be incomplete: a dispatch group seems to take only four ALU uops, which the probes show and real loops contradict,
so it is not in the model. No held-out loop was scored for this round.

## Round 17

ZEN3, ADL-P and ICX change in most parts of the pipeline ([DESIGN.md](DESIGN.md#model-round-17) has the parameters); ADL-E only in
the inputs of a few instructions. The rules come from probe loops that isolate one mechanism, and most were then tested on fresh
loops whose predictions were saved before the measurement. Where probes and development loops disagreed, the probes usually
decided: one rule of ICX (`portRankEliminated`) is in although it costs 0.7 points on the older development set.

**What was learned**

- **ZEN3: an ALU uop's queue is chosen for the whole issue group at once.** The four integer queues each take one ALU uop per
  cycle, and the choice sees how full they were three cycles earlier. This was the missing piece of the scalar chains: a prefix
  sum runs at 1.00 cycles, and one `nop` more makes it 1.34.
- **ZEN3: many instructions cost more dispatch slots than uops.** Indexed operands and read-modify-writes take two of the six slots,
  microcoded instructions go alone, three memory operations fit in a group. The CPU has no stack-synchronization uop.
- **ZEN3: vector registers are counted by name.** Moves and zeroed registers take none, and the FP side is two schedulers of 32
  entries, not one pool.
- **ZEN3 and both Intel CPUs: a load that cannot be forwarded waits for the store to reach the cache**, not for a fixed time.
  Stores get there in program order after they retire; on ZEN3 through a write buffer that merges neighbors.
- **ADL-P: what the renamer does by itself has narrow limits** (partly taken out again, see "Fewer rules").
  Additions cost no execution only for constants from -1024 to 1023, and some instructions get such a value one or two cycles late. A stored value reaches a later load at rename only under
  narrow conditions (no index, not from a vector register, not into ADC, CMOVcc and the like).
- **ADL-P and ICX: a uop's port depends on its place among the like uops of the last few slots**, and moves that are eliminated
  count. Load and store buffers are limits of their own (192 and 112, 128 and 72 entries).
- **ICX: the way between vector units costs cycles by pair.** One table of delays replaces the AES rule, and a value zeroed by
  an idiom costs up to four cycles. Eight general-purpose registers can be read per cycle, and results of one port cannot arrive
  together.
- **ICX: loads and stores share a limit by their width**, and code with 512-bit registers has a lower one (round 18 has the cause).
- **All CPUs, uiCA's included: two operands relative to RIP are the same variable if their addresses agree**, not their
  displacements.

**What is a fit.** These numbers reproduce measurements, but no cause is known, so they can fail on code unlike the probes: ADL-P's limit of 16
overtakes at a write-back conflict; ZEN3's register file (156 entries and a delay of 6, only as a pair), the rule by which
waiting FP uops leave their queue, and the ALU slots lost to widening multiplies and vector-to-integer moves; ICX's delay of
freed registers and its rule for the loop branch. A guess of ICX about
sources of PUNPCK* and PSADBW that the loop never writes was taken out again ("Fewer rules").

**Fresh random loops.** Made after the rules, from pieces of real loops, from loops as a compiler made them and from single
instructions; the model of the time predicted them before they were measured. The table is at 1,000 cycles, with the
model shortly before its last corrections, which move no share of the development loops. The round-16 column was computed
afterwards for this table.

| Loops | Count | Round 16: within 10 % | MAPE | Round 17: within 5 % | within 10 % | within 20 % | MAPE |
|---|---:|---:|---:|---:|---:|---:|---:|
| ZEN3, mixed | 1,330 | 73.1% | 9.6% | 72.5% | 85.4% | 95.6% | 4.5% |
| ZEN3, forms that the new rules touch | 564 | 59.6% | 13.1% | 66.3% | 80.7% | 91.5% | 5.5% |
| ADL-P, mixed | 2,706 | 79.7% | 7.1% | 75.7% | 90.6% | 97.6% | 3.9% |
| ADL-P, loops as a compiler made them | 3,427 | 82.6% | 6.2% | 84.1% | 92.4% | 96.8% | 3.1% |
| ADL-P, forms that the new rules touch | 2,565 | 63.7% | 38.1% | 72.5% | 86.0% | 94.9% | 4.3% |
| ICX, mixed | 4,616 | 81.8% | 6.4% | 83.3% | 93.2% | 97.8% | 3.3% |
| ICX, forms that the new rules touch | 1,348 | 61.9% | 33.5% | 74.2% | 87.4% | 96.9% | 4.5% |

The sets are not equally blind. On ADL-P some rules were repaired after the first two of three batches; on the third, 91.2 % of
the 968 mixed and 92.4 % of the 989 compiled loops are within 10 %. A few rules of ADL-P and ICX were decided later, by other
probes, and scored on these loops afterwards. Two earlier ZEN3 sets of 738 and 1,241 mixed loops gave 71.1 and 72.1 %; they are
left out because their inner branches tested RSP, which real loops do not do and the model gets wrong. ICX loops whose runs
spread by more than 5 % are not counted (436).

**Real loops.** The development halves of both sets, at 1,000 cycles, are in "Real hot loops" above. The rules were chosen with
these loops in view, so the gain there is not a test. The held-out half of the third set is the test of this round:
85.7 % (ZEN3), 95.4 % (ADL-P) and 94.5 % (ICX), 1 to 2 points below its development half.

**The random sets of the accuracy gate**, at 500 cycles. Of the 21 dogfood loops on ZEN3, 19 are within 10 % (MAPE 3.8 %).

| Model | Loops | Count | Round 16: within 10 % | MAPE | Round 17: within 5 % | within 10 % | within 20 % | MAPE |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| ZEN3 | random, `holdout7` | 1,960 | 85.6% | 3.9% | 79.3% | 88.6% | 95.8% | 3.4% |
| ZEN3 | random, `holdout8` | 1,956 | 86.4% | 3.7% | 80.5% | 89.4% | 96.5% | 3.0% |
| ZEN3 | BHive, `bhive5` | 1,941 | 88.7% | 3.6% | 88.9% | 91.8% | 95.9% | 2.8% |
| ZEN3 | BHive, `bhive6` | 1,895 | 89.7% | 3.7% | 89.2% | 92.6% | 95.6% | 2.6% |
| ADL-P | random, `holdout7` | 1,933 | 91.1% | 2.8% | 89.6% | 95.3% | 98.0% | 1.8% |
| ADL-P | random, `holdout8` | 1,923 | 90.9% | 2.6% | 90.3% | 95.2% | 97.9% | 1.7% |
| ADL-P | BHive, `bhive5` | 1,896 | 93.5% | 3.9% | 91.1% | 94.8% | 97.1% | 2.5% |
| ADL-P | BHive, `bhive6` | 1,837 | 92.1% | 3.5% | 92.0% | 94.6% | 96.3% | 2.6% |
| ICX | random, `holdout7` | 1,879 | 85.8% | 3.9% | 81.3% | 90.5% | 97.9% | 3.0% |
| ICX | random, `holdout8` | 1,867 | 86.0% | 3.6% | 81.7% | 90.7% | 98.2% | 2.8% |
| ICX | BHive, `bhive5` | 1,928 | 89.6% | 3.0% | 89.4% | 93.8% | 97.0% | 2.3% |
| ICX | BHive, `bhive6` | 1,869 | 88.3% | 3.3% | 89.2% | 93.3% | 96.6% | 2.5% |

## Known errors and what was ruled out

Measured, and not in the model or not right in it. The errors that were open after round 16, with every explanation that
measurements ruled out, are in [ACCURACY-HISTORY.md](ACCURACY-HISTORY.md#known-errors-as-of-round-16); round 17 closed the
scalar chains (the prefix sum: measured 1.00, predicted 1.27 before and 1.00 now) and several others of that list.

**ZEN3**

- **Shuffle mixes and lane-crossing permutes.** 8 `vmulps` + 6 `vpalignr` ymm take 5.58 cycles, predicted 5.00 (4.67 before);
  with 4 `vmulps` 3.35, predicted 4.00 (3.33 before). Two `vpermd` in a row take 2.65, predicted 2.00. Two `vperm2i128` + four
  `vpshufd` take 2.41, predicted 2.00. Which scheduler an FP uop gets when both are nearly full is not known;
  `_mm256_set_epi64x` (four `vmovq`, two `vpunpcklqdq`, `vinserti128`) takes 4.01, predicted 4.78.
- **Flags from the iteration before.** Two SETcc or CMOVcc that read the flags of the last iteration's DEC: 1.50, predicted 2.00.
- **RSP as an operand** of ADD, CMP or TEST takes two issue slots; the model gives it one.
- **Four loads before two stores** take 2.50 cycles, predicted 2.00.
- **DIV with a short quotient** is faster than the tables say; which one a loop has cannot be seen in its code.
- **Appending to a stream** by a step as wide as the store, or wider, is predicted too slow (4 to 5 cycles, predicted 9). ADL-P
  uses the same rule.
- Long chains that fill the vector register file are 3 to 5 % too slow.
- **A load behind three overlapping stores** (`mov [rsi+4],eax; mov [rsi],rbx; mov byte [rsi],cl; mov eax,[rsi+4]`, then an add)
  takes 2.9 to 3.0 cycles, predicted 1.5.

**ADL-P**

- **Loops with two stable speeds.** Some mixes of vector operations with loads and stores start fast and settle at a slower speed
  after about a millisecond. The power limiter describes the settled state.
- **Gathers** are treated as one load at their base address.
- Read-modify-write and load-op chains through a forwarded value are up to one cycle per step off for some instructions (ADDPS,
  CMOVcc, SBB).
- Close to the limit of the load banks the model is 3 to 13 % too fast.
- A value that MOVBE stored reaches its load 1 cycle too early.

**ICX**

- **Two stores per cycle.** The CPU pairs neighbors in program order that write to one aligned line; the model pairs addresses less
  than 64 bytes apart. Stores to 192, 256, 224 and 288 take 4.00 cycles, predicted 3.00.
- **The port of the loop branch** is not modeled (`wbNoLoopBranch` stands in for it).
- `mov rax, rdx; mul r8` with a carried high half takes 5.00 cycles, predicted 4.17. The cause is open.
- **Conversions from a general-purpose register** into a vector chain are up to 25 % off.
- `pop word ptr [m]` before a load of the same bytes: 10.0 cycles, predicted 2.0.
- 512-bit code *before* the loop slows vector memory accesses in it; the model sees only the loop.
- A short chain through memory takes about 1.5 cycles more than forwarding explains (one add: measured 7.5, predicted 6.0).
- Loops with one or two microcoded instructions often run 1 to 2 cycles faster than predicted, loops with MASKMOVDQU slower
  (mostly 0.4 to 5 cycles). `vpscatterdq` with ZMM takes 12.0 cycles, predicted 9.0.

**ADL-E** was not worked on in round 17: its open errors are those of rounds 15 and 16. A chain through a load that fails to
forward is 3 cycles too slow (`mov rax,[rsi]; add rax,1; mov [rsi],eax`: measured 12.0, predicted 15.0).

**All four.** Pointers whose relation is set outside the loop, as after `lea rdi, [rsi+8]` in front of it, count as unrelated;
so does a stride in a register. 8- and 16-bit register writes other than of a constant give an unknown value.

## Rounds 6 to 16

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
- The front end of ZEN3 is the op cache and, for loops that do not fit in it, a simple model of the decoders. Branch prediction
  and instruction fetch are not modeled.
- On these four models a load finds the store it reads from also when the two write the address differently, so chains through
  memory with a moving pointer or stack frame are predicted: `a[i+1] = a[i] + 1` takes 6.0 cycles on ICX, measured 6.6. uiCA's
  Intel models do not do this.
- Random loops do not represent typical code; the real-code blocks are closer to it but come from one benchmark collection.
