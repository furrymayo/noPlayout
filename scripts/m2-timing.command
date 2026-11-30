#!/bin/bash
# noPlayout M2 timing kit: spikes S1b (receiver-level pacing: modes A and B at 59.94 and 50,
# then all eight formats in one mode, each row judged by a separate NDI receiver process on this
# machine), S7b (recovery at the receiver: S7a's matrix + K5 slow/stuck + K6), S3 (monitor JPEG
# + IPC cost at 4 channels) and the receiver-side fault check (the eight injected faults of
# PLAN §5.5 at the receiver, fault-inject output build).
#
# Self-contained: run it from the unpacked kit (`cargo xtask kit` builds one) on a Mac with no
# Rust toolchain and the NDI runtime installed. Double-click one of the RUN-*.command wrappers
# in Finder (or `open -a Terminal …`), so it runs in the logged-in GUI (Aqua) session: a gateway
# or SSH shell coalesces timers and its numbers are not evidence. The script records the session
# type; with REFERENCE=1 outside Aqua it refuses to label the run as reference evidence and
# writes `provisional` instead. One results JSON and one log go to results/<host>-<UTC>/ next to
# this script; the last line printed is DONE.
#
# Knobs (environment): FRAMES (per S1b row; default 10 minutes at each rate, PLAN §5.6),
# S1B_MODE (A|B, the mode for the eight-format pass; default A), SKIP_S1B=1, SKIP_FORMATS=1 (only
# the four A/B rows), SKIP_S7B=1, SKIP_S3=1, SKIP_FAULTS=1, S7B_RUNS (default 20), S7B_KINDS
# (comma list, e.g. K1,K5; default all), S7B_K5=0 / S7B_K6=0, S3_SECONDS (default 30),
# REFERENCE=1 (only on the reference machine, D-020: verdicts against the fail lines instead of
# "provisional"; refused outside an Aqua session), KEEP_TMP=1.
# With the defaults it loads the machine for about 2 h 30 min (S1b 4 × 10 min + 8 × 10 min,
# S7b about 35 min, S3 and the fault check about 10 min). Run it between shows only.
# TODO(M6): Windows and Linux equivalents (their timing rows are `pending (D-019)` until the
# post-air phase; see STATUS.md).
set -u
KIT="$(cd "$(dirname "$0")" && pwd)"
cd "$KIT" || exit 1
BIN="$KIT/bin"
export NOPLAYOUT_BIN="$BIN" NOPLAYOUT_HOST_DIR="$BIN/host"
STAMP=$(date -u +%Y%m%dT%H%M%SZ)
HOST=$(scutil --get LocalHostName 2>/dev/null || hostname -s)
OUT="$KIT/results/$HOST-$STAMP"
mkdir -p "$OUT"
LOG="$OUT/log.txt"
exec > >(tee -a "$LOG") 2>&1
FRAMES=${FRAMES:-}
S1B_MODE=${S1B_MODE:-A}
export TMPDIR="$OUT/tmp"
mkdir -p "$TMPDIR"
echo "noPlayout M2 timing kit: $OUT"

