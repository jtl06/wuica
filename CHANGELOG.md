# Changelog

What changed for a user of the page, the npm package and the API. The model's history is in
[docs/ACCURACY.md](docs/ACCURACY.md); the commits have the rest.

## Unreleased

- **A chain through memory is named.** When a loop's throughput is set by a value that goes through memory from one iteration
  to the next (a store that a later load reads), the report has a `Memory chain:` line with its cycles per iteration, the
  address and the instructions on it. uiCA's own lines are unchanged. It is also in `insights.memoryChains` (`-json`, the
  library, the API and MCP), in Markdown, in the tables and in `wuica diff`.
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
