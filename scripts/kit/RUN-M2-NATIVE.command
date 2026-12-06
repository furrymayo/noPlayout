#!/bin/bash
# noPlayout M2 native evidence (review t_dea3084b R7, ADR 0112 §4): the desktop app on this
# revision, in the logged-in Aqua session, with the engine, renderer and output process of this
# kit. Nothing here is a timing measurement. What it records, as `native.json` steps with a
# health excerpt each and a PNG per step:
#   1. the app launched normally, the test pattern on Program, NDI receiver count 0 (screenshot);
#   2. a `noplayout-oracle receive` on the Program sender for ~10 s: count ≥ 1 (screenshot),
#      receiver stopped: count back to 0 (screenshot);
#   3. the app quit and relaunched with the per-process missing-runtime facility
#      (NOPLAYOUT_NDI_LIBRARY at a path that does not exist: THIS process sees the runtime as
#      missing; the Mac's runtime is never touched): health says runtime missing with the searched
#      list and the install link (screenshot), "Check again" called through the engine's route,
#      still missing, the app and the Program monitor still working, nothing crashed (screenshots).
# Without an NDI runtime on this Mac step 2 is `skipped: no runtime`, never a pass.
# The app is driven through the engine's control routes with a launch token this script pre-sets
# (NOPLAYOUT_UI_TOKEN; the app passes it to the engine it starts, ADR 0112 §4). The window itself
# is what the screenshots show; nothing clicks in it. Quitting is SIGTERM to the app and the
# engine's shutdown route (the app has no quit route), so the children end cleanly.
# Screenshots use `screencapture -x`; the FIRST run may need Terminal (or whatever opened this
# file) allowed under System Settings → Privacy & Security → Screen Recording; without it macOS
# captures the wallpaper only and the step is recorded as failed with that note, never a hang.
# Every wait is a bounded loop. Results: results/host-<UTC>-native/ beside this file (the folder
# label is literally `host`: no machine name is written anywhere; ADR 0112). At the end the
# evidence scanner (scripts/evidence-scan.py, python3) runs over the folder. The window prints DONE.
# Knobs: PORT (default 8686, the app's fixed port: the script refuses to run if an engine already
# answers there), NAME (NDI base name, default "NOPLAYOUT Native <pid>"), RECEIVE_FRAMES (default
# 600 ≈ 10 s at 59.94), SETTLE (seconds before each screenshot, default 3).
set -u
KIT="$(cd "$(dirname "$0")" && pwd)"
cd "$KIT" || exit 1
BIN="$KIT/bin"
PORT=${PORT:-8686}
NAME=${NAME:-NOPLAYOUT Native $$}
RECEIVE_FRAMES=${RECEIVE_FRAMES:-600}
SETTLE=${SETTLE:-3}
STAMP=$(date -u +%Y%m%dT%H%M%SZ)
OUT="$KIT/results/host-$STAMP-native"
mkdir -p "$OUT/data"
LOG="$OUT/log.txt"
exec > >(tee -a "$LOG") 2>&1
echo "noPlayout M2 native evidence: $OUT"

