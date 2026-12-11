#!/bin/bash
# noPlayout M2 timing kit: spikes S1b (receiver-level pacing: modes A and B at 59.94 and 50,
# then all eight formats in one mode, each row judged by a separate NDI receiver process on this
# machine), S7b (recovery at the receiver: S7a's matrix + K5 slow/stuck + K6), S3 (monitor JPEG
# + IPC cost at 4 channels) and the receiver-side fault check (the eight injected faults of
# PLAN §5.5 at the receiver, fault-inject output build). Before S1b, the alpha round-trip
# reference (D-036, ADR 0103): the plain reference sender `noplayout-oracle send-ref` is
# received on this machine for each layout, fill and rate the rows use, and every S1b row and
# the fault check judge the round trip relative to it (`alphaRoundTripMode: differential`).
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
# S1B_MODE (A|B, the mode for the eight-format pass; default A), S1B_VARIANTS (space-separated
# pacing variants to run every S1b row under, ADR 0085/0087, the same tokens as the M1 kit's
# S1A_VARIANTS: `qos` | `tc-pacer` | `tc-both` with optional `+pin` and `+noguard` (ADR 0106: the
# CEF pump guard is on by default, `+noguard` turns it off for an A/B, `+guard` is the explicit
# on; ADR 0132: `+hintceil` / `+nohintceil` set NOPLAYOUT_CEF_PUMP_HINT_ROUND_UP=1/0, the pump
# hint round-up, for an A/B; neither token leaves it unset = the renderer's default), or
# `default` = the ENGINE's own profile with both variables unset (ADR 0109 / D-049:
# tc-pacer, pin on on macOS arm64; the row records what the engine log says it ran). An explicit token
# exports BOTH NOPLAYOUT_RT_POLICY and NOPLAYOUT_CEF_PIN_FRAMES (`qos` = rt qos AND pin 0),
# because unset no longer means qos/pin-off. Default `tc-pacer+pin`, the first-air profile
# (D-049; ADR 0113 lets Web-Animations graphics finish under the pin); e.g.
# `S1B_VARIANTS="qos tc-pacer tc-pacer+pin"` triples the S1b time and records `variant`,
# `rtPolicy`, `cefPin`, `cefPumpGuardUs`, `cefPumpHintRoundUp` and the engine's `timingProfile` per row; S7b and the
# fault check always run the engine default and record it from the engine logs), SKIP_S1B=1,
# SKIP_FORMATS=1 (only the four A/B rows), S1B_ROWS=d038 (only the D-038 row, 1080p59.94 A, of
# the A/B block: a variant A/B on that row) or S1B_ROWS=formats (no A/B block: the eight formats
# only, RUN-FORMATS.command), SKIP_S7B=1, SKIP_S3=1, SKIP_FAULTS=1, S7B_RUNS (default 20),
# S7B_KINDS (comma list, e.g. K1,K5; default all), S7B_K5=0 / S7B_K6=0, S3_SECONDS (default 30),
# S3_CHANNELS (default "1 2 4"), REFERENCE=1 (only on the reference machine, D-020: verdicts
# against the fail lines instead of "provisional"; refused outside an Aqua session), KEEP_TMP=1.
# S1_CLOCK=1 (RUN-S1-D038-CLOCK) opts into the prepared linked-clock load and a
# -s1clock row directory; plain rows and their judge are unchanged without the flag.
# Geometry (ADR 0111): every S1b row exports NOPLAYOUT_SIZE (1920x1080 or 3840x2160) to the
# engine and `--size` to the receiver, and records the requested and the RECEIVED geometry; a
# row whose received geometry differs is `pass:false`, `invalid:"geometry mismatch"`, never a
# pass. Every results folder is per run (results/<host>-<UTC>/): a failed attempt is never
# overwritten by the next one. Engine logs of S7b are kept beside s7b.json.
# With the defaults it loads the machine for about 2 h 40 min (S1b 4 × 10 min + 8 × 10 min with
# the 2160p references, S7b about 35 min, S3 and the fault check about 10 min). Run it between
# shows only.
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
if [ "${S1_CLOCK:-0}" = 1 ]; then
  HOST=host
  OUT="${S1_CLOCK_OUT:-$KIT/results/host-$STAMP-s1clock}"
fi
mkdir -p "$OUT"
LOG="$OUT/log.txt"
if [ "${S1_CLOCK:-0}" = 1 ]; then
  exec 3>&1 4>&2
  # Keep the live logger outside result scans, before TMPDIR points inside OUT.
  S1_CLOCK_LOG_DIR=$(mktemp -d "${TMPDIR:-/tmp}/s1clock.XXXXXX") || exit 1
  S1_CLOCK_LOG_FIFO="$S1_CLOCK_LOG_DIR/log-pipe"
  mkfifo "$S1_CLOCK_LOG_FIFO" || exit 1
  tee -a "$LOG" <"$S1_CLOCK_LOG_FIFO" &
  S1_CLOCK_TEE_PID=$!
  exec >"$S1_CLOCK_LOG_FIFO" 2>&1
else
  exec > >(tee -a "$LOG") 2>&1
fi
FRAMES=${FRAMES:-}
S1B_MODE=${S1B_MODE:-A}
export TMPDIR="$OUT/tmp"
mkdir -p "$TMPDIR"
echo "noPlayout M2 timing kit: $OUT"

