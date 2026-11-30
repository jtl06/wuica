#!/usr/bin/env bash
# Builds what is out of date and runs all test suites in parallel, with one summary table at the end (see docs/PORTING.md,
# "Checks"). The work is done by scripts/check.mjs; this wrapper sets up PATH and sccache, and runs the check on another
# host with --remote.
#
#   scripts/check.sh [quick|full] [--only PATTERN] [--jobs N] [--chrome-jobs N] [--serial-jobs N] [--all] [--no-skip] [--list] [--remote HOST]
#
#   quick (default)  subsets, about a minute: before every commit of work in progress
#   full             everything: before a push to main (CI then runs every suite)
#                    (both run only the suites whose inputs changed since their last pass in that mode; the others are
#                    reported as passed, "up to date")
#   --only PATTERN   only the suites whose name matches (a regular expression; --list shows the names)
#   --all            every suite, whether its inputs changed or not
#   --no-skip        every suite, untraced, and a skipped suite (no Chrome, or one that skipped itself) counts as failed:
#                    `full --no-skip` is what CI runs, and the gate before a release or a deploy
#   --remote HOST    copy the tree to /data/projects/wuica-remote on HOST and data/ and fixtures/generated/ to
#                    /data/projects/wuica-data (rsync; WUICA_REMOTE_DIR, WUICA_REMOTE_DATA for other folders), and run the
#                    check there under a perfq lease (shared); the WebAssembly module is built here and copied (the host
#                    needs no wasm32 target). CHROME, CI, WUICA_CHROME_JOBS and WUICA_TEST_* are passed on (on the check
#                    runner: CHROME=/data/projects/wuica-check/chrome/chrome)
#
# Logs: target/check/<suite>.log. Exit status 1 if a suite failed.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

# cargo: not on the default PATH on the development Mac; ~/.cargo/bin elsewhere
for d in "$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin" "$HOME/.cargo/bin"; do
  if [ -d "$d" ]; then PATH="$d:$PATH"; fi
done
export PATH
# a shared compiler cache, if installed (not required; WUICA_SCCACHE=0 to leave it out)
if [ -z "${RUSTC_WRAPPER:-}" ] && [ "${WUICA_SCCACHE:-1}" != 0 ] && command -v sccache >/dev/null 2>&1; then
  export RUSTC_WRAPPER="$(command -v sccache)"
fi

remote=""
args=()
while [ $# -gt 0 ]; do
  case "$1" in
    --remote) remote="${2:?--remote needs a host}"; shift 2 ;;
    --remote=*) remote="${1#--remote=}"; shift ;;
    *) args+=("$1"); shift ;;
  esac
done

if [ -z "$remote" ]; then
  exec node scripts/check.mjs ${args[@]+"${args[@]}"}
fi

# ---- remote: build the WebAssembly module here (if out of date), copy the tree and the generated files, run the check
# there under a lease. Project files on the lab machines live under /data (not /data/projects/wuica-check: that is the
# check runner's, scripts/check-remote.sh, and a copy with --delete there would remove it).
dir="${WUICA_REMOTE_DIR:-/data/projects/wuica-remote}"
data="${WUICA_REMOTE_DATA:-/data/projects/wuica-data}"
node scripts/check.mjs --wasm-only >/dev/null || { echo "check: building the WebAssembly module failed (target/check/build_wasm.log)" >&2; exit 1; }
echo "check: copying the tree to $remote:$dir and the generated files to $remote:$data"
ssh "$remote" "mkdir -p $(printf %q "$dir")/target/wasm32-unknown-unknown/release $(printf %q "$dir")/fixtures $(printf %q "$data")/fixtures"
# target dirs, dist/ and node_modules/ stay on the host; data/ and fixtures/generated/ are links to the copies in $data,
# which are made the same as this tree's (data/ and fixtures/generated/ here, followed through links)
rsync -a --delete \
  --exclude '/target*' --exclude 'node_modules' --exclude '.claude' --exclude '.git' --exclude '.DS_Store' \
  --exclude '/data' --exclude '/fixtures/generated' --exclude '/web/dist' --exclude '/packages/wuica/dist' \
  ./ "$remote:$dir/"
rsync -aL --delete --exclude '.DS_Store' data/ "$remote:$data/data/"
rsync -aL --delete --exclude '.DS_Store' fixtures/generated/ "$remote:$data/fixtures/generated/"
rsync -a target/wasm32-unknown-unknown/release/wuica_wasm.wasm "$remote:$dir/target/wasm32-unknown-unknown/release/"
ssh "$remote" "cd $(printf %q "$dir") && ln -sfn $(printf %q "$data/data") data && ln -sfn $(printf %q "$data/fixtures/generated") fixtures/generated"

quoted=""
for a in ${args[@]+"${args[@]}"}; do quoted+=" $(printf '%q' "$a")"; done
envs=""
for v in CHROME CI WUICA_CHROME_JOBS $(compgen -e | grep -E '^WUICA_TEST_[A-Z_]+$' || true); do
  if [ -n "${!v+x}" ]; then envs+=" $v=$(printf %q "${!v}")"; fi
done
echo "check: running on $remote under a perfq lease (waits while the host is busy)${envs:+, with$envs}"
exec "$HOME/perfq/perfq" ssh "$remote" --est 10m --mode shared -- "cd $(printf %q "$dir") && env$envs bash scripts/check.sh --no-wasm-build$quoted"
