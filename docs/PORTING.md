# Working on the port

Read [TOUR.md](TOUR.md) first, and before you change the core the "Rules for an exact port" in [DESIGN.md](DESIGN.md).

## Setup

- Rust: `export PATH=$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$PATH` (cargo is not on the default PATH on the
  development Mac).
- When several people or agents build at the same time, use your own target directory, e.g.
  `export CARGO_TARGET_DIR=$PWD/target-<name>` (`target*/` is ignored by git).
- `data/` (instruction tables, configurations) and `fixtures/generated/` are generated and not in git; they are present on the
  development Mac. `tools/export_data.py` and `tools/export_fixtures.py` regenerate them from a uiCA installation.

## Checks

`scripts/check.sh` builds what is out of date and runs the test suites whose inputs changed since their last pass (all of
them with `--all` or `--no-skip`) in parallel: up to one job per CPU, and at most 4 headless Chrome suites at a time. Each suite writes its output to `target/check/<suite>.log`. At the end the script prints one
table with each suite's result, time and count line (also written to `target/check/results.json`). On failure it prints the tail
of the failed logs and exits with 1. `--list` shows the suites. `--only PATTERN` (a regular expression) runs the matching suites
and the builds they need. `--chrome-jobs N` sets how many browser suites run at a time (default `$WUICA_CHROME_JOBS`, else 4: on the 12-core Mac,
`full --no-skip` with the serial suites 3 at a time took 246, 246 and 254 s with 4, 247, 250 and 250 s with 6, 252, 248 and
253 s with 8, and 430 s with 2;
`auto`: a quarter of the CPUs, 2 to 16).

The suites whose checks bound wall-clock or frame time are *serial*: they run after every other suite has finished, 3 at a
time with nothing else beside them (`--serial-jobs N`, `WUICA_SERIAL_JOBS`; at most `--chrome-jobs` browser suites; `--list`
marks them). All 12 passed 20 runs in a row 3 at a time, in the gate's environment (`CI=true WUICA_TEST_SCROLLBARS=15`) and
in the strict one (neither): 93 to 105 s for the 12, against 266 s one at a time. A suite that fails beside the others goes
into `SERIAL_ALONE` (`scripts/check.mjs`), which runs it alone. A browser suite is serial if it imports one of the timing bounds of `tests-js/cdp.mjs` (`FRAME_MS`,
`LONG_TASK_MS`, `TIMING_SLACK`), which the "under a frame" and "no long task" checks of autorun, lag, layout, qa2, trace,
trace_range and views use. Any suite is also serial if `SERIAL` in `scripts/check.mjs` lists it, with its reason. The list holds
`web_robust_browser` (bounds of its own in ms), `web_host_browser` (it types every 200 ms against the page's 1.2 s quiet time
before an update reload), `web_sw_update_browser` (the race it sets up for an update depends on timing), `web_upgrade_browser`
(it holds a page's update reload with key presses against the same quiet time and waits for a deploy's worker to take over) and
`web_asm_tokens`, which is not a browser suite (its bounds in ms failed beside the other suites on the check runner). A new
browser suite that asserts on time should use the bounds of `cdp.mjs`, which makes it serial; any other suite that asserts on
time should be added to `SERIAL`. In `full`, `web_noscroll_browser` (13 independent cases, the longest browser suite) runs as 8
shards (`WUICA_SHARD=k/n`), as `analyze_fixtures` runs as 4; the check counts of the shards add up to those of a whole run.
`--part main|serial|serial:K/N|browser:K/N` selects one part of the suites, to spread a check over several machines; together
the parts run every suite once. `main` selects every suite that is not a browser suite, `serial` the serial browser suites
(`serial:K/N` the K-th of N groups of them), and `browser:K/N` the K-th of N groups of the other browser suites.

- `scripts/check.sh` (= `quick`, about a minute): the simulation fixtures only for SKL and ZEN3, `analyze_fixtures.mjs 7`,
  `web_trace.mjs 16`, browser suites only if their last run took at most 10 s; no npm package, no doc tests. Run it while
  working.
- `scripts/check.sh full`: everything (`analyze_fixtures.mjs 1` in 4 shards), but only the suites whose inputs changed (see
  "Affected only" below). Run it before a push to main; CI then runs every suite, and a push counts as good when CI passes.
- `scripts/check.sh full --no-skip`: every suite, untraced, and a skipped suite counts as failed. It is what CI runs, and
  the gate before a release or a deploy.

Affected only: after a pass, a suite is not run again until one of its inputs changes; the table shows it as passed, "up to
date", and its log says since when. A suite's record (`target/check/manifests/<suite>.json`) holds the hash of every input
and a key over its settings: the mode (a pass in `quick` does not count for `full`), its arguments and variant environment,
the environment the suites read (`WUICA_*`, `CI`, `CHROME`, `NODE_*`, `TZ`, `LANG`, `LC_*`), the Node version and the
runner's own files (`scripts/check.mjs`, `check-trace.mjs`, `check-stamps.mjs`, `check.sh`, `tests-js/chrome.mjs`: a change
to one of them runs everything). The record is written only after a pass, and only if no input changed while the suite ran.
A suite runs when it has no record, when its record cannot be written, or with `--all` (every suite; `--only PATTERN --all`
for the matching ones). The builds still run first as before (each skipped by its own content hash), and a suite's inputs
include what the builds made (`web/dist`, the WebAssembly module, the test executables), so a change reaches a suite only if
it changes what the suite reads. `WUICA_CHECK_TRACE=0` turns records and tracing off.

- Node suites (every `tests-js/*.mjs` suite, `npm:wuica`, `npm:server`, `typecheck`, `interfaces`) are traced:
  `scripts/check-trace.mjs` is loaded into each of their processes with `node --import` (through `NODE_OPTIONS`, so child
  Node processes load it too, and Node loads it in worker threads) and records every file in the repository that they read
  (the `fs` functions, and the module loads through `module.registerHooks`, with the `package.json` files that decide how a
  module loads), every directory they list, every path whose existence they check (a file that appears is a change: for
  example `fixtures/generated/more_sim_fixtures.jsonl.gz`), and every directory they copy whole (`copyDist`: all of
  `web/dist`). What a suite writes itself (logs, temporary folders) is not an input, nor is anything outside the repository.
  The browser suites serve the site from their own process, so what Chrome loads is recorded; `node --test` lists its test
  files itself, so the files below the package are an input of `npm:wuica` and `npm:server` (a new test file runs them).
  Tracing needs Node 22.15 or later (`module.registerHooks`); on an older Node no record is written and every suite runs.