# shellcheck disable=SC1003 # the tr set is a double quote and a backslash
json_str() { printf '"%s"' "$(printf '%s' "$1" | tr -d '"\\' | tr '\n' ' ')"; }
# 1 -> true, 0 -> false, else null. A function, not an inline `case` inside $(...): macOS /bin/bash
# 3.2 ends the substitution at the first `1)` and writes the rest literally (kit run 20261205T210428Z
# produced an invalid results.json that way).
json_pin() { if [ "$1" = 1 ]; then echo true; elif [ "$1" = 0 ]; then echo false; else echo null; fi; }
# D-053: reference runs take place with noComms running beside noPlayout (production is one M2
# running both), so a row records that co-load as a named factor: whether nocommsd was up, its
# accumulated CPU time (ps `time`, min:sec; the row's share is end minus start) and the load
# average, sampled when the row starts and when it ends. Recorded only; it judges nothing.
co_load() {
  local p cpu
  p=$(pgrep -x nocommsd 2>/dev/null | head -1)
  if [ -n "$p" ]; then cpu=$(ps -o time= -p "$p" 2>/dev/null | tr -d ' '); fi
  printf '{"nocommsd":%s,"nocommsdCpuTime":%s,"loadavg":%s}' \
    "$(if [ -n "$p" ]; then echo true; else echo false; fi)" \
    "$(if [ -n "${cpu:-}" ]; then json_str "$cpu"; else echo null; fi)" \
    "$(json_str "$(sysctl -n vm.loadavg 2>/dev/null | tr -d '{}' | sed 's/^ *//; s/ *$//')")"
}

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
KITV=$(cat "$KIT/VERSION" 2>/dev/null || echo unknown)
# A top-level or unique-keyed scalar/array field of a one-line report (first occurrence).
jv() { printf '%s' "$2" | grep -o "\"$1\":\(\[[^]]*\]\|\"[^\"]*\"\|[^,}]*\)" | head -1 | sed "s/^\"$1\"://"; }
# The effective timing profile from engine logs (ADR 0109): the engine's own
# `timing profile: rt=<v> (<default|explicit>) pin=<v> (<default|explicit>)` line, one per child
# launch; distinct values joined with `;`, `unknown` when no log carries it. Read, never assumed.
EXPECTED_PROFILE="rt=tc-pacer (default) pin=1 (default)"
profile_from_logs() { # <engine.log…>
  local p
  p=$(cat "$@" 2>/dev/null | grep -ao 'timing profile: rt=[^ ]* ([a-z]*) pin=[^ ]* ([a-z]*)' | sed 's/^timing profile: //' | sort -u | paste -sd';' -)
  if [ -n "$p" ]; then printf '%s' "$p"; else printf 'unknown'; fi
}
# The begin-frame lead the engine ran (ADR 0114: the default is one period + 4.17 ms, so its
# ratio differs per rate): the engine's `begin-frame lead <r> periods (<ns> ns, <source>)` line,
# distinct values joined with `;`, `unknown` when no log carries it.
lead_from_logs() { # <engine.log…>
  local l
  l=$(cat "$@" 2>/dev/null | grep -ao 'begin-frame lead [0-9.]* periods ([0-9]* ns[^)]*)' | sed 's/^begin-frame lead //' | sort -u | paste -sd';' -)
  if [ -n "$l" ]; then printf '%s' "$l"; else printf 'unknown'; fi
}
# "first-air profile (engine default, ADR 0109 / D-049): rt=tc-pacer pin=1" when the logs say exactly
# that; otherwise what they said (or unknown), labelled so.
profile_line() { # <profile string>
  if [ "$1" = "$EXPECTED_PROFILE" ]; then
    printf 'first-air profile (engine default, ADR 0109 / D-049): rt=tc-pacer pin=1'
  else
    printf 'timing profile from the engine logs: %s (NOT the first-air default %s)' "$1" "$EXPECTED_PROFILE"
  fi
}
profile_json() { # <profile string> -> {"timingProfile":…,"expected":…,"firstAirProfile":bool}
  printf '{"timingProfile":%s,"expected":%s,"firstAirProfile":%s}' "$(json_str "$1")" "$(json_str "$EXPECTED_PROFILE")" "$([ "$1" = "$EXPECTED_PROFILE" ] && echo true || echo false)"
}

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

# --- Alpha round-trip reference (D-036, ADR 0103) -------------------------------------------
# For each layout / fill / rate / geometry the S1b rows and the fault check use:
# `noplayout-oracle send-ref` (the ideal ramp, no noPlayout output code) is received by
# `noplayout-oracle receive` on this machine, 300 judged frames at the row's geometry, and the
# report goes to ref-<layout>-<fill>-<rate with / as _>.json at 1080p (the name the fault check's
# NOPLAYOUT_ALPHA_REF_DIR lookup expects) and ref-…-3840x2160.json at 2160p. The reference run's
# own verdict is informational (its sender is not under test): its arrivalGaps / frames rows are
# reported, never judged; only its alpha round trip is used, by every row below. Without a
# reference a row judges the round trip absolutely and its report says so (alphaRoundTripMode);
# a reference of another geometry is refused by the receiver, so each size has its own.
ALPHA_REFS='"skipped"'
alpha_ref_file() { # <layout> <fill> <rate> [size]
  local size=${4:-1920x1080} suffix=""
  [ "$size" = 1920x1080 ] || suffix="-$size"
  echo "$OUT/ref-$1-$2-${3//\//_}$suffix.json"
}
# Which S1b rows run (S1B_ROWS: all | d038 | formats; SKIP_FORMATS=1 drops the formats pass),
# so the references cover exactly them.
S1B_ROWS=${S1B_ROWS:-all}
AB_BLOCK=1; FORMATS_PASS=1
case "$S1B_ROWS" in formats) AB_BLOCK=0 ;; esac
[ "${SKIP_FORMATS:-0}" != 1 ] || FORMATS_PASS=0
if [ "$NDI_OK" = 1 ] && { [ "${SKIP_S1B:-0}" != 1 ] || [ "${SKIP_FAULTS:-0}" != 1 ]; }; then
  refs=()
  ref_run() { # <layout> <fill> <rate> [size]
    local layout=$1 fill=$2 rate=$3 size=${4:-1920x1080} file log name fifo spid rc R maxerr bystep fails
    file=$(alpha_ref_file "$layout" "$fill" "$rate" "$size")
    log="${file%.json}.log"
    name="NOPLAYOUT Reference $$"
    echo "reference: $layout $fill $rate $size, 300 judged frames"
    # The sender runs until its stdin ends: a FIFO held open on fd 7 for the receiver's run.
    fifo="$TMPDIR/ref-stdin"
    rm -f "$fifo"; mkfifo "$fifo"
    "$BIN/noplayout-oracle" send-ref --name "$name" --layout "$layout" --fill "$fill" --rate "$rate" \
      --size "$size" --frames 0 <"$fifo" >>"$log" 2>&1 &
    spid=$!
    exec 7>"$fifo"
    "$BIN/noplayout-oracle" receive --name "$name" --layout "$layout" --fill "$fill" --mode A --rate "$rate" \
      --size "$size" --frames 300 --warmup 120 --find-timeout 30 --lead-in-timeout 30 --frame-timeout 15 \
      >"$file" 2>>"$log"
    rc=$?
    exec 7>&-
    for _ in $(seq 1 20); do kill -0 $spid 2>/dev/null || break; sleep 0.5; done
    kill $spid 2>/dev/null # a sender that outlives its stdin by 10 s is not waited for
    wait $spid 2>/dev/null
    rm -f "$fifo"
    R=$(tail -1 "$file")
    case "$R" in "{"*) ;; *) echo "reference: $layout $fill $rate: no report (receiver exit $rc)"; rm -f "$file"; R='{}' ;; esac
    maxerr=$(printf '%s' "$R" | sed -n 's/.*"alphaRoundTripMaxErr":\([-0-9.e+]*\).*/\1/p'); [ -n "$maxerr" ] || maxerr=null
    bystep=$(printf '%s' "$R" | sed -n 's/.*"alphaRoundTripByStep":\(\[[^]]*\]\).*/\1/p'); [ -n "$bystep" ] || bystep=null
    fails=$(printf '%s' "$R" | sed -n 's/.*"failures":\(\[[^]]*\]\).*/\1/p'); [ -n "$fails" ] || fails=null
    echo "reference: $layout $fill $rate $size: alpha round trip max $maxerr LSB; receiver rows (informational): $fails"
    refs+=("{\"layout\":\"$layout\",\"fill\":\"$fill\",\"rate\":\"$rate\",\"size\":\"$size\",\"maxErr\":$maxerr,\"byStep\":$bystep,\"informationalFailures\":$fails,\"receiveExit\":$rc,\"path\":$(json_str "$file")}")
  }
  # S1b rows are Fill+Alpha Unshaped: the A/B block at 59.94 (and 50) at 1080p, the formats
  # pass at the four rates at both geometries; the fault check's cases are FILL + KEY at 59.94
  # 1080p (Shaped, the default, and Unshaped).
  if [ "${SKIP_S1B:-0}" != 1 ]; then
    if [ "$AB_BLOCK" = 1 ]; then
      ab_rates="60000/1001 50"
      [ "$S1B_ROWS" = d038 ] && ab_rates="60000/1001"
      for rate in $ab_rates; do ref_run fill-alpha unshaped "$rate" 1920x1080; done
    fi
    if [ "$FORMATS_PASS" = 1 ]; then
      for size in 1920x1080 3840x2160; do
        for rate in 60000/1001 50 30000/1001 25; do
          [ -s "$(alpha_ref_file fill-alpha unshaped "$rate" "$size")" ] || ref_run fill-alpha unshaped "$rate" "$size"
        done
      done
    fi
  fi
  if [ "${SKIP_FAULTS:-0}" != 1 ]; then
    ref_run fill-key unshaped 60000/1001
    ref_run fill-key shaped 60000/1001
  fi
  ALPHA_REFS="[$(IFS=,; echo "${refs[*]}")]"