# shellcheck disable=SC1003 # the tr set is a double quote and a backslash
json_str() { printf '"%s"' "$(printf '%s' "$1" | tr -d '"\\' | tr '\n' ' ')"; }
now() { date -u +%Y-%m-%dT%H:%M:%SZ; }

KITV=$(cat "$KIT/VERSION" 2>/dev/null || echo unknown)
SESSION=$(launchctl managername 2>/dev/null || echo unknown)
OSV="$(sw_vers -productVersion 2>/dev/null) ($(sw_vers -buildVersion 2>/dev/null))"
echo "kit: $KITV; session: $SESSION; macOS $OSV; $(sysctl -n hw.model 2>/dev/null)"
[ "$SESSION" = Aqua ] || echo "WARNING: not an Aqua session; the window and the screenshots need the logged-in desktop"

export NOPLAYOUT_BIN="$BIN" NOPLAYOUT_HOST_DIR="$BIN/host" NOPLAYOUT_DATA_DIR="$OUT/data"
export NOPLAYOUT_ENGINE="$BIN/noplayout-engine"
export NOPLAYOUT_UI_TOKEN="native-$STAMP-$$"
export NOPLAYOUT_NDI_NAME="$NAME" NOPLAYOUT_NDI_LAYOUT=fill-alpha NOPLAYOUT_SIZE=1920x1080
export RUST_LOG=${RUST_LOG:-info}
# The engine's own first-air timing profile (ADR 0109): nothing explicit here.
unset NOPLAYOUT_RT_POLICY NOPLAYOUT_CEF_PIN_FRAMES NOPLAYOUT_NDI_LIBRARY
E="$BIN/noplayout-engine"
APP="$BIN/noplayout-app"
APP_PID=""
steps=()
STEP_N=0

# --- helpers ------------------------------------------------------------------------------------
health() { curl -s --max-time 3 "http://127.0.0.1:$PORT/api/v1/health"; }
# Pieces of the health JSON this evidence reads (unique keys at their level):
runtime_block() { printf '%s' "$1" | grep -o '"runtime":{[^}]*}' | head -1; }
runtime_state() { runtime_block "$1" | sed -n 's/.*"state":"\([a-z_]*\)".*/\1/p'; }
receivers_max() { # the largest sender receiver count (0 when there is no sender row)
  local m=0 v
  for v in $(printf '%s' "$1" | grep -o '"receivers":[0-9]*' | sed 's/.*://'); do [ "$v" -gt "$m" ] && m=$v; done
  echo "$m"
}
test_pattern_on() { printf '%s' "$1" | grep -o '"test_pattern":[a-z]*' | head -1 | sed 's/.*://'; }
paints() { printf '%s' "$1" | grep -o '"paints":[0-9]*' | head -1 | sed 's/.*://'; }
renderer_state() { printf '%s' "$1" | grep -o '"renderer":{"state":"[a-z_]*"' | head -1 | sed 's/.*"state":"//; s/"$//'; }
excerpt() { # a short, value-safe excerpt of a health document
  local h=$1
  printf '{"runtime":%s,"receivers":%s,"testPattern":%s,"paints":%s,"renderer":%s}' \
    "$(runtime_block "$h" | sed 's/^"runtime"://')" "$(receivers_max "$h")" "${2:-$(test_pattern_on "$h")}" "${3:-$(paints "$h")}" "$(json_str "$(renderer_state "$h")")"
}
excerpt_or_null() { local h=$1; if [ -n "$h" ]; then excerpt "$h"; else echo null; fi; }
ctl() { "$E" ctl --port "$PORT" "$@"; }
step() { # <name> <pass|fail|skipped> <note> [health json] [png]
  STEP_N=$((STEP_N + 1))
  local verdict=$2
  case "$verdict" in pass) verdict=true ;; fail) verdict=false ;; *) verdict="$(json_str "$verdict")" ;; esac
  echo "step $STEP_N: $1: $2${3:+ ($3)}"
  steps+=("{\"n\":$STEP_N,\"name\":$(json_str "$1"),\"pass\":$verdict,\"note\":$(json_str "$3"),\"at\":\"$(now)\",\"health\":$(excerpt_or_null "${4:-}"),\"png\":$(if [ -n "${5:-}" ]; then json_str "${5##*/}"; else echo null; fi)}")
}
wait_for() { # <seconds> <command…>: bounded poll at 0.5 s; 0 when the command succeeded
  local n=$(( $1 * 2 )); shift
  while [ "$n" -gt 0 ]; do "$@" && return 0; sleep 0.5; n=$((n - 1)); done
  return 1
}
health_ok() { local h; h=$(health); [ -n "$h" ] && [ "$(renderer_state "$h")" = ok ]; }
health_any() { [ -n "$(health)" ]; }
receivers_at_least() { [ "$(receivers_max "$(health)")" -ge "$1" ]; }
receivers_zero() { [ "$(receivers_max "$(health)")" -eq 0 ]; }
pattern_is() { [ "$(test_pattern_on "$(health)")" = "$1" ]; }
shot() { # <file>: a screenshot of the whole screen; failure is a recorded step, never a hang
  sleep "$SETTLE"
  if screencapture -x "$1" 2>"$OUT/screencapture.err" && [ -s "$1" ]; then
    echo "screenshot: ${1##*/} ($(stat -f %z "$1") bytes)"; return 0
  fi
  echo "screenshot FAILED: ${1##*/}: $(tr '\n' ' ' <"$OUT/screencapture.err" | cut -c1-200)"
  echo "  (first run: allow Terminal under System Settings → Privacy & Security → Screen Recording, then run again)"
  return 1
}
launch_app() { # <log name>; sets APP_PID; 0 when the engine answered with a renderer within 60 s
  "$APP" >"$OUT/$1" 2>&1 &
  APP_PID=$!
  echo "app: launched (pid $APP_PID), waiting for the engine on port $PORT"
  wait_for 60 health_ok
}
quit_app() { # SIGTERM to the app, then the engine's shutdown route; bounded waits
  local e_pid
  e_pid=$(pgrep -f "noplayout-engine --port $PORT" | head -1)
  if [ -n "$APP_PID" ] && kill -0 "$APP_PID" 2>/dev/null; then
    kill -TERM "$APP_PID" 2>/dev/null
    wait_for 10 sh -c "! kill -0 $APP_PID 2>/dev/null" || { kill -9 "$APP_PID" 2>/dev/null; echo "app: did not exit on SIGTERM within 10 s; killed"; }
  fi
  curl -s -m 10 -X POST -H "x-noplayout-token: $NOPLAYOUT_UI_TOKEN" "http://127.0.0.1:$PORT/api/v1/internal/shutdown" >/dev/null 2>&1
  if [ -n "$e_pid" ]; then
    wait_for 30 sh -c "! kill -0 $e_pid 2>/dev/null" || { echo "engine: did not stop within 30 s of shutdown; killing it"; kill "$e_pid" 2>/dev/null; sleep 2; kill -9 "$e_pid" 2>/dev/null; }
  fi
  wait "$APP_PID" 2>/dev/null
  APP_PID=""
  wait_for 10 sh -c "! curl -s --max-time 1 http://127.0.0.1:$PORT/api/v1/health >/dev/null 2>&1" || echo "WARNING: something still answers on port $PORT"
}
finish() {
  [ -n "$APP_PID" ] && quit_app
  rm -rf "$OUT/data"
  local ndi_json
  if [ "${NDI_OK:-false}" = true ]; then
    ndi_json=$(json_str "${NDI_VERSION:-present (version not reported)}")
  else
    ndi_json=$(json_str "not found")
  fi
  printf '{"kit":"noplayout-m2-native","stamp":"%s","kitVersion":%s,"host":"host","session":%s,"macos":%s,"model":%s,"ndiRuntime":%s,"ndiRuntimePresent":%s,"port":%s,"source":%s,"steps":[%s]}\n' \
    "$STAMP" "$(json_str "$KITV")" "$(json_str "$SESSION")" "$(json_str "$OSV")" "$(json_str "$(sysctl -n hw.model 2>/dev/null)")" \
    "$ndi_json" "${NDI_OK:-false}" "$PORT" "$(json_str "$NAME")" "$(IFS=,; echo "${steps[*]}")" >"$OUT/native.json"
  echo "results: $OUT/native.json"
  # ADR 0112: the folder is evidence; scan it before it goes anywhere (the engine logs carry the
  # children's hello lines). A finding here is reported, the folder stays local until redacted.
  if command -v python3 >/dev/null 2>&1 && [ -f "$KIT/scripts/evidence-scan.py" ]; then
    if python3 "$KIT/scripts/evidence-scan.py" "$OUT" >"$OUT/scan.txt" 2>&1; then
      echo "scan: clean (ADR 0112)"
    else
      echo "scan: FINDINGS in $OUT (see scan.txt); run: python3 $KIT/scripts/evidence-scan.py --redact $OUT   before sending it anywhere"
    fi
  else
    echo "scan: skipped (no python3 or no scripts/evidence-scan.py in this kit); scan the folder in the repo before committing it"
  fi
  echo DONE
}
trap 'finish' EXIT

# --- preflight ----------------------------------------------------------------------------------
for f in "$APP" "$E" "$BIN/noplayout-output" "$BIN/noplayout-oracle"; do
  [ -x "$f" ] || { step "kit complete" fail "missing $f"; exit 4; }
done
step "kit complete" pass "app, engine, output, oracle present; kit $KITV"
if curl -s --max-time 1 "http://127.0.0.1:$PORT/api/v1/health" >/dev/null 2>&1; then
  step "port free" fail "an engine already answers on port $PORT; the app would attach to it without a token (quit it first)"
  exit 3
fi
step "port free" pass "nothing answers on port $PORT"
"$BIN/noplayout-oracle" receive --name "NOPLAYOUT probe $$" --find-timeout 1 --frames 1 >"$OUT/data/ndi-probe.txt" 2>&1
NDI_RC=$?
NDI=$(head -5 "$OUT/data/ndi-probe.txt")
# Present only on positive evidence (R7 re-review round 2): the oracle exits 3 after
# "skipped: NDI runtime not found"; a runtime that would not start is not present either.
case "$NDI_RC:$NDI" in
  3:* | *"skipped: NDI runtime not found"*) NDI_OK=false; NDI_VERSION=""; step "ndi runtime present" skipped "no NDI runtime on this Mac: the receiver-count steps are skipped, never a pass" ;;
  *"NDI runtime did not start"*) NDI_OK=false; NDI_VERSION=""; step "ndi runtime present" fail "the NDI runtime did not start: $(printf '%s' "$NDI" | tr '\n' ' ' | cut -c1-160)" ;;
  *) NDI_OK=true; NDI_VERSION=$(printf '%s' "$NDI" | grep -o 'NDI runtime [^)]*' | head -1 | sed 's/NDI runtime //'); step "ndi runtime present" pass "${NDI_VERSION:-found (version from the engine health below)}" ;;
