# wuica

[![CI](https://github.com/jtl06/wuica/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/jtl06/wuica/actions/workflows/ci.yml)
[![npm](https://img.shields.io/npm/v/wuica-cli)](https://www.npmjs.com/package/wuica-cli)

wuica predicts how fast an x86-64 loop runs on a given CPU: cycles per iteration, what limits it, and where every uop goes.
It runs in the browser, on the command line, or from a coding agent.

Give it a hot loop as assembly, as the output of `gcc -S`, `objdump -d` or `perf annotate`, or as machine code, and pick the
CPUs. wuica simulates the pipeline cycle by cycle, from the front end to retirement, fast enough to update as you type. The
web page and the command-line tool run on your machine: the web page sends nothing to a server.

[![The page: a dot product with four accumulators on five CPUs](docs/img/page.png)](https://wuica.jacen.li)

The simulator is an independent Rust/WebAssembly port of [uiCA](https://github.com/andreas-abel/uiCA) by Andreas Abel and Jan
Reineke, with four more CPU models ([details](#relation-to-uica)).

## Use it

- **In the browser:** [wuica.jacen.li](https://wuica.jacen.li).
- **On the command line:** `npx wuica-cli loop.s -arch SKL,ZEN3,ADL-P` (Node 20 or later, no dependencies; offline once
  downloaded). `-list` prints the CPU names.

      clang -O3 -march=haswell -S dot.c -o dot.s
      npx wuica-cli dot.s -arch SKL,ZEN3            # the loop it picked, one row per CPU
      npx wuica-cli diff dot.s dot4.s               # before and after
      objdump -d dot.o | npx wuica-cli              # objdump output; perf annotate --stdio works the same way

  The package [`wuica-cli`](https://www.npmjs.com/package/wuica-cli) is also a Node library. Its full documentation is in
  [packages/wuica/README.md](packages/wuica/README.md).
- **From a coding agent:** a local MCP server, `claude mcp add wuica -- npx -y wuica-cli mcp` (other clients start the same
  server, `npx -y wuica-cli mcp`). Tools: analyze, what-if, diff two versions, compare CPUs, list loops, assemble.
- **Over HTTP:** [api.wuica.jacen.li](https://api.wuica.jacen.li), for scripts and agents without Node; an MCP endpoint is at
  `https://api.wuica.jacen.li/mcp`. Unlike the web page and `wuica-cli`, this sends your code to a server.

      curl -s -X POST https://api.wuica.jacen.li/api/analyze/SKL -d '{"hex":"4801d84801c349ffcf75f5"}'

## Features

- **Up to 16 CPUs side by side:** cycles per iteration on each, what limits it (front end, ports, or a loop-carried dependency
  chain, also one through memory), and how far away the other limits are.
- **Where every uop goes:** a row per instruction with its uops, ports and fusion, the critical dependency chain, and a
  cycle-by-cycle trace of the pipeline.
- **A–B comparison:** two versions of a loop, with what changed per instruction and per port. On the command line,
  `wuica diff old.o new.o -loop all` compares every function, and `-max-slowdown 5%` fails a CI job.
- **What-if:** the same loop unrolled, with more accumulators, at each alignment, or with parts of the model switched off, to
  see what a change would gain before you write it.
- **llvm-mca on the same code**, next to wuica's result.
- **Input:** Intel or AT&T assembly, whole `-S` files (it finds the loops and lets you pick), `objdump -d`, `perf annotate`,
  object files (command line), hex, or a Compiler Explorer link.
- **Sharing:** "Copy link" gives a link to exactly what you see; results can be copied as Markdown.

## A worked example

This loop fills an array with random numbers from xoshiro256++, whose state is a struct of four 64-bit words:

```c
void fill(rng *r, uint64_t *out, long n) {
    for (long i = 0; i < n; i++)
        out[i] = next(r);            // reads and updates r->s[0..3]
}
```

Because `out` might point into `r->s`, gcc loads the four state words from memory and stores them back on every iteration
(25 instructions, 4 loads, 5 stores). Changing the parameter to `uint64_t *restrict out` keeps the state in registers.
Cycles per number, without → with `restrict`:

| CPU | wuica | measured | llvm-mca 22 |
|---|---|---|---|
| `ICX`, Xeon Gold 6314U | 8.96 → 3.51 | 8.91 → 3.78 | 4.18 → 3.50 |
| `ADL-P`, Core i7-12650H | 4.00 → 3.30 | 4.04 → 3.26 | 4.69 → 4.01 |
| `ZEN3`, Ryzen 7 7735U | 4.50 → 3.61 | 4.54 → 4.01 | 5.01 → 2.76 |

Without `restrict`, each load on the Xeon has to wait for the store of the previous iteration; the other two CPUs forward the
stored value without that delay. So the change makes the loop 2.4 times faster on the Xeon and 13 to 24 % faster on the other
two. wuica predicts this from the assembly alone; llvm-mca misses the slowdown on the Xeon.

[Open this comparison in the browser](https://wuica.jacen.li/#v=1&m=asm&s=att&a=ICX&as=ICX,ADL-P,ZEN3&c=LkwzOgoJbW92cQkoJXJkaSksICVyY3gKCW1vdnEJOCglcmRpKSwgJXJkeAoJYWRkcQkkOCwgJXI4Cgltb3ZxCTE2KCVyZGkpLCAlcjkKCW1vdnEJMjQoJXJkaSksICVyYXgKCW1vdnEJJXJkeCwgJXIxMAoJeG9ycQklcmN4LCAlcjkKCW1vdnEJJXJheCwgJXJzaQoJYWRkcQklcmN4LCAlcmF4Cgl4b3JxCSVyOSwgJXIxMAoJeG9ycQklcmR4LCAlcnNpCglyb2xxCSQyMywgJXJheAoJbW92cQklcjEwLCA4KCVyZGkpCglzYWxxCSQxNywgJXJkeAoJbW92cQklcmN4LCAlcjEwCglhZGRxCSVyY3gsICVyYXgKCXhvcnEJJXJzaSwgJXIxMAoJeG9ycQklcjksICVyZHgKCXJvcnEJJDE5LCAlcnNpCgltb3ZxCSVyMTAsICglcmRpKQoJbW92cQklcmR4LCAxNiglcmRpKQoJbW92cQklcnNpLCAyNCglcmRpKQoJbW92cQklcmF4LCAtOCglcjgpCgljbXBxCSVyOCwgJXIxMQoJam5lCS5MMwo&ab=1&bm=asm&bs=att&bc=Lkw4OgoJbGVhcQkoJXJheCwlcmRpKSwgJXJkeAoJbW92cQklcjgsICVyOQoJeG9ycQklcmRpLCAlcmN4Cgl4b3JxCSVyOCwgJXJheAoJcm9scQkkMjMsICVyZHgKCXNhbHEJJDE3LCAlcjkKCWFkZHEJJDgsICVyc2kKCXhvcnEJJXJjeCwgJXI4CglhZGRxCSVyZGksICVyZHgKCXhvcnEJJXI5LCAlcmN4Cgl4b3JxCSVyYXgsICVyZGkKCXJvcnEJJDE5LCAlcmF4Cgltb3ZxCSVyZHgsIC04KCVyc2kpCgljbXBxCSVyc2ksICVyMTEKCWpuZQkuTDgK), or see [the sources, the method, where wuica is off, and a second case](docs/worked-example/README.md).

## CPU models and accuracy

| Models | From | Checked against hardware |
|---|---|---|
| Intel Sandy Bridge to Rocket Lake (12 models) | uiCA | by the uiCA authors (see their paper); not re-measured here |
| AMD Zen 3 (`ZEN3`), Ice Lake server (`ICX`), Alder Lake P-core (`ADL-P`) and E-core (`ADL-E`) | the fork [jtl06/uiCA](https://github.com/jtl06/uiCA), marked `prototype` | on one machine each, below |

The prototype models are tested on hot loops from open-source libraries, each measured with performance counters. This is the
share of loops predicted within 1 % and within 10 % of the measurement, averaged per library, on 986 loops from 77 libraries
that the models were not developed with, scored once, after model round 17 was finished (round 18 changed
these three models a little; it was not scored on these loops):

| Model | Measured on | Loops | wuica, 1 % | wuica, 10 % | llvm-mca 22, 1 % | llvm-mca 22, 10 % |
|---|---|---:|---:|---:|---:|---:|
| `ADL-P` | Core i7-12650H, P-core | 768 | 53.1 % | **95.4 %** | 17.5 % | 50.3 % |
| `ICX` | Xeon Gold 6314U | 912 | 43.3 % | **94.5 %** | 20.3 % | 61.1 % |
| `ZEN3` | Ryzen 7 7735U, a Zen 3+ laptop chip | 816 | 39.5 % | **85.7 %** | 20.0 % | 45.9 % |

`ADL-E` has no such result: it has 76 % of the loops it was developed with within 10 %.

Treat a prediction as an estimate to reason with, not as a measurement, and check the changes that matter with `perf`. The model
assumes data in the L1 cache and perfectly predicted branches. Pointers are taken to be different unless the code in the loop
shows that they are related. The method, all numbers and the known errors are in [docs/ACCURACY.md](docs/ACCURACY.md).

## Measure your own CPU

[wuica-calibrate](https://github.com/jtl06/wuica-calibrate) (pre-release) runs about 1,800 of those loops and a set of pipeline probes on a
Linux x86-64 machine in under ten minutes, without root. It prints a report about that CPU: which model fits it best, where
predictions miss, and what the probes say about its pipeline. A model for a new CPU is built from the result file it writes.
Runs on Zen 4, Zen 5, desktop Zen 3 and recent Intel cores would help most.

## Relation to uiCA

wuica is a separate project, not affiliated with [uiCA](https://github.com/andreas-abel/uiCA) or its authors (paper: *uiCA:
Accurate Throughput Prediction of Basic Blocks on Recent Intel Microarchitectures*, ICS 2022; official web version:
[uiCA.uops.info](https://uiCA.uops.info)). At equal options it gives exactly the report of the Python code in the fork
[jtl06/uiCA](https://github.com/jtl06/uiCA), about 40 times faster ([how that is checked](docs/TOUR.md#checking-a-change)); the fork
corrects a few mistakes in uiCA ([list](docs/DEVIATIONS.md)). By default wuica simulates at least 1,000 cycles, uiCA 500:
`-minCycles 500` gives uiCA's window.

## Building and contributing

    scripts/check.sh            # builds what changed and runs the quick tests (about a minute)
    scripts/check.sh full       # every suite: Rust, WebAssembly, web page, npm package

Start with [docs/TOUR.md](docs/TOUR.md): how the code works, how to change it and where the other documents are. A
prediction that disagrees with a measurement is the most useful kind of [issue](https://github.com/jtl06/wuica/issues): include
the loop, the CPU and both numbers. What changed in each version: [CHANGELOG.md](CHANGELOG.md).

## Licenses

- wuica is a derivative work of uiCA and is licensed under the **GNU AGPL v3** (`LICENSE`), like uiCA.
- `third_party/xed` is a subset of [Intel XED](https://github.com/intelxed/xed) (Apache License 2.0, `third_party/xed/LICENSE`).
- The assembler is a modified build of [LLVM](https://llvm.org) 22.1.2 (Apache License 2.0 with LLVM Exceptions,
  `assembler/LICENSE-LLVM.txt`; the changes are in `assembler/llvm-22.1.2-wasi.patch`).
- The web page uses IBM Plex Mono (SIL Open Font License 1.1, `web/fonts/OFL.txt`).
- The instruction data (latencies, throughputs and port usage) comes from [uops.info](https://www.uops.info) by Andreas Abel and
  Jan Reineke (the port usage of `ADL-E` is the fork's estimate). It is not part of this repository: the tables are generated
  locally from a uiCA installation with `tools/export_data.py`.