- What a suite starts that is not Node is not traced; it is replaced by what it stands for: Chrome by its version; the CLI
  that `build:rust` built by its executable and `data/`; `web/build.sh` (run by `web_upgrade_browser`) by the inputs of
  `build:web`; a shell command (`bash -c`) by the paths it names, if it runs only Node and plain utilities (`echo`,
  `printf`, `head`, `cat`, ...); any argument that is a path in the repository is an input too. A suite that starts anything
  else (git, cargo, an unknown program; also through `process.execve`, as TypeScript 7's `tsc` starts its native compiler,
  so `typecheck` always runs), or that the tracer cannot follow (a worker or Node child without a trace, an import
  that is not found), gets no record and always runs; its log ends with the reason.
- Rust suites are not traced: their inputs are declared in `scripts/check.mjs` (`RUST_INPUTS`, `RUST_EXTRA`): the test
  executable, `data/`, `fixtures/` and the crate's `tests/` folder (`rust:unit`: also `crates/`; `rust:doc`, which cargo
  compiles: the sources, `Cargo.toml`, `Cargo.lock` and the rustc version). A Rust test that starts to read another file
  must have it added there, or the suite may be skipped when that file changes.
- What the WebAssembly module is compared on: `tests-js/analyze_fixtures.mjs` runs the main and extra simulation sets with the
  binary tables the site ships. For every sampled case it compares the response's `tp` and `text` (the report without terminal
  hyperlinks) and the error text of the reference's input errors. For every 10th sampled case that has a `-json` output
  (`WUICA_TRACE_EVERY`), it also compares the response's `trace` with that output, as values (about 220 traces with `full`).
  Not compared there: the other fields of the response (`rows`, `columns`, `limits`, `bottlenecks`, ... are derived from the
  same simulation and checked natively by `wuica:end_to_end`, `details` and the interface suites), the remaining traces (all
  2,204 are compared natively by `wuica-core:sim_fixtures`), and the set `more`.
- The trace's text: `SimResult::trace_json` writes uiCA's `-json` output directly (no tree of `serde_json::Value`s; about 85 % of
  the time of a request with a trace went into building that tree). `wuica:trace_oracle` compares its text byte for byte with
  the tree's (`SimResult::to_json`, kept behind the feature `trace-oracle`, which only the tests turn on) on a sample of the
  simulation fixtures (every 24th case of each set and configuration: 1,112 cases with the set more) and on blocks of unusual
  shapes on every CPU at 500 and 1,000 cycles (192), and fails if a shape it is meant to reach (merge, stack-sync and
  eliminated uops, the LSD, unrolled blocks, a port dispatched twice in a cycle, a fractional execution cycle) did not occur
  (about 9 s alone on the 12-core Mac). The full comparison, every case of the fixtures (26,431 traces, about 65 s; 23,012
  without the set `more`, which CI does not have: the counts the test asserts follow the sets that are there), is to be run
  whenever `crates/wuica-core/src/sim/trace.rs` or `crates/wuica-core/src/sim/output.rs` changes:
  `WUICA_TRACE_ORACLE_ALL=1 cargo test --profile check-fast -p wuica --test trace_oracle -- --nocapture`.
- The trace view's model: `web_trace_model` compares `buildModel` (numeric keys, with string keys as the fallback) with the
  previous `buildModel`, kept in the test as the oracle, on each of the page's examples on two CPUs (all 16 among them), three
  real loops, ten fixture traces of each set and every constructed trace of the fallback paths (about 3 s). The full corpus
  (every example on all 16 CPUs at 500 and 1,000 cycles, the loops at three windows, every 20th fixture trace; about 35 s) is
  to be run whenever `buildModel` (`web/js/trace.js`) changes: `WUICA_TRACE_MODEL_ALL=1 node tests-js/web_trace_model.mjs`.