elif [ "$NDI_OK" != 1 ]; then
  ALPHA_REFS='{"skipped":"no NDI runtime"}'
fi

# --- S1b: pacing through the real renderer, NDI and the receiver ----------------------------
# Row order (PLAN §5.6): A and B at 59.94 and 50 (10 min each) at 1080p, then the eight formats
# in S1B_MODE at their real geometry (ADR 0111: NOPLAYOUT_SIZE to the engine, `--size` to the
# receiver; the receiver's `resolution` row and this script's geometry check both fail a row
# that did not arrive at the requested geometry). The settings store (M4) replaces the knob for
# operators; the eight formats stay the harness's.
S1B="[]"
# Pacing variants (ADR 0085, ADR 0087, ADR 0104, ADR 0109). A token is
# `<rt-policy>[+pin][+guard|+noguard][+lead<NNN>]` or `default`; the mapping to
# NOPLAYOUT_RT_POLICY / NOPLAYOUT_CEF_PIN_FRAMES / NOPLAYOUT_CEF_PUMP_GUARD_US / NOPLAYOUT_BEGIN_FRAME_LEAD_PERIODS
# (`+lead<NNN>` = begin-frame lead N.NN periods; no token = the engine's default, one period + 4.17 ms since ADR 0114 (= 1.25 periods at 59.94, ADR 0107 / D-047), `+lead100` the pre-D-047 value; RUN-LEAD-AB.command) is the twin of the S1A_VARIANTS loop in
# m1-timing.command (kept in step by hand: four lines are smaller than a shared helper the kit
# would have to ship). An explicit token exports both NOPLAYOUT_RT_POLICY and
# NOPLAYOUT_CEF_PIN_FRAMES (unset is the engine's default since ADR 0109, not qos/pin-off);
# `default` leaves both unset and the row records what the engine log says. S7b and the fault
# check run the engine default (both variables unset) and record the engine's `timing profile:`
# line beside their results.
DEFAULT_VARIANT='"variant":"engine-default"'
if [ "${SKIP_S1B:-0}" != 1 ] && [ "$NDI_OK" = 1 ]; then
  rows=()
  s1b_row() { # <mode> <rate> <label> <size>; reads variant, rt, pin, guard, lead from the loop below
    local mode=$1 rate=$2 label=$3 size=$4
    local n=${FRAMES:-}
    if [ -z "$n" ]; then
      case "$rate" in
        60000/1001) n=35964 ;; 50) n=30000 ;; 30000/1001) n=17982 ;; 25) n=15000 ;; *) n=30000 ;;
      esac
    fi
    # The row's alpha round-trip reference (D-036) at the row's geometry; none → absolute.
    local ref alpha_mode="absolute (no reference)"
    ref=$(alpha_ref_file fill-alpha unshaped "$rate" "$size")
    if [ -s "$ref" ]; then alpha_mode="differential: ${ref##*/}"; else ref=""; fi
    echo "s1b: $label mode $mode rate $rate size $size, $n frames, variant $variant (rt ${rt:-engine default}, pin ${pin:-engine default}, pump guard $guard us, pump hint round-up ${hintceil:-renderer default}, begin-frame lead $(if [ "$lead" = default ]; then echo "engine default (one period + 4.17 ms)"; else echo "$lead periods"; fi)), alpha round trip $alpha_mode"
    export NOPLAYOUT_RATE=$rate NOPLAYOUT_SIZE=$size NOPLAYOUT_CEF_PUMP_GUARD_US=$guard
    # ADR 0114: unset is the engine's per-rate default; only a `+lead<NNN>` token sets a ratio.
    if [ "$lead" = default ]; then unset NOPLAYOUT_BEGIN_FRAME_LEAD_PERIODS; else export NOPLAYOUT_BEGIN_FRAME_LEAD_PERIODS=$lead; fi
    if [ -n "$hintceil" ]; then export NOPLAYOUT_CEF_PUMP_HINT_ROUND_UP=$hintceil; else unset NOPLAYOUT_CEF_PUMP_HINT_ROUND_UP; fi
    if [ "$variant" = default ]; then
      unset NOPLAYOUT_RT_POLICY NOPLAYOUT_CEF_PIN_FRAMES
    else
      export NOPLAYOUT_RT_POLICY=$rt NOPLAYOUT_CEF_PIN_FRAMES=$pin
    fi
    # S1b rows are first-air judgments (D-038, ADR 0104: A 59.94 at the receiver on macOS arm64
    # may show up to 3 attributed repeats per 10 min; D-038's exception is that row's alone, ADR
    # 0104 / R4: the judge carries the row identity); the fault check below keeps zero.
    export NOPLAYOUT_ORACLE_FIRST_AIR=1
    local R co0 co1
    co0=$(co_load)
    echo "s1b: $label: co-load at start $co0 (D-053)"
    R=$(PORT=18690 NDI_LAYOUT=fill-alpha ALPHA_REF="$ref" bash "$KIT/scripts/dev-ndi-oracle-run.sh" "$mode" "$n" | tail -1)
    unset NOPLAYOUT_RATE NOPLAYOUT_SIZE NOPLAYOUT_RT_POLICY NOPLAYOUT_CEF_PIN_FRAMES NOPLAYOUT_CEF_PUMP_GUARD_US NOPLAYOUT_CEF_PUMP_HINT_ROUND_UP NOPLAYOUT_BEGIN_FRAME_LEAD_PERIODS NOPLAYOUT_ORACLE_FIRST_AIR
    case "$R" in "{"*) ;; *) R='{"error":"no report"}' ;; esac
    co1=$(co_load)
    echo "s1b: $label: co-load at end $co1 (D-053)"
    # A row dir per judged row. The A/B block and the formats block both judge 1080p50 A: with
    # the same name `mv` nests the second run inside the first (kit run 20261203T023049Z:
    # s1b-1080p50-A-…/np-ndi-oracle-A), so a repeated name gets a `-2`, `-3`… suffix.
    local rowdir="$OUT/s1b-${label// /_}-$mode-$variant" k=2
    if [ "${S1_CLOCK:-0}" = 1 ]; then
      rowdir="$rowdir-s1clock"
      while [ -e "$rowdir" ]; do rowdir="$OUT/s1b-${label// /_}-$mode-$variant-$k-s1clock"; k=$((k + 1)); done
    else
      while [ -e "$rowdir" ]; do rowdir="$OUT/s1b-${label// /_}-$mode-$variant-$k"; k=$((k + 1)); done
    fi
    mv "$TMPDIR/np-ndi-oracle-$mode" "$rowdir" 2>/dev/null
    # What the row actually was: the received geometry and runtime from the receiver's report,
    # the timing profile from the engine's log (ADR 0109), the kit and the session. A row whose
    # received geometry is not the requested one is `pass:false` with `invalid:"geometry
    # mismatch"`, whatever the report's own verdict says: an HD surrogate never counts as UHD.
    local rw rh received pass invalid profile leadran leadjson ndi
    rw=$(jv width "$R"); rh=$(jv height "$R")
    if [ -n "$rw" ] && [ -n "$rh" ]; then received="${rw}x${rh}"; else received=""; fi
    pass=$(jv pass "$R"); [ "$pass" = true ] || pass=false
    invalid=null
    if [ "$received" != "$size" ]; then
      pass=false; invalid='"geometry mismatch"'
      echo "s1b: $label: received geometry ${received:-none} is not the requested $size: pass:false (geometry mismatch)"
    fi
    profile=$(profile_from_logs "$rowdir/engine.log")
    leadran=$(lead_from_logs "$rowdir/engine.log")
    # `beginFrameLeadPeriods`: the token's ratio, null for the engine default (ADR 0114);
    # `beginFrameLead`: what the engine log says ran.
    leadjson=$lead; [ "$lead" != default ] || leadjson=null
    ndi=$(jv runtimeVersion "$R"); [ -n "$ndi" ] || ndi=null
    echo "s1b: $label: pass $pass, requested $size, received ${received:-none}, timing profile $profile, begin-frame lead $leadran"
    rows+=("{\"label\":$(json_str "$label"),\"mode\":\"$mode\",\"rate\":\"$rate\",\"requestedSize\":\"$size\",\"receivedSize\":$(if [ -n "$received" ]; then json_str "$received"; else echo null; fi),\"frames\":$n,\"pass\":$pass,\"invalid\":$invalid,\"variant\":\"$variant\",\"rtPolicy\":$(if [ -n "$rt" ]; then json_str "$rt"; else echo null; fi),\"cefPin\":$(json_pin "$pin"),\"cefPumpGuardUs\":$guard,\"cefPumpHintRoundUp\":$(json_pin "$hintceil"),\"beginFrameLeadPeriods\":$leadjson,\"beginFrameLead\":$(json_str "$leadran"),\"timingProfile\":$(json_str "$profile"),\"ndiRuntime\":$ndi,\"kit\":$(json_str "$KITV"),\"session\":$(json_str "$SESSION"),\"coLoad\":{\"start\":$co0,\"end\":$co1},\"report\":$R}")
  }
  for variant in ${S1B_VARIANTS:-tc-pacer+pin}; do
    if [ "$variant" = default ]; then
      rt="" pin=""
    else
      rt=${variant%%+*}
      pin=0
      case "$variant" in *+pin*) pin=1 ;; esac
    fi
    guard=10500 lead=default hintceil=""
    case "$variant" in *+noguard*) guard=0 ;; esac
    # ADR 0132: the pump hint round-up A/B (no token: unset, the renderer's default).
    case "$variant" in *+nohintceil*) hintceil=0 ;; *+hintceil*) hintceil=1 ;; esac
    # `+lead100` → 1.00 periods (three digits: units, hundredths); the engine rejects anything outside 0.5–1.4.
    # No token: the engine's default (ADR 0114: one period + 4.17 ms, = 1.25 periods at 59.94).
    case "$variant" in *+lead[0-9][0-9][0-9]*) lead=$(printf '%s\n' "$variant" | sed -n 's/.*+lead\([0-9]\)\([0-9][0-9]\).*/\1.\2/p') ;; esac
    if [ "$AB_BLOCK" = 1 ]; then
      for rate in 60000/1001 50; do
        for mode in A B; do
          # S1B_ROWS=d038: only the D-038 first-air row (1080p59.94 A) of the A/B block, for a
          # variant A/B on that row alone (RUN-S1B-GUARD-AB.command; pair with SKIP_FORMATS=1).
          case "$S1B_ROWS" in d038) [ "$rate $mode" = "60000/1001 A" ] || continue ;; esac
          s1b_row "$mode" "$rate" "1080p${rate%%/*}" 1920x1080
        done
      done
    fi
    if [ "$FORMATS_PASS" = 1 ]; then
      # The eight formats of PLAN §2.10.1 in the chosen mode (1080p and 2160p × 59.94, 50, 29.97, 25),
      # each at its own geometry (ADR 0111).
      for f in "1080p59.94 60000/1001" "1080p50 50" "1080p29.97 30000/1001" "1080p25 25"; do
        s1b_row "$S1B_MODE" "${f#* }" "${f% *}" 1920x1080
      done
      for f in "2160p59.94 60000/1001" "2160p50 50" "2160p29.97 30000/1001" "2160p25 25"; do
        s1b_row "$S1B_MODE" "${f#* }" "${f% *}" 3840x2160
      done
    fi
  done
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
  # The engine default (ADR 0109): both variables unset; the e2e engines' logs say what ran.
  unset NOPLAYOUT_RT_POLICY NOPLAYOUT_CEF_PIN_FRAMES
  export NOPLAYOUT_SIZE=1920x1080
  echo "faults: engine default timing profile (both variables unset, ADR 0109); 1920x1080"
  echo "faults: in-process (NdiSink + receiver oracle)"
  "$BIN/tests/noplayout-output-tests" ndi_oracle_tests --test-threads=1 --nocapture >"$OUT/faults-inprocess.log" 2>&1
  F1=$?
  # With --nocapture the test's own output lands between `test …` and `ok`, so a `^test .* ok$`
  # count reads 0 for a passing run (kit run 20261203T023049Z: "exit 0 (0 ok)" with 2 passed).
  # The harness's own summary line is the count.
  echo "faults: in-process exit $F1 ($(sed -n 's/^test result: [a-zA-Z]*\. \([0-9]*\) passed; \([0-9]*\) failed.*/\1 passed, \2 failed/p' "$OUT/faults-inprocess.log" | tail -1))"
  echo "faults: end-to-end (engine + renderer + fault-inject output + receiver; alpha references from $OUT)"
  NOPLAYOUT_FAULT_OUTPUT="$BIN/fault-inject/noplayout-output" NOPLAYOUT_FIXTURES="$KIT/fixtures" \
    NOPLAYOUT_NDI_ORACLE_REQUIRE=1 NOPLAYOUT_NDI_ORACLE_FRAMES="${FAULT_FRAMES:-1800}" \
    NOPLAYOUT_ALPHA_REF_DIR="$OUT" \
    "$BIN/tests/ndi_oracle" --test-threads=1 --nocapture >"$OUT/faults-e2e.log" 2>&1
  F2=$?
  unset NOPLAYOUT_SIZE
  echo "faults: end-to-end exit $F2"
  # The e2e harness's engine logs land in its own work dirs under $TMPDIR (and in its output);
  # the profile line is read from wherever it is, `unknown` when nowhere.
  FAULT_PROFILE=$(profile_from_logs "$OUT/faults-e2e.log" "$TMPDIR"/*/engine.log "$TMPDIR"/*/*/engine.log)
  echo "faults: $(profile_line "$FAULT_PROFILE")"
  reports=$(grep -E '^(clean|repeat|skip|back|keyprev|tear|tcbump|freeze|block): \{' "$OUT/faults-e2e.log" |
    sed 's/^\([a-z]*\): /{"case":"\1","report":/; s/$/}/' | paste -sd, -)
  FAULTS="{\"inProcessExit\":$F1,\"endToEndExit\":$F2,\"session\":$(json_str "$SESSION"),\"kit\":$(json_str "$KITV"),$DEFAULT_VARIANT,\"profile\":$(profile_json "$FAULT_PROFILE"),\"size\":\"1920x1080\",\"endToEnd\":[${reports}],\"note\":\"timing rows of the end-to-end cases are asserted only in strict mode; in-process cases assert exact sets\"}"
