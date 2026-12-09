#!/usr/bin/env bash
# The API server's side of scripts/release.sh: what runs on the VM (wuica-api). scripts/release.sh sends this file over ssh
# and runs it there with bash, one command at a time:
#
#   ssh wuica-api bash -s -- check                      < scripts/release-vm.sh   (reads only)
#   ssh wuica-api bash -s -- install TGZ SHA256 VERSION < scripts/release-vm.sh   (/opt/wuica.new, tested on port 18787)
#   ssh wuica-api bash -s -- switch VERSION EPOCH       < scripts/release-vm.sh   (the switch and the restart)
#   bash scripts/release-vm.sh --print install|switch ...                          (prints the commands; runs nothing)
#
# check    reads only: node, curl, sha256sum, the service user, the service (active, ExecStart with /usr/bin/node), /opt/wuica,
#          no /opt/wuica.new left over, port 18787 free, free space, the version that runs.
# install  checks the bundle's sha256, unpacks it to /opt/wuica.new (root:root, a+rX), starts it once as the service user on
#          127.0.0.1:18787 (one worker) and checks /healthz, /api/version (wuica and server are VERSION) and one analyze, then
#          stops that process. Production is not touched. On failure /opt/wuica.new stays for inspection; remove it with
#          `sudo rm -rf /opt/wuica.new` before the next run.
# switch   mv /opt/wuica /opt/wuica.old-EPOCH, mv /opt/wuica.new /opt/wuica, systemctl restart wuica-api, and checks
#          /healthz and /api/version on 127.0.0.1:8787. Old installs are kept as /opt/wuica.old-<epoch>; nothing is
#          deleted. The systemd unit is not touched.
# Exit status: 0 done, 1 failed, 2 usage. Everything is in functions and stdin is /dev/null from the start, so no command
# can read the rest of the script from ssh's standard input.
set -uo pipefail

APP=/opt/wuica
NEW=/opt/wuica.new
NODE=/usr/bin/node
SERVICE=wuica-api
USER_=wuica
PORT=8787
TEST_PORT=18787
HEX=4801d84801c349ffcf75f5   # add rax, rbx; add rbx, rax; dec r15; jnz: 2.00 cycles per iteration on SKL

PRINT=0
say() { echo "release-vm: $*"; }
die() { echo "release-vm: FAILED: $*" >&2; exit 1; }
# a command that changes the VM: printed with --print, else echoed and run (its status is returned)
run() { if [ "$PRINT" = 1 ]; then echo "  $*"; return 0; fi; echo "+ $*"; "$@"; }
# a check that needs the VM: described with --print
note() { if [ "$PRINT" = 1 ]; then echo "  # $*"; fi; }

# GET URL into $body; no status through a pipe
get() { body="$(curl -fsS --max-time 20 "$1")"; }

# the JSON checks, with the VM's node
json_check() { # JSON EXPRESSION(of j) ARG
  "$NODE" -e 'let j; try { j = JSON.parse(process.argv[1]); } catch { process.exit(1); } const v = process.argv[3]; process.exit(eval(process.argv[2]) ? 0 : 1);' "$1" "$2" "${3:-}"
}

# /healthz, /api/version (wuica and server: VERSION) and, with "analyze", one analyze, on BASE; polls for SECONDS until healthz
check_server() { # BASE VERSION SECONDS [analyze]
  local base=$1 version=$2 secs=$3 what=${4:-} t=0 body=
  if [ "$PRINT" = 1 ]; then
    echo "  curl -fsS $base/healthz              # until {\"ok\":true}, at most $secs s"
    echo "  curl -fsS $base/api/version          # wuica and server: $version"
    [ "$what" = analyze ] && echo "  curl -fsS -X POST $base/api/analyze/SKL -H 'Content-Type: application/json' -d '{\"hex\":\"$HEX\"}'   # code 0, tp 2"
    return 0
  fi
  while :; do
    if get "$base/healthz" && json_check "$body" 'j.ok === true'; then break; fi
    t=$((t + 1)); [ "$t" -ge "$secs" ] && { say "$base/healthz: not ok after $secs s (${body:-no answer})"; return 1; }
    sleep 1
  done
  say "$base/healthz: $body"
  get "$base/api/version" || { say "$base/api/version: no answer"; return 1; }
  json_check "$body" 'j.wuica === v && j.server === v' "$version" || { say "$base/api/version: ${body:0:200} (expected $version)"; return 1; }
  say "$base/api/version: wuica and server $version"
  if [ "$what" = analyze ]; then
    body="$(curl -fsS --max-time 60 -X POST "$base/api/analyze/SKL" -H 'Content-Type: application/json' -d "{\"hex\":\"$HEX\"}")" || { say "$base/api/analyze/SKL: failed"; return 1; }
    json_check "$body" 'j.code === 0 && j.tp === 2' || { say "$base/api/analyze/SKL: ${body:0:200} (expected code 0, tp 2)"; return 1; }
    say "$base/api/analyze/SKL: 2.00 cycles per iteration"
  fi
}

