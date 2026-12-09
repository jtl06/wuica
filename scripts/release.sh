#!/usr/bin/env bash
# The release of the site (wuica.jacen.li) and the API server (api.wuica.jacen.li, the VM wuica-api) in one run, in order,
# stopping at the first failure, and ending with the live smoke check (docs/PORTING.md, "Releases"; the API side:
# server/deploy/README.md, "Updating").
#
#   scripts/release.sh VERSION [--dry-run] [--site-only | --api-only] [--yes] [--keep-previous] [--gate-log FILE]
#                              [--root DIR (with --dry-run only)]
#
# Run it from a clean checkout of the release commit (HEAD = origin/main, CI green on it) with the generated files of its
# CI data asset (ci/data-asset.txt), on the Mac (macOS tar, the pinned cf CLI in web/node_modules, ssh to wuica-api).
#
# It refuses to start unless: the tree is clean; HEAD is origin/main after a fetch; scripts/check-version.mjs VERSION passes;
# the CI workflow passed for this commit on GitHub; the generated files match the asset's MANIFEST.txt; Chrome is found;
# (site) web/node_modules/.bin/cf is the version web/package-lock.json pins and is signed in; (API) ssh -o BatchMode=yes
# wuica-api works, sudo -n works there, and scripts/release-vm.sh check passes there (it only reads). In a real run it also
# refuses a side that is already VERSION (a second site deploy would take this build's files as the legacy files and drop the
# previous release's), and a --site-only/--api-only run whose other side is not VERSION yet.
#
# Steps (each logged to target/release/VERSION/<time>-<mode>/<step>.log, its exit status in <step>.status):
#   gate          CI=true WUICA_TEST_SCROLLBARS=15 scripts/check.sh full --no-skip (or --gate-log: the passed gate of an
#                 earlier run of this script on this commit)
#   beacon        node scripts/beacon-capture.mjs                                          (site)
#   legacy        scripts/fetch-legacy.sh RUN/legacy [--keep-previous]                     (site)
#   site-build    WUICA_LEGACY_DIR=RUN/legacy web/build.sh; the manifest lists the legacy files; web/dist's hash is kept
#   package       packages/wuica: ./build.sh, npm ci, npm test; server: npm ci, npm test    (API)
#   bundle        the API bundle: staged, npm ci --omit=dev --ignore-scripts in server/, packed with COPYFILE_DISABLE=1
#                 tar --no-xattrs --no-mac-metadata, checked (scripts/release-tools.mjs verify-bundle)  (API)
#   bundle-test   the bundle unpacked and started here on a free port: scripts/smoke-live.sh VERSION --no-site --api ...
#   cf-dry-run    (cd web && ./node_modules/.bin/cf deploy ./dist --dry-run)                (site)
#   dist-unchanged  web/dist still has the hash it had after site-build, and lists the legacy files    (site)
#   then, in a real run, after a confirmation (unless --yes), the changing steps:
#   site-deploy   (cd web && ./node_modules/.bin/cf deploy ./dist), after the same check of web/dist (dist-check); then the
#                 live manifest.json must be the new build (site-live)
#   api-copy      scp the bundle to wuica-api:/tmp/wuica-api-VERSION.tgz
#   api-install   scripts/release-vm.sh install: /opt/wuica.new, tested on 127.0.0.1:18787 (production unchanged)
#   api-switch    scripts/release-vm.sh switch: /opt/wuica -> /opt/wuica.old-<epoch>, /opt/wuica.new -> /opt/wuica,
#                 systemctl restart wuica-api, checked on 127.0.0.1:8787
#   api-public    /healthz and /api/version through https://api.wuica.jacen.li
#   smoke         scripts/smoke-live.sh VERSION (site and API)
# On a failure it says what state production is in and how to go back.
#
# --dry-run        everything that does not change production: the preflight, the builds and tests, the bundle and its local
#                  test, cf deploy --dry-run, the smoke check of what is live now (its own version); prints the changing
#                  commands it would run. Old installs, the unit and the tunnel on the VM are never touched.
# --site-only      only the site (the API is already VERSION); --api-only: only the API (the site is already VERSION)
# --yes            no confirmation prompt before the first changing command (the release is approved in chat; the prompt is
#                  a second guard)
# --keep-previous  passed to fetch-legacy.sh: also the live build's own legacy files (a release within a day or so of the last)
# --gate-log FILE  skip the gate if FILE is the gate.log of an earlier run of this script whose gate passed on this commit
#                  (gate.status 0, gate.commit = HEAD, gate.results.json: every suite run and passed, gate.wasm.sha256:
#                  the analyzer in target/ is still the one the gate tested)
# --root DIR       (with --dry-run only) the checkout to release from, when this script is newer than the release commit
#
# Left to the person: the version bump, the push to main and its CI, the 100,000-case fuzz run on the reference machine
# (docs/PORTING.md, "Differential fuzzer"), npm publish, tags. This script bumps, tags, pushes and publishes nothing.
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SITE_URL=https://wuica.jacen.li
API_URL=https://api.wuica.jacen.li
HOST=wuica-api
REPO=jtl06/wuica
WORKER=wuica
SSH=(ssh -o BatchMode=yes -o ConnectTimeout=15)
SCP=(scp -o BatchMode=yes -o ConnectTimeout=15)

