# Working on the port

Read `docs/DESIGN.md` first: the architecture, the fixtures and, above all, the "Rules for an exact port".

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
    beacon       node scripts/beacon-capture.mjs                                       # what the host's analytics script sends (SPEC 10.6)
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

Before a release, on the reference machine: `tools/fuzz/run.sh --cases 100000 --seed <new seed>` (under a shared lease; see
"Differential fuzzer"); every case must be `same`, or its finding explained.

## Speed

- The times below were measured at the default window of their time, 500 cycles. The default is 1,000 cycles now
  (`docs/ACCURACY.md`, "The simulation window"): an analysis at the default simulates about twice as many cycles; give
  `minCycles` 500 to compare with them.
- Where the time goes, function by function and line by line: `docs/PROFILING.md`.
- `cargo run --release -p wuica --example phases -- ARCH N HEXFILE...`: the time and the allocations of each phase (native).
- `cargo run --release -p wuica --example load -- [N] [TABLE...]`: the time of `load_uarch` and of `load_arch` for each table.
- The WebAssembly module: `node tools/profile-wasm.mjs [ARCH]` profiles `wuica_wasm.debug.wasm`, whose name section names the
  functions; the shipped `wuica_wasm.wasm` does not have one (`build-wasm.sh`). The code is the same, so a `wasm-function[N]`
  frame of the shipped module is function N of the named one. A function that is inlined into its caller does not appear on its own.
- Report numbers from aethia, when nothing else runs there (`uptime`); the Mac varies by a factor of two when other work runs there.
- An optimization must leave every response the same, including the trace and the fields that `analyze_fixtures.mjs` does not
  compare: `examples/golden.rs` writes every fixture response; compare its output before and after the change.
- Start-up work done at build time, measured after 0.3.0 and not kept. From the compiled module to the first result Chrome 159 needs
  27 ms on the Mac: compile 4, `uarch.json` 5, the table 2, the first analysis 15, of which 13 are V8 compiling functions when they
  are first called. (1) A snapshot of the module's memory after `uarch.json` and XED's tables are loaded (as Wizer does): 4.5 ms
  less, but 30 kB more with brotli -q 4, 5 ms at 50 Mbit/s. (2) A reader for the configurations without serde's derived code: 0.5 ms
  and 8 kB less for 110 lines of macros. (3) V8's compilation hints (the section `metadata.code.compilation_priority`): Chrome 159
  ignores it without a flag. Compiling everything up front takes 34 ms on the Mac. (4) Profile-guided optimization (a native
  profile used for the wasm build): 1.5 % on ZEN3 and ADL-P predictions on aethia, nothing on diomedea.
- Known costs (aethia, node 22, round 3): V8 compiles a function when it is first called, with its baseline compiler first. The
  first analysis in a new instance therefore takes 17.5 ms for a small block, where later analyses take 1.9 ms, and 107 ms for
  the SHA-256 showcase, where later ones take 40 ms. Node has no code cache for WebAssembly modules (`v8.serialize` of a
  module gives an empty result in node 22 and 26). In headless Chrome (Mac) the first analysis of the showcase takes 60-66 ms
  and later ones 25 ms, also on a second visit and with `WebAssembly.compileStreaming` (whose code cache made the compilation
  faster, not the first analysis). Before the binary tables, loading a table took 2 to 15 ms in a new instance (80 ms for all 15 tables), nearly all of
  it `serde_json`; the first table also compiles the parser (8 to 11 ms for SKL). In the npm package (aethia), `createWuica`
  takes 45 ms (14 ms of it the brotli decompression of the module), the first analysis of a 1-byte block with the SKL table
  51 ms, the first showcase analysis after it 92 ms, and the next 47 ms. The scheduler re-checks no uop: every uop in
  `nonReadyUops` and
  `pendingUops` is visited once (counted on the blocks of the benchmark), so its work per cycle is proportional to the uops in
  flight, not to the size of the block.
- Threads and warm-up (aethia, node 22, round 4). The first analysis is slow because V8 compiles each function at its first
  call with its baseline compiler and optimizes the hot ones in the background later; the compiled code belongs to the
  `WebAssembly.Module`, so it is shared by the instances in worker threads that were given the same module. One analysis of
  a 482-instruction block (`WARM_HEX`, ~10 ms) followed by a pause gets most of that code optimized: the first showcase
  analysis then takes 54-61 ms instead of 78-83 (later ones 47-50) in Node, and 58 instead of 66 ms in headless Chrome (Mac;
  later ones 29 ms). Without the pause, while the optimizing compiler is still running, the warm-up gains nothing. Several
  cold analyses at once are
  slower than one: in 8 new threads the first showcase analysis takes 210-256 ms (one thread: 112-160; warmed module:
  85-142), and even warm ones take ~85 instead of ~45 ms with 8 threads busy (shared cores and clock). Starting a thread
  takes ~80 ms, and stopping threads at exit ~3 ms per thread plus their memory (8 threads after the showcase: 45-60 ms,
  15: 73 ms). So `-arch all` on the showcase takes 0.60 s with 4 or 8 threads, 0.67 s with 12 and 0.71 s with 15 (1.04 s
  without), and on a small block 8 threads are as fast as none and 15 are 12 % slower; the default is one thread per two
  microarchitectures. `-arch all` minus `-arch SKL` is the cost of the other 14: 0.73 s before, 0.30 s on threads.
- Threads by work (round 0.1.9; the measurement machine, node 22, 5 runs, medians; the Mac in parentheses). The default
  is no longer one thread per two CPUs but comes from the estimated work of a call (threads.js, `WORK`): 8 ms for each
  table (loaded once), and 1.2 ms plus 0.009 ms per instruction for each analysis (SKL: saxpy 1.1 ms, the SHA-256 block
  26 ms, Mac). Below 300 ms of estimated work there are no threads; above, one per 150 ms, from 2 to 8, and at most one
  fewer than the cores. A thread costs about 50-60 MB (its isolate, its tables, its memory) and saves nothing on short
  work. `-arch all` on saxpy: 0.37 s with no thread, 0.38-0.42 s with 2-8 (197 MB against 240-347 MB): none. The SHA-256 block on all 15 CPUs: 1.01 s with none, 0.75 / 0.60 / 0.62 s
  with 2 / 4 / 8 (236 / 296 / 405 / 597 MB): the default picks 4 (0.61 s, 400 MB). 20 SHA-256 blocks on SKL: 1.18 / 0.94
  / 0.79 / 0.78 s with 1 / 2 / 4 / 8: 4 (0.79 s). 50 small blocks on 3 CPUs: 0.44 s with none, 0.48-0.55 s with threads:
  none. The SHA-256 block on 3 CPUs (105 ms of estimated work): none, 0.42 s against 0.39-0.42 s with threads, at 195
  instead of 277-311 MB.
- Batches (wuica a.s b.s ...): 50 small files in one process instead of 50: 0.39 s instead of 14.4 s on SKL, 0.43 s
  instead of 18.2 s on 3 CPUs; 20 SHA-256 blocks: 0.79 s instead of 6.5 s (Mac: 0.21 / 0.24 / 0.41 s instead of 7.6 /
  7.9 / 3.5 s).
- Memory (0.1.8 -> 0.1.9, peak RSS, the measurement machine; Mac in parentheses): saxpy on 3 CPUs 233 -> 159 MB (186 ->
  124), `-arch all` 396 -> 193 MB (347 -> 157), the SHA-256 block on all CPUs 676 -> 445 MB (673 -> 470), `-whatif` on 3
  CPUs 252 -> 183 MB (214 -> 155): fewer threads, binary tables (SKL: 4 instead of 6 MB of WebAssembly memory), no copy
  of decompressed bytes, table bytes not kept (read again after a trap). A small run on one CPU is 133-139 MB (100-111
  on the Mac) against node's 56 (46), with no single cause. On the Mac: the analyzer's module decompressed and compiled
  +24 MB, the code V8 compiles for loading a table +8 MB and for the first analysis +15 MB, the assembler (assembly
  input only) +17 MB with its decompression. Freeing the assembler before the analysis lowers the peak by 5 MB, and only
  with a forced garbage collection; not done.
- Binary tables: 14.6 MB of JSON -> 6.4 MB (brotli 681 -> 614 kB for the 15); loading a table (decompress and load,
  warm) SKL 2.2 -> 1.4 ms, ADL-P 6.1 -> 3.7 ms, all 15 55 -> 33 ms (Mac); the analyzer module grows by 21 kB.

- Model round 11 (the measurement machine under an exclusive lease, `phases` example, 100 runs per block, pinned to one core, two
  interleaved repetitions, the faster taken; before: `e2e3293` with round 10's data, after: `model-r11` with round 11's;
  `/data/projects/wuica-r11/speed/`). Mean over six blocks (the SHA-256 showcase, b1000, b100, a random loop, a BHive block, the
  291-instruction `x_r11_window`), time of `simulate` and of the whole analysis (`total`), before -> after: SKL 2.81 -> 2.81 ms and 6.91
  -> 6.89 ms (unchanged: nothing of round 11 runs with its parameters off); ZEN3 2.90 -> 3.23 ms, 7.50 -> 7.91 ms; ICX 2.98 -> 3.26 ms,
  7.17 -> 7.68 ms; ADL-P 3.16 -> 3.41 ms, 7.42 -> 7.70 ms. Part of the slowdown is more work: b1000's predictions rose from 178-300 to 950-1064
  cycles per iteration on the three CPUs (the register files bind), so it simulates several times the cycles (simulate +22 to +27 %);
  on blocks whose prediction did not change (b100, the random loop) the round's bookkeeping (register counts at issue and retirement,
  the store index, the queue counts) costs +6 to +10 % of the simulation and +3 to +8 % of the analysis.