# shellcheck disable=SC1003 # the tr set is a double quote and a backslash
json_str() { printf '"%s"' "$(printf '%s' "$1" | tr -d '"\\' | tr '\n' ' ')"; }

# --- Machine, session, evidence label --------------------------------------------------------
SESSION=$(launchctl managername 2>/dev/null || echo unknown)
REF=0
LABEL="provisional: not the reference machine or not REFERENCE=1; not a pass"
if [ "${REFERENCE:-0}" = 1 ]; then
  if [ "$SESSION" = Aqua ]; then
    REF=1; LABEL="reference run (REFERENCE=1, Aqua session, D-020)"
  else
    LABEL="provisional: REFERENCE=1 was asked for but this is a $SESSION session, not Aqua (timers coalesce); not evidence"
    echo "WARNING: $LABEL"
  fi
fi
MACHINE=$(printf '{"model":%s,"cpu":%s,"memBytes":%s,"os":%s,"build":%s,"session":%s,"kit":%s,"label":%s}' \
  "$(json_str "$(sysctl -n hw.model)")" \
  "$(json_str "$(sysctl -n machdep.cpu.brand_string)")" \
  "$(sysctl -n hw.memsize)" \
  "$(json_str "$(sw_vers -productVersion)")" \
  "$(json_str "$(sw_vers -buildVersion)")" \
  "$(json_str "$SESSION")" \
  "$(json_str "$(cat "$KIT/VERSION" 2>/dev/null || echo unknown)")" \
  "$(json_str "$LABEL")")
echo "machine: $MACHINE"
TIMER=$("$BIN/noplayout-output" --bench-timer)
echo "timer: $TIMER"

# --- NDI runtime ------------------------------------------------------------------------------
# The receiver prints the runtime version or the skipped: line; without a runtime S1b, S7b and
# the fault check cannot run and say so (never a pass).
NDI=$("$BIN/noplayout-oracle" receive --name "NOPLAYOUT probe $$" --find-timeout 1 --frames 1 2>&1 | head -5)
case "$NDI" in
  *"skipped: NDI runtime not found"*) NDI_OK=0; echo "ndi: $NDI" ;;
  *) NDI_OK=1; echo "ndi: runtime found ($(printf '%s' "$NDI" | grep -o 'NDI runtime [^)]*' | head -1))" ;;
esac
# The dylib's own version string, for the record (the receiver reports grafton's runtime info).
NDI_VERSION=$(printf '%s' "$NDI" | grep -o 'NDI runtime [^)]*' | head -1 | sed 's/NDI runtime //')
[ -n "$NDI_VERSION" ] || NDI_VERSION="not found"

# --- S1b: pacing through the real renderer, NDI and the receiver ----------------------------
# Row order (PLAN §5.6): A and B at 59.94 and 50 (10 min each), then the eight formats in
# S1B_MODE. Formats are rates here: 1080p/2160p geometry is M4's settings store (TODO(M4): the
# channel format is 1080p until then, so the 2160p rows run at 1080p geometry and say so).
S1B="[]"
if [ "${SKIP_S1B:-0}" != 1 ] && [ "$NDI_OK" = 1 ]; then
  rows=()
  s1b_row() { # <mode> <rate> <label> [geometry note]
    local mode=$1 rate=$2 label=$3 note=${4:-}
    local n=${FRAMES:-}
    if [ -z "$n" ]; then
      case "$rate" in
        60000/1001) n=35964 ;; 50) n=30000 ;; 30000/1001) n=17982 ;; 25) n=15000 ;; *) n=30000 ;;
      esac
    fi
    echo "s1b: $label mode $mode rate $rate, $n frames${note:+ ($note)}"
    export NOPLAYOUT_RATE=$rate
    local R
    R=$(PORT=18690 NDI_LAYOUT=fill-alpha bash "$KIT/scripts/dev-ndi-oracle-run.sh" "$mode" "$n" | tail -1)
    unset NOPLAYOUT_RATE
    case "$R" in "{"*) ;; *) R='{"error":"no report"}' ;; esac
    rows+=("{\"label\":$(json_str "$label"),\"mode\":\"$mode\",\"rate\":\"$rate\",\"frames\":$n,\"geometryNote\":$(json_str "$note"),\"report\":$R}")
    mv "$TMPDIR/np-ndi-oracle-$mode" "$OUT/s1b-${label// /_}-$mode" 2>/dev/null
  }
  for rate in 60000/1001 50; do
    for mode in A B; do s1b_row "$mode" "$rate" "1080p${rate%%/*}"; done
  done
  if [ "${SKIP_FORMATS:-0}" != 1 ]; then
    # The eight formats of PLAN §2.10.1 in the chosen mode (1080p and 2160p × 59.94, 50, 29.97, 25).
    for f in "1080p59.94 60000/1001" "1080p50 50" "1080p29.97 30000/1001" "1080p25 25"; do
      s1b_row "$S1B_MODE" "${f#* }" "${f% *}"
    done
    for f in "2160p59.94 60000/1001" "2160p50 50" "2160p29.97 30000/1001" "2160p25 25"; do
      s1b_row "$S1B_MODE" "${f#* }" "${f% *}" "TODO(M4): 1080p geometry; the channel format is fixed until the settings store"
    done
  fi
  S1B="[$(IFS=,; echo "${rows[*]}")]"
