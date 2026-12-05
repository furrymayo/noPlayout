#!/bin/bash
# Frame-oracle run on the M1 dump path: engine + output + CEF renderer play fixtures/frame-oracle,
# the output process dumps N slots (patch crops only), then noplayout-oracle judges the dump.
# Usage: scripts/dev-oracle-run.sh [A|B] [frames]   (logs and dump under $TMPDIR/np-oracle-<mode>)
# Timing numbers from a gateway/SSH shell on a Mac with timer coalescing are not evidence; the
# S1a harness runs this from a Terminal .command (scripts/m1-timing.command).
# Pacing variants (ADR 0085, ADR 0087) pass through the environment: NOPLAYOUT_RT_POLICY=qos|
# tc-pacer|tc-both (timing-thread policy) and NOPLAYOUT_CEF_PIN_FRAMES=0|1 (the compositor
# pin). Unset is the ENGINE's default (ADR 0109 / D-048: tc-pacer, pin off on macOS arm64, qos + no pin
# elsewhere and in CI); a kit row that wants a specific profile exports both values. engine.log
# shows what each process got ("thread policy variant", "compositor pin", the engine's
# `timing profile:` line) and the pacer's 1 Hz selector line (held, stale, lock, cut-off, relocks).
# Geometry: NOPLAYOUT_SIZE (default 1920x1080; ADR 0111) sets the channel and the dump crops.
set -u
cd "$(dirname "$0")/.."
MODE=${1:-A}
FRAMES=${2:-1200}
D=${TMPDIR:-/tmp}/np-oracle-$MODE
BIN=${NOPLAYOUT_BIN:-target/release}
rm -rf "$D" && mkdir -p "$D"
export NOPLAYOUT_DATA_DIR="$D/data" NOPLAYOUT_UI_TOKEN=oracle NOPLAYOUT_HOST_DIR="${NOPLAYOUT_HOST_DIR:-$PWD/web/dist/host}"
export NOPLAYOUT_DRIVE_MODE="$MODE"
# The output process's 1 Hz counters (slots_skipped, held, submit_blocked, ...) go to engine.log,
# and so do the renderer's 1 Hz stats line and its late begin-frame lines (ADR 0102; the
# renderer's stderr is the engine's): scripts/s1a-attribute.py reads both.
export RUST_LOG="${RUST_LOG:-info,noplayout_core::supervisor=debug}"
export NOPLAYOUT_RENDERER_STATS=1
# The dump starts with the output clock; the oracle drops the lead-in before the first readable
# frame (the page loading), so dump 10 s more than asked.
export NOPLAYOUT_DUMP_PAINTS="$D/dump" NOPLAYOUT_DUMP_FRAMES=$((FRAMES + 600))
export NOPLAYOUT_SIZE="${NOPLAYOUT_SIZE:-1920x1080}"
NOPLAYOUT_DUMP_CROP=$("$BIN/noplayout-oracle" --print-crops "$NOPLAYOUT_SIZE") || exit 2
export NOPLAYOUT_DUMP_CROP
E=$BIN/noplayout-engine
PORT=${PORT:-18688}
$E --port "$PORT" >"$D/engine.log" 2>&1 &
PID=$!
for _ in $(seq 1 100); do grep -q "program page configured" "$D/engine.log" && break; sleep 0.2; done
ctl() { $E ctl --port "$PORT" "$@"; }
M=$(ctl import fixtures/frame-oracle | sed -n 's/.*"manifestUrl":"\([^"]*\)".*/\1/p')
echo "load: $(ctl load 10 "$M")"
echo "play: $(ctl play 10)"
# Wait for the whole dump: (FRAMES + 600) slots at ≥ 50 Hz plus a minute of start-up. A fixed
# 300 s cap cut the M2 mini's 10-minute rows to 5 minutes (2026-11-28).
WAIT=$(( (FRAMES + 600) / 50 + 60 ))
DONE=0
for _ in $(seq 1 $((WAIT * 2))); do grep -q "DumpComplete" "$D/engine.log" && DONE=1 && break; sleep 0.5; done
[ "$DONE" = 1 ] || echo "dev-oracle-run: no DumpComplete within ${WAIT} s; judging a partial dump" >&2
curl -s -X POST -H "x-noplayout-token: oracle" "http://127.0.0.1:$PORT/api/v1/internal/shutdown" >/dev/null
wait $PID
echo "engine exit $?"
"$BIN/noplayout-oracle" "$D/dump" --mode "$MODE" --rate "${NOPLAYOUT_RATE:-60000/1001}" | tee "$D/report.json"