- Model round 16 (the measurement machine, `phases` example, pinned to one core, 5 interleaved runs of 24 iterations per block, medians;
  before: main at `5497160`; `/data/projects/wuica-r16/speed/`, `speed.sh`, `speedsum.py`; out11). `simulate`, in us, before -> after, at
  the default window of 1,000 cycles:

  | Block (instructions) | SKL | HSW | ZEN3 | ICX | ADL-P | ADL-E |
  |---|---|---|---|---|---|---|
  | SHA-256 (2,949) | 12,048 -> 12,157 | 11,846 -> 11,990 | 12,390 -> 13,472 (+8.7 %) | 13,988 -> 14,864 (+6.3 %) | 14,548 -> 14,970 (+2.9 %) | 13,051 -> 13,851 (+6.1 %) |
  | b1000 | 3,674 -> 3,719 | 3,668 -> 3,693 | 4,861 -> 5,017 (+3.2 %) | 4,941 -> 5,091 (+3.0 %) | 5,223 -> 5,444 (+4.2 %) | 5,267 -> 5,458 (+3.6 %) |
  | b100 | 928 -> 941 | 919 -> 936 | 1,568 -> 1,565 | 1,112 -> 1,111 | 1,180 -> 1,195 | 1,235 -> 1,254 |
  | random loop (46) | 511 -> 508 | 500 -> 507 | 927 -> 931 | 580 -> 590 | 586 -> 595 | 563 -> 574 |
  | BHive block | 476 -> 465 | 325 -> 321 | 440 -> 436 | 412 -> 405 | 403 -> 396 | 619 -> 610 |
  | `x_r11_window` (291) | 747 -> 744 | 739 -> 748 | 930 -> 930 | 927 -> 936 | 1,142 -> 1,150 | 1,165 -> 1,177 |
  | mean change of the six | 0.0 % | +0.9 % | +1.8 % | +1.7 % | +1.5 % | +2.1 % |
  | moving pointer (8) | 757 -> 786 | 735 -> 743 | 1,300 -> 522 | 1,114 -> 598 | 1,016 -> 582 | 1,095 -> 583 |
  | stack frame (14) | 705 -> 717 | 729 -> 730 | 810 -> 932 (+15 %) | 888 -> 1,094 (+23 %) | 1,315 -> 1,557 (+18 %) | 934 -> 1,048 (+12 %) |
  | a new address per iteration (8) | 761 -> 782 | 640 -> 646 | 852 -> 1,072 (+26 %) | 811 -> 672 | 1,060 -> 695 | 873 -> 1,072 (+23 %) |

  The last three blocks have other predictions than before on the four CPUs (a chain or a renamed load that was not seen), so they
  simulate other work. The SHA-256 block stays above 5 % on three CPUs; about half of that is setup, done once per block. The whole
  analysis (`total`, sum of the nine blocks): SKL +0.4, HSW -0.8, ZEN3 +5.2, ICX +0.1, ADL-P +1.9, ADL-E -4.1 %; the dependency graph
  (`dep`, 1 us to 2 ms) takes up to 24 % longer on the larger blocks (up to twice as long, 2 to 6 us, on the smallest). On SKL and HSW nothing of the
  round runs. In user cycles of `simulate` over four code layouts and six blocks (`lay3.sh`), SKL changes by 0.0 % on average (median
  +0.4) and HSW by +0.6 % (median +0.6; one layout alone scatters by +-2 %), with -0.1 to +0.4 % more instructions; before the change
  for RDRAND below the medians were +0.2 and +0.1 %, so that change costs these CPUs a small part of a percent.
- Round 16, memory (peak of the allocations of `simulate`): at 1,000 cycles within 1 % on the six blocks (SHA-256 22.2 -> 22.5 MB). At 20,000
  cycles, the most the server accepts: SHA-256 51.0 -> 51.1 MB, b100 57.0 -> 57.0, moving pointer 86.4 -> 18.5, a new address per iteration 43.4 -> 51.2 on
  ZEN3 and 48.2 -> 52.1 on ADL-E (the tables get an entry per address and never lose one). At 1,000,000 cycles, the most the MCP tools
  accept (`out12_1m`, one run each): b100 2,980 -> 2,950 MB on ZEN3 and 1,646 -> 1,646 on ADL-E, a new address per iteration 1,904 -> 2,255 MB
  on ZEN3 (+18 %) and 1,938 -> 2,263 on ADL-E (+17 %), stack frame 1,816 -> 1,841 on ZEN3 and 2,231 -> 2,368 on ADL-E, moving pointer 4,160 -> 443 on
  ZEN3; SKL unchanged on all four. The time of long windows is mostly the kernel's page faults and differs by up to 70 % between runs of one
  program; in instructions (`perf stat`, user mode, 20,000 cycles) the six blocks change by -0.7 to +1.9 % on the four CPUs, and in
  cycles by -1.0 to +6.8 %.
- A uop finds the operands that earlier uops of its instruction wrote in a table (it searched a list), and a large list of operands
  grows by a quarter: a block with RDRAND, 8,800 cycles and thousands of uops per instance in the data of SKL (KBL and CFL are alike), took 33 s
  on SKL and takes 0.6 s, with a peak of 0.87 instead of 1.33 GB. Four new files in `fixtures/extra-src` had moved such a block (`y_misc.s`) to SKL in
  the server's test, which showed it. On KBL it still needs more than the server's 2 GB.
- An arena for the blocks of an analysis (after 0.3.0; `tools/compare-wasm.mjs`, Node 22, 909 real loops, each analyzed once, 8 to 10
  processes per build, medians). ms per loop, against the free lists of 0.3.0, every response the same:

  | Allocator | Zen 3 (7735U) | Ice Lake (6314U) |
  |---|---:|---:|
  | the same module twice (the noise) | +0.2 % | -0.6 % |
  | arena in front of the free lists (kept) | -8.5 to -10.3 % | -3.7 to -3.9 % |
  | the same with bumpalo 3.20 as the arena | -8.9 % | -5.7 % (the arena in the same run: -6.2 %) |
  | arena in front of dlmalloc, no free lists | -9.8 % | not clear; a table loads in 2.6 instead of 1.6 ms |

  An earlier version of the benchmark, which repeated loops, gave talc 5.2 -2 to -7 %, dlmalloc alone -2 to -3 % and rlsf 0.2 -4 to +1 %;
  mimalloc does not build for wasm32-unknown-unknown (no C library). Not better either: 4 instead of 16 MB for the arena, taking back
  its last block, blocks up to 1 or 64 kB. The first analysis of an instance takes 24 instead of 26 ms (Mac) and 49 instead of 54 ms.
  The macro-fusion lists of the table are shared with the instructions instead of copied: another 1 %.

## Size of the modules

Measured on 0.1.8 (sizes in bytes; brotli with the command-line tool, window 24 unless said otherwise). Model round 16 took the analyzer
(without the name section) from 3,206,166 to 3,280,046 bytes (+2.3 %; brotli -q 11 606,893 to 626,113, -q 4 790,282 to 813,873, gzip
854,985 to 879,467), round 17 to 3,637,277 (+10.9 %; -q 11 701,820). With the allocator out of line (after 0.3.0) it is 3,410,433 bytes (-6.2 %;
-q 11 679,500). An analysis takes 14 to 18 % longer on ZEN3, ADL-P and ICX with
round 17 and 7 % on SKL (WebAssembly on the development Mac, 328 blocks of the corpus, 0.70 to 0.86 ms -> 0.75 to 1.00 ms).

- The analyzer, `wuica_wasm.wasm`: 4,307,652 with the name section, 3,093,000 without (shipped without it after 0.1.8, `build-wasm.sh`):
  code 1,898,829, data 1,125,476, function table (element section) 46,422, the rest under 22 kB. Brotli -q 11: 629,775 ->
  569,418; -q 4: 841,200 -> 747,612; gzip -9: 924,647 -> 816,848. Code: Rust 814,584 (`wuica-core` ~455 k, `serde_json` ~173 k,
  formatting and float parsing of `core`), XED 1,084,242 (the decoder's 19,719 small `xed3_phash_find_*` functions 727 k in
  `xed3-phash-lu-vv*.c`, `xed3-dynamic-decode.c` 256 k, the shim's `decode` with the record writer 36 k, the Intel disassembler
  `xed-disas.c` 12 k). Data: XED ~1.07 MB (the phash lookup tables 477 k, `xed_inst_table` 91 k, the decoder's function-pointer
  tables 61 k, `xed_iform_db` 55 k, the iform names 222 k of strings plus 55 k of pointers, the iclass names 15 k + 14 k), Rust
  ~60 kB plus its strings. Everything of XED that is linked is used: the linker keeps only what is called (`wasm-ld`
  collects unused functions and data, and clang puts each in its own section for wasm by default:
  `-ffunction-sections -fdata-sections` gives the same bytes), and the shim uses the iclass, iform, category, extension,
  isa-set, operand, register and operand-action names, `str2xed_chip_enum_t` and `xed_format_generic` (the `asm` field); the
  enums it does not print (e.g. `xed-iformfl-enum.c`) are not in the module. Identical data symbols: 5 kB.
- `panic = "abort"` is already the target's default for wasm32-unknown-unknown (setting it changes only the order of a few
  functions and strings: 64 bytes). Brotli -q 11 moves by up to 6 kB with such reorderings (563,389 for that build), so
  differences of a few kB at -q 11 are noise; -q 4 moved by 76 bytes.
- `wasm-opt -Oz` (binaryen 123) on the stripped module: 2,714,295 raw but 578,742 with brotli -q 11, 771,552 with -q 4 and
  818,200 with gzip: larger compressed than the module it started from. Not used.
- The LLVM modules have no custom sections at all (no name section to strip): the assembler 3,802,001 (code 967,243, data
  2,827,957; brotli -q 11 687,897), llvm-mca 4,376,885 (code 1,134,742, data 3,233,333; -q 11 801,898). Their data is 44 % zero
  bytes but in short runs (runs of 64 or more: 21 kB and 55 kB), so splitting the data segments would not help either.
- One module for the assembler and llvm-mca: the two compressed in one brotli stream (-q 11) are 921,005 instead of 1,489,795
  apart, so they share ~570 kB of compressed content (the x86 tables and MC); llvm-mca adds only ~233 kB to the assembler.
  A merged module would therefore be ~233 kB (~34 %) larger for a visitor who never opens the llvm-mca tab, and save ~570 kB
  for one who does; it would also lose the assembler-only patch. Not done: the assembler is on the common path.
- What the site sends: the host compresses on the fly at a low brotli level. Measured on the live site (0.1.8): the analyzer
  866,526 (brotli -q 11: 629,775), the assembler 941,580 (687,897), llvm-mca 1,103,294 (801,898), the 15 tables 1,280,826
  (680,863). The host has no setting for the level (Compression Rules choose only the algorithm), and its documentation of static
  assets says nothing about precompressed files (a `Content-Encoding` set in `_headers` is reported not to work; not tried
  here). A Worker in front of the `.wasm` paths (`run_worker_first`) can return a
  precompressed `.br` file with `Content-Encoding: br` and `encodeBody: "manual"`, which the browser decodes itself.
  Measured with the local host (`tests-js/static-host.mjs` serving brotli: -q 2 for everything, close to the site's sizes,
  or the two modules precompressed at -q 11), time to the first result of a fresh visit in headless Chrome (median of 3):
  unthrottled 232 / 217 / 224 ms (with names / stripped / stripped at -q 11), 10 Mbit/s with 40 ms latency 2,582 / 2,499 /
  2,084 ms, 4 Mbit/s with 80 ms 5,690 / 5,567 / 4,548 ms; the two modules on the wire 1,848,252 / 1,757,297 / 1,257,315.
  Decompressing in the page instead needs a brotli decoder in JavaScript or WebAssembly in Chrome: `DecompressionStream`
  has no `brotli` in Chrome 157 (Node has it); `gzip` it has everywhere, but gzip -9 of the stripped analyzer (816,848) is
  larger than the host's brotli of it. A proposal for the Worker: `docs/plans/precompressed-modules.md`.
