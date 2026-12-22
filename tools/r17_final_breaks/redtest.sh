#!/bin/bash
# applies each break of breaks.py (the second and third wave of round 17 and the decided rules) to the worktree, runs the unit tests of
# wuica-core, wuica:round17_parameters and the `later` tests of wuica:model_r17 (model_r17_final*.jsonl.gz), restores the file; one line per
# break: the tests that fail. A break without a test is not covered. The files must have no other changes (it stops otherwise).
B=$(cd "$(dirname "$0")" && pwd)
cd "$B/../.."
export PATH=$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:/opt/homebrew/opt/rustup/bin:$PATH CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$PWD/target-breaks}
run() {
  { cargo test --profile check-fast --no-fail-fast -p wuica-core --lib 2>&1
    cargo test --profile check-fast --no-fail-fast -p wuica --test round17_parameters --test model_r17 -- the_shared each_parameter later --nocapture 2>&1
  } | grep -oE '^test [^ ]+ \.\.\. FAILED|^    [a-z_0-9:]+$|[0-9]+ failures|^error(\[|: [^t]).*|does not exist: skipped' | sed -E 's/^test //; s/ \.\.\. FAILED//; s/^ +//; s/^.*:://' | sort -u | tr '\n' ' '
}
# (arguments: only these breaks)
for b in ${@:-$(cd $B && python3 -c "import breaks; print(' '.join(breaks.BREAKS))")}; do
  f=$(cd $B && python3 -c "import breaks; print(breaks.BREAKS['$b'][0])")
  git diff --quiet -- "$f" || { echo "$f has changes: stop"; exit 1; }
  (cd $B && python3 breaks.py $b "$B/../..") || exit 1
  out=$(run)
  git checkout -q -- "$f"
  echo "$b: $out"
done
echo "unchanged: $(run)"
