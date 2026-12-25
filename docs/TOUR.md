# A tour of the code

Read this first. It says what happens to a loop, where the code for each step is, and how to change it without breaking it.

## What wuica does

You give it a small piece of x86-64 code and a CPU. It simulates the CPU's pipeline cycle by cycle, running the code as a loop,
and reports how many cycles one iteration takes and what limits it. It is a port of the Python program uiCA: for the same input it
must give exactly the same answer as the fork [jtl06/uiCA](https://github.com/jtl06/uiCA) ("the reference"). That one rule explains
most of what looks odd in the code, and it is what makes changes safe: any difference shows up in the tests.

## The life of one request

| Step | What happens | Where |
|---|---|---|
| 1. Text to machine code | find the loop in the pasted text, assemble it with LLVM's assembler | `web/js/loop-find.js`, `asm-text.js`; `assembler/` |
| 2. Decode | Intel XED turns bytes into instructions with operands | `crates/wuica-xed` |
| 3. Build | look each instruction up in the CPU's table: its uops, their ports and latencies | `wuica-core/src/instr_builder.rs` and its folder, `data.rs` |
| 4. Prepare | turn that into flat arrays that are quick to simulate | `sim/prep.rs` and its folder |
| 5. Simulate | one round of the pipeline per cycle, until enough iterations have retired | `sim/mod.rs` |
| 6. Explain | the bounds of each part of the pipeline, the slowest dependency chain | `facile.rs`, `analyze.rs` |
| 7. Report | text, tables, the trace of every uop | `sim/output.rs`, `sim/trace.rs`, `details.rs` |

(`sim/` is `crates/wuica-core/src/sim/`.) Steps 2 to 7 are Rust, compiled to one WebAssembly module with a small interface
([WASM-API.md](WASM-API.md)). The page (`web/`), the npm package (`packages/wuica/`) and the server (`server/`) all call that module.

## The simulator

Each simulated cycle runs these parts. Uops pass through them in this order:

1. **Front end** (`sim/frontend.rs`): fetches and decodes instructions, or takes uops from the uop cache or the loop buffer, and puts
   them in a queue (the IDQ).
2. **Renamer** (`sim/renamer.rs`): takes a few uops from the queue per cycle. It gives every written register a new name, eliminates
   moves, and decides which store a load reads from. Start at `renamer_cycle`, then `rename_uop`.
3. **Scheduler** (`sim/scheduler.rs`): picks a port for each uop (`port_choice.rs`), holds it until its inputs are ready (`bypass.rs`;
   the delays between units are a table per CPU in `sim/prep/bypass_table.rs`), and lets every port take one ready uop per cycle
   (`dispatch.rs`).
4. **Reorder buffer** (in `sim/frontend.rs`): retires finished uops in program order.

Words you will meet:

- **uop**: a small operation that a CPU splits an instruction into. A **fused** uop is two that share a slot in the reorder buffer; a
  **laminated** uop is one entry of the queue, which can hold several fused uops.
- **`Prep`, `PropInfo`, `InstrInfo`**: what is known before the simulation starts, per kind of uop and per instruction. Never changed.
- **`Sim`**: what changes. It has one array per kind of thing (uops, names, stores), and they refer to each other by index (`u32`);
  `NONE` means "no such thing" and `UNSET` "not yet known".
- **Store buffer entry** (`sbe`): one store in flight; loads look for theirs among them.
- A name in backticks in camelCase, such as `foldedShiftDelay`, is a model parameter. `config.rs` says what each one means.

## CPU models

A CPU is a set of parameters (`UArchConfig` in `config.rs`; values in `data/uarch.json`) and a table of instructions
(`data/arch/`). There are about 150 parameters, and half of them are used by one CPU only. A parameter that is off must cost nothing
and change nothing. [DESIGN.md](DESIGN.md) lists the current ones, [ACCURACY.md](ACCURACY.md) how well the models do.

**To change a model:**

1. Measure first: a short loop that shows the wrong prediction, with its real cycles.
2. Say the rule in one sentence. If you cannot, it is a fit, not a rule: say so where you add it, or leave it out.
3. Add a parameter, off by default, to `config.rs`, and the code for it in a helper of its own. Try it in Rust.
4. Check that no other CPU changes, and that the loops the model was developed with do not get worse. Never tune on, or look at,
   loops marked as held out.
5. When it is confirmed, write the same rule in the Python reference, and compare the two ([PORTING.md](PORTING.md), "Model rounds").

A parameter that no CPU uses any more should go. It is easy to bring back from git.

## Checking a change

    scripts/check.sh            # quick, about a minute
    scripts/check.sh full       # everything whose inputs changed; before a push
    cargo run --release -p wuica --example golden -- after.jsonl    # every response of 27,699 cases, in about 10 s

For a change that should not change results, write the last one before and after and compare the files. It is the quickest and
strictest check there is. If you touched the simulator, check the speed too ([PROFILING.md](PROFILING.md)).

What makes the tests worth trusting:

- Every stage (decoder, builder, simulator) is compared with recorded output of the reference, so a fault shows where it is made.
- `tools/r*_breaks/` holds about 450 deliberate faults. Each was seen to make a test fail. They quote the source, so if you move code,
  `tools/check_breaks.py` tells you which quotes to update.
- `tools/fuzz/` compares random code on both programs. Run it before a release.

These tests show that the port is exact. They do not show that the model is right; only measurements on real CPUs do.

## Rules that must hold

- Same results as the reference, at equal options. If something looks like a bug in uiCA, port it, and fix it in the reference first
  ([DEVIATIONS.md](DEVIATIONS.md)). [DESIGN.md](DESIGN.md), "Rules for an exact port", lists the traps, such as the order of Python's dicts.
- An optimization changes no output at all.
- Nothing typed into the page leaves the browser, except that pasting a Compiler Explorer link asks godbolt.org for its code.
- The npm package has no runtime dependencies.
- `packages/wuica/lib/web/` holds copies of files in `web/js/`; change the originals and run `packages/wuica/copy-web.mjs`.
- Nothing may suggest that the authors of uiCA or uops.info endorse this. The four newer models are labeled as prototypes everywhere.
- License: AGPL-3.0, with the notices for uiCA, uops.info, XED and LLVM.

## The other documents

| File | What for |
|---|---|
| [DESIGN.md](DESIGN.md) | the current model's parameters, the layout of the data, the rules for an exact port |
| [PORTING.md](PORTING.md) | working in the repository: checks, CI, releases, fixtures, fuzzer |
| [PROFILING.md](PROFILING.md) | finding out what is slow |
| [ACCURACY.md](ACCURACY.md) | predictions against measurements, known errors |
| [ACCURACY-HISTORY.md](ACCURACY-HISTORY.md) | an archive: earlier model rounds and ideas that measurements ruled out. Search it before trying a new idea |
| [DEVIATIONS.md](DEVIATIONS.md) | where results differ from the original uiCA, and why |
| [WASM-API.md](WASM-API.md) | the requests and responses of the WebAssembly module |
| [plans/precompressed-modules.md](plans/precompressed-modules.md) | a proposal that is not deployed |

Longer versions of these documents, with the measurements of every round, are in git: `git show 9f3cfeb:docs/PORTING.md`, and
`docs/SPEC.md`, `docs/DESIGN-HISTORY.md` and `docs/plans/` at the same commit.