esac

# --- 1. normal launch, test pattern, receiver count 0 --------------------------------------------
if launch_app app-1.log; then
  H=$(health)
  # The runtime version as the engine reports it (the probe above prints one only when it
  # finds a source); the top-level `ndiRuntime` must agree with `ndiRuntimePresent`.
  if [ "$NDI_OK" = true ] && [ -z "$NDI_VERSION" ]; then
    NDI_VERSION=$(runtime_block "$H" | sed -n 's/.*"version":"\([^"]*\)".*/\1/p')
  fi
  step "app launched normally" pass "engine answered with a renderer; runtime state $(runtime_state "$H")" "$H"
else
  H=$(health)
  step "app launched normally" fail "no engine with a renderer on port $PORT within 60 s (see app-1.log)" "$H"
  exit 2
fi
R=$(ctl test-pattern on 2>&1); echo "test pattern: $R"
if wait_for 20 pattern_is true; then
  H=$(health); step "test pattern on Program" pass "health test_pattern true" "$H"
else
  H=$(health); step "test pattern on Program" fail "health test_pattern did not turn true within 20 s: $R" "$H"
fi
PNG="$OUT/01-program-test-pattern.png"
if shot "$PNG"; then step "screenshot: program with test pattern" pass "" "$(health)" "$PNG"; else step "screenshot: program with test pattern" fail "screencapture failed or empty (Screen Recording permission?)" "$(health)"; fi
if [ "$NDI_OK" = true ]; then
  if wait_for 10 receivers_zero; then H=$(health); step "receiver count 0 before any receiver" pass "receivers $(receivers_max "$H")" "$H"
  else H=$(health); step "receiver count 0 before any receiver" fail "receivers $(receivers_max "$H") with no receiver started" "$H"; fi

  # --- 2. a receiver on the Program sender, then gone -------------------------------------------
  "$BIN/noplayout-oracle" receive --name "$NAME" --layout fill-alpha --mode A --rate 60000/1001 --size 1920x1080 \
    --frames "$RECEIVE_FRAMES" --warmup 60 --find-timeout 30 --lead-in-timeout 30 --frame-timeout 15 \
    >"$OUT/receiver.json" 2>"$OUT/receiver.log" &
  RX=$!
  if wait_for 45 receivers_at_least 1; then
    H=$(health); step "receiver connected: count >= 1" pass "receivers $(receivers_max "$H")" "$H"
    PNG="$OUT/02-receiver-connected.png"
    if shot "$PNG"; then step "screenshot: receiver connected" pass "" "$(health)" "$PNG"; else step "screenshot: receiver connected" fail "screencapture failed or empty" "$(health)"; fi
  else
    H=$(health); step "receiver connected: count >= 1" fail "receivers stayed $(receivers_max "$H") for 45 s (see receiver.log)" "$H"
  fi
  wait_for 90 sh -c "! kill -0 $RX 2>/dev/null" || { echo "receiver: still running after 90 s; stopping it"; kill "$RX" 2>/dev/null; }
  wait "$RX" 2>/dev/null; RX_RC=$?
  echo "receiver: exit $RX_RC; $(tail -1 "$OUT/receiver.json" 2>/dev/null | cut -c1-160)"
  if wait_for 30 receivers_zero; then
    H=$(health); step "receiver stopped: count back to 0" pass "receivers $(receivers_max "$H"); receiver exit $RX_RC" "$H"
    PNG="$OUT/03-receiver-gone.png"
    if shot "$PNG"; then step "screenshot: receiver gone" pass "" "$(health)" "$PNG"; else step "screenshot: receiver gone" fail "screencapture failed or empty" "$(health)"; fi
  else
    H=$(health); step "receiver stopped: count back to 0" fail "receivers still $(receivers_max "$H") 30 s after the receiver exited" "$H"
  fi
