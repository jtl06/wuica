# Changelog

What changed for a user of the page, the npm package and the API. The model's history is in
[docs/ACCURACY.md](docs/ACCURACY.md); the commits have the rest.

## 0.4.0

- **Dense vector loops on `ADL-P` and `ICX` are predicted by what the hardware does.** These cores run such code at full speed, then
  stop for some cycles, again and again, so that the average activity stays under a limit. wuica now models these stops in place of
  four fitted limits on loads, stores and vector operations, and the trace says at an idle port that the power limiter has stopped
  the core. Few real loops get there: an `axpy` with AVX on `ADL-P` is one, 2.90 cycles (measured 2.92), 2.33 without the limiter.
- **`ZEN3` knows the 64-byte lines of the code.** The front end takes one new line per cycle, and a dispatch group has instructions
  of at most two lines, so the alignment of a loop matters more often. With the removals below, about half of the predictions on
  `ZEN3` change, most of them by less than 2 %.
- **The four models of this project are simpler:** 42 parameters are gone that no measurement supports or that hardly help. A few
  loops are predicted worse for it ([list](docs/ACCURACY.md#fewer-rules)). [docs/RULES.md](docs/RULES.md) is new: every rule of
  these models, how it is known, and what it is worth.
- Of the real loops that the models were developed with, 87.7 % (`ZEN3`, 86.8 % before), 97.3 % (`ADL-P`, 97.5 %) and 95.8 % (`ICX`,
  95.6 %) are within 10 % of the measurement. The other 12 models do not change.

## 0.3.1

No prediction changes: this version is only faster.

- **The page shows its first result sooner on a first visit.** It requests the analyzer at once instead of after all its scripts,
  and starts the worker and loads the CPU's table meanwhile. In a local test the default example's result appears after 1.4
  instead of 1.8 seconds at 10 Mbit/s, 3.4 instead of 4.0 at 4 Mbit/s, and 120 instead of 133 ms without a limit. On a slow line
  the page's controls start to work a little later (0.2 s at 10 Mbit/s), because the analyzer shares the line with the scripts.
- **Analyses are faster** in the page, the npm package and the API: about 10 % on a Zen 3 machine, 4 % on an Ice Lake server and
  an Apple M-series Mac. The analyzer is 6 % smaller (3 % as the package ships it).

## 0.3.0

- **`ZEN3`, `ADL-P` and `ICX` are much closer to the hardware.** Most predictions on these three CPUs change a little, and loops
  at a limit that the models did not know change a lot: indexed operands and read-modify-writes in the Zen 3 renamer, its
  integer queues, the number of registers and of loads and stores in flight, loads that cannot be forwarded from a store, delays
  between vector units. A prefix sum on `ZEN3` goes from 1.27 to 1.00 cycles (measured 1.00). Of real loops that the models were
  developed with, 87 % (`ZEN3`), 96 % (`ADL-P`) and 94 % (`ICX`) are now within 10 % of the measurement, from 77, 89 and 84 %.
  On loops of 77 other libraries, scored once after the models were finished, it is 85.7 % (`ZEN3`), 95.4 % (`ADL-P`) and 94.5 %
  (`ICX`). `ADL-E` changes in a few loops, among them those where POPCNT, LZCNT or TZCNT waited for its destination.
- **Chains through memory with a moving address are predicted** on `ZEN3`, `ICX`, `ADL-P` and `ADL-E`. A load used to find an earlier
  store only if both wrote the address the same way. Now they are matched by the address itself: `[rdi]` after `add rdi, 8` is the
  `[rdi+8]` that the iteration before stored to. Constants added to a pointer or an index, `lea`, copies and sums of registers, sign
  and zero extension, `push`, `pop`, `call`, `ret` and `sub rsp`, and RIP-relative addresses are followed. A loop that reads what an
  earlier iteration wrote (`a[i+1] = a[i] + 1`) goes from 1.4 to 6.0 cycles on `ICX`, measured 6.6. Most loops have no such chain and
  keep their prediction: of about 900 real loops per CPU, one changes on `ICX`, `ADL-P` and `ADL-E` and 12 on `ZEN3`.
  - Pointers whose relation is set up outside the loop are still treated as different: with `lea rdi, [rsi+8]` before the loop, wuica
    does not see that `[rdi]` and `[rsi+8]` are one address.
  - The 12 models from Sandy Bridge to Rocket Lake do not follow moving addresses: that part is uiCA's own and stays.
  - The critical path says when an edge goes back two or more iterations ("2 iterations before").
- **Accumulators are only suggested where they keep the result.** `try` and `-whatif` offered them for hashes, polynomials and CRC,
  too, where splitting the chain gives another result; these now say `the chain cannot be split`. A variant opened from `try` has
  its branches at the right place: as assembly it is the whole loop, not only its last copy.
- **The line under the limits explains the limit**: the port set, the divider's instructions, the front end or the chain, or what
  the simulation waited for when no limit is named. Long chains are shortened, with their sum, and the next limit is marked.
- **The divider is among the limits** of the page and of `insights`. Code with instructions that have no data shows a lower bound
  (`≥`), and the CPU table names the nearest limit instead of "unknown".
- **A–B and `wuica diff` say when the two loops do different work per iteration** (`steps differ ×16`: an unrolled or vectorized
  version) and offer the comparison per element; new JSON fields `steps` and `workRatio`.
- **`wuica diff` names the loop and the function of each file.** `-loop all` compares every function, and `-max-slowdown 5%` exits
  with 4 when B is slower by more, for CI.
- **Text copied from Compiler Explorer assembles as it is**: C++ names as labels, call targets and operands, and constants that
  were not copied. GCC, clang and ICX in both syntaxes, MSVC in Intel syntax.
- **A bracket that is not closed is an error** with its line and column. `add rax, [rdi` was read as address 0.
- **Memory operands relative to RIP are compared by their real address on every CPU.** A store and a later load of one global variable
  now form a chain through memory although their displacements differ, and two variables whose displacements happen to be equal
  no longer do. None of the 7,925 loops of the accuracy test changes on the 12 models from uiCA.
- **`ret` on `ICL`, `TGL` and `RKL`** no longer counts a store that the instruction does not do.
- **A block with `rdrand` no longer takes half a minute** on `SKL`, `KBL` and `CFL`, whose data give the instruction thousands of
  uops: 33 s became 0.6 s on `SKL`, with the same result. The API server stopped such a request after 10 s; it now
  answers it, except on `KBL`, where the block needs more memory than the server allows.
- **The page uses the whole width of a wide window.** The trace gets it, and instructions are cut less: in the trace, in A–B's
  tables next to each other. The divider between the input and the result is dragged, or moved with the arrow keys, Home and
  End; a double click goes back to the default. The width is remembered, for single mode and for A–B.
- **A–B shows what differs first.** The aligned list of changes is open above the two full tables; in a window too short for
  both, the tables are closed under it, and what you open or close stays so for the next results. The headline always shows
  the difference, the percent and the factor in full.
- **Try: `code` and `model`.** The experiments are in two groups, changes one can make to the code (unrolling, accumulators)
  and changes to the model alone (front end, fusion, no chain), under the original. When accumulators split a floating-point
  chain, a line says that rounding can change.
- **Model settings that are on show next to the result.** `simple front end`, `no micro-fusion` and `no macro-fusion` have a
  tag like the alignment offset's, in single mode and in A–B; a click turns the setting off.
- **The trace says why a port was idle.** The tooltip of an idle cycle in the port rows says what the port waited for: how
  many uops, the oldest one and the instruction its operand comes from; the fixed delay from issue to dispatch; a busy
  divider or another limit of the port; or that nothing was waiting for it.
- **A chain through memory is named.** When a loop's throughput is set by a value that goes through memory from one iteration
  to the next (a store that a later load reads), the report has a `Memory chain:` line with its cycles per iteration, the
  address and the instructions on it. uiCA's own lines are unchanged. It is also in `insights.memoryChains` (`-json`, the
  library, the API and MCP), in Markdown, in the tables and in `wuica diff`.
- **Loads that cannot be forwarded from a store are named** when nothing else explains a loop's throughput: the report has a
  `Failed store forwarding:` line, the response has `failedForwards`. With `details`, `details.holds` says what kept uops waiting.
- **`wuica FILE -range START:END`** analyzes the instructions at an address range of an object file or executable (stripped
  ones too), or of `objdump -d` or `perf annotate --stdio` text, as one block; `START+LENGTH` works too. The library, the API
  and MCP take `range` in a request.

## 0.2.0

- **A 16th CPU, `ADL-E`** (Alder Lake E-core): a prototype of the fork [jtl06/uiCA](https://github.com/jtl06/uiCA), like `ZEN3`,
  `ICX` and `ADL-P`. uops.info has no port usage for the E-cores, so the fork estimates it from the operands of each
  instruction. On the development loops of the benchmark, 75.6 % of its predictions are within 10 % of the measurement; it has
  no held-out result.
- **New models for `ZEN3`, `ICX` and `ADL-P`** (the fork's rounds 13 to 15), so their predictions differ from 0.1.13's. On the
  development loops the shares within 10 % are now 77.4 % (`ZEN3`), 84.4 % (`ICX`) and 88.9 % (`ADL-P`). The held-out loops
  were not scored again. The 12 models from Sandy Bridge to Rocket Lake are unchanged.
- **The default simulation window is 1,000 cycles** (it was 500, which is uiCA's default). A longer window makes a result depend
  less on where the window ends, and it can change a default result on every CPU. At equal options the output is still uiCA's:
  `-minCycles 500` (`"minCycles": 500` in the library, the API and MCP, "min cycles" on the page) gives uiCA's default window
  and its result. A shared link from before 0.2.0 that names no window now runs at 1,000 cycles.
- **The trace view opens faster and needs less memory.** At 1,000 cycles it appears in about 40 to 55 ms where it took 55 to
  100 ms, and the analyzer's memory after a trace is 12 to 24 MB instead of 27 to 63 MB (six loops on `SKL` and `ADL-E`, on one
  machine). The `trace` of a response is the same text as before.