usage() {
  echo "usage: scripts/release.sh VERSION [--dry-run] [--site-only | --api-only] [--yes] [--keep-previous] [--gate-log FILE] [--root DIR]" >&2
  echo "       (see the header of scripts/release.sh)" >&2
  exit 2
}

VERSION=""; DRY=0; SITE=1; API=1; YES=0; KEEP_PREVIOUS=0; GATE_LOG=""; ROOT_ARG=""; only=""
while [ $# -gt 0 ]; do
  case "$1" in
    --dry-run) DRY=1 ;;
    --site-only) [ -z "$only" ] || usage; only=site; API=0 ;;
    --api-only) [ -z "$only" ] || usage; only=api; SITE=0 ;;
    --yes) YES=1 ;;
    --keep-previous) KEEP_PREVIOUS=1 ;;
    --gate-log) [ $# -ge 2 ] || usage; GATE_LOG="$2"; shift ;;
    --root) [ $# -ge 2 ] || usage; ROOT_ARG="$2"; shift ;;
    -h|--help) sed -n '2,/^set -uo/p' "${BASH_SOURCE[0]}" | sed '$d; s/^# \{0,1\}//'; exit 0 ;;
    -*) echo "release: unknown option $1" >&2; usage ;;
    *) [ -z "$VERSION" ] || usage; VERSION="$1" ;;
  esac
  shift
done
[[ $VERSION =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "release: VERSION must be MAJOR.MINOR.PATCH (got '${VERSION}')" >&2; usage; }
if [ -n "$ROOT_ARG" ] && [ "$DRY" = 0 ]; then echo "release: --root is only for --dry-run" >&2; usage; fi
if [ "$KEEP_PREVIOUS" = 1 ] && [ "$SITE" = 0 ]; then echo "release: --keep-previous is for the site" >&2; usage; fi
if [ -n "$GATE_LOG" ] && [ "$(basename "$GATE_LOG")" != gate.log ]; then echo "release: --gate-log takes the gate.log of an earlier run of this script" >&2; usage; fi
ROOT="$(cd "${ROOT_ARG:-$HERE/..}" 2>/dev/null && pwd)" || { echo "release: no directory ${ROOT_ARG}" >&2; exit 2; }
[ -f "$ROOT/scripts/check.sh" ] && [ -f "$ROOT/web/build.sh" ] || { echo "release: $ROOT is not a wuica checkout" >&2; exit 2; }

TOOLS=(node "$HERE/release-tools.mjs")
VM_SCRIPT="$HERE/release-vm.sh"
CF="$ROOT/web/node_modules/.bin/cf"
WASM="$ROOT/target/wasm32-unknown-unknown/release/wuica_wasm.wasm"
MODE=release; [ "$DRY" = 1 ] && MODE=dry-run
RUN="$ROOT/target/release/$VERSION/$(date -u +%Y%m%dT%H%M%SZ)-$MODE"
mkdir -p "$RUN" || exit 1
LOG="$RUN/release.log"
TGZ="$RUN/bundle/wuica-api-$VERSION.tgz"
REMOTE_TGZ="/tmp/wuica-api-$VERSION.tgz"

say() { echo "$*"; echo "$*" >> "$LOG"; }

# ---- the state of production, for the report on a failure ------------------------------------------------------------
SITE_PHASE=none     # none | deploying | deployed
API_PHASE=none      # none | copied | installing | installed | switching | switched
CURRENT_STEP=""
SITE_PREV_ID=""     # the Worker version that served the site before the deploy
SITE_PREV_BUILD=""; SITE_LIVE_VERSION=""; API_LIVE_VERSION=""
EPOCH=""

site_rollback() {
  if [ -n "$SITE_PREV_ID" ]; then
    say "    (cd web && ./node_modules/.bin/cf workers deployments create --worker $WORKER --strategy percentage \\"
    say "       --versions '[{\"version_id\":\"$SITE_PREV_ID\",\"percentage\":100}]')"
    say "    (not tested by this script; or in the dashboard: Workers & Pages > $WORKER > Deployments, the one before)"
  else
    say "    the deployment before this one in: (cd web && ./node_modules/.bin/cf workers deployments list --worker $WORKER)"
  fi
  say "    the site before was version ${SITE_LIVE_VERSION:-?}, build ${SITE_PREV_BUILD:-?}"
}
api_rollback() {
  say "    ssh $HOST 'sudo mv /opt/wuica /opt/wuica.failed-\$(date +%s) && sudo mv /opt/wuica.old-$EPOCH /opt/wuica && sudo systemctl restart wuica-api'"
  say "    then: curl -s $API_URL/api/version   (version ${API_LIVE_VERSION:-?} again)"
}
report_state() {
  say ""
  if [ "$DRY" = 1 ]; then say "Production: unchanged (dry run)."; return; fi
  case "$SITE_PHASE/$API_PHASE" in
    none/none|none/copied)
      say "Production: nothing deployed (site ${SITE_LIVE_VERSION:-?}, API ${API_LIVE_VERSION:-?} as before)."
      [ "$API_PHASE" = copied ] && say "  (the bundle is in $HOST:$REMOTE_TGZ; harmless)" ;;
    none/installing|none/installed)
      say "Production: nothing deployed (site ${SITE_LIVE_VERSION:-?}, API ${API_LIVE_VERSION:-?} as before)."
      say "  /opt/wuica.new on $HOST is left for inspection; before the next run: ssh $HOST sudo rm -rf /opt/wuica.new" ;;
  esac
  case "$SITE_PHASE" in
    deploying)
      say "Site: the deploy did not finish; the live build may be the old one or the new one. Check:"
      say "    node scripts/release-tools.mjs site-build $SITE_URL   (old ${SITE_PREV_BUILD:-?}, new $(cat "$RUN/site-build-id" 2>/dev/null || echo ?))"
      say "  To go back to the previous site version:"; site_rollback ;;
    deployed)
      if [ "$API" = 1 ] && [ "$API_PHASE" != switching ] && [ "$API_PHASE" != switched ]; then
        say "Production: the site is deployed ($VERSION), the API is not (still ${API_LIVE_VERSION:-?})."
        [ "$API_PHASE" = installing ] || [ "$API_PHASE" = installed ] && say "  /opt/wuica.new on $HOST is left for inspection; before the next run: ssh $HOST sudo rm -rf /opt/wuica.new"
        say "  To finish: fix the cause, then scripts/release.sh $VERSION --api-only"
      else
        say "Site: deployed ($VERSION)."
      fi
      say "  To go back to the previous site version:"; site_rollback ;;
  esac
  case "$API_PHASE" in
    switching)
      say "API: the switch on $HOST did not finish (see api-switch.log). Look at the state first:"
      say "    ssh $HOST 'ls -ld /opt/wuica /opt/wuica.new /opt/wuica.old-$EPOCH; systemctl status wuica-api --no-pager | head -5'"
      say "  If /opt/wuica is the new install and /opt/wuica.old-$EPOCH the old one, to go back:"; api_rollback
      say "  If /opt/wuica is missing: ssh $HOST 'sudo mv /opt/wuica.old-$EPOCH /opt/wuica && sudo systemctl restart wuica-api'" ;;
    switched)
      say "API: deployed ($VERSION); the previous install is /opt/wuica.old-$EPOCH on $HOST. To go back:"; api_rollback ;;
  esac
  if [ "$CURRENT_STEP" = smoke ]; then say "Both sides are deployed; the live smoke check failed (smoke.log)."; fi
}