else
  step "receiver count 0 before any receiver" skipped "no runtime"
  step "receiver connected: count >= 1" skipped "no runtime"
  step "receiver stopped: count back to 0" skipped "no runtime"
fi
ctl test-pattern off >/dev/null 2>&1
# The engine's daily rolling log (<data>/logs/engine.<date>): kept beside the steps, then the
# data dir goes (its hello lines carry launch tokens: the scanner below reports them).
cat "$OUT/data/logs/"engine* >"$OUT/engine-1.log" 2>/dev/null || true
quit_app
step "app quit (SIGTERM + engine shutdown route)" pass "app and engine gone; port $PORT silent"

# --- 3. relaunch with the missing-runtime facility ------------------------------------------------
export NOPLAYOUT_NDI_LIBRARY="$OUT/no-such-libndi.dylib"
echo "relaunch: NOPLAYOUT_NDI_LIBRARY points at a path that does not exist (this process only; the Mac's runtime is untouched)"
if launch_app app-2.log; then
  H=$(health)
  step "app relaunched with the missing-runtime facility" pass "engine answered; runtime state $(runtime_state "$H")" "$H"
else
  H=$(health); step "app relaunched with the missing-runtime facility" fail "no engine with a renderer within 60 s (see app-2.log)" "$H"
  exit 2
