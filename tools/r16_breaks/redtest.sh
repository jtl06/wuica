#!/bin/bash
# applies each break of breaks.py to the worktree, runs wuica:model_r16 and the canonical-address cases of wuica-core (the store that each
# load reads, and the dependency graph), restores the file; one line per break. The files must have no other changes (it stops otherwise).
B=$(cd "$(dirname "$0")" && pwd)
cd "$B/../.."
export PATH=$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:/opt/homebrew/opt/rustup/bin:$PATH CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$PWD/target-breaks}
run() {
  # (the progress dot of the first test that finishes can precede the second count line; "panicked" outside the case tests: a unit test)
  { cargo test --profile check-fast -q -p wuica --test model_r16 -- --nocapture 2>&1 | grep -oE '(one parameter|boundaries)[^,]*, [0-9]+ failures'
    cargo test --profile check-fast -q -p wuica-core --lib canonical -- --nocapture 2>&1 | grep -oE '[0-9]+ cases.*, [0-9]+ failures|error(\[|:).*|test result: .*' | sed 's/, [0-9]* loads.*before)//; s/ [0-9]* ignored.*//'
  } | tr '\n' ' '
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