elif [ "${SKIP_FAULTS:-0}" != 1 ]; then
  FAULTS='{"skipped":"no NDI runtime"}'
fi

# --- S3: monitor JPEG + IPC cost at 1, 2 and 4 channels ----------------------------------------------
# The program tap runs in every output process (every 4th slot → 480×270 JPEG q80 → the engine's
# monitor socket, under credits). Measured: per-process CPU (ps %cpu, sampled) of the engine and
# the output processes with 1, 2 and 4 channels (S3_CHANNELS) on the Basketball on-air set, the taps' sent/dropped
# counters from each engine's 1 Hz output stats, and the encode cost of one monitor frame from
# `noplayout-output --bench-monitor`, reported once more as the stand-in for a second 480×270
# stream (the preview browser does not exist yet, M2-D6 / D-031: TODO(M3)).
S3='"skipped"'
if [ "${SKIP_S3:-0}" != 1 ]; then
  S3_SECONDS=${S3_SECONDS:-30}
  BENCH=$("$BIN/noplayout-output" --bench-monitor)
  echo "s3: bench $BENCH"
  S3_PORT_BASE=18840
  start_channel() { # <index>; sets STARTED_PID
    local i=$1 port=$((S3_PORT_BASE + $1)) d="$TMPDIR/s3-$1"
    mkdir -p "$d"
    NOPLAYOUT_DATA_DIR="$d/data" NOPLAYOUT_UI_TOKEN="s3$i" NOPLAYOUT_NDI_NAME="NOPLAYOUT s3 $i $$" \
      RUST_LOG="info,noplayout_core::supervisor=debug" "$BIN/noplayout-engine" --port "$port" >"$d/engine.log" 2>&1 &
    STARTED_PID=$!
  }
  load_on_air_set() { # <index>
    local port=$((S3_PORT_BASE + $1)) d="$TMPDIR/s3-$1" layer=10
    for _ in $(seq 1 100); do grep -q "PageLoaded" "$d/engine.log" && break; sleep 0.2; done
    sleep 2
    for g in bball-scorebug bball-ticker bball-sponsor-bug; do
      local m
      m=$(NOPLAYOUT_UI_TOKEN="s3$1" "$BIN/noplayout-engine" ctl --port "$port" import "$KIT/fixtures/basketball-ograf-package/$g" |
        sed -n 's/.*"manifestUrl":"\([^"]*\)".*/\1/p')
      r=$(NOPLAYOUT_UI_TOKEN="s3$1" "$BIN/noplayout-engine" ctl --port "$port" load $layer "$m")
      # Kit run 20261203T023049Z: 2 of 4 ticker loads came back 504 at 4 channels (the active
      # renderer stalled 379–383 ms under 202 % output CPU → K2g promotion). Counted per row.
      case "$r" in *'"statusCode":200'*) ;; *) echo "s3: load $g on channel $1 FAILED: $r"; S3_LOAD_FAILURES=$((S3_LOAD_FAILURES + 1)) ;; esac
      NOPLAYOUT_UI_TOKEN="s3$1" "$BIN/noplayout-engine" ctl --port "$port" play $layer >/dev/null
      layer=$((layer + 10))
    done
  }
  stop_channel() { # <index> <pid> <channels>
    # Kit run 20261202T170349Z hung here for 2 h 46 m: the shutdown went to 18700+i while the
    # engine listened on 18840+i, and the `wait` had no bound. One port base now, and a kill
    # after 30 s whatever the reason.
    curl -s -m 10 -X POST -H "x-noplayout-token: s3$1" "http://127.0.0.1:$((S3_PORT_BASE + $1))/api/v1/internal/shutdown" >/dev/null
    for _ in $(seq 1 60); do kill -0 "$2" 2>/dev/null || break; sleep 0.5; done
    if kill -0 "$2" 2>/dev/null; then
      echo "s3: channel $1 engine did not stop within 30 s of shutdown; killing it"
      kill "$2" 2>/dev/null; sleep 2; kill -9 "$2" 2>/dev/null
    fi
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
  # Resident set (MiB, summed) of the same process tree, per pattern. Kit run 20261203T023049Z
  # found the 4-channel row CPU-starved (outputs 202 %) and could not say anything about memory
  # (8 GB mini): sampled now, with the kernel's memory level (kern.memorystatus_level, % of
  # memory the kernel counts as available; 0 = critical) and swap in use.
  rss_of() { # <pattern> <pids…>
    local pat=$1; shift
    ps -A -o pid=,ppid=,rss=,command= | awk -v roots="$*" -v pat="$pat" '
      { pid[NR]=$1; ppid[NR]=$2; rss[NR]=$3; $1=$2=$3=""; cmd[NR]=$0 }
      END {
        n = split(roots, r, " "); for (i = 1; i <= n; i++) keep[r[i]] = 1
        do { added = 0
          for (i = 1; i <= NR; i++) if (!(pid[i] in keep) && (ppid[i] in keep)) { keep[pid[i]] = 1; added = 1 }
        } while (added)
        for (i = 1; i <= NR; i++) if ((pid[i] in keep) && cmd[i] ~ pat) total += rss[i]
        printf "%d", total / 1024 }'
  }
  mem_level() { sysctl -n kern.memorystatus_level 2>/dev/null || echo null; }
  swap_used_mb() { sysctl -n vm.swapusage 2>/dev/null | sed -n 's/.*used = \([0-9.]*\)M.*/\1/p' | sed 's/^\./0./'; }
  rows=()
  # S3_CHANNELS: the channel counts to measure (default 1 2 4; 2 is the mini's proposed planning
  # number after the 4-channel row of kit run 20261203T023049Z, S1b doc §"Reference run 2").
  for channels in ${S3_CHANNELS:-1 2 4}; do
    echo "s3: $channels channel(s), Basketball on-air set, ${S3_SECONDS}s"
    pids=()
    S3_LOAD_FAILURES=0
    for i in $(seq 1 "$channels"); do start_channel "$i"; pids+=("$STARTED_PID"); done
    for i in $(seq 1 "$channels"); do load_on_air_set "$i"; done
    sleep 3
    eng=0 out=0 rnd=0 n=0
    rss_eng=0 rss_out=0 rss_rnd=0 lvl_min=100 lvl0=$(mem_level) swap0=$(swap_used_mb)
    for _ in $(seq 1 "$S3_SECONDS"); do
      sleep 1
      eng=$(echo "$eng + $(cpu_of 'noplayout-engine' "${pids[@]}")" | bc)
      out=$(echo "$out + $(cpu_of 'noplayout-output' "${pids[@]}")" | bc)
      rnd=$(echo "$rnd + $(cpu_of 'noplayout-renderer|Helper' "${pids[@]}")" | bc)
      n=$((n + 1))
      # Memory: the window's peak resident set per group and the lowest kernel memory level.
      v=$(rss_of 'noplayout-engine' "${pids[@]}"); [ "$v" -gt "$rss_eng" ] && rss_eng=$v
      v=$(rss_of 'noplayout-output' "${pids[@]}"); [ "$v" -gt "$rss_out" ] && rss_out=$v
      v=$(rss_of 'noplayout-renderer|Helper' "${pids[@]}"); [ "$v" -gt "$rss_rnd" ] && rss_rnd=$v
      v=$(mem_level); case "$v" in [0-9]*) [ "$v" -lt "$lvl_min" ] && lvl_min=$v ;; esac
    done
    swap1=$(swap_used_mb)
    taps=()
    for i in $(seq 1 "$channels"); do
      line=$(grep "output stats" "$TMPDIR/s3-$i/engine.log" | tail -1)
      sent=$(printf '%s' "$line" | sed -n 's/.*monitor_sent: \([0-9]*\).*/\1/p')
      dropped=$(printf '%s' "$line" | sed -n 's/.*monitor_dropped: \([0-9]*\).*/\1/p')
      taps+=("{\"channel\":$i,\"monitorSent\":${sent:-null},\"monitorDropped\":${dropped:-null}}")
    done
    for i in $(seq 1 "$channels"); do stop_channel "$i" "${pids[$((i - 1))]}" "$channels"; done
    # bc prints 0.3 as ".3", which is not JSON: give means under 1 their leading zero.
    mean1() { echo "scale=1; $1 / $2" | bc | sed 's/^\./0./; s/^-\./-0./'; }
    rows+=("{\"channels\":$channels,\"seconds\":$n,\"loadFailures\":$S3_LOAD_FAILURES,\"cpuPercentMean\":{\"engines\":$(mean1 "$eng" "$n"),\"outputs\":$(mean1 "$out" "$n"),\"renderers\":$(mean1 "$rnd" "$n")},\"memory\":{\"rssMiBPeak\":{\"engines\":$rss_eng,\"outputs\":$rss_out,\"renderers\":$rss_rnd},\"memoryLevelBefore\":${lvl0:-null},\"memoryLevelMin\":$lvl_min,\"swapUsedMiB\":{\"before\":${swap0:-null},\"after\":${swap1:-null}}},\"taps\":[$(IFS=,; echo "${taps[*]}")]}")
    echo "s3: ${rows[${#rows[@]}-1]}"
  done
  S3="{\"bench\":$BENCH,\"channels\":[$(IFS=,; echo "${rows[*]}")],\"secondStream\":{\"standIn\":true,\"note\":\"the preview tap has no publisher yet (TODO(M3)); its cost is one more bench.encode per tapped slot per channel, on the standby's paints\"},\"notes\":\"one engine per channel (upper bound for the engine column); %cpu is ps's per-process mean over the window; rssMiBPeak is the window's peak summed resident set per group; memoryLevel is kern.memorystatus_level (% available, 0 = critical); loadFailures counts on-air set loads that did not return 200 (504 = renderer lost, ADR 0062/0079); NDI senders on, no receiver connected\"}"
