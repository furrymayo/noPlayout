#!/bin/bash
# noPlayout M2 pacing diagnosis: one 1080p59.94 mode-A row (tc-pacer+pin, the S1b variant, D-049) with
# Chromium's own startup trace of the renderer's browser process, so the Chromium tasks that run
# at the renderer's late begin-frames can be named (S1a doc: the ~29 s start-up stall, the 15 s
# cadence phase-locked to launch, t+179.6 s). Diagnostics only: the trace switches go through
# NOPLAYOUT_CEF_EXTRA_SWITCHES (ADR 0102, logged "(extra)" on the renderer's startup line) and
# nothing in the kit's measurement rows sets them. Double-click in Finder on the reference Mac
# between shows; about 5 minutes per row, TRACE_ROWS (default 2) rows, ~125 MB of trace per row.
# Results land in results/<host>-<UTC>-trace/row-N/ (chrome-trace.json, engine.log, report.json;
# the dump is deleted). Read on the dev box with the repo's scripts/trace-tasks.py <row-N/chrome-trace.json> <row-N/engine.log>
# Knobs: TRACE_ROWS (default 2), TRACE_SECONDS (default 230: covers t+179.6 s with a lead-in),
# TRACE_VARIANT (default tc-pacer+pin), TRACE_RATE (default 60000/1001), TRACE_MODE (default A).
set -u
KIT="$(cd "$(dirname "$0")" && pwd)"
cd "$KIT" || exit 1
BIN="$KIT/bin"
export NOPLAYOUT_BIN="$BIN" NOPLAYOUT_HOST_DIR="$BIN/host"
STAMP=$(date -u +%Y%m%dT%H%M%SZ)
HOST=$(scutil --get LocalHostName 2>/dev/null || hostname -s)
OUT="$KIT/results/$HOST-$STAMP-trace"
mkdir -p "$OUT"
LOG="$OUT/log.txt"
exec > >(tee -a "$LOG") 2>&1
export TMPDIR="$OUT/tmp"
mkdir -p "$TMPDIR"
echo "noPlayout M2 trace rows: $OUT"
echo "kit: $(cat "$KIT/VERSION" 2>/dev/null || echo unknown); session: $(launchctl managername 2>/dev/null || echo unknown)"
case "$(launchctl managername 2>/dev/null)" in Aqua) ;; *) echo "WARNING: not an Aqua session; timer coalescing makes the lateness lines worthless (run from the desktop)" ;; esac

ROWS=${TRACE_ROWS:-2}
SECS=${TRACE_SECONDS:-230}
VARIANT=${TRACE_VARIANT:-tc-pacer+pin}
RATE=${TRACE_RATE:-60000/1001}
MODE=${TRACE_MODE:-A}
rt=${VARIANT%%+*}
pin=0 guard=10500 lead=1.25
case "$VARIANT" in *+pin*) pin=1 ;; esac
case "$VARIANT" in *+noguard*) guard=0 ;; esac
case "$VARIANT" in *+lead[0-9][0-9][0-9]*) lead=$(printf '%s\n' "$VARIANT" | sed -n 's/.*+lead\([0-9]\)\([0-9][0-9]\).*/\1.\2/p') ;; esac
# Frames for the row: the trace length plus 10 s, at the row's rate (the oracle drops the lead-in).
if [ "$RATE" = 50 ]; then FRAMES=$(( (SECS + 10) * 50 )); else FRAMES=$(( (SECS + 10) * 60 )); fi
# toplevel = every scheduled task with its posted-from location; sequence_manager/base = the task
# queues; cc/viz/gpu = compositor; ipc = the browser<->renderer messages.
CATS="toplevel,toplevel.flow,sequence_manager,base,cc,viz,gpu,ipc,disabled-by-default-toplevel.flow"

for i in $(seq 1 "$ROWS"); do
  ROW="$OUT/row-$i"
  mkdir -p "$ROW"
  echo "trace: row $i of $ROWS, mode $MODE rate $RATE, $FRAMES frames, variant $VARIANT (rt $rt, pin $pin, pump guard $guard us, begin-frame lead $lead periods), trace ${SECS}s"
  # Explicit profile (ADR 0109: unset would be the engine's own default) and geometry (ADR 0111).
  export NOPLAYOUT_RATE=$RATE NOPLAYOUT_SIZE=1920x1080 NOPLAYOUT_RT_POLICY=$rt NOPLAYOUT_CEF_PIN_FRAMES=$pin NOPLAYOUT_CEF_PUMP_GUARD_US=$guard NOPLAYOUT_BEGIN_FRAME_LEAD_PERIODS=$lead
  export NOPLAYOUT_ORACLE_FIRST_AIR=1
  export NOPLAYOUT_CEF_EXTRA_SWITCHES="--trace-startup=$CATS --trace-startup-duration=$SECS --trace-startup-file=$ROW/chrome-trace.json"
  R=$(PORT=18690 bash "$KIT/scripts/dev-oracle-run.sh" "$MODE" "$FRAMES" | tail -1)
  unset NOPLAYOUT_RATE NOPLAYOUT_SIZE NOPLAYOUT_RT_POLICY NOPLAYOUT_CEF_PIN_FRAMES NOPLAYOUT_CEF_PUMP_GUARD_US NOPLAYOUT_BEGIN_FRAME_LEAD_PERIODS NOPLAYOUT_ORACLE_FIRST_AIR NOPLAYOUT_CEF_EXTRA_SWITCHES
  case "$R" in "{"*) ;; *) R='{"error":"no report"}' ;; esac
  printf '%s\n' "$R" >"$ROW/report.json"
  cp "$TMPDIR/np-oracle-$MODE/engine.log" "$ROW/engine.log" 2>/dev/null
  rm -rf "$TMPDIR/np-oracle-$MODE"
  if [ -s "$ROW/chrome-trace.json" ]; then
    # Chromium writes the trace 0600 as the GUI user; the dev box reads it over SSH as another user.
    chmod a+r "$ROW/chrome-trace.json" 2>/dev/null || true
    echo "trace: row $i trace $(du -h "$ROW/chrome-trace.json" | cut -f1), late begin-frame lines $(grep -ac 'late begin-frame' "$ROW/engine.log" 2>/dev/null || echo 0), extra switches logged $(grep -ac '(extra)' "$ROW/engine.log" 2>/dev/null || echo 0)"
  else
    echo "trace: row $i wrote NO trace file (check the renderer's 'chromium switches' line in engine.log)"
  fi
  echo "trace: row $i report $R"
done
rm -rf "$TMPDIR"
echo "DONE $OUT"