elif [ "${SKIP_S1B:-0}" != 1 ]; then
  S1B='{"skipped":"no NDI runtime"}'
fi

# --- Receiver-side fault check: the eight injected faults at the receiver --------------------
# Two layers: the in-process test (real NdiSink + real runtime + the oracle's receiver on a
# deterministic painter, exact failure sets) and the end-to-end test (real engine, CEF renderer
# and fault-inject output; each fault must trip its detector). Both print skipped: without a
# runtime. The test binaries are built by `cargo xtask kit`.
FAULTS='"skipped"'
if [ "${SKIP_FAULTS:-0}" != 1 ] && [ "$NDI_OK" = 1 ]; then
  echo "faults: in-process (NdiSink + receiver oracle)"
  "$BIN/tests/noplayout-output-tests" ndi_oracle_tests --test-threads=1 --nocapture >"$OUT/faults-inprocess.log" 2>&1
  F1=$?
  echo "faults: in-process exit $F1 ($(grep -c '^test .* ok$' "$OUT/faults-inprocess.log") ok)"
  echo "faults: end-to-end (engine + renderer + fault-inject output + receiver)"
  NOPLAYOUT_FAULT_OUTPUT="$BIN/fault-inject/noplayout-output" NOPLAYOUT_FIXTURES="$KIT/fixtures" \
    NOPLAYOUT_NDI_ORACLE_REQUIRE=1 NOPLAYOUT_NDI_ORACLE_FRAMES="${FAULT_FRAMES:-1800}" \
    "$BIN/tests/ndi_oracle" --test-threads=1 --nocapture >"$OUT/faults-e2e.log" 2>&1
  F2=$?
  echo "faults: end-to-end exit $F2"
  reports=$(grep -E '^(clean|repeat|skip|back|keyprev|tear|tcbump|freeze|block): \{' "$OUT/faults-e2e.log" |
    sed 's/^\([a-z]*\): /{"case":"\1","report":/; s/$/}/' | paste -sd, -)
  FAULTS="{\"inProcessExit\":$F1,\"endToEndExit\":$F2,\"session\":$(json_str "$SESSION"),\"endToEnd\":[${reports}],\"note\":\"timing rows of the end-to-end cases are asserted only in strict mode; in-process cases assert exact sets\"}"
elif [ "${SKIP_FAULTS:-0}" != 1 ]; then
  FAULTS='{"skipped":"no NDI runtime"}'
fi