fi

# --- S7b: recovery at the receiver -----------------------------------------------------------
S7B='"skipped"'
if [ "${SKIP_S7B:-0}" != 1 ] && [ "$NDI_OK" = 1 ]; then
  ref=""
  [ "$REF" = 1 ] && ref=--reference
  kinds=""
  if [ -n "${S7B_KINDS:-}" ]; then kinds="--kinds $S7B_KINDS"; fi
  # S7b runs the ENGINE's default timing profile (ADR 0109: both diagnostic variables unset, so
  # the engine sets tc-pacer, pin 1 on macOS arm64 itself); the profile is read back from the
  # engine logs, which are kept beside s7b.json (NOPLAYOUT_S7B_KEEP), never assumed.
  unset NOPLAYOUT_RT_POLICY NOPLAYOUT_CEF_PIN_FRAMES
  export NOPLAYOUT_SIZE=1920x1080 NOPLAYOUT_S7B_KEEP=1
  echo "s7b: ${S7B_RUNS:-20} runs per kind (${S7B_KINDS:-all kinds}), K5 ${S7B_K5:-1}, K6 ${S7B_K6:-1}, ${ref:-provisional}, engine default timing profile (both variables unset, ADR 0109), 1920x1080, kit $KITV, session $SESSION"
  # shellcheck disable=SC2086 # $ref and $kinds are empty or fixed words
  "$BIN/noplayout-conformance" s7b --bin "$BIN" --host "$BIN/host" --fixtures "$KIT/fixtures" \
    --work "$TMPDIR/s7b" --runs "${S7B_RUNS:-20}" --k5 "${S7B_K5:-1}" --k6 "${S7B_K6:-1}" \
    --fault-output "$BIN/fault-inject/noplayout-output" $kinds $ref --out "$OUT/s7b.json"
  S7B_RC=$?
  echo "s7b: exit $S7B_RC"
  # Independent offline re-judge of the same receiver excerpts (ADR 0110 round-2 amendment):
  # kept beside s7b.json so the verdict can be checked without trusting the run's summary.
  if [ -s "$OUT/s7b.json" ]; then
    "$BIN/noplayout-conformance" s7b-rejudge "$OUT/s7b.json" --out "$OUT/s7b-rejudge.json"
    echo "s7b-rejudge: exit $? ($OUT/s7b-rejudge.json)"
  fi
  unset NOPLAYOUT_SIZE NOPLAYOUT_S7B_KEEP
  n=0
  for f in "$TMPDIR"/s7b/*/engine.log; do
    [ -f "$f" ] || continue
    cp "$f" "$OUT/s7b-engine-$(basename "$(dirname "$f")").log" && n=$((n + 1))
  done
  echo "s7b: $n engine log(s) kept as $OUT/s7b-engine-*.log"
  S7B_PROFILE=$(profile_from_logs "$OUT"/s7b-engine-*.log)
  echo "s7b: $(profile_line "$S7B_PROFILE")"
  if [ -s "$OUT/s7b.json" ]; then S7B=$(cat "$OUT/s7b.json"); else S7B='{"error":"no s7b report"}'; fi
elif [ "${SKIP_S7B:-0}" != 1 ]; then
  S7B='{"skipped":"no NDI runtime"}'
fi
S7B_RC=${S7B_RC:-null}
S7B_PROFILE=${S7B_PROFILE:-unknown}

# s7b is the conformance tool's own JSON; what it ran under sits beside it (s7bVariant: the
# engine-default profile as read from its engine logs, the kit, the session, the exit code).
# The 1 s probe finds no source, so it prints no runtime line; take the version from the first
# receiver row that connected (its receiver.log) rather than recording "not found" next to a found runtime.
[ -n "$NDI_VERSION" ] || NDI_VERSION=$(grep -rho -D skip 'NDI runtime [^)]*' "$OUT" 2>/dev/null | head -1 | sed 's/NDI runtime //')
[ -n "$NDI_VERSION" ] || NDI_VERSION=$([ "$NDI_OK" = 1 ] && echo "found (version not reported)" || echo "not found")
printf '{"kit":"noplayout-m2-timing","kitVersion":%s,"stamp":"%s","machine":%s,"ndiRuntime":%s,"timer":%s,"alphaReference":%s,"s1b":%s,"s1bFormatsMode":"%s","s1bRows":"%s","faults":%s,"s3":%s,"s7b":%s,"s7bVariant":{%s,"profile":%s,"exit":%s,"kit":%s,"session":%s,"size":"1920x1080"},"pending":{"windows":"pending (D-019)","linux":"pending (D-019)"}}\n' \
  "$(json_str "$KITV")" "$STAMP" "$MACHINE" "$(json_str "$NDI_VERSION")" "$TIMER" "$ALPHA_REFS" "$S1B" "$S1B_MODE" "$S1B_ROWS" "$FAULTS" "$S3" "$S7B" "$DEFAULT_VARIANT" "$(profile_json "$S7B_PROFILE")" "$S7B_RC" "$(json_str "$KITV")" "$(json_str "$SESSION")" >"$OUT/results.json"
[ "${KEEP_TMP:-0}" = 1 ] || rm -rf "$TMPDIR"
echo "results: $OUT/results.json"
echo DONE
if [ "${S1_CLOCK:-0}" = 1 ]; then
  # Let the logger close before the clock launcher's publication redaction.
  exec 1>&3 2>&4
  exec 3>&- 4>&-
  wait "$S1_CLOCK_TEE_PID"
  S1_CLOCK_TEE_RC=$?
  rm -f "$S1_CLOCK_LOG_FIFO"
  rmdir "$S1_CLOCK_LOG_DIR"
  exit "$S1_CLOCK_TEE_RC"
fi