- `typecheck` (in `full`): `scripts/typecheck.mjs` runs `tsc --noEmit --checkJs` with the root `tsconfig.json` (strict, without
  `noImplicitAny`) over `packages/wuica/lib` and `bin`, `server/lib`, the page modules listed in
  `packages/wuica/web-modules.json`, and `packages/wuica/typecheck/api.ts`. That file uses the public API through `index.d.ts`
  as the README does, and checks that `lib/index.js` has every declared export and method, each accepting the declared arguments.
  A second project checks the page's own modules (`web/js/*.js`, the UI with them) with the browser's types only and without
  `strictNullChecks`: the page looks up the elements of `index.html` by id, and the checker would call each of about 600 such
  uses possibly null. Errors in the shared modules are left to the first project. TypeScript and `@types/node` (20, the
  package's oldest Node) are development dependencies of `packages/wuica`; none of it is shipped.
- `scripts/check-remote.sh [COMMIT] [check arguments]`: the check of a commit on the check runner (diomedea, 64 cores; see
  "Check runner" below).
- `scripts/check.sh full --remote aethia`: the check of the working tree (not a commit) on aethia, under a shared perfq lease
  taken from the Mac. The tree is copied to `/data/projects/wuica-remote/` with rsync, and this tree's `data/` and
  `fixtures/generated/` to `/data/projects/wuica-data/` (the tree there links to them; `WUICA_REMOTE_DIR` and
  `WUICA_REMOTE_DATA` choose other folders; not `/data/projects/wuica-check/`, which is the check runner's). The
  WebAssembly module is built on the Mac, because aethia has no wasm32 target. `CHROME`, `CI`, `WUICA_CHROME_JOBS` and
  `WUICA_TEST_*` are passed on; without `CHROME` a host without a Chrome of its own skips the browser suites (aethia has
  none; on diomedea: `CHROME=/data/projects/wuica-check/chrome/chrome`).

The browser suites serve `web/dist` with `tests-js/static-host.mjs`, which behaves like the host (Cloudflare): `/index.html`
redirects to `/` and `/404.html` to `/404` (307), `/404` and missing files get `404.html` with status 404, and `_headers` is
applied. `web_host_browser.mjs` checks the service worker against it (fresh profile, reloads, `/index.html`, offline). A new
browser suite should use `hostHandler` too. A suite counts as a browser suite (run at most `--chrome-jobs` at a time) if it
starts Chrome with `--headless` or `--remote-debugging-port`. Browser suites run side by side, so a suite must not use a fixed
port, a fixed temporary folder or a shared Chrome profile (`cdp.mjs`: `serve` listens on port 0, `launch` and `copyDist` make
their own folders).

What makes the check fast:
- Rust tests use the profile `check-fast` (`Cargo.toml`: release without LTO, 16 codegen units, incremental). The
  WebAssembly module and everything deployed keep `release` (fat LTO).
- The WebAssembly module, `web/dist` and `packages/wuica/dist` are rebuilt only when their inputs change (content hashes in
  `target/check/stamps/`). The test binaries are run directly, without cargo.
- `sccache` is used as `RUSTC_WRAPPER` when it is installed (`brew install sccache`; `WUICA_SCCACHE=0` turns it off). It
  speeds up a clean rebuild at the same path (12 s -> about 10 s: XED's C files and the registry crates are cached). In
  another worktree only the registry crates hit the cache (the paths differ, so XED's C files miss), and a clean build is
  about 2 s slower than without sccache. The workspace crates are built incrementally, which sccache does not cache.
- The Rust fixture tests read the fixtures through `wuica-testkit` (a dev-dependency): the smaller gzipped files are
  decompressed once into `target/fixture-cache/`, and tests that do not use the `json` field of the simulation fixtures
  (1.3 of their 1.4 GB) read a copy without it (`lines_without_json`). Copies are remade when a fixture's size or
  modification time changes; `WUICA_FIXTURE_CACHE=off` reads the gzipped files directly, `WUICA_FIXTURE_CACHE=DIR` puts the
  cache elsewhere (e.g. one for several worktrees). New fixture tests should read files with `wuica_testkit::lines`.

## CI

`.github/workflows/ci.yml` runs `scripts/check.sh full --no-skip` (a skipped suite fails) on GitHub Actions (ubuntu-latest,
Rust 1.100, Node 22, the runner's clang and Chrome) for pushes to main and pull requests, in six parallel jobs, one per
`--part`: `main` (everything but the browser suites), `serial:1/2` and `serial:2/2` (the serial browser suites, one at a time),
and `browser:1/3` to `browser:3/3` (the other browser suites, one at a time). Each job's table goes to its job summary, and the
logs of a failed job are uploaded as the artifact `check-logs-<job index>`. The generated files are not in git, so the workflow
downloads them from the pre-release named in `ci/data-asset.txt` and checks their sha256. The asset holds `data/`, the four
fixture files the suites read, the accuracy table, and `assembler/dist/wuica_asm.wasm` and `mca/dist/wuica_mca.wasm`, whose
LLVM builds are too heavy for CI.

A second job, `node20`, runs the package on the oldest Node its `engines` field allows (`>=20`). It builds the analyzer and the
package from the asset's data (`ci/fetch-data-asset.sh --data-only`), runs `npm test` in `packages/wuica`, and installs the
packed tarball into an empty directory and runs it there (`packages/wuica/test/smoke.sh`: the CLI with one and several CPUs, a
batch of files, `-md`, `-whatif`, and `wuica-mcp` over stdio). The server is not run there: its `engines` field says `>=22`.

The accuracy table `fixtures/generated/accuracy.jsonl.gz` is read by `crates/wuica/tests/accuracy_gate.rs` (see
`docs/ACCURACY.md`, "Policy and the accuracy gate"). It is made in the fork's tree on the reference machine from the dogfood
loops and from the measurement files of the sets with their prediction caches (`microbench/measurements/fuzz/`; the caches are
not in git):

    cd microbench && ~/uica-zen/venv/bin/python accuracy_export.py OUT/accuracy.jsonl.gz \
      holdout7:<improve-r9 tree>/microbench/measurements/fuzz bhive5:<improve-r9 tree>/microbench/measurements/fuzz \
      holdout8 bhive6 dogfood -reference=OUT/accuracy_reference.json

`-reference` also writes the numbers the gate must reproduce, computed with the Python reference. Round 13 ran `accuracy_export.py` in
the exported tree `/data/projects/wuica-r13/uica/microbench`, with the tree's `out_fuzz` a link to that of `improve-r10`, the caches
of holdout7 and bhive5 given as `holdout7:/data/projects/uica-r9/microbench/measurements/fuzz` and `bhive5:...`, and those of
holdout8 and bhive6 as `holdout8:/data/projects/uica-r10/microbench/measurements/fuzz` and `bhive6:...` (as rounds 11 and 12 did). The
table came out byte-identical to that of rounds 11 and 12, since it depends only on the measurements and the caches, and the gate's
accepted numbers equal the reference's (`/data/projects/wuica-r13/acc/accuracy_reference.json`) for every set and CPU; only ZEN3's
numbers on bhive5 and bhive6 changed, and none of ADL-P and ICX. Round 14 ran it the same way in `/data/projects/wuica-r14/uica/microbench`
(output in `/data/projects/wuica-r14/acc`): the table is byte-identical again, and only ICX's numbers changed (within 10 %: holdout7
1,615 to 1,612 of 1,879 loops, bhive5 1,731 to 1,726 of 1,928, holdout8 1,606 of 1,867 unchanged, bhive6 1,655 to 1,651 of 1,869;
within 5 %: 1,328 to 1,335, 1,578 to 1,583, 1,322 to 1,323, 1,519 to 1,525). The gate failed on them, was accepted, and its
accepted numbers equal the reference's for all 12 gated pairs of set and CPU. Round 15 ran it the same way in
`/data/projects/wuica-r15/uica/microbench` (output in `/data/projects/wuica-r15/acc`): the table is byte-identical again, and only
ADL-P's numbers changed (within 10 %: holdout7 1,757 to 1,761 of 1,933 loops, bhive5 1,770 to 1,772 of 1,896, holdout8 1,746 to
1,748 of 1,923, bhive6 1,691 to 1,692 of 1,837; within 5 %: 1,602 to 1,606, 1,692 unchanged, 1,609 to 1,614, 1,640 unchanged; 146
of the 7,589 ADL-P predictions change). The gate failed on them, was accepted, and its accepted numbers equal the reference's for
all 12 gated pairs. ADL-E has no set in the table (it was not measured on these loops). Round 16 ran it the same way in
`/data/projects/wuica-r16/uica/microbench` (output in `/data/projects/wuica-r16/acc`): the table is byte-identical again, and three
of the 22,905 predictions changed (ZEN3 one block of bhive5 and one of bhive6, ICX one of bhive5), each into the 10 % band. The gate
failed on ZEN3's MAPE, was accepted, and its accepted numbers equal the reference's for all 12 gated pairs. The table's first line is
a header (format, analysis options, and per set the rounding of the prediction); then comes one line per loop: set, name,
machine code, analysis mode, and the measured cycles per CPU where the loop counts. When the model changes on purpose, accept
the gate's new numbers with `WUICA_ACCURACY_ACCEPT=1 cargo test --release -p wuica --test accuracy_gate` (this rewrites
`crates/wuica/tests/accuracy_expected.json`).

When the data, the fixtures or the assembler change, publish a new asset (the old release stays for older commits):

    ci/make-data-asset.sh ci-data-v2 [SRC]   # SRC: a checkout with the files (default: this one); updates ci/data-asset.txt
    gh release create ci-data-v2 target/ci-data/wuica-ci-data.tar.xz --prerelease \
      --title "CI data (generated test fixtures and tables)" \
      --notes $'Generated from uiCA with tools/export_*.py;\nused by the CI workflow.'

then commit `ci/data-asset.txt` with the change that needs it. A new fixture file that a default suite reads also has to be
added to the list in `ci/make-data-asset.sh`.

## Check runner

diomedea (Linux, 64 cores, Ice Lake server) runs the check of any commit, started from the Mac with one command:

    CI=true WUICA_TEST_SCROLLBARS=15 scripts/check-remote.sh [COMMIT] full --no-skip    # COMMIT: default HEAD

`scripts/check-remote.sh` pushes the commit (it may be unpushed) over ssh to a bare repository on the runner. It checks the
commit out in the runner's tree with nothing else in it: only `target/` and the npm installations stay, and the npm
installations are reinstalled when their lock file changed. It links the generated files from the commit's CI data asset
(`ci/data-asset.txt`; fetched and checked on first use) and runs the commit's own `scripts/check.sh` with the given arguments
under a shared perfq lease (`--est 15m`, `WUICA_RUNNER_EST`). The output streams to the terminal; the output, `results.json` and
the logs of the failed suites are copied back to `target/check-remote/<run>/`. The exit status is the check's; a run that did
not finish (Ctrl-C, the lease's end, a lost connection) exits non-zero. `CI`, `WUICA_TEST_*` and `WUICA_CHROME_JOBS` are passed
on (the runner's default: `auto`, 16 browser suites at a time). Only one check at a time runs in the tree; a second one waits on
the runner until the first is done. The runner's side is `scripts/runner-remote.sh`, which the Mac sends over ssh each time, so
commits older than that script can be checked too.

On the runner, under `/data/projects/wuica-check/`: `repo.git` (refs `refs/check/<sha>`, the last 50 kept), `tree/` (the checkout
and its build caches), `assets/<tag>/` (the CI data asset of each tag), `extra/` (`more_sim_fixtures.jsonl.gz`, not in the asset;
with it `full` runs the set 'more' as on the Mac), `chrome/` (Chrome for Testing: `<version>/`, `current`, and the wrapper
`chrome/chrome` that the check uses as `$CHROME`), `runs/<id>/` (the last 30 runs: output, status, results, logs; temporary
files of the running check under `tmp/`). The wrapper adds `--no-sandbox`, because AppArmor does not let a Chrome outside the
system's packages make its sandbox. Toolchains are the machine's: rustup in the home directory (with `wasm32-unknown-unknown`),
the system's Node 22, npm, clang 21 (with the wasm32 target) and its llvm-ar and llvm-objcopy.

To set up the runner from nothing (or to check its setup): `scripts/runner-setup.sh --more-sim` from a checkout on the Mac
(`--host HOST` for another machine). It checks the tools, adds the wasm32 target, makes the bare repository, installs the
current Chrome for Testing stable build for linux64 and fetches the data asset. Chrome comes only from Google's endpoints: the
version from `googlechromelabs.github.io/chrome-for-testing/last-known-good-versions-with-downloads.json`, the zip from
`storage.googleapis.com/chrome-for-testing-public/`; its URL, sha256 and size are in `chrome/<version>/SOURCE.txt`. The
first check then builds everything (about 1.5 minutes). To update Chrome: `scripts/runner-setup.sh --chrome-update` (`current`
then points at the new version; remove old versions by hand).

Chrome needs shared libraries that the machine does not have (as of November 2026: `libatk-1.0.so.0`, `libatk-bridge-2.0.so.0`,
`libatspi.so.0`, `libasound.so.2`, `libXdamage.so.1`; on Ubuntu 26.04 `sudo apt-get install libatk1.0-0t64 libatk-bridge2.0-0t64
libatspi2.0-0t64 libasound2t64 libxdamage1`). Until they are installed, the check finds no Chrome that starts, so the browser
suites are skipped there and `--no-skip` counts them as failures; `runner-setup.sh` and every check print the missing libraries.

## The site: build, engine files, updates

`web/build.sh` assembles `web/dist` (`WUICA_OUT` selects another output directory, `WUICA_DATA` another data directory). The
engine files (the analyzer, `uarch.json`, the 16 tables) get names that hold the first 16 hex digits of the sha256 of their
content (`wuica_wasm.<hash>.wasm`, `data/uarch.<hash>.json`, `data/arch/<NAME>.<hash>.bin.gz`; `web/tools/manifest.mjs`).
`manifest.json` lists them under `engine` (plain name -> path, size, sha256), next to `version` (the build id, also stamped into
`sw.js` and `index.html`), `files` (what the page can request, with sizes: the service worker's list) and `tables`. The hashed
names keep their extensions, so the host's content types (`.wasm` and `.json` compressed by the host, `.bin.gz` gzip already),
the `/data/*` rules of `_headers` and the worker's lazy pattern are unchanged; `tests-js/dist-files.mjs` resolves the names for
the suites.

The rule: a page computes only with the engine files of its own build. It takes their paths only from its own build's
manifest: the manifest's version must equal the build id stamped into the page's HTML, and a manifest of another build is the
update case. The page checks each file's size and sha256 before use, with `crypto.subtle`, off the page's thread. Where
`crypto.subtle` is missing (in a page served over plain http from a host other than localhost), it checks the size only. The
service worker does not store a hashed file whose bytes do not match its name. A file the page cannot use is an error in the
result area and the status line, never a number:
- 404 (a later deploy or a rollback replaced the page's build): "out of date", final for the page (no more requests for engine
  files), and one update check (`registration.update()`, or without a worker the site's manifest). The new build's worker
  takes the page over, and the page reloads itself when idle (`updated()`, the same path as for any deploy: at most once per
  build, not while the user types, the note otherwise). A page that could not start reloads too.
- other bytes (a cache or proxy on the way): refused, removed from the worker's cache, tried again on the next use.
- a network failure (offline): an ordinary error, tried again on the next use.

Because names change with content, a page still open from the build before a deploy, and its old worker, keep asking for that
build's files. The new deploy has them only if it ships them; these are the legacy files. Without them such a page shows the
error and reloads; with them it keeps computing with its own files until it reloads. Pages of 0.1.10 and older ask for the
plain names (`wuica_wasm.wasm`, `data/uarch.json`, `data/arch/<NAME>.bin.gz`). From 0.1.11 on these names are never a build's
own files, so such a request gets a legacy file or a 404 (0.1.10 then shows its own "Analysis failed: ... HTTP 404").
`tests-js/web_upgrade_browser.mjs` builds two versions whose engine files differ and checks the scenarios of an upgrade (old
worker, a table not cached; the new worker taking over before the reload; a link opened mid-swap; a rollback; Data Saver;
offline; other bytes at a page's own paths) with and without legacy files: every number shown is the page's own build's, or an
error.

`scripts/fetch-legacy.sh DIR [--site URL] [--keep-previous]` downloads the engine files of the live build, as its
`manifest.json` lists them (`engine`; for 0.1.10, which has none, the plain names of the analyzer, `uarch.json` and its
`tables`). It checks each (sha256, or for 0.1.10 the size and the kind of file) and writes them with `legacy.json` (the live
build, each file's size and sha256). `WUICA_LEGACY_DIR=DIR web/build.sh` copies them into the build at their paths and lists
them in the manifest as `legacy` (and `legacyOf`, the live build). They are not in `files` (so neither precached nor counted in
the transfer budgets) and not part of the build id. A legacy path that the build also has itself (an unchanged table keeps its
hashed name) must have the same bytes. Without `WUICA_LEGACY_DIR` (development, CI) a build has none. Keep legacy files for one
release (the default: only the live build's own files). `--keep-previous` also carries over the live build's legacy files, for
a release that follows the previous one within a day or so, while pages of the release before that may still be open.

**Analytics.** The host (Cloudflare) injects its Web Analytics script into the served page, and the content security policy allows it.
The URL fragment holds the user's code, so what the script sends matters: as captured on 2026-11-27 with `scripts/beacon-capture.mjs`,
it posts load timings, browser and page address without the fragment to the page's own origin, once after the load and once when the
page is left, and nothing while the code is edited. The host chooses the script and its version, so capture it again before each
release. Only a browser's first visit is counted: later ones are served by the service worker, whose copy has no such script.

## Releases

The version is written in 15 places: the page (`web/js/app.js` `VERSION`), `packages/wuica` and `server/` (their
`package.json` and lock files), and the Rust workspace (`Cargo.toml`'s `[workspace.package]` version and the workspace crates in
`Cargo.lock`). `node scripts/check-version.mjs [VERSION]` lists them and fails unless all are equal (and equal to `VERSION` if
given); the suite `web_version` runs it in every check. Bump them together.

A release of the site and the API server is one run of `scripts/release.sh VERSION`, from a clean checkout of the release
commit with the data of its CI asset, on the Mac. It deploys in order, stops at the first failure and says then what state
production is in and how to go back. First, always:

    scripts/release.sh VERSION --dry-run       # everything that does not change production; prints the changing commands
    scripts/release.sh VERSION                 # the release (asks for the version before the first changing command)

It refuses to start unless the tree is clean, `HEAD` is `origin/main` after a fetch, `scripts/check-version.mjs VERSION`
passes, the `CI` workflow passed for this commit on GitHub (`gh run list --commit`), the generated files match the
`MANIFEST.txt` of the asset in `ci/data-asset.txt` (the asset is downloaded once per tag to `target/release/data-asset/`,
its sha256 checked; no table in `data/arch` beyond it), Chrome is found, the project's `cf` CLI is installed at the version
`web/package-lock.json` pins and signed in (`cf auth whoami --json`, of which only the verdict is printed), and `ssh -o
BatchMode=yes wuica-api`, `sudo -n` there and `scripts/release-vm.sh check` there (it only reads: node 22 or later, the
service active with `/usr/bin/node`, no `/opt/wuica.new` left over, port 18787 free, space) work. A real run also refuses a
side that is already `VERSION` (a second site deploy would fetch this build's own files as the legacy files and drop the
release before's) and a `--site-only`/`--api-only` run whose other side is not `VERSION` yet; a dry run notes these. Each
refusal says what to do.

The steps, each logged to `target/release/VERSION/<time>-<mode>/<step>.log` with its exit status in `<step>.status`:

    gate         CI=true WUICA_TEST_SCROLLBARS=15 scripts/check.sh full --no-skip       # every suite, web/dist without legacy files
    beacon       node scripts/beacon-capture.mjs                                       # what the host's analytics script sends ("Analytics")
    legacy       scripts/fetch-legacy.sh RUN/legacy                                    # the live build's engine files, checked
    site-build   WUICA_LEGACY_DIR=RUN/legacy web/build.sh                              # web/dist again, with them (the same build id)
    package      (cd packages/wuica && ./build.sh && npm ci && npm test); (cd server && npm ci && npm test)
    bundle       the API bundle (server/deploy/README.md, step 1), checked by scripts/release-tools.mjs verify-bundle
    bundle-test  the bundle unpacked and started here on a free port; scripts/smoke-live.sh VERSION --no-site --api http://127.0.0.1:PORT
    cf-dry-run   cd web && ./node_modules/.bin/cf deploy ./dist --dry-run              # uploads nothing
    dist-unchanged  web/dist is still the build with the legacy files                  # (and dist-check before the deploy)
    site-deploy  cd web && ./node_modules/.bin/cf deploy ./dist                        # then the live manifest.json must be the new build
    api-*        the update of the API server (server/deploy/README.md, "Updating")
    smoke        scripts/smoke-live.sh VERSION

The deploy needs the project's pinned CLI (`web/package.json`: `cf` 1.0.0-rc.2; `cd web && npm ci`). The `cf` on the PATH
(Homebrew, 0.15) does not take a directory ("Unknown command: ./dist"). Nothing may rebuild `web/dist` between the build with
the legacy files and the deploy (a check would: it builds it without them): the script keeps a hash of `web/dist` after
that build and checks it again after `cf-dry-run` (`dist-unchanged`, also in a dry run) and just before the deploy
(`dist-check`), with the legacy files of the live build in the manifest. `cf deploy` copies `web/dist` to
`web/.cloudflare/output/v1/workers/default/assets` (ignored by git) and uploads from there; the copy is made again on every
run. Before the
deploy it records the Worker version that serves the site; a failure after the deploy prints the command that makes it
serve that version again (`cf workers deployments create --worker wuica --strategy percentage --versions
'[{"version_id":"...","percentage":100}]'`, not yet run by the script or by hand: check it, or use the dashboard's list of
deployments). For the API it prints the commands that put `/opt/wuica.old-<epoch>` back.

Options: `--dry-run`; `--site-only` / `--api-only` (a release whose other side is already out); `--yes` (no prompt: the
release is approved in chat, the prompt is a second guard); `--keep-previous` (to `fetch-legacy.sh`, see above); `--gate-log
RUN/gate.log` (do not run the gate again if that earlier run of the script passed it on this commit: `gate.status` 0,
`gate.commit` this commit, `gate.results.json` every suite run and passed, `gate.wasm.sha256` the analyzer in `target/`
now, which the site and the package only copy; e.g. a dry run just before); `--root DIR` (dry run
only: the checkout to release from, when the script is newer than the release commit). A dry run also runs
`scripts/smoke-live.sh` against what is live, with its own version.

The script bumps, tags, pushes and publishes nothing. Left to the person: the version in all places and the push to main
(CI then has to pass), the release fuzz run below, and `npm publish` of `packages/wuica`. The changing steps
(`site-deploy`, `api-*`) had not been run by the script when it was added (0.2.0 was released by hand with the same commands).
`tests-js/web_release.mjs` (in every check) tests what can be tested without production: the scripts parse, bad arguments
are refused, the VM's commands in their order (`release-vm.sh --print`), the bundle check against synthetic bundles with
each fault it is meant to catch, and the readers of what `gh`, `cf` and a recorded gate say.

`scripts/beacon-capture.mjs` loads the live page under this checkout's content policy, lets nothing of the analytics script's
reports through, and fails if one holds any part of the URL fragment (the user's code) or if editing sends reports.

A deploy of a build without its legacy files (a plain `web/build.sh`, or a check run after the build with them, which
builds web/dist again) leaves the live build's open pages without their files: errors instead of results until they reload
(0.1.10's pages may not reload by themselves); smoke-live then fails ("the manifest lists the legacy files"), unless
`--no-legacy`.

After a deploy, `scripts/smoke-live.sh VERSION` checks what is live, reading only. In headless Chrome it checks the site: the
footer's version, the service worker's cache named after the stamp in `/sw.js`, one analysis, and the bytes on the wire of the
first visit and of the 16 tables against `tests-js/budgets.mjs`, which `web_host_browser` checks for the build. That check
would have caught the uncompressed tables of 0.1.9; the script also checks that the analyzer, the assembler and the
tables arrive compressed. It checks the engine files of the manifest (each served with its size and sha256) and the legacy
files: none listed fails, unless `--no-legacy`; each must be served byte-identical to what the release before served (the size
and sha256 `fetch-legacy` recorded from the site), the large ones compressed. It also checks the API (`/healthz`,
`/api/version` for the package and the server, one analyze, one compare, MCP `tools/list` and one `what_if`). `--site URL` and
`--api URL` point it elsewhere (a staging host, a local server), and `--no-site`/`--no-api` skip a part.

Before a release, on the reference machine: `tools/fuzz/run.sh --cases 100000 --seed <new seed>` (see
"Differential fuzzer"); every case must be `same`, or its finding explained.

## Speed

[PROFILING.md](PROFILING.md) says how to find out where the time goes and whether a change helped. An optimization must leave every
response the same, including the fields that `analyze_fixtures.mjs` does not compare: write them with `examples/golden.rs` before and
after, and compare the files. Time things on a Linux host when nothing else runs there (`uptime`); the Mac varies by a factor of two.

What is known, so that nobody has to measure it again:

- **The first analysis is slow because of V8**, not because of wuica: V8 compiles a function when it is first called. A small block
  takes about ten times as long the first time. Compiled code belongs to the `WebAssembly.Module`, so worker threads that share one
  module share it. Analyzing one block of 482 instructions (`WARM_HEX`), followed by a pause, gets most of it compiled.
- **The allocator matters.** An arena for the blocks of an analysis, in front of the free lists, made the module 8 to 10 % faster on
  Zen 3 and 4 % on Ice Lake (`crates/wuica-wasm/src/alloc.rs`). bumpalo as the arena was no better; talc, dlmalloc alone and rlsf
  were worse; mimalloc does not build for this target.
- **Long windows cost memory:** at 1,000,000 cycles, the most the MCP tools accept, a simulation can take 2 to 3 GB.

Tried and not kept:

| Idea | Result |
|---|---|
| A snapshot of the module's memory with `uarch.json` loaded | 4.5 ms less at start, 30 kB more to download |
| A hand-written reader for `uarch.json` instead of serde's | 0.5 ms and 8 kB for 110 lines |
| V8's compilation hints | ignored by Chrome 159 |
| Profile-guided optimization | 1.5 % on one machine, nothing on another |
| A code cache for the module in Node | `v8.serialize` of a module is empty in Node 22 and 26 |
| `opt-level` 2, `+simd128` | no gain |
| `opt-level = "s"` | 25 % slower |
| `wasm-opt -O3`, `-O4` | no gain, a few % slower on real code |

### Threads

`packages/wuica/lib/threads.js` decides from the estimated work of a call (`WORK`): 8 ms for each table, and 1.2 ms plus 0.009 ms per
instruction for each analysis. Below 300 ms there are no threads; above, one per 150 ms, from 2 to 8, and at most one fewer than the
cores. A thread takes about 80 ms to start and 50 to 60 MB, so it gains nothing on short work, and 12 or 15 threads were slower than 4 to 8.

## Size of the modules

The analyzer is 3.41 MB (0.68 MB with brotli -q 11), the assembler 3.80 MB (0.69 MB), llvm-mca 4.38 MB (0.80 MB). The host compresses
on the fly at a low level, so a visitor gets about a third more than that; [a Worker could serve them
precompressed](plans/precompressed-modules.md).

- More than half of the analyzer's code, and nearly all of its data, is Intel XED. Only what is called is linked.
- XED's iform names take 274 kB (41 kB compressed). Dropping them needs tables keyed by the numeric iform of this XED version.
- `wasm-opt -Oz` makes the files smaller but larger once compressed: not used. Differences of a few kB at brotli -q 11 are noise.
- The assembler and llvm-mca share most of their content. One merged module would cost everyone 233 kB more to save 570 kB for those
  who open the llvm-mca tab: not done.

**What the page downloads, and when.** `web/build.sh` adds a `modulepreload` for every script that `js/app.js` imports, and
`js/early.js` preloads the analyzer and `uarch.json` by their hashed names, so the downloads overlap. The assembler is loaded after the
first result: the built-in examples ship their machine code (`web/js/asm-shipped.js`; `tests-js/web_asm_shipped.mjs` checks that it is
what the text assembles to). `tools/first-result.mjs` measures the time to the first result at several line speeds.

## The reference

The reference is the fork [jtl06/uiCA](https://github.com/jtl06/uiCA) at the commit in the `uica_commit` line of `ci/data-asset.txt`:
`e06d99f`, branch `power-limiter`. All fixtures and tables are exported from it. The fork's `CHANGES.md` says what each round changed.

- **To read it:** `reference/uiCA/` has its Python files, next to the Rust code.
- **To run it:** a checkout of the fork needs uiCA's `setup.sh` (the `xed` module and the instruction tables). Set
  `PYTHONHASHSEED=0`. Installed copies are on the measurement machines, among them `/data/projects/r17e/py-final` on diomedea, with the
  interpreter `/data/projects/icx-diag/py312/bin/python3.12`. Do not change an installed reference: copy it.

`crates/wuica/tests/round17_parameters.rs` needs no reference: each new parameter alone changes a short loop in the direction of its
rule, and for the rules without a parameter short loops must come out near their measured cycles.

## Fixtures

One JSON object per line, gzip. A case with an `error` field is one where the reference raised an exception. The fixed reference
raises none on the fixtures; the only exception it raises on purpose is `InputError` (an input that cannot be analyzed), and a case
with `"error": "InputError: <message>"` must give an error with the text `<message>` (the tests check this, and treat any other
`error` as a failure). The sets were exported with `tools/export_fixtures.py` (the extra set with `FRESH=1`; the set `more` with
`REPLAY=`); with the fixed reference, every case that did not fail before is byte-identical to the export from `adf62ae`.

- `fixtures/decode_fixtures.jsonl.gz`: `{file, chip, hex, instrs}`: decoder output (`instrs` deserializes into
  `wuica_core::decoded::DecodedInstr`; the extra `ast` field is ignored) for each file and each XED chip name.
- `fixtures/generated/instr_fixtures.jsonl.gz`: `{file, arch, options, hex, operands, instrs}`: `{operands, instrs}` is the JSON
  form of `wuica_core::model::InstrList` for the configuration `arch` (a key of `configs` in `data/uarch.json`). `options` is `{}`
  or one of `{"alignmentOffset": n}`, `{"noMicroFusion": true}`, `{"noMacroFusion": true}`.
- `fixtures/generated/sim_fixtures.jsonl.gz`: `{file, arch, options, hex, TP, stdout[, json]}`: the result of
  `runSimulation(..., printDetails=True)`: the throughput, the text it prints, and for some cases the content of the `-json`
  file. `options` can also contain `initPolicy`, `simpleFrontEnd`, `minIterations`, `minCycles` (defaults: those of the reference,
  alignmentOffset 0, initPolicy "diff", simpleFrontEnd false, minIterations 10, minCycles 500; wuica's own default window is
  1,000 cycles, so every reader of the fixtures sets 500 when a case has no `minCycles`: `REFERENCE_MIN_CYCLES` of
  `crates/wuica-core/src/sim/mod.rs`, `web/js/sim-window.js` for `tests-js/analyze_fixtures.mjs`). Blocks of more than 2000 bytes have simulation cases
  but no instruction-object cases.

**Extra set** (same formats; files `fixtures/decode_fixtures_extra.jsonl.gz`, `fixtures/generated/extra_instr_fixtures.jsonl.gz`,
`fixtures/generated/extra_sim_fixtures.jsonl.gz`; sources in `fixtures/extra-src/x_*.s`): hand-written blocks for paths that the main
corpus does not reach (ZMM registers, stack operations, high-8 registers, LCP, lock, rep, fences, microcode, x87, ...); those
of a model round are named after it (`x_r16_*.s`). Each block has all option variants and, for some cases, the `-json` output:
13,860 simulation cases, 1,540 of them with the `-json` output, and 7,700 instruction-object cases. Every case was run in a new
process (`FRESH=1`), like a run of the command-line tool, because the reference modifies its instruction tables in place for code that
uses ZMM registers: within one process, earlier cases can change later ones (the main set has no ZMM code). `x_zmm_first.o` must keep
the bytes it has in the fixtures: another version of `as` swaps two operands.

**Set `more`** (`fixtures/generated/more_sim_fixtures.jsonl.gz`, optional): 3419 simulation cases of main and extra blocks with
options, each with the `-json` output; made with `REPLAY=<the previous file> tools/export_fixtures.py UICA_DIR OUT_FILE`. The
simulation fixture test reads it with `WUICA_SET=more WUICA_MORE_SIM_FIXTURES=<path>`; `scripts/check.sh full` runs it if the file
is present.

**Making them again.** `tools/export_all.sh` exports everything from a uiCA tree. For a commit of the fork, `regen.sh COMMIT WORKTREE`
in `/data/projects/wuica-r17-merge/tools` on diomedea does all steps: it makes the reference tree, exports data, fixtures and case
files, and copies them into the worktree. The archive that CI downloads is made with `ci/make-data-asset.sh` and recorded in
`ci/data-asset.txt`.

**The default window.** wuica's default `minCycles` is 1,000, uiCA's 500 (`docs/ACCURACY.md`, "The simulation window"). Each
language has one constant for it: `DEFAULT_MIN_CYCLES` in `crates/wuica-core/src/sim/mod.rs` (the request's default and
`SimOptions::default`; the WebAssembly module's default) and in `web/js/sim-window.js` (the page's request and link defaults,
the "min cycles" field, and through `packages/wuica/lib/web` the package's `OPTION_DEFAULTS`, its CLI and MCP help; the server
uses the package's). `web/index.html` repeats the value for the field before the script runs. `REFERENCE_MIN_CYCLES` (500) is
the reference's default, which every comparison with the reference uses when a case names no window: `wuica -compare`, the
fixture tests, the one-parameter tests of rounds 11 to 16, the accuracy gate and both fuzzers (`tools/fuzz/fuzz.py` and
`crates/wuica/tests/fuzz` write `minIterations` and `minCycles` into every case, so both sides simulate the same window).
A link of the page leaves out values equal to the defaults: a link without `mc=` made before the change (at 500 cycles) now
opens at 1,000.


The decoded records of a case are found in the decode fixtures by `file` and the chip `configs[arch].XEDName`.
Compare JSON with `wuica_core::jsoncmp::diff` (numbers by value, object key order ignored).

## Model rounds

A model round changes the parameters of a CPU, or adds new ones. The shipped configurations switch many of them on at once, so each
round has tests that switch one at a time. They were run by the reference, and each case must also change the result of its block, or it
would test nothing. The boundary files hold blocks at the edges of the rules.

| Round | Test (`crates/wuica/tests/`) | Case files, there | Made by (`tools/`) | Faults (`tools/`) |
|---|---|---|---|---|
| 11 | `model_r11.rs` | `model_r11*.jsonl.gz` | `gen_model_r11_cases.py`, `gen_model_r11_boundary.py` | `r11_breaks/` |
| 12 | `model_r12.rs` | `model_r12*.jsonl.gz` | `gen_model_r12_cases.py` | `r12_breaks/` |
| 13 | unit test of `vector_domain` | `wuica-core/tests/vector_domain.txt.gz` | `export_vector_domains.py` | |
| 14 | `model_r14.rs` | `model_r14*.jsonl.gz` | `gen_model_r14_cases.py` | `r14_breaks/` |
| 15 | `model_r15.rs` | `model_r15*.jsonl.gz` | `gen_model_r15_cases.py` | `r15_breaks/` |
| 16 | `model_r16.rs` | `model_r16*.jsonl.gz` | `gen_model_r16_cases.py` | `r16_breaks/` |
| 17, ZEN3 | `model_r17.rs` | `model_r17.jsonl.gz`, `model_r17_boundary.jsonl.gz` | `gen_model_r17_cases.py` | `r17_breaks/breaks.py` |
| 17, ADL-P and ADL-E | `model_r17.rs` | `model_r17_adlp*.jsonl.gz` | `gen_model_r17_adlp_cases.py` | `r17_breaks/breaks_adlp.py` |
| 17, second part | `model_r17_rest.rs` | `model_r17_rest*.jsonl.gz` | `gen_model_r17_rest_cases.py` | `r17_rest_breaks/` |
| 17, finished model | `model_r17.rs`, `round17_parameters.rs` | `model_r17_final*.jsonl.gz` | `gen_model_r17_final_cases.py` | `r17_final_breaks/` |
| 18 | the tests of round 17 | in the files of round 17: `limiter*`, `accounts*` (the limiter), `lines*` | the generators of round 17 | in the lists of round 17 |

The faults are deliberate changes of the port, each of which made a test fail. `breaks.py` lists them, `redtest.sh` applies each and
runs the test, and `tools/check_breaks.py` checks that they still fit the source.

**The order of work.** Try a rule in Rust first: it predicts the development loops in seconds where the Python takes minutes. When a
rule is confirmed, write it down in words, and write the Python from those words, not from the Rust code. Then compare the two
programs on the development loops, on random loops and on loops made for single rules. Round 17 found faults in both programs this
way, and sentences in the text that did not say what either did. Decide a difference by a measurement, not by which program came
first. A fault that both share, because the rule itself is wrong, shows only against measured loops.

**To add a rule to the tests:**

1. In the fork: the change, one commit each.
2. In wuica: a new parameter gets the reference's name and default in `config.rs`; a new attribute of `Instr` goes to `model.rs` and to
   `instrToDict` of `tools/export_fixtures.py`, written only when it is set, so that older cases keep their form.
3. Cases in the round's generator, faults in its `breaks.py`, and the parameter in `REACH_PARAMS` of `tools/fuzz/fuzz.py`.
4. New fixtures ("Fixtures", above), then `scripts/check.sh full`.

## The third set of real loops

`fixtures/real_loops3.jsonl.gz` holds 1,895 loops of 149 libraries that the first two sets do not use, with their machine code,
alignment and measured cycles on ZEN3, ADL-P and ICX; `fixtures/real_loops3.md` describes the format, how the loops were chosen and
measured, and the licenses. The set is split by library into two halves in one file.

- **Development** (909 loops): `crates/wuica/tests/accuracy_gate.rs` and the profiling tools read only this half.
- **Held out** (986 loops): predicted only with `WUICA_HELDOUT=1`, once for a finished model and on the owner's word: so far for
  round 17, on 2026-12-23, and again that day with the same models for the shares within 1 % and llvm-mca's (docs/ACCURACY.md). No
  tool, test or person looks at its loops otherwise, not even at single predictions.

## Differential fuzzer

`tools/fuzz/run.sh --cases N --seed S [--arch X] [--jobs J] [--out DIR] [--reach]` runs random blocks through the Python reference and through
the native binary and compares throughput, report text and `-json` output field by field (as the fixture tests do). `UICA_DIR` is the reference and
`PYTHON` its interpreter ("The reference", above). A rerun with the same arguments skips the chunks already done.

- Pool (`fuzz.py pool`, built once, in the parent of the output directory): the encodings of the decode fixtures, random changes
  of their register fields, REX/VEX bits and immediates, and the instances of `tools/fuzz/templates.py` assembled with GNU `as`.
  Each is checked with the reference's decoder and tables for each CPU (forms it decodes, with and without data). Branches,
  system instructions and forms of more than 200 uops are left out.
- Blocks (`fuzz.py gen`): 1 to 64 instructions of the forms the CPU supports (2 % without data), drawn uniformly or with a bias
  to a few themes (shuffles, lane-crossing ymm, MUL, rotates, narrow stores, SSE/AVX, high-8 registers, rip-relative operands,
  LCP, zero idioms, eliminable moves, stack instructions, microcode). Since round 11 the themes also include `stlf` (stores and
  loads with the same base at displacements from a small set near 0x100, of all widths, into GPRs, xmm and ymm), `fpadd` (fast
  FP adds and subs feeding other instructions on four registers), `vecwin` (long-latency vector and integer instructions with
  many vector and GPR writers), and the VEX ones idioms among the zero idioms. 80 % of the blocks end in a branch to the start
  (macro-fusible pair, jcc, jmp, rel8 or rel32). Since round 11 the fusible instructions include memory forms with and without
  an immediate and a displacement, RIP-relative ones, a 10-byte compare that with a rel32 branch makes a pair longer than 15
  bytes, INC/DEC and a read-modify-write, and the conditions include JBE. Case `i` of seed `S` depends only on `(S, i)`, the
  pool and `--arch`.
- Options: a quarter of the cases with the reference's defaults, the others from a pairwise covering array (960 rows) of CPU ×
  `alignmentOffset` 0..63 × `initPolicy` × `simpleFrontEnd` × `noMicroFusion` × `noMacroFusion` × 11 `minIterations`/`minCycles`
  pairs (0 and negative values among them). Every case names its `minIterations` and `minCycles` (the reference's 10 and 500 for
  the default ones), since wuica's default window is not the reference's; the fuzzer does not run wuica's default window of
  1,000 cycles against the reference.
- Reference: worker processes (as in the exporter), an alarm per case (120 s), a fork per case with ZMM registers (the reference
  changes its tables in place for them). `fuzz.py calibrate UICA_DIR FIXTURES N` checks that the runner reproduces the fixture lines
  (all fields, compared as values). A `-json` output above 4 MB (about one case in ten: long simulations of large blocks) is not compared (counted as such; throughput and text still are).
- `--reach`: for each parameter in `REACH_PARAMS` that a configuration of the run sets to something other than its default, wuica
  compares each chunk again with that parameter reset. The cases whose verdict then changes reach the parameter (`reach CPU PARAMETER`
  in `summary.json`). Each parameter adds one comparison of up to ~750 MB of reference output, so use it with `--arch`.
- wuica: `wuica -compare FILE|-` (crates/wuica-cli/src/compare.rs) reads the reference's lines and prints one verdict per case:
  `same`, `differs` (TP, stdout, json or the input error), `wuica-error`, `wuica-panic`, `ref-crash`, `ref-timeout`.
- Each kind of difference: run again with the reference in a new process, minimized (ddmin over the instructions, then the
  options and the end of the block), classified (port divergence, reference crash or hang, or a deviation of
  `docs/DEVIATIONS.md`) and written to `DIR/findings/<class>-<CPU>-<hash>.json`; `DIR/summary.json` has the verdicts per CPU.
  `fuzz.py replay FINDING.json` runs a finding again.
- Checked against two deliberate changes of `sim/frontend.rs` (3,000 cases each, seed 1): 2 predecoder stall cycles per LCP
  instead of 3 (204 cases differ, minimized to `sub ax, 0xae` on TGL), and the DSB rule for 16-byte blocks with LCP and
  macro-fusible instructions at 3 instead of 2 (2 cases, minimized to 6 such instructions and a `jp` on ICL).
- Results for the finished model of round 17: 80,000 cases on each of ZEN3, ADL-P, ADL-E and ICX gave one finding (on ICX, repaired),
  and 240,000 more on ICX and ADL-P none. Releases 0.3.1 and 0.4.0: 100,000 cases each over all CPUs, none. A fault that one case in 80,000 shows can
  still be there. The blocks are too small for ZEN3's op cache; to reach its rules, give both sides a copy of the data with a
  small one.

## Shared code

`crates/wuica-core/src/{model,config,decoded,x64,jsoncmp}.rs` are the contract between the parts. If one of them needs a change,
make the smallest possible change and say so clearly, because other work depends on them.