- XED's iform names in the analyzer: 219,323 bytes of strings and 54,944 of pointers; the module with them zeroed is 41 kB
  smaller with brotli -q 11 and 60 kB with -q 4 (the iclass names: 12,566 + 13,968 bytes, 0.5 / 12 kB). Who reads them: the
  shim writes the iform and iclass of every instruction into the decoded records, as uiCA's `xed` module does; `wuica-core`
  looks the instruction up in the table by iform name (`instrData`), takes the iclass from the iform's first word (MOV
  elimination, ADD/SUB/INC/DEC/LEA rules, `memRenamingExcluded`) and matches the serializing and fence iforms by name;
  `wuica_decode` returns both names (docs/WASM-API.md; the server counts the instructions of its output by the `"iclass"` keys). The text output and the page do not show them. Dropping the strings
  needs tables keyed by the numeric iform of this XED version, the iclass rules on numbers, and the names of
  `wuica_decode` from elsewhere (or that export changed).
- The page's modules: `js/app.js` imports 51 modules statically, in four levels, and the analyzer's download starts only
  when app.js runs, after all of them. `web/build.sh` adds a `<link rel="modulepreload">` for each (found from the imports
  at build time). First result of a fresh visit (everything at brotli -q 2, median of 10, the local host, which speaks
  HTTP/1.1, so Chrome fetches six modules at a time either way; the site's HTTP/2 should gain about the three round trips
  saved): 10 Mbit/s, 40 ms: 2,505 -> 2,444 ms; 4 Mbit/s, 80 ms: 5,561 -> 5,474 ms. A `<link rel="preload" as="fetch">` for
  the two modules as well: 2,330 ms at 10 Mbit/s (median of 3; not done: the mock page and visits that never need the assembler would
  download a module they do not use, and Chrome warns about an unused preload).
