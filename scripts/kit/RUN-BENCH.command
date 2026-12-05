#!/bin/bash
# noPlayout M2 bench: NDI sources for the D-010 switcher key check and the interop matrix
# (PLAN M2 tasks 10 and done-when; steps in BENCH.md beside this file). Double-click in Finder;
# the Terminal window shows a menu. The engine runs with the kit's renderer and output process,
# one channel ("Main"), and sends over NDI on this machine's network interfaces:
#   fill-key  -> sources "NOPLAYOUT Main FILL" and "NOPLAYOUT Main KEY" (KEY = alpha as grey)
#   fill-alpha -> source "NOPLAYOUT Main" (BGRA with alpha)
# Changing the layout or the fill type restarts the engine (the output reads them at start);
# the graphic has to be played again afterwards. Nothing here is a timing measurement.
# Knobs: PORT (default 18690), NAME (NDI base name, default "NOPLAYOUT Main").
set -u
KIT="$(cd "$(dirname "$0")" && pwd)"
cd "$KIT" || exit 1
BIN="$KIT/bin"
PORT=${PORT:-18690}
NAME=${NAME:-NOPLAYOUT Main}
D="$KIT/results/bench-$(date -u +%Y%m%dT%H%M%SZ)"
mkdir -p "$D"
export NOPLAYOUT_BIN="$BIN" NOPLAYOUT_HOST_DIR="$BIN/host" NOPLAYOUT_DATA_DIR="$D/data" \
  NOPLAYOUT_UI_TOKEN=bench NOPLAYOUT_RENDERER_STATS=1 RUST_LOG=${RUST_LOG:-info}
E="$BIN/noplayout-engine"
PID=""
LAYOUT=fill-key
FILL=shaped
MANIFEST_RAMP=""
MANIFEST_L3=""
MANIFEST_MATCHUP=""

ctl() { "$E" ctl --port "$PORT" "$@"; }

stop_engine() {
  if [ -n "$PID" ] && kill -0 "$PID" 2>/dev/null; then
    kill "$PID" 2>/dev/null
    for _ in $(seq 1 50); do kill -0 "$PID" 2>/dev/null || break; sleep 0.1; done
    kill -9 "$PID" 2>/dev/null
  fi
  PID=""
}

start_engine() {
  stop_engine
  export NOPLAYOUT_NDI_NAME="$NAME" NOPLAYOUT_NDI_LAYOUT="$LAYOUT" NOPLAYOUT_NDI_FILL="$FILL"
  local log="$D/engine-$LAYOUT-$FILL.log"
  echo "engine: $LAYOUT $FILL (log $log)"
  "$E" --port "$PORT" >>"$log" 2>&1 &
  PID=$!
  for _ in $(seq 1 150); do grep -q "program page configured" "$log" 2>/dev/null && break; sleep 0.2; done
  if ! kill -0 "$PID" 2>/dev/null; then echo "engine exited; see $log"; return 1; fi
  MANIFEST_RAMP=$(ctl import fixtures/frame-oracle | sed -n 's/.*"manifestUrl":"\([^"]*\)".*/\1/p')
  MANIFEST_L3=$(ctl import fixtures/basketball-ograf-package/bball-lower-third | sed -n 's/.*"manifestUrl":"\([^"]*\)".*/\1/p')
  MANIFEST_MATCHUP=$(ctl import fixtures/basketball-ograf-package/bball-matchup | sed -n 's/.*"manifestUrl":"\([^"]*\)".*/\1/p')
  case "$LAYOUT" in
    fill-key) echo "sources: \"$NAME FILL\" and \"$NAME KEY\" ($FILL)" ;;
    *) echo "source: \"$NAME\" ($FILL)" ;;
  esac
  ctl ndi-check >/dev/null 2>&1 || true
  sleep 1
  health
}

# The health snapshot (GET /api/v1/health, no token): per-channel output rows with the sender
# state, rate and the receiver count that changes as receivers connect and disconnect.
health() {
  # The NDI runtime state and the channel rows (sender rows, rate, receivers); the rest of the
  # snapshot is the supervisor's state.
  local h
  h=$(curl -s --max-time 3 "http://127.0.0.1:$PORT/api/v1/health")
  printf '%s\n' "$h" | grep -o '"runtime":{"state":"[a-z]*"[^}]*"version":[^,]*' | head -1
  printf '%s\n' "$h" | grep -o '"channels":.*' | cut -c1-2500
  echo
}

play() { # <layer> <manifest>
  [ -n "$2" ] || { echo "no manifest (engine not up?)"; return; }
  echo "load: $(ctl load "$1" "$2")"
  echo "play: $(ctl play "$1")"
}

trap 'stop_engine; echo "bench: engine stopped; logs in $D"' EXIT INT TERM

menu() {
  cat <<MENU

  layout now: $LAYOUT $FILL        NDI base name: $NAME
  1  Separate Fill & Key, Shaped     (D-010 default)   3  Fill + Alpha, Unshaped  (default)
  2  Separate Fill & Key, Unshaped                     4  Fill + Alpha, Shaped
  g  play the alpha ramp (frame-oracle, layer 10)      l  play the Basketball lower third (layer 20)
  m  play the Basketball matchup (layer 30)            t  test pattern on      T  test pattern off
  s  stop every layer                                  i  health (sender state, receiver counts)
  r  restart the engine                                q  quit
MENU
}

start_engine
while true; do
  menu
  printf '> '
  read -r cmd || break
  case "$cmd" in
    1) LAYOUT=fill-key; FILL=shaped; start_engine ;;
    2) LAYOUT=fill-key; FILL=unshaped; start_engine ;;
    3) LAYOUT=fill-alpha; FILL=unshaped; start_engine ;;
    4) LAYOUT=fill-alpha; FILL=shaped; start_engine ;;
    g) play 10 "$MANIFEST_RAMP" ;;
    l) play 20 "$MANIFEST_L3" ;;
    m) play 30 "$MANIFEST_MATCHUP" ;;
    t) echo "test pattern: $(ctl test-pattern on)" ;;
    T) echo "test pattern: $(ctl test-pattern off)" ;;
    s) for l in 10 20 30; do ctl stop "$l" >/dev/null 2>&1; ctl dispose "$l" >/dev/null 2>&1; done; ctl test-pattern off >/dev/null 2>&1; echo "stopped" ;;
    i) health ;;
    r) start_engine ;;
    q) break ;;
    "") ;;
    *) echo "unknown: $cmd" ;;
  esac
done