# --- S3: monitor JPEG + IPC cost at 4 channels ----------------------------------------------
# The program tap runs in every output process (every 4th slot → 480×270 JPEG q80 → the engine's
# monitor socket, under credits). Measured: per-process CPU (ps %cpu, sampled) of the engine and
# the output processes with 1 and 4 channels on the Basketball on-air set, the taps' sent/dropped
# counters from each engine's 1 Hz output stats, and the encode cost of one monitor frame from
# `noplayout-output --bench-monitor`, reported once more as the stand-in for a second 480×270
# stream (the preview browser does not exist yet, M2-D6 / D-031: TODO(M3)).
S3='"skipped"'
if [ "${SKIP_S3:-0}" != 1 ]; then
  S3_SECONDS=${S3_SECONDS:-30}
  BENCH=$("$BIN/noplayout-output" --bench-monitor)
  echo "s3: bench $BENCH"
  start_channel() { # <index>; sets STARTED_PID
    local i=$1 port=$((18700 + $1)) d="$TMPDIR/s3-$1"
    mkdir -p "$d"
    NOPLAYOUT_DATA_DIR="$d/data" NOPLAYOUT_UI_TOKEN="s3$i" NOPLAYOUT_NDI_NAME="NOPLAYOUT s3 $i $$" \
      RUST_LOG="info,noplayout_core::supervisor=debug" "$BIN/noplayout-engine" --port "$port" >"$d/engine.log" 2>&1 &
    STARTED_PID=$!
  }
  load_on_air_set() { # <index>
    local port=$((18700 + $1)) d="$TMPDIR/s3-$1" layer=10
    for _ in $(seq 1 100); do grep -q "PageLoaded" "$d/engine.log" && break; sleep 0.2; done
    sleep 2
    for g in bball-scorebug bball-ticker bball-sponsor-bug; do
      local m
      m=$(NOPLAYOUT_UI_TOKEN="s3$1" "$BIN/noplayout-engine" ctl --port "$port" import "$KIT/fixtures/basketball-ograf-package/$g" |
        sed -n 's/.*"manifestUrl":"\([^"]*\)".*/\1/p')
      r=$(NOPLAYOUT_UI_TOKEN="s3$1" "$BIN/noplayout-engine" ctl --port "$port" load $layer "$m")
      case "$r" in *'"statusCode":200'*) ;; *) echo "s3: load $g on channel $1 FAILED: $r" ;; esac
      NOPLAYOUT_UI_TOKEN="s3$1" "$BIN/noplayout-engine" ctl --port "$port" play $layer >/dev/null
      layer=$((layer + 10))
    done
  }
  stop_channel() { # <index> <pid> <channels>
    curl -s -X POST -H "x-noplayout-token: s3$1" "http://127.0.0.1:$((18700 + $1))/api/v1/internal/shutdown" >/dev/null
    wait "$2" 2>/dev/null
    cp "$TMPDIR/s3-$1/engine.log" "$OUT/s3-$3ch-engine-$1.log" 2>/dev/null
    rm -rf "$TMPDIR/s3-$1"
  }
  # Mean %cpu over the sample window of every process whose command matches <pattern> under the
  # given engine pids (outputs are direct children named noplayout-output).
  cpu_of() { # <pattern> <pids…>
    local pat=$1; shift
    ps -A -o pid=,ppid=,pcpu=,command= | awk -v roots="$*" -v pat="$pat" '
      { pid[NR]=$1; ppid[NR]=$2; cpu[NR]=$3; $1=$2=$3=""; cmd[NR]=$0 }
      END {
        n = split(roots, r, " "); for (i = 1; i <= n; i++) keep[r[i]] = 1
        do { added = 0
          for (i = 1; i <= NR; i++) if (!(pid[i] in keep) && (ppid[i] in keep)) { keep[pid[i]] = 1; added = 1 }
        } while (added)
        for (i = 1; i <= NR; i++) if ((pid[i] in keep) && cmd[i] ~ pat) total += cpu[i]
        printf "%.1f", total + 0 }'
  }
  rows=()
  for channels in 1 4; do
    echo "s3: $channels channel(s), Basketball on-air set, ${S3_SECONDS}s"
    pids=()
    for i in $(seq 1 "$channels"); do start_channel "$i"; pids+=("$STARTED_PID"); done
    for i in $(seq 1 "$channels"); do load_on_air_set "$i"; done
    sleep 3
    eng=0 out=0 rnd=0 n=0
    for _ in $(seq 1 "$S3_SECONDS"); do
      sleep 1
      eng=$(echo "$eng + $(cpu_of 'noplayout-engine' "${pids[@]}")" | bc)
      out=$(echo "$out + $(cpu_of 'noplayout-output' "${pids[@]}")" | bc)
      rnd=$(echo "$rnd + $(cpu_of 'noplayout-renderer|Helper' "${pids[@]}")" | bc)
      n=$((n + 1))
    done
    taps=()
    for i in $(seq 1 "$channels"); do
      line=$(grep "output stats" "$TMPDIR/s3-$i/engine.log" | tail -1)
      sent=$(printf '%s' "$line" | sed -n 's/.*monitor_sent: \([0-9]*\).*/\1/p')
      dropped=$(printf '%s' "$line" | sed -n 's/.*monitor_dropped: \([0-9]*\).*/\1/p')
      taps+=("{\"channel\":$i,\"monitorSent\":${sent:-null},\"monitorDropped\":${dropped:-null}}")
    done
    for i in $(seq 1 "$channels"); do stop_channel "$i" "${pids[$((i - 1))]}" "$channels"; done
    rows+=("{\"channels\":$channels,\"seconds\":$n,\"cpuPercentMean\":{\"engines\":$(echo "scale=1; $eng / $n" | bc),\"outputs\":$(echo "scale=1; $out / $n" | bc),\"renderers\":$(echo "scale=1; $rnd / $n" | bc)},\"taps\":[$(IFS=,; echo "${taps[*]}")]}")
    echo "s3: ${rows[${#rows[@]}-1]}"
  done
  S3="{\"bench\":$BENCH,\"channels\":[$(IFS=,; echo "${rows[*]}")],\"secondStream\":{\"standIn\":true,\"note\":\"the preview tap has no publisher yet (TODO(M3)); its cost is one more bench.encode per tapped slot per channel, on the standby's paints\"},\"notes\":\"one engine per channel (upper bound for the engine column); %cpu is ps's per-process mean over the window; NDI senders on, no receiver connected\"}"