- After 0.3.0 the page's downloads overlap. The analyzer used to be requested only when all the page's scripts had run and the
  manifest had answered, and the worker's scripts and the CPU's table only when the analyzer was there. Now `web/tools/manifest.mjs`
  writes the hashed names of the analyzer and `uarch.json` into the page's head and `js/early.js` preloads them (not in mock mode,
  which has no analyzer; not `manifest.json`, because during an update the page must see the one of the worker that serves it), and
  `app.js` starts the worker and the table's download while the analyzer arrives. While a link with its own code waits for the
  assembler, the worker analyzes one short block (`warmUpFirst`), so V8 has compiled the simulator when the code is there: 15 ms.
  `tools/first-result.mjs`, median of 5, before -> after (Mac, HTTP/1.1; the site's HTTP/2 will differ, measure it there):

  | | unthrottled | 10 Mbit/s, 40 ms | 4 Mbit/s, 80 ms |
  |---|---:|---:|---:|
  | first result, default example | 133 -> 120 ms | 1,806 -> 1,424 ms | 3,956 -> 3,367 ms |
  | first result, a link with other code | 148 -> 117 ms | 2,564 -> 2,191 ms | 5,886 -> 5,307 ms |
  | first paint | 60 -> 56 ms | 308 -> 324 ms | 588 -> 636 ms |
  | the page's scripts have run | 50 -> 55 ms | 898 -> 1,098 ms | 1,846 -> 2,330 ms |

  The last row is the price on a slow link: the analyzer shares the line with the scripts.
- The default example without the assembler (a visit with the same example as machine code, the proxy for shipping the
  example's bytes): 1,171,367 instead of 2,153,091 bytes before the first result, 10 Mbit/s: 2,553 -> 1,728 ms, 4 Mbit/s:
  5,503 -> 3,685 ms.
- Done after 0.1.9 (`web/js/asm-shipped.js`; `app.js` loads the assembler after the first result, at once for a link with
  other code, or on the first focus, edit or paste of an editor). `tools/first-result.mjs` (the method above: brotli -q 2 for
  everything, a new browser context per visit, median of 10), before -> after: unthrottled 121 -> 109 ms; 10 Mbit/s, 40 ms:
  2,314 -> 1,531 ms; 4 Mbit/s, 80 ms: 5,320 -> 3,366 ms; on the wire before the first result 2,116,897 -> 1,136,985 bytes
  (throttled runs; the assembler is not requested before it in any run). Every built-in example's machine code is what its
  text assembles to (`avx` ships the assembler's `49 01 ca` for `add r10, rcx`, not the corpus's `4c 03 d1`, which only the
  mock engine's recorded result keeps), so all 27 texts are answered this way: `tests-js/web_asm_shipped.mjs` checks both
  ways, the same bytes, the same result and the same analysis.

## The reference

The reference is [jtl06/uiCA](https://github.com/jtl06/uiCA) at commit `934dd19` (branch `improve-r17`), the
finished model of round 17 (`docs/DESIGN.md`, "Model round 17"). It stands on `912906a` (branch `r17-all-ref`), the first part
of the round: the merge `6925a99` of `r17-zen3`, `r17-adlp` (`55cce5a`) and `r17-icx` (`e528743`), the parameter `gprReadPorts`
and the merged rule for unread destinations. That part stands on branch `addr-match` (commit `cc1d425`; worktree
`/data/projects/addr-match/uica` on the reference machine): loads find their store by the canonical address (`119c286`,
`aafa9da`, `cc1d425`; `docs/DESIGN.md`, "Canonical addresses"), on top of `improve-r15` (`8b49ef2`, pushed; worktree
`/data/projects/gracemont/uica-r15`): the new ADL-E model (`27366e1`, `6de47d2`, `80cf4ea`, `9f26f27`, `66e9311`, `084ced3`) and
ADL-P's write-back conflicts (`ea69a4a`) of round 15 (`8b49ef2` only adds the entry in `CHANGES.md`; see `docs/ACCURACY.md` and
the fork's `CHANGES.md`) on top of `improve-r14` (`2af510d`, pushed; worktree `/data/projects/icx-r14/uica-queues`, branch
`icx-r14-queues` at the same commit: the three ICX mechanisms of round 14, `c421e94`, `6f4722f`, the model at `aced137`) on top
of `improve-r13` (`ba47b19`, pushed: the corrections of round 13, the data at `d30a604`, the model at `a28292c`) on top of
`improve-r12` (`aee92a7`, pushed: the model changes of round 12, model at `377cf6a`; `a42d97a` and `aee92a7` only add the probe
loops and `CHANGES.md`) on top of `improve-r11` (model and data at `5429430`, pushed: the changes of round 11) on top of
`improve-r10` (model `7301b04`: the change of round 10) on top of `improve-r9` (model and data at `640e40e`, pushed; branch tip
`5a07a40`) on top of `improve-r8` (model `c899be7`: the changes of round 8) on top of `improve-r7` (model `f4a7868`: the changes
of round 7) on top of `improve-r6` (`21b0b17`). `improve-r6` merges the model changes of round 6 (`9bed908`) with branch
`crash-fixes` (`f85fcbd`), which is branch `perf` (`adf62ae`, whose output is identical to that of `8f24bd3`) plus the fixes of
the inputs on which uiCA raised an exception (`docs/DEVIATIONS.md`). All fixtures in `fixtures/generated` are exported from the
reference (`tools/export_all.sh`, and the set `more` with `REPLAY=`).

- Read: `reference/uiCA/*.py` is still `8f24bd3`; the fixed code differs from it by the commits listed in `docs/DEVIATIONS.md`
  (`git diff adf62ae f85fcbd -- uiCA.py` in the fork). The decoder's C code that produces the decoded records is mirrored in
  `crates/wuica-xed/shim/wuica_xed.c`.
- Run: the references are installed on the host `aethia` (`ssh aethia`) and run with the Python interpreter
  `~/uica-zen/venv/bin/python`. The fixed reference is in `~/uica-zen/uiCA-crashfix` (branch `crash-fixes`), the unfixed one in
  `~/uica-zen/uiCA-perf`, `improve-r6` in `~/uica-zen/uiCA-r6`, `improve-r7` in `~/uica-zen/uiCA-r7`, `improve-r8` in
  `~/uica-zen/uiCA-r8`, `improve-r9` in `/data/projects/uica-r9`, `improve-r10` in `/data/projects/uica-r10`, `improve-r11` in
  `/data/projects/uica-r11`, `improve-r12` in `/data/projects/uica-r12`, `improve-r13` in `/data/projects/uica-r13`, `improve-r14` in
  `/data/projects/icx-r14/uica-queues`, `improve-r15` in
  `/data/projects/gracemont/uica-r15`, and the reference of this branch, `addr-match`, in `/data/projects/addr-match/uica`. Never modify any of them. To add debug output, copy the directory
  (e.g. to `~/uicaspeed/<name>/uiCA`, 60 MB) and edit the copy. Example:
  `cd ~/uica-zen/uiCA-perf && ~/uica-zen/venv/bin/python -c "import xed, uiCA; ..."`; the functions take the list returned by
  `xed.disasHex(hexString, chip=config.XEDName)`.
- aethia is also a measurement machine. A single short Python run needs no lease. Anything CPU-heavy (more than a few seconds,
  or parallel) must hold a lease, taken from the Mac: `~/perfq/perfq ssh aethia --est 5m --mode shared -- 'COMMAND'` (it blocks while
  queued; a lease ends after 10 minutes). No sudo, no installing anything outside your own directory.

### Round 17: two programs from one set of rules

Until round 16 the model was written in Python and then ported. The later parts of round 17 went the other way, because the Rust
simulator predicts the development loops in seconds where the Python takes minutes: each rule was tried in Rust first. Then the
Python fork was written from the rules in words, not from the Rust code, and the two were compared.

- **Order.** Rules and measurements in Rust; the rules written down; the Python from that text, reading the Rust only afterwards
  (one exception, `clusterBypassDelay`); the comparison.
- **Loops.** The 2,090 development loops of both real-loop sets, random loops, and loops made for single rules. Development
  loops hardly reach some rules (streams that are appended to, the divider, 16-bit PUSH), so no difference there says little
  until switching the rule off has been seen to change some of them.
- **First comparison** (the second of three parts): ZEN3 differed on none of the 2,090 development loops and 45 of 10,000 random
  ones, ADL-P on 431 and 445, ICX on 7 and 67. Each difference was traced to a cause.
- **A difference was decided by a measurement** where a loop could tell the two readings apart, not by which program came first.
  Otherwise the simpler reading was taken.
- **What it found.** In the Rust: uops of moves that are eliminated were left out of the port rank, RIP-relative operands were
  compared by their displacement, CALL and 16-bit PUSH and POP had the wrong width, stores behind a younger one to the same
  address were lost. In the fork, an older fault about the stack-synchronization uop. In the text, several sentences that did
  not say what either program did.
- **What it cannot find:** a fault that both share, because the rule itself is wrong or both rest on the same older code. Only
  measured loops show those.
- **Last comparison** (`934dd19` against this port): throughput equal on the 2,090 development loops for 20 configurations (all but the
  two `CLX_SimplePorts`, which wuica does not support); on 7,925 guard, 20,000 random and 16,000 slow loops for ZEN3, ADL-P, ADL-E and
  ICX; and on 149,713 loops made for single rules (ZEN3, ADL-P, ICX). The fuzzer's runs are under "Differential fuzzer".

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
`fixtures/generated/extra_sim_fixtures.jsonl.gz`; sources in `fixtures/extra-src/x_*.s`): 36 hand-written blocks, six more
since round 9 (`x_r9_*.s`), four more since round 10 (`x_r10_*.s`), six more since round 11 (`x_r11_*.s`), five more since round 12
(`x_r12_*.s`), four more since round 13 (`x_r13_*.s`), three more since round 14 (`x_r14_*.s`), five more since round 15
(`x_r15_*.s`), four more since round 16 (`x_r16_*.s`) and four more since round 17 (`x_r17_*.s`), all for paths that the main corpus does not reach (ZMM registers, stack operations, high-8 registers, LCP, lock, rep, fences, microcode, x87,
..., and four blocks for the crash fixes: `x_dsb_fused_mid*.s`, `x_push_mem_pair.s`, `x_stack_init.s`). Each block has all
option variants and, for some cases, the `-json` output: 13,860 simulation cases, 1,540 of them with the `-json` output, and 7,700
instruction-object cases. Every case was run in a new process (`FRESH=1`), like a run of the command-line tool, because the
reference modifies its instruction tables in place for code that uses ZMM registers: within one process, earlier cases can
change later ones (the main set has no ZMM code).

**Set `more`** (`fixtures/generated/more_sim_fixtures.jsonl.gz`, optional): 3419 simulation cases of main and extra blocks with
options, each with the `-json` output; made with `REPLAY=<the previous file> tools/export_fixtures.py UICA_DIR OUT_FILE`. The
simulation fixture test reads it with `WUICA_SET=more WUICA_MORE_SIM_FIXTURES=<path>`; `scripts/check.sh full` runs it if the file
is present.

The present sets, tables and case files are exported from the finished reference of round 17, `934dd19`, in the way described next.
The table that follows counts the changes of the first part of the round only. In the finished model more cases differ from round
16: on the 12 original models too, those with RIP-relative operands, and on ICL, TGL and RKL those with `ret`; on the four
prototypes also those with 16-bit PUSH and POP. The exporter writes the attribute `slotPorts` (`portRankEliminated`) since then.

Sets of the first part of round 17: exported from `912906a` on diomedea in `/data/projects/wuica-r17-merge` (Python 3.12,
`PYTHONHASHSEED=0`), with the scripts in its folder `tools`. `regen.sh COMMIT WORKTREE` (run on the Mac) does everything for one
commit of the fork: `sync.sh` copies the generators of the worktree; `mkref.sh` makes the reference tree `ref/COMMIT`, a `git
archive` of the commit, the `xed` module of round 16, and `instrData/` made from `instructions.xml` with the commit's own
`convertXML.py`; `export.sh` writes `out/COMMIT/{data,fix,cases,lists}` (steps `data`, `lists`, `cases`, `rest`, `adlp`, `old`,
`main`, `more`, `decode`, `extra`; `old` makes the case files of rounds 11 to 16); `install.sh` copies them into the worktree;
then the mock data of the page and the accuracy values are written. `x_zmm_first.o` must keep the bytes it has in the fixtures.
Of the 16 tables, `ZEN3.json` and `ICX.json` differ from round 16's. Against round 16 (`loops3`) only cases of ZEN3, ADL-P,
ADL-E and ICX differ:

| Set | Cases | ZEN3 | ADL-P | ADL-E | ICX |
|---|---:|---:|---:|---:|---:|
| instruction objects, main | 8,480 | 200 | 363 | 2 | 2 |
| instruction objects, extra | 7,700 | 170 | 360 | 10 | 5 |
| simulation, main | 10,420 | 194 | 278 | 2 | 123 |
| simulation, extra | 13,860 | 246 | 176 | 18 | 250 |
| simulation, `more` | 3,419 | 38 | 177 | 0 | 35 |

(changed cases; the new ones below are not counted)
The four new blocks of the extra set, `x_r17_bytes.s`, `x_r17_blocks.s`, `x_r17_code.s` and `x_r17_loaded.s` (stores), add 400
instruction-object, 720 simulation and 48 decoder cases. CI needs these files as the data asset `ci-data-v15`
(`ci/data-asset.txt`).

Round 16's sets were exported from the fork's `addr-match` (`cc1d425`) on the reference machine with `/data/projects/wuica-r16/export_r16.sh`
(`PYTHONHASHSEED=0`) into `/data/projects/wuica-r16/r16` (`data/`, `fix/`, the accuracy table in `/data/projects/wuica-r16/acc`, the
one-parameter case files in `cases` and `r11cases`; a copy on the development Mac in `~/Documents/blackedge/wuica-r16-exports/r16`,
with the archive of the data asset beside it). The uiCA tree is `/data/projects/wuica-r16/uica`, a `git archive` of `cc1d425` with the
`xed` module and `instrData/` of round 15 (all 16 tables are byte-identical; `uarch.json` differs only in the six new keys of every
configuration). Against round 15's fixtures (`tools/fixcmp16.py` in that folder), every case of the 12 original Intel configurations
is byte-identical, and so is every instruction-object case. Of the simulation cases of the four changed models 48 differ in the main
set (ADL-E 12, ADL-P 12, ICX 11, ZEN3 13), 73 in the extra set (19, 16, 27, 11) and 35 in the set `more` (ADL-P 10, ICX 15, ZEN3
10). The new blocks add 400 instruction-object and 720 simulation cases, and 48 decoder cases (828 to 876; the old ones are
unchanged): `x_r16_ptr.s`, pointers and an index that move, with a load that reads what an earlier iteration stored; `x_r16_stack.s`,
push, pop, call, ret and `rsp` arithmetic between a store and its load; `x_r16_ext.s`, addresses through `lea`, 32-bit arithmetic,
extensions, an 8-bit constant and a spilled pointer; `x_r16_order.s`, many stores between a store and its load, overlapping stores
and an indexed read-modify-write. Every case of the main, extra and `more` sets passes. CI needs these files as the data asset
`ci-data-v14` (`ci/data-asset.txt`).

Round 15's sets were exported from the fork's `improve-r15` (`8b49ef2`) on the reference machine with `/data/projects/wuica-r15/export_r15.sh`
(`PYTHONHASHSEED=0`) into `/data/projects/wuica-r15/r15` (`data/`, `fix/`, the accuracy table in `/data/projects/wuica-r15/acc`, the
one-parameter case files in `cases` and `r11cases`; a copy on the development Mac in `~/Documents/blackedge/wuica-r15-exports/r15`,
with the archive of the data asset beside it). The uiCA tree is `/data/projects/wuica-r15/uica`, a copy of `8b49ef2` with the `xed`
module and `instrData/` of the fork's worktree (all 15 tables of round 14 are byte-identical; `ADL-E.json` is new, and `uarch.json`
differs in the new keys of every configuration, the ADL-E configuration and ADL-P's `wbConflictPorts` and `wbGprOnly`). Against
round 14's fixtures (`tools/fixcmp15.py` in that folder) every case of a configuration other than ADL-P and ADL-E is byte-identical
or new with a new block; of ADL-P's simulation cases 14 of the main set, 19 of the extra set and 6 of the set `more` differ, and no
instruction-object case does. ADL-E adds 424 instruction-object and 521 simulation cases to the main set and 345 and 621 to the
extra set (the set `more` replays round 14's cases and has none). The sources of the extra blocks are those of round 14 plus five
of round 15 (`x_r15_*.s`; 69 blocks, and its decoder fixtures go from 768 to 828 cases): `x_r15_domain.s`,
crossings between the floating-point and integer domains after `mulps`, the logic operations and other producers, scalar moves
and GPR-vector moves; `x_r15_flags.s`, the flag-merging mnemonics (`inc`, `dec`, rotates, `bt`, `clc`/`stc`/`cmc`, `sahf`,
`adcx`/`adox`) with register, memory and fused forms; `x_r15_vec.s`, zero idioms, `roundps`/`vpermq` and legacy and VEX scalar
moves; `x_r15_wb.s`, FMA, multiply and 1-cycle vector results side by side; `x_r15_gpr.s`, multi-cycle GPR results (`imul`, `popcnt`, `pext`,
`lzcnt`, `mul`) beside 1-cycle operations, flag writers and a stack sync. Every case of the main, extra and `more` sets passes.

Round 13's sets were exported from the fork's `improve-r13` (`ba47b19`) on the reference machine with `/data/projects/wuica-r13/export_r13.sh`
into `/data/projects/wuica-r13/r13` (`data/`, `fix/`, and the accuracy table in `/data/projects/wuica-r13/acc`; a copy on the
development Mac in `~/Documents/blackedge/wuica-r13-exports/r13`, with the archive of the data asset beside it). The uiCA tree is
`/data/projects/wuica-r13/uica`, a `git archive` of `ba47b19` with the `xed` module copied and `instrData/` generated with
`PYTHONHASHSEED=0 ~/uica-zen/venv/bin/python convertXML.py ~/uica-zen/data/instructions.xml` (in the reference worktree; every table
but ZEN3's is byte-identical to round 12's, and ZEN3's differs in the six prefetch forms and nothing else). The sources of the extra
blocks are those of round 12 plus four of round 13 (`x_r13_*.s`; the extra set now has 61 blocks): `x_r13_movq.s`, chains of `movq xmm,
xmm` in its four encodings (the two `0F D6` forms as `.byte`) with floating-point adds and with `paddd`; `x_r13_shuf.s`, one chain of
the 13 shuffles of `INT_DOMAIN_FP_SHUFFLES` and of `blendpd`, each followed by a floating-point add; `x_r13_shuf_vex.s`, VEX forms
with ymm registers and memory sources beside floating-point adds, and `vshufpd`, `vunpckhps` and `vblendvps` beside integer adds;
`x_r13_scalar.s`, `movss` and `movsd` between vector registers (legacy and VEX) beside integer adds, and the load and store forms.
With the rule of round 12 in `vector_domain`, the simulation test fails on all 36 ZEN3 cases of these blocks (34 of them with another
throughput) and on one case of the main set. The prefetch data have no block of their own: a block with prefetches fails
`tests-js/web_asm_text.mjs`, because the page writes a prefetch as a `.byte` line (the decoder prints its operand as `zmmword ptr`,
which the assembler does not take), so llvm-mca would not see it; the three ZEN3 prefetch cases of `model_r12_boundary.jsonl.gz`
cover the new data. The object files of the older blocks are those of round 12 (`/data/projects/wuica-r12/extra-src`, which
has those of round 11): assembling `x_zmm_first.s` again gives other bytes than the exported object. The cases of the set `more` are
replayed from `~/uicaspeed/wuica-fix-crash/final`. Compared with the export of `improve-r12` (case by case, and a count per
configuration; `/data/projects/wuica-r13/tools/fixcmp13.py`): every case of every configuration other than ZEN3 is byte-identical, and
so are `uarch.json` and all instruction tables but ZEN3's; of ZEN3, one of 521 simulation fixtures of the main set differs (a block
with a shuffle) and no instruction fixture, no case of the old extra blocks and no case of the set `more` (plus the cases of the new
blocks: 20 instruction and 36 simulation cases per configuration). `fixtures/decode_fixtures_extra.jsonl.gz` gained the decoder
cases of the new blocks (732 cases; the 684 old ones are unchanged). CI needs these files as the data asset `ci-data-v11` (with the
accuracy table); `ci/data-asset.txt` names it. Earlier sets: `crash-fixes` (`f85fcbd`) in
`~/uicaspeed/wuica-fix-crash/final`; `improve-r6` in `~/projects/wuica-r6/r6m`; `improve-r7` in `~/projects/wuica-r7/t1`; `improve-r8` in
`~/projects/wuica-r8/r8`; `improve-r9` in `/data/projects/wuica-r9/r9`; `improve-r10` in `/data/projects/wuica-r10/r10`; `improve-r11` in
`/data/projects/wuica-r11/r11b` (on the Mac `~/Documents/blackedge/wuica-r11-exports/r11b`); `improve-r12` in
`/data/projects/wuica-r12/r12` (on the Mac `~/Documents/blackedge/wuica-r12-exports/r12`).

**Model round 11, one parameter at a time** (`crates/wuica/tests/model_r11.rs`, `model_r11.jsonl.gz`): the shipped configurations
switch several round-11 parameters on at once, so the test runs 23 blocks with one parameter switched on in a configuration that does
not have it (or off in ZEN3), as the reference ran them, each in a new process. The cases are made with
`tools/gen_model_r11_cases.py UICA_DIR EXTRA_OBJ_DIR OUT.jsonl.gz` on the reference machine (`EXTRA_OBJ_DIR`: the object files of
`x_r11_*.s`). Each case must also change the result of its block, so that it tests the parameter. A second file,
`model_r11_boundary.jsonl.gz` (258 cases, `tools/gen_model_r11_boundary.py`), holds blocks at the boundaries of each mechanism,
run by the reference with their parameters set, including values that no shipped configuration has: a non-zero
`gprRegFreeDelay`, negative delays, queues and register files a few entries large, other branch ports and move slots. These
blocks were chosen from the generated blocks of the round's review (`/data/projects/wuica-r11-review/targ`: `r11targ.py`,
`lsdend.py`; 4,860 blocks) with deliberate off-by-one changes of the port. Each change was built and compared on the review's
reference results, and up to 25 of the blocks on which it differs were taken, smallest first, spread over the configurations
and parameter sets (`/data/projects/wuica-r11/breaks`: `breaks.py`, `run_breaks.sh`, `select.py`). None of the review's blocks
reaches a compare-and-branch pair of exactly 15 bytes, so 32 hand-made pairs of 13 to 16 bytes were added. With each change,
the test fails
  (`tools/r11_breaks/`: `breaks.py` lists the changes, `redtest.sh` applies each to this tree and runs the test; `run_breaks.sh`,
  `select.py` and `fuse15.jsonl` made the selection on the reference machine). Failing boundary cases out of 258 per change (in
  parentheses, failing cases out of the 23 of the first file): a load exactly at a store's end treated as overlapping (`d <= ds + w/8`) 26 (0); a vector register
  freed one cycle early 20 (2); the LSD line end off by one (`a + len`) 25 (0); the fail interval one cycle short 45 (3); fusion
  of a 15-byte pair refused (`< 15`) 4 (0); the blocked move slot off by one 26 (3); a scheduler queue full one entry early 38 (2);
  `gprRegFreeDelay` taken from `vecRegFreeDelay` 24 (1); the ymm forwarding delay taken as xmm's 8 (3); the fast-add delay also
  for store-data uops 6 (1); INC/DEC fused with JNBE 8 (0). One change makes no case fail: dropping the exemption of loads from the
  fast-add delay (none of the review's 420 fast-add blocks differs either: a load uop's value only reaches its own instruction, and
  for a fast add that is a fast add). Both files were made again with the reference of round 12 (`aee92a7`), because their ZEN3 cases start from
  ZEN3's configuration, which now has the round-12 parameters: the cases of the first file are unchanged, and 32 ZEN3 cases of the
  boundary file differ (every other line is byte-identical). They were made once more with the reference of round 13 (`ba47b19`): the
  first file is unchanged, and one ZEN3 case of the boundary file differs (a fast-add block with a store, in its text and not in its
  throughput). And again with the reference of round 14 (`2af510d`), because their ICX cases start from ICX's configuration, which now
  has the round-14 parameters: the first file is unchanged in content, and 15 ICX cases of the boundary file differ (6 in their
  throughput).

**Model round 12, one parameter at a time** (`crates/wuica/tests/model_r12.rs`; `model_r12.jsonl.gz` and `model_r12_boundary.jsonl.gz`,
both made by `tools/gen_model_r12_cases.py UICA_DIR EXTRA_OBJ_DIR OUT_DIR` on the reference machine, each case in a new process;
`EXTRA_OBJ_DIR`: the object files of `x_r12_*.s`). The first file has 22 cases: `complexAddressLoadDelay` switched on in SKL, ICX and
ADL-P (also with the simple front end) and with 2 in HSW, on the address chain of `x_r12_addr.s`; `sharedThroughputKeys` with keys of
their own in SKL, HSW and ADL-P (in the Intel tables only dividers, locked instructions and a few others have a TP of their own, so
ZEN3's key changes nothing there); and in ZEN3 each parameter switched off (the delay, the queues, the key), a delay of 2, queues of
20, five queues, a key with part of the prefixes, two keys and a key with other prefixes. Each case must change the result of its block.
The boundary file has 333 small blocks: 32 address forms on a chain through `rax` (`[rdi+rax]`, scales 2 and 8, a displacement of 8,
-8, 0x80 and an encoded displacement of 0, `rbp` and `r13` bases, which need a displacement byte of 0, an index without a base with
scale 1 and 2, a SIB byte with scale 2 and no index, 32-bit addresses, load-op, sign-extending, vector, read-modify-write,
compare-and-branch and gather loads, a store, LEA and prefetch) with ZEN3's delay and delays of 2 and -1 in ZEN3, 1 in SKL and 3 in
ADL-P; windows of 20 to 88 waiting `imul`, `rorx` and `lea` fillers around the size at which a ZEN3 queue stops issue, also with queues
of 24, 25 and 27 and four queues in SKL; and 13 pairs of lane-crossing, ymm-widening and other instructions with 11 sets of keys
(ZEN3's, part of a family such as only the register forms, whole instruction strings, the last of two matching keys, a key named like
an instruction string, an empty prefix that matches every instruction, keys named 'div', 'port0', 'port5', 'portk' and 'portl', which
in the reference are the divider's and the ports' entries of `blockedResources`, and ZEN3's key in ICX). With each of eight deliberate
changes of the port the test fails (`tools/r12_breaks/`: `breaks.py` lists them, `redtest.sh` applies each and runs the test; failing
cases of the first file and of the boundary file): an index with scale 1 counted as complex 0 and 40; the displacement condition
dropped (base and index alone complex) 0 and 35; a scale without an index counted 0 and 16; a negative delay ignored (`> 0`) 0 and 18;
keys matched by equality instead of by prefix 9 and 18; the first matching key winning 0 and 2; keys named after another resource given
a resource of their own 1 and 5; a scheduler queue full one entry early 7 and 62. Both files were made again with the reference of
round 13 (`ba47b19`): the first is unchanged, and the three ZEN3 cases of the boundary file with a prefetch differ in their text (the
prefetch is one uop now), not in their throughput. And again with the reference of round 14 (`2af510d`): one ICX case of the first
file differs (in its throughput) and 12 ICX cases of the boundary file (in their text).

**Model round 13** has no parameter to switch. Its rule is checked on every instruction string: the unit test of `vector_domain`
(`crates/wuica-core/src/sim/prep.rs`) compares it with the reference's `vectorDomain` for the 15,990 distinct instruction strings of
all instruction tables (`crates/wuica-core/tests/vector_domain.txt.gz`, made with `tools/export_vector_domains.py UICA_DIR OUT` on the
reference machine; 235 of them changed their domain in round 13, 76 of ZEN3's own 3,754). The blocks `x_r13_*.s` of the extra set run
the rule through the simulator.

**Model round 17, second part** (`crates/wuica/tests/model_r17_rest.rs`; `model_r17_rest.jsonl.gz` and
`model_r17_rest_boundary.jsonl.gz`, both made by `tools/gen_model_r17_rest_cases.py UICA_DIR OUT_DIR`, each case in a new
process). The first file has 68 cases that must give another result with the parameters `against`; there `extraUops` stands for
ZEN3's table without the extra uops of one kind. The boundary file has 3,680 cases, in one section per change: loops at both
sides of each edge (the number of uops on ALU1 and on the other ALUs, one move more or less than multiplies, loops of 1 to 76
uops), other options, and on other CPUs. `gprReadPorts`, which no configuration set then (ICX does now), alone and together with
ADL-P's `vecMemBudget` (section `both`), and `zeroLatencyDestNotRead` in ICX were only tested here. The kind `imul` of
`extraUops` no longer exists, so its cases are gone. With each of the 30 deliberate changes of the port in
`tools/r17_rest_breaks/` the tests fail.

**Model round 17, finished model** (`wuica:model_r17`; `model_r17_final.jsonl.gz` and `model_r17_final_boundary.jsonl.gz`, made by
`tools/gen_model_r17_final_cases.py UICA_DIR OUT_DIR`): 305 cases that must give another result with other parameters and 8,467
boundary cases for the rules of the later parts, with 233 deliberate changes in `tools/r17_final_breaks/`, each of which makes a
test fail. `tools/check_breaks.py` checks that the changes of all rounds still fit the source.

The first files of rounds 14, 15 and 16 have fewer cases than the text below says, 28, 38 and 47: with the parameters of round 17
the others change nothing any more (the generators name the reason of each).

**Model round 14, one parameter at a time** (`crates/wuica/tests/model_r14.rs`; `model_r14.jsonl.gz` and `model_r14_boundary.jsonl.gz`,
both made by `tools/gen_model_r14_cases.py UICA_DIR EXTRA_OBJ_DIR OUT_DIR` on the reference machine, each case in a new process;
`EXTRA_OBJ_DIR`: the object files of `x_r14_*.s` and `x_r12_queue.s`). The first file has 33 cases: `aesBypassDelay` switched on in
SKL, HSW (2), ADL-P (also with the simple front end) and ZEN3, off and 3 in ICX; `shaSrcBypassDelay` on in ICL and ADL-P (3), off in
ICX; `regLatencyOverrides` for `SHA1RNDS4` in ICL and ZEN3, for `AESENC` and `PXOR` in SKL, and none in ICX; `DSBSets` with 1 to 3
sets on a body of six lines in SKL, ICL and HSW and with ICX's values on a 4.2 KiB body in ADL-P (whose loop stream detector takes
the six lines); in ICX no sets on bodies of 4.2 KiB of 2- and 3-byte NOPs and 8.5 KiB of 5-byte NOPs, 6 retained entries, and 32
sets of 12; ICX without queues and with smaller ones. Each case must change the result of its block. The boundary file has 710
small blocks: 18 pairs of producer and consumer for the AES rule on a chain through `xmm0` (another round, integer, floating-point
and shuffle operations, the round key from another operation, `aesimc` and `aeskeygenassist`, a memory source, the key from a load,
an address from an instruction without vector operands, a store, a hop through `rax`, eliminated moves, flags, the VEX forms) with
ICX's delay, 2 and -1 in ICX, 1 in SKL and in ZEN3, and four 256- and 512-bit rounds (one with a mask between) in ICX and ICL; 13
blocks for the second source of `SHA1RNDS4` (from itself through an eliminated move, from `paddd`, the destination from `paddd`,
source and destination one register, from another `SHA1RNDS4`, from `sha1nexte`, a memory source, a source from a load, through
`rax`, the other SHA instructions) with ICX's values, delays of 3 and -1, the delay without the latency, ADL-P, and overrides of 7,
of two entries for one string, of the memory form and of 0; 11 blocks for latency overrides of other forms (multiplies, a zero
idiom, load-op and read-modify-write forms, flags in and out, `shld`, LEA, a divide) with four sets of overrides, one of which
matches nothing; 8 bodies of four to eight 64-byte lines of 2, 3, 4 and 6 entries with 25 settings of sets, entries per set and
retained entries (1 to 5 and 64 sets, a negative number of sets, more retained entries than a set has, none; SKL, ICL, HSW, ADL-P
and ZEN3, where the rule does nothing), at two alignments; and windows of 28 to 56 waiting `add`, load and store fillers around
the size at which each of ICX's queues stops issue, also with queues one entry smaller and larger. With each of 14 deliberate
changes of the port the test fails (`tools/r14_breaks/`; failing cases of the first file and of the boundary file): the AES delay
also for a store-data uop 0 and 5; a load uop counted as producer 0 and 5; only out of a round, not into one 7 and 71; a producer
that is not a vector instruction counted 0 and 4; the `LAST` forms not rounds 7 and 15; an instruction with only ZMM operands not a
vector instruction 0 and 9; a load counted as producer of `SHA1RNDS4`'s source 0 and 8; the source from another `SHA1RNDS4` delayed
4 and 15; the destination delayed too 3 and 14; memory and address latencies overridden too 0 and 4; the first of two entries
winning 0 and 11; a set that is exactly full counted as overfilled 0 and 21; one retained entry less 5 and 82; the per-set rule
not applied 12 and 250. (The test of the consumer in the AES rule cannot be broken visibly: every instruction that reads the
result of a round names a vector register.) Without the round's code 30 of the 33 and 422 of the first 691 boundary cases fail.
The two string rules of the AES delay are also checked on every instruction string: the unit test of `is_aes` and `is_vec_op`
(`crates/wuica-core/src/sim/prep.rs`) compares them with the reference's `isAES` and `isVecOp` for the 15,990 distinct instruction
strings of all tables (`crates/wuica-core/tests/instr_classes.txt.gz`, made with `tools/export_instr_classes.py UICA_DIR OUT`; 48
AES rounds, 13,789 vector operations). The fuzzer was not run for this round.

**Model round 15, one parameter at a time** (`crates/wuica/tests/model_r15.rs`; `model_r15.jsonl.gz` and `model_r15_boundary.jsonl.gz`,
both made by `tools/gen_model_r15_cases.py UICA_DIR EXTRA_OBJ_DIR OUT_DIR` on the reference machine, each case in a new process;
`EXTRA_OBJ_DIR`: the object files of `x_r15_*.s`). The first file has 43 cases: `domainBypassDelayMap` switched on in ADL-P (also
with the simple front end), SKL and ZEN3, off and with one entry in ADL-E; `scalarMoveIntDomain` off in ADL-E;
`gprVecLatencyOverrides` on in ADL-P and ICX, off in ADL-E; `gmFlagMerge` on in ADL-P (also with `initPolicy` 'same'), SKL and ZEN3,
off in ADL-E (also without macro-fusion); `gmZeroIdiomNoPort` on in ZEN3, off in ADL-E; `gmDestFalseDep` on in ADL-P and ZEN3, off
in ADL-E; `movssMergeLatency` 1 in ADL-P, 3 in SKL, off in ADL-E; `wbConflictPorts` in SKL and ZEN3, with `wbFmaOnly` in SKL, off in
ADL-P (also with the simple front end and at 3,000 cycles) and in ADL-E; `wbGprOnly` off in ADL-P and on in ADL-E, `wbFmaOnly` and
`wbLatClasses` off in ADL-E; `portAssignment` 'leastLoaded' in SKL, ADL-P and ICX, off in ADL-E. Each case must change the result
of its block. The boundary file has 1,132 small blocks: 20 producer-consumer chains of the domain map (`MULP` and the other
prefixes, `ANDN` behind `AND`, the default entry, integer to floating point, lane crossings, FMA, load-op and load producers, a
store, legacy and VEX scalar moves with and without memory, `movq`, `shufps`) with ADL-E's map, none, a single entry, six entries
of every direction, a negative delay, without the scalar rule, and in ADL-P, SKL and ZEN3; 10 GPR-vector round trips with ADL-E's
overrides, none, a string given twice and an override of 0, in ADL-P and in SKL (with a memory form); 19 flag blocks (each
mnemonic in register, memory, 8-bit, 32-bit and fused forms, rotates by CL, a full writer before a partial one) with ADL-E's list,
none, two shorter lists and in ADL-P, SKL and ZEN3; 10 zero-idiom blocks, 9 scalar-move blocks and 12 blocks that read their
destination, each with ADL-E's values, none, other values and in other configurations; 13 vector blocks at the port bound (FMA,
add, multiply, logic, divide and blend mixes) with nine settings of the write-back parameters in ADL-E and SKL, and 14 GPR blocks
(a 1-cycle chain beside one to three 3-cycle uops, flag writers, `mul`, a stack sync, a divide, shifts by CL) with nine settings in
ADL-P, SKL, ZEN3 and ADL-E, both groups at 500 and 3,000 cycles; 5 port-assignment blocks with six settings; and 17 edge cases,
each with its `-json` trace: broadcast loads (one load uop with a domain) as producers in SKL, ADL-P and ZEN3, partial flag
writers whose registers reach the new flag group late (`bt`, `adox`, `adcx`, `bts`, a memory `bt`), 2-cycle results in the
latency classes (`bswap`, `bextr`, `rol` by CL) and stack-sync uops on ports with write-back conflicts. With each of 22 deliberate
changes of the port the test fails (`tools/r15_breaks/`; failing cases of the first file and of the boundary file): the last
matching map entry winning 6 and 58; a load uop counted as producer 0 and 4; the prefix matched with the leading V 1 and 17;
`VMOVSS`/`VMOVSD` not scalar moves 3 and 7; the GPR-vector value for every register pair 5 and 3; the first entry of a string
winning 0 and 1; zero idioms with different registers taking no port either 6 and 19; the merged destination first among the
inputs 0 and 1; `movss` of a register to itself merging 0 and 3; the destination read with latency 1 3 and 20; the destination
added twice 0 and 1; the new flag groups 1 cycle from the registers 0 and 6; the old flags an input of the register outputs 2 and
109; two-uop `inc`/`dec` not split 7 and 177; flags and vector results counted with `wbGprOnly` 7 and 106; results of one class
conflicting 11 and 31; every claim dropped at the cleanup 8 and 205; no claim taken 21 and 255; class 2 from 3 cycles 0 and 4;
the newest conflict-free uop first 22 and 457; stack-sync uops without a result cycle 0 and 2; 'leastLoaded' ignored 21 and 607.
Two other changes cannot be seen in a simulation, so they are not in the list: a store-data uop given the map delay (in every
table the store-data uop of an instruction with a domain, `pextr*`, the masked stores and AVX-512's down-converting stores, reads a
value of its own instruction, and the other stores have no domain), and scalar moves with a memory operand counted as integer
moves (their strings have no domain; the unit test below catches it, on 18 strings). Dropping only the claims of the current cycle
at the cleanup (`c <= clock` instead of `c < clock`) cannot be seen either: a claim is looked up only for later cycles. Without the
round's code all 43 cases and 897 of the first 1,115 boundary cases fail. The scalar-move rule and the FMA class are checked on
every instruction string too: the unit test of the instruction classes (`crates/wuica-core/src/sim/prep.rs`) compares
`is_scalar_vec_move` and `is_fma` with the reference's `isScalarVecMove` and its FMA test on the 15,990 strings of all tables (17
scalar moves, 2,214 FMAs; `tools/export_instr_classes.py` writes the letters 's' and 'f' now). ADL-E adds no instruction string:
the string lists of `vector_domain.txt.gz` and `instr_classes.txt.gz` are those of round 14.

**Model round 17** (`crates/wuica/tests/model_r17.rs`; `model_r17.jsonl.gz` and `model_r17_boundary.jsonl.gz`, both made by
`tools/gen_model_r17_cases.py UICA_DIR EXTRA_OBJ_DIR OUT_DIR`, each case in a new process). The generator has one section per
mechanism, each with its blocks, its CASES and its BOUNDARY; a later commit of the reference adds a section. The first file has 46
cases, each with the parameters `set` and other parameters `against` that must give another result; among them are three loops of
5 to 31 KB that do not fit in ZEN3's op cache as it is. The boundary file has 2,382: 23 loops with 14 small op caches and decoders of
other widths, at two offsets, and 400 random settings; 63 blocks of stores with 11 rules, options and other CPUs; the older rules
`storeLineRestrictedPorts` and `narrowStorePenalty`; and the new latencies of ZEN3's table. With each of the 50 deliberate changes of the port in
`tools/r17_breaks/` the tests fail.

To add a later commit of the reference: (1) make its tree with `mkref.sh`; if several branches have commits, merge them first,
since a fixture set comes from one tree. (2) Port the change, one commit per change; a new parameter gets the reference's name and default in `config.rs`,
and a new attribute of `Instr` goes to `model.rs` and to `instrToDict` of `tools/export_fixtures.py`, written only when it is set, so that older cases keep their
form. (3) Add a section to `gen_model_r17_cases.py`, breaks to `tools/r17_breaks/breaks.py` and the parameter to `REACH_PARAMS` of
`tools/fuzz/fuzz.py`. (4) Run `regen.sh` ("Current sets" above) and `scripts/check.sh full`.

**Model round 16, one parameter at a time** (`crates/wuica/tests/model_r16.rs`; `model_r16.jsonl.gz` and `model_r16_boundary.jsonl.gz`,
both made by `tools/gen_model_r16_cases.py UICA_DIR EXTRA_OBJ_DIR OUT_DIR` on the reference machine, each case in a new process;
`EXTRA_OBJ_DIR`: the object files of `x_r16_*.s`). The first file has 49 cases: `canonicalAddresses` switched on in SKL, HSW, ICL and TGL
and off in the four models that have it; `canonicalMatchRenamed` off in ZEN3, ADL-P and ADL-E; `memRenamingAddressForms` with each
of the other two values; `memRenamingLatestStore` off; `memRenamingMaxStores` none, 0, 13, 14 and 16; `memRenamingRulesForAll` off
in ZEN3, on in ADL-P and ADL-E. Each case must change the result of its block. The boundary file has 6,177 cases: the 213 blocks of
`tools/address_blocks.py`, each in the four models with the three values of `initPolicy`, and with 17 other settings of the
parameters (among them the conditions without canonical addresses, without `storeForwardOverlap`, and with `loadValueNumbering` and
`memRenamingWidths` changed). The blocks: a load from 1, 2, 3 and more iterations before; 0 to 17 other stores in between; base +
displacement, index, RIP-relative and absolute addresses on either side; read-modify-writes with an index; `lea` with and without an
index; push, pop, call, ret, `enter` and `leave`; 32-bit arithmetic that wraps, zero and sign extension; the same and different
constants written to `cl`, `ch` and `cx`; the zero displacement of code that is not linked; loads that overlap a store in part;
pointers spilled to the stack in one or more slots, widths and base registers; doubling and negation. A third file,
`crates/wuica-core/tests/canonical_addresses.jsonl.gz` (`tools/gen_address_cases.py`, 1,891 cases), records the store that the
reference finds for each load of these blocks and of the extra blocks, its distance and whether the load is renamed (19,878 loads;
10,202 read a store, 4,668 of them renamed, 285 from two or more iterations before) and the dependency graph.

With each of 43 deliberate changes of the port the tests fail (`tools/r16_breaks/`; failing cases of the first, second and third
file): RIP-relative addresses do not count the position of the instruction: 1, 80, 50; displacement 0 is an address in the code,
not a relocation: 0, 7, 13; each LEA of a relocation gives the same address: 0, 20, 20; PUSH and CALL write at the old RSP: 1,
187, 222; the implicit change of RSP is not followed: 1, 247, 230; ENTER changes RSP by a constant: 0, 13, 14; the scale of the
index is ignored: 0, 233, 149; a 32-bit address is not truncated: 0, 37, 33; a 32-bit constant does not wrap around: 0, 25, 15; a
value that has 32 bits is another one after a 32-bit MOV: 0, 116, 60; MOVSXD is the same as a 32-bit MOV: 0, 52, 27; MOVSXD of a
constant extends with zeros: 0, 26, 11; MOVZX of x and of x + 1 give the same value: 0, 25, 11; MOVZX of CH and of CL give the
same value: 0, 19, 14; a second MOV CL, 3 gives a new value: 0, 288, 160; MOV CH writes the low byte: 0, 61, 42; MOV CX writes
one byte: 0, 38, 28; SUB adds: 1, 199, 116; XOR and SUB of a register and itself are not 0: 0, 75, 53; an offset that is a
multiple of 2^64 counts as 0: 0, 25, 11; initPolicy 'stack': RBP starts like the other registers: 0, 0, 6; a load gets a stored
value of another width: 0, 28, 12; a store does not overwrite a value that starts before it: 0, 23, 6; a 32-bit store keeps the
upper half: 0, 10, 6; a load whose value does not matter leaves a value of another width: 0, 24, 6; addresses with different base
registers always differ: 0, 6, 3; stack slots count as fixed although PUSH and POP move RSP: 0, 16, 4; a load through another
register does not read a stack slot: 0, 11, 4; only a store to the same address counts: 0, 252, 115; the oldest overlapping store
counts: 0, 162, 62; a store reaches one byte too far: 0, 40, 23; a range of addresses is only looked up in its first line: 9,
1780, 601; memRenamingLatestStore
is ignored: 4, 77, 47; one store less may be in between: 2, 32, 3; 'baseDisp' only asks about the store: 3, 59, 22; 'baseDisp'
only asks about the load: 1, 90, 38; RIP is a base register for 'baseDisp': 1, 29, 8; 'noIndexedRMW' is ignored: 2, 13, 12;
memRenamingRulesForAll is ignored: 4, 133, 2; canonicalMatchRenamed is ignored: 3, 103, 0; the graph looks back 6 iterations, not
7: 0, 0, 10; each edge spans one iteration at most: 0, 21, 38; the graph has the chains of renamed loads: 3, 261, 280. One test
of the port decides nothing and is not in the list: that `leave` gives RSP a new symbol (`leave` names RSP as an operand that it
writes, which does the same). Without the round's code all 49 cases and 2,624 of the first 5,974 boundary cases fail, and 441 of
the simulation fixtures.

Making the case files of round 11 again showed a bug of the generators that run each case in a new process: `Pool.map` with
`maxtasksperchild=1` hands a worker a chunk of several cases, and the parameters set for one case stayed set for the next ones of
its chunk. `gen_model_r11_cases.py` and `gen_model_r15_cases.py` pass `chunksize=1` now; with it, the round-11 file made by round
15's reference is byte-identical to the repository's, and its boundary file differs in one ADL-P case (the write-back rule).

**Model round 17, ADL-P and ADL-E** (`wuica:model_r17`; `model_r17_adlp.jsonl.gz` and `model_r17_adlp_boundary.jsonl.gz`, made by
`tools/gen_model_r17_adlp_cases.py UICA_DIR OUT_DIR`, in the form of `model_r17.jsonl.gz`). Kept apart from ZEN3's cases so that either set can be
made again alone. The first file has 82 cases, each with parameters `against`
that must give another result. The boundary file has 5,051: 30 to 87 small blocks per mechanism with several values of its parameters, with
options and on other CPUs, and 220 random blocks. A loop for the predecoder needs `LSDEnabled` off, or it runs from the loop buffer. `LSDUnrolling`
is set with integer keys, as in the reference; with strings the reference unrolls nothing and the case tests nothing. With each of the 48 deliberate changes of
the port in `tools/r17_breaks/breaks_adlp.py` the tests fail.
When this part was ported alone (reference `d93f763`, a merge of `761a4b3` and `55cce5a`), against
`761a4b3` only cases of ADL-P and ADL-E differ: 363 + 2 of the 8,480 instruction-object cases and 278 + 2 of the 10,420 simulation cases of the main set, 380 + 10 of 7,700 and
186 + 18 of 13,860 of the extra set, 177 (ADL-P) of 3,419 of the set `more`. `x_zmm_first.o` must keep the bytes it has in the fixtures: another version of `as` swaps two operands.
The development loops of round 17 (725 + 874 for ADL-P, 2,090 for ADL-E, at their own alignment, 500 and 1,000 cycles) are the same in
throughput and text, with the trace of every 20th.

**Exactness on the development loops.** `crates/wuica/examples/batch_tp.rs` takes the simulation window as an optional third
argument (`DATA_DIR ARCH [MIN_CYCLES]`; the default is wuica's, 1,000 cycles, as in the command-line tool; the reference's is
500). The fork scored ADL-E and ADL-P with `-minCycles 3000` in round 15; the library, the CLI (`-minCycles`), the server and
the page take any window through the `minCycles` option. On the development split of the real-loop benchmark wuica's predictions
equal the reference's on all 874 ADL-E and all 874 ADL-P loops at 3,000 cycles, and on all 961 ZEN3 and 1,029 ICX loops at 500.
Round 16 compared the whole output with `wuica -compare` (throughput and report on every loop, the `-json` trace on every 20th), at each
loop's own alignment: the 1,029 ICX, 961 ZEN3, 874 ADL-P and 874 ADL-E development loops at 500 and 1,000 cycles, and ADL-P's and ADL-E's
at 3,000 too. All 9,224 cases are the same.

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

## The third set of real loops

`fixtures/real_loops3.jsonl.gz` holds 1,895 loops of 149 libraries that the first two sets do not use, with their machine code,
alignment and measured cycles on ZEN3, ADL-P and ICX; `fixtures/real_loops3.md` describes the format, the sources and the
licenses.

- **Which loops.** New libraries only, permissive licenses, the library's own code as 11 compiler configurations build it. The
  loops were chosen from what the library is used for and from measurements; nobody ran a model on them while they were
  gathered. The split is by library, from a hash of the names: 72 development, 77 held out.
- **Two halves in one file.** `crates/wuica/tests/accuracy_gate.rs` reads only the development half (909 loops: 791 ZEN3, 719
  ADL-P, 825 ICX). The held-out half (986: 816, 768, 912) is predicted only with `WUICA_HELDOUT=1`, once for a finished model
  and on the owner's word: so far for round 17, on 2026-12-23, and again that day with the same models for the shares within 1 %
  and llvm-mca's (docs/ACCURACY.md). No tool, test or person looks at its loops otherwise, not even at single predictions.
- **The reference cycles** are the median of nine runs in separate processes, each from seven lengths of the loop, with clean
  upper halves of the vector registers before each call and at least 1,024 instructions in the shorter call. A value is dropped
  if fewer than seven of the nine lie within 5 % of the median (42 of 4,873). The rule was written before the full measurement
  and without a look at any prediction. The first references were the minimum of seven differences in one process: 0.4 to 0.8 %
  too low, and one draw where a loop runs at two speeds. 276 of the 4,831 values that stayed changed by more than 2 %, 60 by
  more than 5 %, 15 by more than 10 %.

## Differential fuzzer

`tools/fuzz/run.sh --cases N --seed S [--arch X] [--jobs J] [--out DIR] [--reach]` runs random blocks through the Python reference and through
the native binary and compares throughput, report text and `-json` output field by field (as the fixture tests do). It runs on
the reference machine; `UICA_DIR` is the reference (default `/data/projects/wuica-fuzz/uica`: a worktree of the fork at the
reference commit with `instrData/` and the `xed` module copied from the reference tree) and `PYTHON` its interpreter. On aethia,
run it under `perfq ssh aethia --mode shared --resumable`. A rerun with the same arguments skips the chunks already done.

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
- Finished model of round 17 (`934dd19`), random options: 80,000 cases (seed 201) on each of ZEN3, ADL-P, ADL-E and ICX, with one
  finding, on ICX, repaired; after that 160,000 on ICX (seed 301) and 80,000 on ADL-P (302), and 2,000 on each of the 12 original
  models: all the same. A fault that one case in 80,000 shows can still be there.
- `--reach`: for each parameter of model rounds 11, 16 and 17 (`REACH_PARAMS` in `fuzz.py`: the 14 of round 11, the free delays included, the six of round 16 and three of round 17)
  that a configuration of the run sets to something other than its default, wuica compares each chunk again with that parameter reset
  to its default (a data directory per parameter in `DIR/reach`). The cases whose verdict then changes reach the parameter
  (`reach CPU PARAMETER` among the features of `summary.json`). The shipped configurations of round 11 set 22 of round 11's (ZEN3 8, ICX 7, ADL-P 7;
  none sets `gprRegFreeDelay`, which only `wuica:model_r11` covers). Each parameter adds one `-compare` on chunks of up to
  ~750 MB of reference output, so use `--reach` with `--arch`: each comparison of a 1,000-case chunk of all 15 CPUs takes about
  1.7 GB, and the 22 at once exceed the reference machine's 26 GB (each of them alone completes).
- wuica: `wuica -compare FILE|-` (crates/wuica-cli/src/compare.rs) reads the reference's lines and prints one verdict per case:
  `same`, `differs` (TP, stdout, json or the input error), `wuica-error`, `wuica-panic`, `ref-crash`, `ref-timeout`.
- Each kind of difference: run again with the reference in a new process, minimized (ddmin over the instructions, then the
  options and the end of the block), classified (port divergence, reference crash or hang, or a deviation of
  `docs/DEVIATIONS.md`) and written to `DIR/findings/<class>-<CPU>-<hash>.json`; `DIR/summary.json` has the verdicts per CPU.
  `fuzz.py replay FINDING.json` runs a finding again.
- Checked against two deliberate changes of `sim/frontend.rs` (3,000 cases each, seed 1): 2 predecoder stall cycles per LCP
  instead of 3 (204 cases differ, minimized to `sub ax, 0xae` on TGL), and the DSB rule for 16-byte blocks with LCP and
  macro-fusible instructions at 3 instead of 2 (2 cases, minimized to 6 such instructions and a `jp` on ICL).
- Model round 11 (`model-r11`): `UICA_DIR=/data/projects/wuica-r11/uica` (the exported tree of `7b8f800` for the runs of seeds 11001-11004, of `5429430` for 11005), the pool and the runs are in
  `/data/projects/wuica-r11/fuzz/` (the pool rebuilt with the new templates). The default `UICA_DIR`,
  `/data/projects/wuica-fuzz/uica`, is still a round-10 worktree: against it the round-11 port differs on the three prototypes. Seed 11001,
  100,000 cases over all 15 CPUs (without `--reach`): every case `same` (6,664-6,672 per CPU; 6,982 input errors of the reference reproduced; the `-json` trace compared
  in 83,743), no finding. Seeds 11002, 11003, 11004 with `--arch` ZEN3, ICX, ADL-P and `--reach`,
  20,000 cases each: every case `same` (input errors of the reference: 1,369, 1,377, 1,383), no finding. Cases that reach each
  parameter: ZEN3 `branchPorts` 12,958, `amdBranchFusionRules` 1,871,
  `fusedALUBranchPorts` 1,866, `storeForwardFailInterval` 1,840, `vectorStoreForwardDelay` 1,676, `storeForwardOverlap` 1,161,
  `vecRegFileSize` 985; ICX `moveElimBlockedSlots` 5,899, `storeForwardFailInterval` 1,807, `storeForwardOverlap` 1,121, `vecRegFileSize`
  822, `vectorStoreForwardDelay` 362, `lsdLineDelivery` 316; ADL-P `schedulerQueues` 7,340, `fastAddBypassDelay` 3,130, `storeForwardFailInterval` 1,847, `storeForwardOverlap` 1,215,
  `gprRegFileSize` 199, `vecRegFileSize` 194 (these runs did not yet reset the free delays). Seed 11005, ZEN3, 20,000 cases against
  `5429430` with `--reach` including the free delays: every case `same` (1,366 input errors), no finding; `branchPorts` 13,091,
  `storeForwardFailInterval` 1,893, `amdBranchFusionRules` 1,892, `fusedALUBranchPorts` 1,846, `vectorStoreForwardDelay` 1,718,
  `storeForwardOverlap` 1,201, `vecRegFileSize` 995, `vecRegFreeDelay` 994. The table-only changes of the round (the ones idiom, zmm on
  ports 0 and 5, the fusible flags) are not parameters and are not counted.
- Model round 12 (`model-r12`): the fuzzer has not been run against `improve-r12`. `--reach` resets `schedulerQueues` (a parameter of
  round 11, now also set by ZEN3) but does not know the two new parameters. The round's checks are the
  fixtures and `wuica:model_r12`.
- Model round 16 (`model-r16`): new theme `addr` (73 templates on `rax`, `rbx`, `rcx`, `rdx` and `rsp`: moves, additions, `lea`,
  extensions, partial writes, push and pop, loads, stores and read-modify-writes through these registers, RIP-relative and absolute
  operands) and block style `address` (15 % of the cases: 2 to 60 instructions drawn almost only from it, with `call` to the next
  instruction and `ret`). `UICA_DIR=/data/projects/wuica-r16/uica`. Every case is `same`, with no finding: 24,000 cases
  (seeds 16001 to 16005) and 160,000 (16101 to 16105) while the port was made faster, 68,000 of them over all 16 CPUs; then 300,000 (16201 to 16204
  and 16206 to 16209) on the four CPUs, each time with the code of that day; and with the final code 180,000
  (16211 to 16214, 20,000 on each of the four CPUs, and 16210, 100,000 over all 16). The input
  errors of the reference (about 7 % of the cases) are reproduced. Cases that reach each parameter, per 25,000 (seeds 16206 to
  16209): `canonicalAddresses` ZEN3 4,213, ICX 3,488, ADL-P 4,118, ADL-E 3,894; `memRenamingLatestStore` ZEN3 42, ADL-P 133, ADL-E 106;
  `memRenamingAddressForms` ADL-P 626, ADL-E 237; `memRenamingMaxStores` ZEN3 264; `memRenamingRulesForAll` ZEN3 212.
  `canonicalMatchRenamed` has its default on every CPU, so only `wuica:model_r16` tests it.
- Model round 17, all parts together (`model-r17-all`, reference `912906a`): 45,000 cases, each `same`, no finding: ZEN3 8,000 (seeds 17501, 17511) and
  7,000 with the small op cache (17507, 17517), ADL-P 8,000 (17502, 17512), 5,000 with the small uop cache and no loop buffer (17508, 17518) and 3,000 with
  `gprReadPorts` 6 (17506: 1,798 reach it), ADL-E 5,000 (17503, 17513), ICX 5,000 (17504, 17514) and 3,000 with `gprReadPorts` 8 and `zeroLatencyDestNotRead`
  (17505: 746 and 211 reach them), SKL 1,000 (17519). Of 1,500 more blocks with 256-bit uops that wait for the budget next to uops that read registers
  (ADL-P, `gprReadPorts` 4), all are the same, and 555 change if the read check looks at the uop that goes instead of the oldest.
- Model round 17, ADL-P and ADL-E (`model-r17-adlp`, reference `d93f763`): 16,000 cases, each `same`, no finding:
  ADL-P 9,000 (seeds 17101, 17104), ADL-P with a uop cache of 2 sets and 2 ways and no loop buffer, on both sides, 5,000
  (17102, 17105; most blocks then use the predecoder), ADL-E 1,000 (17103), ICX 1,000 (17106).
  Cases that reach each parameter (seed 17101, 3,000 cases): `zeroLatencyDestNotRead` 238, `wbMaxOvertakes` 2, `aesBypassDelay` 93, `fastAddDelaysAllInputs` 230,
  `foldedShiftPortCycles` 103, `unlaminatedStartEntries` 262, `vecMemBudget` 1, `secondTakenBranchPort` 81, `storePairFoldedOffsets` 27, `preDecodeBlockSize` 369, `DSBSets` 0
  (367 of 1,000 with the small uop cache, seed 17102).
  Random blocks rarely reach the budget and the write-back limit, so 2,100 more were drawn for them (many 256-bit loads, stores and operations; many POPCNT, IMUL and additions):
  every case `same` in throughput, text and trace; the budget changes 1,033 of them and the write-back limit 64.

- Model round 17 (`model-r17`): `--reach` also resets `opCacheSets`, `opCacheFillEntries` and `storeCommitRule`. The blocks are too small for ZEN3's
  op cache, so some of the runs use a copy of the reference and of the data in which ZEN3 has 2 sets, 2 ways and 5 filled entries. All
  on ZEN3, every case `same`: seeds 17001 and 17011 (13,000 cases) and, with the small op cache, 17002 and 17012 (4,000). In the first
  2,000 cases of 17001, 326 reach `storeCommitRule`; in the 1,000 of 17012, 490 reach `opCacheSets` and 93 `opCacheFillEntries`.

## Shared code

`crates/wuica-core/src/{model,config,decoded,x64,jsoncmp}.rs` are the contract between the parts. If one of them needs a change,
make the smallest possible change and say so clearly, because other work depends on them.