fail() { # what failed
  say ""
  say "FAILED: $1"
  report_state
  say "Logs: $RUN"
  exit 1
}
trap 'say ""; say "interrupted during ${CURRENT_STEP:-the preflight}"; report_state; say "Logs: $RUN"; exit 130' INT TERM

# run_step NAME DESCRIPTION COMMAND...: the command's output and its commands (set -x) to RUN/NAME.log, its exit status to RUN/NAME.status (read
# directly, never through a pipe); stops the release on a failure
run_step() {
  local name=$1 desc=$2 st t0
  shift 2
  CURRENT_STEP=$name
  say ""
  say "== $name: $desc"
  printf '# %s: %s\n' "$name" "$desc" > "$RUN/$name.log"
  t0=$SECONDS
  # (the commands of the step are traced into its log: set -x; the status is the subshell's, not a pipe's)
  ( set -x; "$@" ) >> "$RUN/$name.log" 2>&1 < /dev/null
  st=$?
  echo "$st" > "$RUN/$name.status"
  say "   exit $st, $((SECONDS - t0)) s; log: $RUN/$name.log"
  if [ "$st" != 0 ]; then
    tail -n 30 "$RUN/$name.log" | sed 's/^/   | /'
    fail "$name (exit $st)"
  fi
}

# ---- preflight --------------------------------------------------------------------------------------------------------
REFUSED=0
refuse() { say "  REFUSED: $1"; say "    -> $2"; REFUSED=$((REFUSED + 1)); }
ok() { say "  ok: $*"; }
note() { say "  note: $*"; }
PRE="$RUN/preflight.log"