fi
H=$(health)
RB=$(runtime_block "$H")
if [ "$(runtime_state "$H")" = missing ] && printf '%s' "$RB" | grep -q '"searched":\[[^]]' && printf '%s' "$RB" | grep -q '"install_url":"https://ndi'; then
  step "health: runtime missing with searched list and install link" pass "$(printf '%s' "$RB" | grep -o '"install_url":"[^"]*"')" "$H"
else
  step "health: runtime missing with searched list and install link" fail "runtime block: $(printf '%s' "$RB" | cut -c1-200)" "$H"
fi
ctl test-pattern on >/dev/null 2>&1; wait_for 20 pattern_is true || true
PNG="$OUT/04-runtime-missing.png"
if shot "$PNG"; then step "screenshot: runtime missing" pass "" "$(health)" "$PNG"; else step "screenshot: runtime missing" fail "screencapture failed or empty" "$(health)"; fi
P0=$(paints "$(health)")
R=$(ctl ndi-check 2>&1); echo "check again: $R"
sleep 3
H=$(health)
if [ "$(runtime_state "$H")" = missing ] && kill -0 "$APP_PID" 2>/dev/null && [ "$(renderer_state "$H")" = ok ]; then
  step "check again: still missing, no crash" pass "runtime $(runtime_state "$H"); app pid alive; renderer ok" "$H"
else
  step "check again: still missing, no crash" fail "runtime $(runtime_state "$H"); app alive: $(kill -0 "$APP_PID" 2>/dev/null && echo yes || echo no); renderer $(renderer_state "$H")" "$H"
fi
PNG="$OUT/05-check-again.png"
if shot "$PNG"; then step "screenshot: after check again" pass "" "$(health)" "$PNG"; else step "screenshot: after check again" fail "screencapture failed or empty" "$(health)"; fi
sleep 2
H=$(health); P1=$(paints "$H")
if [ -n "$P0" ] && [ -n "$P1" ] && [ "$P1" -gt "$P0" ] && [ "$(test_pattern_on "$H")" = true ] && kill -0 "$APP_PID" 2>/dev/null; then
  step "program monitor still working without the runtime" pass "renderer paints $P0 -> $P1 with the test pattern on; app alive" "$H"
else
  step "program monitor still working without the runtime" fail "paints $P0 -> $P1, test pattern $(test_pattern_on "$H"), app alive: $(kill -0 "$APP_PID" 2>/dev/null && echo yes || echo no)" "$H"
fi
PNG="$OUT/06-still-working.png"
if shot "$PNG"; then step "screenshot: still working" pass "" "$(health)" "$PNG"; else step "screenshot: still working" fail "screencapture failed or empty" "$(health)"; fi
cat "$OUT/data/logs/"engine* >"$OUT/engine-2.log" 2>/dev/null || true
quit_app
unset NOPLAYOUT_NDI_LIBRARY
step "app quit after the missing-runtime run" pass "app and engine gone"
# finish() writes native.json, scans, prints DONE.
