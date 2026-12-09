#!/bin/bash
# One S1b row (PLAN §5.6, M2 task 8): engine + output + CEF renderer play fixtures/frame-oracle
# and send it over NDI; a separate `noplayout-oracle receive` process on the same machine judges
# N frames after a 120-frame warm-up from pixels and timecodes (§5.5) and prints the report.
# Usage: scripts/dev-ndi-oracle-run.sh [A|B] [frames]   (logs under $TMPDIR/np-ndi-oracle-<mode>)
# Knobs: NOPLAYOUT_RATE (60000/1001 default), NOPLAYOUT_SIZE (1920x1080 default or 3840x2160,
# ADR 0111: the engine, the output and the receiver all get the same geometry; the receiver's
# `resolution` row fails when what arrives differs), NDI_LAYOUT (fill-alpha | fill-key, default
# fill-alpha), NDI_FILL (shaped | unshaped; default per layout), ALPHA_REF (a receiver report
# of a `noplayout-oracle send-ref` run with the same layout, fill, size and rate: the alpha
# round trip is then judged differentially, D-036 / ADR 0103; unset = the absolute 1 LSB rule),
# PORT, NOPLAYOUT_BIN, NOPLAYOUT_HOST_DIR. Exit: the receiver's (0 pass, 1 fail, 2 error, 3 no
# NDI runtime).
# S1_CLOCK=1 adds only the kit's opt-in prepare/run clock helper (scorebug layer 1,
# oracle layer 10). Without it the original row's commands and environment are unchanged.
# Timing numbers from a gateway/SSH shell on a Mac with timer coalescing are not evidence; the
# S1b harness runs this from the kit's m2-timing.command in an Aqua session.
# Pacing variants (ADR 0085, ADR 0087) pass through the environment like dev-oracle-run.sh:
# NOPLAYOUT_RT_POLICY=qos|tc-pacer|tc-both and NOPLAYOUT_CEF_PIN_FRAMES=1 reach the engine's
# children; engine.log shows what each process got ("thread policy variant", "compositor pin")
# and the engine's own `timing profile:` line says whether each value was the engine's default
# (ADR 0109 / D-049: on macOS arm64 unset means tc-pacer, pin on) or explicit.
set -u
cd "$(dirname "$0")/.." || exit 2
MODE=${1:-A}
FRAMES=${2:-1200}
LAYOUT=${NDI_LAYOUT:-fill-alpha}
D=${TMPDIR:-/tmp}/np-ndi-oracle-$MODE
BIN=${NOPLAYOUT_BIN:-target/release}
rm -rf "$D" && mkdir -p "$D"
export NOPLAYOUT_DATA_DIR="$D/data" NOPLAYOUT_UI_TOKEN=oracle NOPLAYOUT_HOST_DIR="${NOPLAYOUT_HOST_DIR:-$PWD/web/dist/host}"
export NOPLAYOUT_DRIVE_MODE="$MODE"
RATE=${NOPLAYOUT_RATE:-60000/1001}
export NOPLAYOUT_RATE="$RATE"
SIZE=${NOPLAYOUT_SIZE:-1920x1080}
export NOPLAYOUT_SIZE="$SIZE"
NAME="NOPLAYOUT s1b $MODE $$"
export NOPLAYOUT_NDI_NAME="$NAME" NOPLAYOUT_NDI_LAYOUT="$LAYOUT"
[ -n "${NDI_FILL:-}" ] && export NOPLAYOUT_NDI_FILL="$NDI_FILL"
# The output process's 1 Hz counters (slots_skipped, held, submit_blocked, ndi receivers, ...)
# go to engine.log, and so do the renderer's 1 Hz stats line and its late begin-frame lines
# (ADR 0102; the renderer's stderr is the engine's).
export RUST_LOG="${RUST_LOG:-info,noplayout_core::supervisor=debug}"
export NOPLAYOUT_RENDERER_STATS=1
E=$BIN/noplayout-engine
PORT=${PORT:-18688}
$E --port "$PORT" >"$D/engine.log" 2>&1 &
PID=$!
for _ in $(seq 1 150); do grep -q "program page configured" "$D/engine.log" && break; sleep 0.2; done
ctl() { $E ctl --port "$PORT" "$@"; }
if [ "${S1_CLOCK:-0}" = 1 ]; then
  CLOCK_HELPER="$PWD/scripts/lib/s1-clock-load.py"
  CLOCK_PID=""
  # Prepare while air is empty; never reconfigure the oracle's existing output.
  /usr/bin/python3 "$CLOCK_HELPER" prepare --port "$PORT" --engine-pid "$PID" --out "$D/s1clock.json" >"$D/s1clock.log" 2>&1
  clock_stop() {
    if [ -n "$CLOCK_PID" ]; then
      kill -TERM "$CLOCK_PID" 2>/dev/null
      for _ in $(seq 1 30); do kill -0 "$CLOCK_PID" 2>/dev/null || break; sleep 0.5; done
      if kill -0 "$CLOCK_PID" 2>/dev/null; then kill -KILL "$CLOCK_PID" 2>/dev/null; fi
      wait "$CLOCK_PID" 2>/dev/null
      CLOCK_PID=""
    fi
    # Leaves an already recorded failure's plain reason intact.
    /usr/bin/python3 "$CLOCK_HELPER" fail --out "$D/s1clock.json" >/dev/null 2>&1
  }
  clock_interrupt() {
    clock_stop
    kill -TERM "${RX:-}" "$PID" 2>/dev/null
    exit 130
  }
  trap clock_interrupt HUP INT TERM