port_free() { [ -z "$(ss -ltnH "sport = :$1")" ]; }

cmd_check() {
  local fail=0 v=
  for t in curl sha256sum ss sudo systemctl tar; do command -v "$t" >/dev/null || { say "$t: not found"; fail=1; }; done
  [ -x "$NODE" ] || { say "$NODE: not found"; fail=1; }
  v="$("$NODE" --version 2>/dev/null)"; case "$v" in v2[2-9].*|v[3-9][0-9].*) say "node $v" ;; *) say "node $v: the server needs 22 or later"; fail=1 ;; esac
  sudo -n true || { say "sudo -n true failed: sudo needs a password here"; fail=1; }
  id "$USER_" >/dev/null 2>&1 || { say "no user $USER_"; fail=1; }
  systemctl is-active --quiet "$SERVICE" || { say "$SERVICE is not active"; fail=1; }
  case "$(systemctl show "$SERVICE" -p ExecStart --value 2>/dev/null)" in
    *"path=$NODE "*) ;;
    *) say "$SERVICE's ExecStart does not use $NODE, the node the bundle is tested with here"; fail=1 ;;
  esac
  [ -f "$APP/server/bin/wuica-server.js" ] || { say "$APP/server/bin/wuica-server.js: missing"; fail=1; }
  [ -e "$NEW" ] && { say "$NEW exists (left by an earlier run?): look at it, then sudo rm -rf $NEW"; fail=1; }
  port_free "$TEST_PORT" || { say "port $TEST_PORT is in use (the test server of an earlier run?)"; fail=1; }
  local kb; kb="$(df -Pk /opt | awk 'NR == 2 { print $4 }')"
  [ "${kb:-0}" -ge 1048576 ] || { say "less than 1 GB free under /opt"; fail=1; }
  local body=
  if get "http://127.0.0.1:$PORT/api/version"; then say "running: ${body:0:120}"; else say "http://127.0.0.1:$PORT/api/version: no answer"; fail=1; fi
  say "old installs kept: $(ls -d "$APP".old* 2>/dev/null | tr '\n' ' ')"
  [ "$fail" = 0 ] && say "check: ok"
  return "$fail"
}

TEST_PID=
stop_test_server() {
  [ -n "$TEST_PID" ] || return 0
  local pids t=0
  # the node process itself (sudo, without a terminal, does not pass on a signal sent from its own process group)
  pids="$(pgrep -u "$USER_" -f "^$NODE $NEW/server/bin/wuica-server.js\$" || true)"
  [ -n "$pids" ] && sudo kill $pids
  # (ps, not kill -0: the sudo process belongs to root)
  while ps -p "$TEST_PID" >/dev/null 2>&1; do
    t=$((t + 1))
    if [ "$t" -ge 30 ]; then pids="$(pgrep -u "$USER_" -f "^$NODE $NEW/server/bin/wuica-server.js\$" || true)"; [ -n "$pids" ] && sudo kill -KILL $pids; fi
    [ "$t" -ge 40 ] && break
    sleep 1
  done
  wait "$TEST_PID" 2>/dev/null
  TEST_PID=
  port_free "$TEST_PORT" || { say "port $TEST_PORT is still in use after the test"; return 1; }
  say "test server stopped"
}

