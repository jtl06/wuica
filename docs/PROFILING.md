# Profiling wuica

How to find out what makes wuica slow, and whether a change made it faster. `docs/PORTING.md`, "Speed", has the measured times and
the optimizations that were tried.

## Which tool answers which question

`tools/profile.py MODE` runs on a Linux x86-64 machine. It builds the release code with symbols and predicts the development half
of the third set of real loops (909 loops) on one CPU. `--arch` is the simulated CPU (default `ZEN3`), `--cpu` the CPU to run on.

| Question | Command |
|---|---|
| How fast is it? | `tools/profile.py stat` |
| Which functions take the time? | `tools/profile.py sample` |
| Which lines? | `tools/profile.py lines [REGEX]`, after `sample` |
| Which lines allocate, copy or hash? | `tools/profile.py callers allocation` (or `copies`, `hashing`), after `sample` |
| What is the machine code of a hot function? | `tools/profile.py asm REGEX`, after `sample` |
| What does the CPU wait for? | `tools/profile.py topdown` (Intel only) |
| Which code misses the cache? | `tools/profile.py misses` |
| Which branches are mispredicted? | `tools/profile.py mispredicts`, then `lines --from mispredicts` |
| How many allocations, and where? | `tools/profile.py allocs` |
| How many instructions, without noise? | `tools/profile.py counts` |
| Did my change help? | `tools/profile.py keep before`, change the code, `tools/profile.py compare target/profile/before` |
| Did my change help in the browser and in Node? | `node tools/compare-wasm.mjs BEFORE.wasm AFTER.wasm` (any system) |
| Which functions take the time in the browser and in Node? | `node tools/profile-wasm.mjs [ARCH]` (any system) |
| How long does each phase take on one loop? | `cargo run --release -p wuica --example phases -- ARCH N HEXFILE...` (any system) |

`sample` writes three files to `target/profile`:

- `cpu.svg`: a flame graph; open it in a browser, click a frame to zoom in.
- `cpu.pb.gz`: for [pprof](https://github.com/google/pprof). `pprof -http=:8080 target/profile/cpu.pb.gz` shows a call graph, a
  flame graph and a table; `pprof -peek 'rename_uop' FILE` prints the callers and callees of a function.
- `cpu.data`: for `perf report` and `perf annotate`. `samply import target/profile/cpu.data` opens it in the Firefox Profiler.

`tools/profile-wasm.mjs` writes a `.cpuprofile` file, which Chrome's DevTools open (Performance, "Load profile").

## A round of optimization

1. `keep before`, then `sample` and `lines`: pick one place, and estimate from its share what can be gained at most.
2. `topdown` says what kind of change helps: fewer instructions, fewer unpredictable branches, or less memory traffic.
3. Change one thing. `compare` shows the difference in cycles and instructions with the spread of its repeats. The same binary against
   itself: cycles within 0.2 %, instructions within 0.01 %. A change of cycles below about 0.5 % is not a result.
4. `examples/golden.rs` before and after: every response must be the same (`docs/PORTING.md`, "Speed").
5. `node tools/compare-wasm.mjs` with the module before and after: users run the WebAssembly module, and a gain in native code is not
   always one there. The same module twice: within 0.6 %.

## What to watch for

- The compiler inlines most of the simulator into a few large functions. `sample` counts inlined functions separately;
  `perf report` and the WebAssembly profile cannot, and show `scheduler_cycle` or `front_end_cycle` for all of it.
- The native build allocates with glibc, the WebAssembly module with its own allocator (`crates/wuica-wasm/src/alloc.rs`): the share of
  allocation in `sample` says nothing about the module.
- Do not time the same loops again and again: the allocator's free lists then get into the order that these loops need, which hides
  what other loops cost. And time several processes: one process can be 10 % slower than the next.
- `sample` takes about 6,000 samples. A share of 1 % is about 60 of them, good to about 0.3 points; `--repeat 5` narrows that.
- The time of library code (malloc, memcpy, iterators) counts for the function or line of wuica that calls it. The last line of the
  table says how much of the time that is.
- A line number is that of the instruction after the slow one, now and then. Line 0 is code the compiler made (drops, mostly).
- `allocs` and `counts` run every tenth loop under valgrind, which is about 50 times slower. Their numbers are exact counts, not times.
- AMD's `misses` samples all micro-operations and keeps the loads that missed, so it has few samples; use `--repeat 5`.

## The tools

`perf` and `pprof` are needed for most modes, the others for the mode in brackets. None needs root:

    cargo install --locked inferno samply                                   # flame graph, Firefox Profiler
    GOBIN=~/.local/bin go install github.com/google/pprof@latest            # needs Go
    git clone --depth 1 https://github.com/andikleen/pmu-tools ~/opt/pmu-tools                                     # (topdown)
    apt-get download valgrind && dpkg -x valgrind_*.deb ~/opt/valgrind                                       # (allocs, counts)
    apt-get download libc6-dbg && dpkg -x libc6-dbg_*.deb ~/opt/libc6-dbg    # names for malloc's and memcpy's inner functions

`perf` must be allowed to count: `/proc/sys/kernel/perf_event_paranoid` at 2 or less.

## Where the time went on 2026-12-23

Version 0.3.0, native code, `ZEN3`, 909 loops; one core of a Ryzen 7 7735U:

- 3.25 ms and 36.9 million instructions per loop.
- The simulation takes 64 % of the time: the scheduler 25 %, the renamer 15 %. The decoder takes 8 %, building the instructions 10 %.
- No single place stands out: the hottest function takes 5 %, the hottest line with a number 1.4 %.
- Allocation takes 8 to 13 % and copies 9 % (two runs), spread over the whole program. An analysis makes 17,600 allocations; 4,600 of them
  are the decoder's strings (`Records::string`).
- Memory is not the limit: on an Ice Lake server 3 % of the pipeline slots wait for it, on a 12th-generation Core 7 %. Mispredicted
  branches cost 21 % and 12 %, fetching instructions 26 % and 29 %. So fewer instructions and fewer unpredictable branches should help;
  a more compact data layout should not.