fi
# The receiver first (it drops the unreadable lead-in while the page loads), then the graphic.
# `--fill` only when asked (macOS ships bash 3.2, where an empty array trips `set -u`); the
# reference path goes through the positional parameters so it may contain spaces.
fill_arg=${NDI_FILL:+--fill $NDI_FILL}
if [ -n "${ALPHA_REF:-}" ]; then set -- --alpha-reference "$ALPHA_REF"; else set --; fi
# `frames.csv`: every judged frame (frame, tc, n, paint stamp, lag) so the row can be re-judged
# offline under a later rule exactly (D-039/D-040 had to be re-read from the report's lag steps).
# shellcheck disable=SC2086 # $fill_arg is empty or two fixed words
NOPLAYOUT_ORACLE_FRAMES_OUT="$D/frames.csv" \
"$BIN/noplayout-oracle" receive --name "$NAME" --layout "$LAYOUT" $fill_arg --mode "$MODE" --rate "$RATE" \
  --size "$SIZE" --frames "$FRAMES" --warmup 120 --find-timeout 30 --lead-in-timeout 90 --frame-timeout 30 "$@" \
  >"$D/report.json" 2>"$D/receiver.log" &
RX=$!
M=$(ctl import fixtures/frame-oracle | sed -n 's/.*"manifestUrl":"\([^"]*\)".*/\1/p')
echo "load: $(ctl load 10 "$M")"
echo "play: $(ctl play 10)"
if [ "${S1_CLOCK:-0}" = 1 ]; then
  /usr/bin/python3 "$CLOCK_HELPER" run --port "$PORT" --engine-pid "$PID" --out "$D/s1clock.json" >>"$D/s1clock.log" 2>&1 &
  CLOCK_PID=$!
fi
# Wait for the receiver: N + 120 frames at the row's rate plus start-up (a fixed "≥ 50 Hz"
# budget killed every 25 and 29.97 row of kit run 20261202T170349Z at 422–484 s, 10 500 of
# 15 120 frames in: four empty report.json). Also an engine watchdog: a shutdown that is not
# honoured gets a kill, never an open-ended `wait`.
case "$RATE" in
  */*) WAIT=$(( (FRAMES + 120) * ${RATE#*/} / ${RATE%/*} + 120 )) ;;
  *) WAIT=$(( (FRAMES + 120) / RATE + 120 )) ;;
esac
for _ in $(seq 1 $((WAIT * 2))); do kill -0 $RX 2>/dev/null || break; sleep 0.5; done
if kill -0 $RX 2>/dev/null; then
  echo "dev-ndi-oracle-run: the receiver did not finish within ${WAIT} s (rate $RATE, $FRAMES frames); killing it" >&2
  kill $RX 2>/dev/null
fi
wait $RX
RC=$?
if [ "${S1_CLOCK:-0}" = 1 ]; then clock_stop; fi
curl -s -X POST -H "x-noplayout-token: oracle" "http://127.0.0.1:$PORT/api/v1/internal/shutdown" >/dev/null
for _ in $(seq 1 60); do kill -0 $PID 2>/dev/null || break; sleep 0.5; done
if kill -0 $PID 2>/dev/null; then
  echo "dev-ndi-oracle-run: the engine did not stop within 30 s of shutdown; killing it" >&2
  kill $PID 2>/dev/null
  sleep 2
  kill -9 $PID 2>/dev/null
fi
wait $PID
echo "engine exit $?"
# The output's last 1 Hz counters, for the counter/oracle agreement check (§5.5).
grep "output stats" "$D/engine.log" | tail -1 | sed 's/.*OutputStats/counters: OutputStats/' | cut -c1-400
cat "$D/receiver.log" >&2
cat "$D/report.json"
exit $RC