cmd_install() { # TGZ SHA256 VERSION
  local tgz=$1 sum=$2 version=$3 link=
  note "refuse if $NEW exists, or port $TEST_PORT is in use"
  if [ "$PRINT" = 0 ]; then
    [ -e "$NEW" ] && die "$NEW exists (left by an earlier run?): look at it, then sudo rm -rf $NEW"
    port_free "$TEST_PORT" || die "port $TEST_PORT is in use"
    echo "$sum  $tgz" | sha256sum -c - || die "$tgz: not the bundle that was built (sha256)"
  else
    echo "  echo '$sum  $tgz' | sha256sum -c -"
  fi
  run sudo mkdir "$NEW" || die "mkdir $NEW"
  run sudo tar -xzf "$tgz" -C "$NEW" || die "unpacking $tgz"
  run sudo chown -R root:root "$NEW" || die "chown"
  run sudo chmod -R a+rX "$NEW" || die "chmod"
  note "$NEW/server/node_modules/wuica must be a link to ../../packages/wuica"
  if [ "$PRINT" = 0 ]; then
    link="$(readlink "$NEW/server/node_modules/wuica")"
    [ "$link" = ../../packages/wuica ] || die "$NEW/server/node_modules/wuica: a link to '$link', not ../../packages/wuica"
  fi
  # the new install, once, as the service user, on a spare port
  if [ "$PRINT" = 1 ]; then
    echo "  sudo -u $USER_ env WUICA_HOST=127.0.0.1 WUICA_PORT=$TEST_PORT WUICA_WORKERS=1 $NODE $NEW/server/bin/wuica-server.js &"
  else
    trap 'stop_test_server' EXIT
    echo "+ sudo -u $USER_ env WUICA_HOST=127.0.0.1 WUICA_PORT=$TEST_PORT WUICA_WORKERS=1 $NODE $NEW/server/bin/wuica-server.js &"
    (cd / && exec sudo -n -u "$USER_" env WUICA_HOST=127.0.0.1 WUICA_PORT="$TEST_PORT" WUICA_WORKERS=1 "$NODE" "$NEW/server/bin/wuica-server.js") </dev/null >"/tmp/wuica-release-test.$$.log" 2>&1 &
    TEST_PID=$!
  fi
  local st=0
  check_server "http://127.0.0.1:$TEST_PORT" "$version" 60 analyze || st=1
  if [ "$PRINT" = 1 ]; then echo "  sudo kill <the test server's node process>"; return 0; fi
  if [ "$st" != 0 ]; then say "the test server's output:"; tail -n 30 "/tmp/wuica-release-test.$$.log" | sed 's/^/  | /'; fi
  stop_test_server || st=1
  trap - EXIT
  rm -f "/tmp/wuica-release-test.$$.log"
  [ "$st" = 0 ] || die "the new install did not pass its test on port $TEST_PORT; production is unchanged; $NEW is left for inspection (remove: sudo rm -rf $NEW)"
  say "install: $NEW is ready (version $version); production is unchanged"
}

cmd_switch() { # VERSION EPOCH
  local version=$1 epoch=$2 old="$APP.old-$2"
  note "refuse unless $NEW/server/bin/wuica-server.js exists and $old does not"
  if [ "$PRINT" = 0 ]; then
    [ -f "$NEW/server/bin/wuica-server.js" ] || die "$NEW is not a tested install (run install first)"
    [ -e "$old" ] && die "$old exists already"
  fi
  run sudo mv "$APP" "$old" || die "mv $APP $old failed; production is unchanged"
  if ! run sudo mv "$NEW" "$APP"; then
    say "mv $NEW $APP failed: $APP is missing now; putting the old install back"
    run sudo mv "$old" "$APP" || die "putting $old back failed: $APP is MISSING; the service runs from memory until it restarts"
    die "the switch failed; the old install is back in $APP (the service was not restarted)"
  fi
  run sudo systemctl restart "$SERVICE" || die "systemctl restart $SERVICE failed (the new install is in $APP, the old one in $old)"
  check_server "http://127.0.0.1:$PORT" "$version" 60 || die "$SERVICE does not answer as $version after the restart (the new install is in $APP, the old one in $old)"
  if [ "$PRINT" = 0 ]; then systemctl is-active --quiet "$SERVICE" || die "$SERVICE is not active"; fi
  [ "$PRINT" = 1 ] || say "switch: $SERVICE runs $version from $APP; the previous install is $old"
}

main() {
  exec </dev/null
  [ "${1:-}" = --print ] && { PRINT=1; shift; }
  local cmd=${1:-}; shift || true
  local re_v='^[0-9]+\.[0-9]+\.[0-9]+$'
  case "$cmd" in
    check) [ $# -eq 0 ] && [ "$PRINT" = 0 ] || { echo "usage: release-vm.sh check" >&2; exit 2; }; cmd_check ;;
    install)
      [ $# -eq 3 ] && [[ $2 =~ ^[0-9a-f]{64}$ ]] && [[ $3 =~ $re_v ]] && [[ $1 =~ ^/tmp/[A-Za-z0-9._-]+\.tgz$ ]] \
        || { echo "usage: release-vm.sh [--print] install /tmp/NAME.tgz SHA256 VERSION" >&2; exit 2; }
      cmd_install "$@" ;;
    switch)
      [ $# -eq 2 ] && [[ $1 =~ $re_v ]] && [[ $2 =~ ^[0-9]{10}$ ]] || { echo "usage: release-vm.sh [--print] switch VERSION EPOCH" >&2; exit 2; }
      cmd_switch "$@" ;;
    *) echo "usage: release-vm.sh [--print] check|install|switch ..." >&2; exit 2 ;;
  esac
}
main "$@"; exit $?