fi

# --- S7b: recovery at the receiver -----------------------------------------------------------
S7B='"skipped"'
if [ "${SKIP_S7B:-0}" != 1 ] && [ "$NDI_OK" = 1 ]; then
  ref=""
  [ "$REF" = 1 ] && ref=--reference
  kinds=""
  if [ -n "${S7B_KINDS:-}" ]; then kinds="--kinds $S7B_KINDS"; fi
  echo "s7b: ${S7B_RUNS:-20} runs per kind (${S7B_KINDS:-all kinds}), K5 ${S7B_K5:-1}, K6 ${S7B_K6:-1}, ${ref:-provisional}"
  # shellcheck disable=SC2086 # $ref and $kinds are empty or fixed words
  "$BIN/noplayout-conformance" s7b --bin "$BIN" --host "$BIN/host" --fixtures "$KIT/fixtures" \
    --work "$TMPDIR/s7b" --runs "${S7B_RUNS:-20}" --k5 "${S7B_K5:-1}" --k6 "${S7B_K6:-1}" \
    --fault-output "$BIN/fault-inject/noplayout-output" $kinds $ref --out "$OUT/s7b.json"
  echo "s7b: exit $?"
  if [ -s "$OUT/s7b.json" ]; then S7B=$(cat "$OUT/s7b.json"); else S7B='{"error":"no s7b report"}'; fi
elif [ "${SKIP_S7B:-0}" != 1 ]; then
  S7B='{"skipped":"no NDI runtime"}'
fi

printf '{"kit":"noplayout-m2-timing","stamp":"%s","machine":%s,"ndiRuntime":%s,"timer":%s,"s1b":%s,"s1bFormatsMode":"%s","faults":%s,"s3":%s,"s7b":%s,"pending":{"windows":"pending (D-019)","linux":"pending (D-019)"}}\n' \
  "$STAMP" "$MACHINE" "$(json_str "$NDI_VERSION")" "$TIMER" "$S1B" "$S1B_MODE" "$FAULTS" "$S3" "$S7B" >"$OUT/results.json"
[ "${KEEP_TMP:-0}" = 1 ] || rm -rf "$TMPDIR"
echo "results: $OUT/results.json"
echo DONE