check_data_asset() {
  local asset="$ROOT/ci/data-asset.txt" tag file sum cache got f n extra=""
  tag="$(sed -n 's/^tag=//p' "$asset")"; file="$(sed -n 's/^file=//p' "$asset")"; sum="$(sed -n 's/^sha256=//p' "$asset")"
  [ -n "$tag" ] && [ -n "$file" ] && [ -n "$sum" ] || { refuse "ci/data-asset.txt has no tag, file or sha256" "restore ci/data-asset.txt"; return; }
  cache="$ROOT/target/release/data-asset/$tag"
  if [ ! -f "$cache/MANIFEST.txt" ] || [ "$(cat "$cache/asset.sha256" 2>/dev/null)" != "$sum" ]; then
    rm -rf "$cache.tmp" && mkdir -p "$cache.tmp"
    echo "$ gh release download $tag --repo $REPO --pattern $file" >> "$PRE"
    if ! gh release download "$tag" --repo "$REPO" --pattern "$file" --dir "$cache.tmp" >> "$PRE" 2>&1; then
      refuse "could not download the CI data asset $tag ($PRE)" "check gh auth status and the release $tag"; rm -rf "$cache.tmp"; return
    fi
    got="$(shasum -a 256 "$cache.tmp/$file" | cut -d' ' -f1)"
    if [ "$got" != "$sum" ]; then refuse "the asset $tag/$file has sha256 $got, ci/data-asset.txt says $sum" "find out why the release asset changed"; rm -rf "$cache.tmp"; return; fi
    if ! tar -xJf "$cache.tmp/$file" -C "$cache.tmp" MANIFEST.txt >> "$PRE" 2>&1; then refuse "no MANIFEST.txt in the asset $tag" "see $PRE"; rm -rf "$cache.tmp"; return; fi
    mkdir -p "$cache" && mv "$cache.tmp/MANIFEST.txt" "$cache/MANIFEST.txt" && echo "$sum" > "$cache/asset.sha256"
    rm -rf "$cache.tmp"
  fi
  echo "$ (cd $ROOT && shasum -a 256 -c --quiet $cache/MANIFEST.txt)" >> "$PRE"
  if ! (cd "$ROOT" && shasum -a 256 -c --quiet "$cache/MANIFEST.txt") >> "$PRE" 2>&1; then
    refuse "the generated files differ from the CI data asset $tag (see $PRE)" "put the asset's files in place (ci/fetch-data-asset.sh in a fresh checkout, or link data/ and fixtures/generated/ to a checkout that has them)"
    return
  fi
  # the builds take every table in data/arch: none may be there that the asset does not have
  for f in "$ROOT"/data/arch/*.json; do
    grep -q "  data/arch/$(basename "$f")\$" "$cache/MANIFEST.txt" || extra="$extra $(basename "$f")"
  done
  [ -z "$extra" ] || { refuse "data/arch has tables the asset $tag does not have:$extra" "remove them"; return; }
  TABLES="$("${TOOLS[@]}" asset-tables "$cache/MANIFEST.txt")" || { refuse "the asset $tag lists no tables" "see $cache/MANIFEST.txt"; return; }
  ok "the generated files are those of the CI data asset $tag ($(grep -c . "$cache/MANIFEST.txt") files, $TABLES tables)"
}

preflight() {
  local t head origin out
  say "Preflight ($MODE of $VERSION: $( [ "$SITE" = 1 ] && echo site)$( [ "$SITE" = 1 ] && [ "$API" = 1 ] && echo ' and ')$( [ "$API" = 1 ] && echo API); checkout $ROOT)"
  : > "$PRE"
  for t in node npm git gh shasum tar; do command -v "$t" >/dev/null || refuse "$t is not on the PATH" "install it"; done
  if [ "$API" = 1 ]; then
    for t in ssh scp; do command -v "$t" >/dev/null || refuse "$t is not on the PATH" "install it"; done
    case "$(tar --version 2>/dev/null)" in *bsdtar*) ;; *) refuse "tar is not macOS's bsdtar (the bundle is packed with --no-mac-metadata)" "run on the Mac, with /usr/bin/tar first on the PATH" ;; esac
  fi
  # the tree
  out="$(git -C "$ROOT" status --porcelain 2>&1)"
  if [ -n "$out" ]; then refuse "the tree is not clean: $(echo "$out" | head -3 | tr '\n' ' ')" "commit, stash or remove the changes (git status)"; else ok "the tree is clean"; fi
  echo "$ git fetch origin main" >> "$PRE"
  if git -C "$ROOT" fetch --quiet origin main >> "$PRE" 2>&1; then
    head="$(git -C "$ROOT" rev-parse HEAD)"; origin="$(git -C "$ROOT" rev-parse refs/remotes/origin/main)"
    if [ "$head" = "$origin" ]; then ok "HEAD is origin/main ($head)"; else refuse "HEAD $head is not origin/main $origin" "release from the commit on main: git checkout origin/main (push it first, and wait for CI)"; fi
  else
    refuse "git fetch origin main failed ($PRE)" "check the network and the remote"
  fi
  HEAD_SHA="$(git -C "$ROOT" rev-parse HEAD)"
  echo "$ node scripts/check-version.mjs $VERSION" >> "$PRE"
  if (cd "$ROOT" && node scripts/check-version.mjs "$VERSION") >> "$PRE" 2>&1; then ok "version $VERSION in all places (scripts/check-version.mjs)"; else refuse "scripts/check-version.mjs $VERSION failed ($PRE)" "bump every place to $VERSION, commit, push, wait for CI"; fi
  # CI on GitHub for this exact commit
  echo "$ gh run list --repo $REPO --commit $HEAD_SHA --workflow CI" >> "$PRE"
  if out="$(gh run list --repo "$REPO" --commit "$HEAD_SHA" --workflow CI --limit 50 --json status,conclusion,headSha,url 2>> "$PRE")"; then
    if t="$("${TOOLS[@]}" ci-green "$HEAD_SHA" <<< "$out")"; then ok "$t"; else refuse "$t" "wait for CI on this commit to pass (gh run list --repo $REPO --commit $HEAD_SHA), or fix it"; fi
  else
    refuse "gh run list failed ($PRE)" "check gh auth status"
  fi
  check_data_asset
  if (cd "$ROOT" && node -e "import('./tests-js/chrome.mjs').then((m) => { const c = m.findChrome(); process.exit(c && require('fs').existsSync(c) ? 0 : 1); })") >> "$PRE" 2>&1; then ok "Chrome found (beacon-capture, smoke-live)"; else refuse "no Chrome found (or CHROME names no file)" "install Chrome or set CHROME to its executable"; fi
  # the site: the pinned cf CLI, signed in
  if [ "$SITE" = 1 ]; then
    local want have
    want="$(node -e "console.log(require(process.argv[1]).packages['node_modules/cf'].version)" "$ROOT/web/package-lock.json" 2>> "$PRE")"
    if [ ! -x "$CF" ]; then
      refuse "the project's cf CLI is not installed (web/node_modules/.bin/cf; the cf on the PATH cannot deploy a directory)" "(cd web && npm ci)"
    else
      have="$(cd "$ROOT/web" && "$CF" --version 2>> "$PRE")"
      if [ -z "$want" ] || [ "$have" != "$want" ]; then refuse "web/node_modules/.bin/cf is ${have:-?}, web/package-lock.json pins ${want:-?}" "(cd web && npm ci)"
      else
        ok "cf $have (web/node_modules/.bin/cf, as web/package-lock.json pins)"
        # signed in: only the verdict is printed (the output names the account)
        out="$(cd "$ROOT/web" && "$CF" auth whoami --json 2>/dev/null)"
        if t="$("${TOOLS[@]}" cf-signed-in <<< "$out")"; then ok "cf: $t"; else refuse "cf: $t" "(cd web && ./node_modules/.bin/cf auth login)"; fi
        out="$(cd "$ROOT/web" && "$CF" workers deployments list --worker "$WORKER" 2>/dev/null)"
        if t="$("${TOOLS[@]}" cf-live-version-id <<< "$out")"; then SITE_PREV_ID="${t%% *}"; ok "the site's Worker version now: $t (the rollback target)"; else refuse "could not read the site's current Worker deployment" "(cd web && ./node_modules/.bin/cf workers deployments list --worker $WORKER)"; fi
      fi
    fi
  fi
  # the API server: ssh, sudo, and the VM's own check (reads only)
  if [ "$API" = 1 ]; then
    echo "$ ${SSH[*]} $HOST true" >> "$PRE"
    if "${SSH[@]}" "$HOST" true >> "$PRE" 2>&1; then
      ok "ssh $HOST"
      echo "$ ${SSH[*]} $HOST bash -s -- check < scripts/release-vm.sh" >> "$PRE"
      if "${SSH[@]}" "$HOST" sudo -n true >> "$PRE" 2>&1; then ok "sudo -n on $HOST"; else refuse "sudo -n true fails on $HOST" "sudo on $HOST must work without a password for this user"; fi
      if "${SSH[@]}" "$HOST" bash -s -- check < "$VM_SCRIPT" > "$RUN/vm-check.log" 2>&1; then ok "$HOST: release-vm.sh check ($RUN/vm-check.log)"
      else refuse "$HOST: release-vm.sh check failed: $(grep -v '^release-vm: \(node\|running\|old\)' "$RUN/vm-check.log" | head -3 | tr '\n' ' ')" "see $RUN/vm-check.log"; fi
    else
      refuse "ssh -o BatchMode=yes $HOST true failed ($PRE)" "check ~/.ssh/config and the key agent (ssh $HOST)"
    fi
  fi
  # what is live now
  SITE_LIVE_VERSION="$("${TOOLS[@]}" site-version "$SITE_URL" 2>> "$PRE")" || SITE_LIVE_VERSION=""
  SITE_PREV_BUILD="$("${TOOLS[@]}" site-build "$SITE_URL" 2>> "$PRE")" || SITE_PREV_BUILD=""
  out="$("${TOOLS[@]}" api-version "$API_URL" 2>> "$PRE")" || out=""
  case "$out" in "$VERSION $VERSION") API_LIVE_VERSION=$VERSION ;; *" "*) API_LIVE_VERSION="${out%% *}"; [ "$out" = "$API_LIVE_VERSION $API_LIVE_VERSION" ] || API_LIVE_VERSION="$out (wuica, server)" ;; *) API_LIVE_VERSION="" ;; esac
  say "  live: site ${SITE_LIVE_VERSION:-unknown} (build ${SITE_PREV_BUILD:-unknown}), API ${API_LIVE_VERSION:-unknown}"
  livecheck() { # condition-holds message advice
    if [ "$1" = 1 ]; then if [ "$DRY" = 1 ]; then note "$2 (a real run would refuse: $3)"; else refuse "$2" "$3"; fi; fi
  }
  [ -n "$SITE_LIVE_VERSION" ] || refuse "could not read the live site's version ($PRE)" "check $SITE_URL"
  [ -n "$API_LIVE_VERSION" ] || refuse "could not read the live API's version ($PRE)" "check $API_URL/api/version"
  if [ -n "$SITE_LIVE_VERSION" ] && [ -n "$API_LIVE_VERSION" ]; then
    livecheck "$([ "$SITE" = 1 ] && [ "$SITE_LIVE_VERSION" = "$VERSION" ] && echo 1)" "the live site is already $VERSION; a second deploy would take this build's own files as the legacy files and drop those of the release before" "release the API alone with --api-only, or deploy the site by hand"
    livecheck "$([ "$API" = 1 ] && [ "$API_LIVE_VERSION" = "$VERSION" ] && echo 1)" "the live API is already $VERSION" "release the site alone with --site-only"
    livecheck "$([ "$only" = site ] && [ "$API_LIVE_VERSION" != "$VERSION" ] && echo 1)" "--site-only, but the live API is ${API_LIVE_VERSION}, not $VERSION" "release both (no --site-only)"
    livecheck "$([ "$only" = api ] && [ "$SITE_LIVE_VERSION" != "$VERSION" ] && echo 1)" "--api-only, but the live site is ${SITE_LIVE_VERSION}, not $VERSION" "release both (no --api-only)"
  fi
  # an earlier gate
  if [ -n "$GATE_LOG" ]; then
    if t="$("${TOOLS[@]}" gate-record "$(cd "$(dirname "$GATE_LOG")" 2>/dev/null && pwd)" "$HEAD_SHA" "$WASM")"; then ok "the gate of $(dirname "$GATE_LOG") passed on $HEAD_SHA with the analyzer in the tree now: it is not run again"
    else refuse "--gate-log $GATE_LOG: $(echo "$t" | head -2 | tr '\n' ' ')" "run without --gate-log (the gate runs here)"; fi
  fi
  if [ "$REFUSED" -gt 0 ]; then
    say ""; say "Refused to start: $REFUSED problems (above). Nothing was built or changed. Logs: $RUN"; exit 1
  fi
}

# ---- the steps (each a subshell: a cd or set -e inside stays there) -----------------------------------------------------
step_gate() ( cd "$ROOT" && env CI=true WUICA_TEST_SCROLLBARS=15 "$ROOT/scripts/check.sh" full --no-skip )
gate() {
  if [ -n "$GATE_LOG" ]; then
    CURRENT_STEP=gate
    say ""; say "== gate: accepted the passed gate of $(dirname "$GATE_LOG") (commit $HEAD_SHA)"
    echo "$(cd "$(dirname "$GATE_LOG")" && pwd)" > "$RUN/gate.accepted"
    return
  fi
  echo "$HEAD_SHA" > "$RUN/gate.commit"
  CURRENT_STEP=gate
  # (gate.results.json is copied whatever the result, for the record; run_step stops on a failure)
  say ""; say "== gate: CI=true WUICA_TEST_SCROLLBARS=15 scripts/check.sh full --no-skip (every suite; several minutes)"
  printf '$ %s\n' "env CI=true WUICA_TEST_SCROLLBARS=15 $ROOT/scripts/check.sh full --no-skip" > "$RUN/gate.log"
  local st t0=$SECONDS
  step_gate >> "$RUN/gate.log" 2>&1 < /dev/null
  st=$?
  echo "$st" > "$RUN/gate.status"
  cp "$ROOT/target/check/results.json" "$RUN/gate.results.json" 2>/dev/null
  # (the analyzer the gate built and tested: --gate-log accepts this record only with the same file in the tree)
  shasum -a 256 "$WASM" 2>/dev/null | cut -d' ' -f1 > "$RUN/gate.wasm.sha256"
  say "   exit $st, $((SECONDS - t0)) s; log: $RUN/gate.log"
  if [ "$st" != 0 ]; then tail -n 30 "$RUN/gate.log" | sed 's/^/   | /'; fail "gate (exit $st)"; fi
  say "   $(grep -E '^check full: ' "$RUN/gate.log" | tail -1)"
}

step_beacon() ( cd "$ROOT" && node scripts/beacon-capture.mjs )
step_legacy() (
  cd "$ROOT" || exit 1
  rm -rf "$RUN/legacy"
  if [ "$KEEP_PREVIOUS" = 1 ]; then scripts/fetch-legacy.sh "$RUN/legacy" --keep-previous; else scripts/fetch-legacy.sh "$RUN/legacy"; fi
)
step_site_build() (
  set -e
  cd "$ROOT"
  env WUICA_LEGACY_DIR="$RUN/legacy" web/build.sh
  node "$HERE/release-tools.mjs" dist-legacy web/dist "$RUN/legacy/legacy.json"
  node -e "console.log(require(process.argv[1]).version)" "$ROOT/web/dist/manifest.json" > "$RUN/site-build-id"
  node "$HERE/release-tools.mjs" tree-hash web/dist > "$RUN/site-dist.sha256"
  echo "web/dist: build $(cat "$RUN/site-build-id"), tree hash $(cat "$RUN/site-dist.sha256")"
)
step_package() (
  set -e
  cd "$ROOT/packages/wuica"
  ./build.sh
  npm ci --no-audit --no-fund
  npm test
  cd "$ROOT/server"
  npm ci --no-audit --no-fund
  npm test
)
step_bundle() (
  set -e
  local_stage="$RUN/bundle/stage"
  rm -rf "$RUN/bundle"; mkdir -p "$local_stage/packages/wuica" "$local_stage/server"
  for i in package.json package-lock.json lib bin dist index.d.ts LICENSE licenses README.md; do cp -R "$ROOT/packages/wuica/$i" "$local_stage/packages/wuica/"; done
  for i in package.json package-lock.json lib bin deploy; do cp -R "$ROOT/server/$i" "$local_stage/server/"; done
  find "$local_stage" -name .DS_Store -type f -delete
  # the server's production dependencies, installed here (the VM has node but no npm; no native modules): the package
  # becomes the link server/node_modules/wuica -> ../../packages/wuica
  (cd "$local_stage/server" && npm ci --omit=dev --ignore-scripts --no-audit --no-fund)
  # (macOS tar adds extended attributes and ._* files without these)
  (cd "$local_stage" && COPYFILE_DISABLE=1 tar --no-xattrs --no-mac-metadata -czf "$TGZ" packages server)
  shasum -a 256 "$TGZ" | cut -d' ' -f1 > "$TGZ.sha256"
  echo "$TGZ: $(wc -c < "$TGZ" | tr -d ' ') bytes, sha256 $(cat "$TGZ.sha256")"
  site=()
  [ "$SITE" = 1 ] && site=(--site-manifest "$ROOT/web/dist/manifest.json")
  node "$HERE/release-tools.mjs" verify-bundle "$TGZ" --version "$VERSION" --tables "$TABLES" --wasm "$WASM" ${site[@]+"${site[@]}"}
)
step_bundle_test() (
  set -e
  dir="$RUN/bundle/test"
  rm -rf "$dir"; mkdir -p "$dir"
  tar -xzf "$TGZ" -C "$dir"
  [ "$(readlink "$dir/server/node_modules/wuica")" = ../../packages/wuica ]
  port="$(node "$HERE/release-tools.mjs" free-port)"
  echo "starting the bundle's server on 127.0.0.1:$port (node $(node --version) here; the VM has its own)"
  (cd "$dir/server" && exec env NODE_ENV=production WUICA_HOST=127.0.0.1 WUICA_PORT="$port" WUICA_WORKERS=1 node bin/wuica-server.js) > "$RUN/bundle-server.log" 2>&1 &
  pid=$!
  trap 'kill $pid 2>/dev/null; wait $pid 2>/dev/null' EXIT
  node "$HERE/release-tools.mjs" wait-api "http://127.0.0.1:$port" "$VERSION" 60
  "$ROOT/scripts/smoke-live.sh" "$VERSION" --no-site --api "http://127.0.0.1:$port"
)
step_cf_dry_run() ( cd "$ROOT/web" && "$CF" deploy ./dist --dry-run )

step_live_smoke() (
  # what is live now, with its own version (a dry run: the release's VERSION is not live yet, or is the same)
  cd "$ROOT"
  if [ "$SITE_LIVE_VERSION" = "$API_LIVE_VERSION" ]; then scripts/smoke-live.sh "$SITE_LIVE_VERSION"
  else scripts/smoke-live.sh "$SITE_LIVE_VERSION" --no-api && scripts/smoke-live.sh "$API_LIVE_VERSION" --no-site; fi
)

step_dist_unchanged() (
  h="$(node "$HERE/release-tools.mjs" tree-hash "$ROOT/web/dist")"
  echo "web/dist: tree hash $h (after the build with the legacy files: $(cat "$RUN/site-dist.sha256"))"
  [ "$h" = "$(cat "$RUN/site-dist.sha256")" ] || { echo "web/dist changed since the build with the legacy files"; exit 1; }
  node "$HERE/release-tools.mjs" dist-legacy "$ROOT/web/dist" "$RUN/legacy/legacy.json"
)
step_site_deploy() ( cd "$ROOT/web" && "$CF" deploy ./dist )
step_site_wait() ( node "$HERE/release-tools.mjs" wait-site "$SITE_URL" "$(cat "$RUN/site-build-id")" 180 )
step_api_copy() ( "${SCP[@]}" "$TGZ" "$HOST:$REMOTE_TGZ" )
step_api_install() ( "${SSH[@]}" "$HOST" bash -s -- install "$REMOTE_TGZ" "$(cat "$TGZ.sha256")" "$VERSION" < "$VM_SCRIPT" )
step_api_switch() ( "${SSH[@]}" "$HOST" bash -s -- switch "$VERSION" "$EPOCH" < "$VM_SCRIPT" )
step_api_public() ( node "$HERE/release-tools.mjs" wait-api "$API_URL" "$VERSION" 90 )
step_smoke() ( cd "$ROOT" && scripts/smoke-live.sh "$VERSION" )

changing_commands() { # EPOCH (an example: the switch takes the time it runs)
  if [ "$SITE" = 1 ]; then
    say "  site-deploy:  (cd web && ./node_modules/.bin/cf deploy ./dist)"
    say "                then: node scripts/release-tools.mjs wait-site $SITE_URL $(cat "$RUN/site-build-id" 2>/dev/null) 180"
  fi
  if [ "$API" = 1 ]; then
    say "  api-copy:     ${SCP[*]} $TGZ $HOST:$REMOTE_TGZ"
    say "  api-install:  ${SSH[*]} $HOST bash -s -- install $REMOTE_TGZ $(cat "$TGZ.sha256" 2>/dev/null) $VERSION < scripts/release-vm.sh"
    say "                which runs on $HOST:"
    bash "$VM_SCRIPT" --print install "$REMOTE_TGZ" "$(cat "$TGZ.sha256" 2>/dev/null)" "$VERSION" 2>&1 | sed 's/^/              /' | tee -a "$LOG"
    say "  api-switch:   ${SSH[*]} $HOST bash -s -- switch $VERSION EPOCH < scripts/release-vm.sh   (EPOCH: date +%s when it runs, e.g. $1)"
    say "                which runs on $HOST:"
    bash "$VM_SCRIPT" --print switch "$VERSION" "$1" 2>&1 | sed 's/^/              /' | tee -a "$LOG"
    say "  api-public:   node scripts/release-tools.mjs wait-api $API_URL $VERSION 90"
  fi
  say "  smoke:        scripts/smoke-live.sh $VERSION"
}

# ---- the run ----------------------------------------------------------------------------------------------------------
say "wuica release $VERSION ($MODE), $(date -u +%Y-%m-%dT%H:%M:%SZ); logs: $RUN"
TABLES=""
preflight

gate
if [ "$SITE" = 1 ]; then
  run_step beacon "node scripts/beacon-capture.mjs (what the host's analytics script sends)" step_beacon
  run_step legacy "scripts/fetch-legacy.sh: the live build's engine files" step_legacy
  run_step site-build "WUICA_LEGACY_DIR=... web/build.sh (with the legacy files)" step_site_build
  say "   $(tail -n 1 "$RUN/site-build.log")"
fi
if [ "$API" = 1 ]; then
  run_step package "packages/wuica and server: build, npm ci, npm test" step_package
  run_step bundle "the API bundle: stage, npm ci --omit=dev, pack, check" step_bundle
  say "   $(grep -E 'bundle checks' "$RUN/bundle.log")"
  run_step bundle-test "the bundle's server, started here: smoke-live --no-site" step_bundle_test
  say "   $(grep -E 'checks, [0-9]+ failed' "$RUN/bundle-test.log" | tail -1)"
fi
if [ "$SITE" = 1 ]; then
  run_step cf-dry-run "cf deploy ./dist --dry-run (uploads nothing)" step_cf_dry_run
  # nothing since the build with the legacy files (the package, the bundle, cf) rebuilt web/dist
  run_step dist-unchanged "web/dist is still the build with the legacy files" step_dist_unchanged
fi

if [ "$DRY" = 1 ]; then
  run_step live-smoke "smoke-live of what is live now (site ${SITE_LIVE_VERSION}, API ${API_LIVE_VERSION}), reading only" step_live_smoke
  CURRENT_STEP=""
  say ""
  say "Dry run done: nothing in production was changed. A real run would now ask for confirmation (unless --yes) and run:"
  changing_commands "$(date +%s)"
  say ""
  say "Rollback targets now: site Worker version ${SITE_PREV_ID:-?} (build ${SITE_PREV_BUILD:-?}); API /opt/wuica.old-<epoch> after the switch."
  say "Logs: $RUN"
  exit 0
fi

# ---- the changing steps -----------------------------------------------------------------------------------------------
CURRENT_STEP=confirm
say ""
say "Everything is built and tested. Changing production now:"
changing_commands "$(date +%s)"
if [ "$YES" = 0 ]; then
  if ! ( : < /dev/tty ) 2>/dev/null; then fail "no terminal for the confirmation (run with --yes once the release is approved)"; fi
  printf 'Type the version (%s) to release it to production: ' "$VERSION"
  read -r answer < /dev/tty || answer=""
  [ "$answer" = "$VERSION" ] || fail "not confirmed (typed '$answer')"
  say "confirmed"
fi
# nothing moved since the preflight
[ "$(git -C "$ROOT" rev-parse HEAD)" = "$HEAD_SHA" ] || fail "HEAD changed during the run"
out="$(git -C "$ROOT" status --porcelain 2>&1)"
[ -z "$out" ] || fail "the tree changed during the run: $(echo "$out" | head -3 | tr '\n' ' ')"

if [ "$SITE" = 1 ]; then
  out="$(cd "$ROOT/web" && "$CF" workers deployments list --worker "$WORKER" 2>/dev/null)"
  if t="$("${TOOLS[@]}" cf-live-version-id <<< "$out")"; then SITE_PREV_ID="${t%% *}"; say "the site's Worker version before the deploy: $t"; fi
  run_step dist-check "web/dist is still the build with the legacy files (just before the deploy)" step_dist_unchanged
  SITE_PHASE=deploying
  run_step site-deploy "cf deploy ./dist (the pinned CLI)" step_site_deploy
  SITE_PHASE=deployed
  run_step site-live "the live manifest.json is build $(cat "$RUN/site-build-id")" step_site_wait
fi
if [ "$API" = 1 ]; then
  run_step api-copy "scp the bundle to $HOST:$REMOTE_TGZ" step_api_copy
  API_PHASE=installing
  run_step api-install "$HOST: /opt/wuica.new, tested on 127.0.0.1:18787" step_api_install
  API_PHASE=installed
  EPOCH="$(date +%s)"
  API_PHASE=switching
  run_step api-switch "$HOST: /opt/wuica -> /opt/wuica.old-$EPOCH, /opt/wuica.new -> /opt/wuica, restart" step_api_switch
  API_PHASE=switched
  run_step api-public "$API_URL reports $VERSION" step_api_public
fi
run_step smoke "scripts/smoke-live.sh $VERSION" step_smoke
CURRENT_STEP=""
say ""
say "Released $VERSION: $( [ "$SITE" = 1 ] && echo "site build $(cat "$RUN/site-build-id") (before: Worker version ${SITE_PREV_ID:-?})")$( [ "$SITE" = 1 ] && [ "$API" = 1 ] && echo '; ')$( [ "$API" = 1 ] && echo "API on $HOST (before: /opt/wuica.old-$EPOCH)")."
say "Left to you: npm publish (if the package changed), the 100,000-case fuzz run if not done yet. Logs: $RUN"
