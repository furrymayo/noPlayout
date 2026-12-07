#!/bin/bash
# noPlayout M1 timing kit: spikes S1a (paint-level pacing, modes A and B, 59.94 and 50), S2
# (paint-path cost, process-tree memory at 1 and 2 channels with the Basketball on-air set) and
# S7a (recovery at paint level: K1, K2, K2g, K2g-static, K3a, K4, the cold path and kill-mid-intro
# (ADR 0079: K2 800 ms into the matchup's intro, must stay warm), 20 runs each; the
# kill → rebuild → second-kill and probe declaration cases; the 10-minute static-scene control).
#
# Self-contained: run it from the unpacked kit (`cargo xtask kit` builds one) on a Mac with no
# Rust toolchain. Double-click it in Finder or `open -a Terminal m1-timing.command`, so it runs
# in the logged-in GUI session; a gateway or SSH shell coalesces timers and its numbers are
# not evidence (the timer probe below records which it was). Writes one results JSON and one
# log in results/<host>-<UTC time>/ next to this script, then prints DONE.
#
# Knobs (environment): FRAMES (per S1a run; default 10 minutes at each rate, PLAN §5.6), S1A_VARIANTS
# (space-separated pacing variants to run every S1a row under, ADR 0085/0087; each token is a
# thread-policy name `qos` | `tc-pacer` | `tc-both` with optional `+pin` for the compositor pin
# and `+noguard` to turn the renderer's CEF pump guard off (ADR 0106: on by default, NOPLAYOUT_CEF_PUMP_GUARD_US=10500;
# `+guard` is the explicit on), or `default` = the engine's own profile with both variables unset
# (ADR 0109 / D-049: tc-pacer, pin on on macOS arm64). An explicit token exports BOTH NOPLAYOUT_RT_POLICY
# and NOPLAYOUT_CEF_PIN_FRAMES (`qos` = rt qos AND pin 0; unset is no longer qos/pin-off).
# Default `tc-pacer+pin`, the first-air profile (D-049, ADR 0113); e.g. `S1A_VARIANTS="qos tc-pacer tc-pacer+pin"`
# triples the S1a time and records `variant`, `rtPolicy`, `cefPin`, `cefPumpGuard` and the
# engine's `timingProfile` per row), MEM_SECONDS
# (memory sample window per channel count, default 30), SKIP_MEMORY=1, SKIP_S1A=1, SKIP_S7A=1,
# S7A_RUNS (default 20), S7A_STATIC_SECONDS (default 600; 0 skips the control), S7A_KINDS
# (comma list from K1,K2,K2g,K2g-static,K3a,K4,cold,kill-mid-intro,kill-mid-intro-k1,k3a-mid-intro,
# e.g. K2g,kill-mid-intro; default all),
# S7A_CASES=0 (skip the cases), S7A_KEEP_LOGS (default 1: keep each S7a engine's log as
# results/<run>/s7a-engine-<engine dir>.log, where the engine's `timing profile:` line is read
# from; the rest of the S7a work dir is still removed; 0 drops them),
# RUN_TAG (suffix on the results folder, e.g. `loaded` -> results/<host>-<UTC>-loaded),
# REFERENCE=1 (only on the reference
# machine, D-020: S7a then reports pass/FAIL against the fail lines instead of "provisional").
# S7a runs the ENGINE's default timing profile (both diagnostic variables unset, ADR 0109) and
# records what the engine logs say it ran, the kit version, the session and the static control.
# Every run gets its own results/<host>-<UTC>[-tag]/ folder: a failed attempt is never
# overwritten by the next one.
# Run it between shows only: with the defaults it loads the machine for about 1 h 40 min
# (S1a + S2 about 45 min, S7a about 55 min).
set -u
KIT="$(cd "$(dirname "$0")" && pwd)"
cd "$KIT"
BIN="$KIT/bin"
export NOPLAYOUT_BIN="$BIN" NOPLAYOUT_HOST_DIR="$BIN/host"
STAMP=$(date -u +%Y%m%dT%H%M%SZ)
HOST=$(scutil --get LocalHostName 2>/dev/null || hostname -s)
OUT="$KIT/results/$HOST-$STAMP${RUN_TAG:+-$RUN_TAG}"
mkdir -p "$OUT"
LOG="$OUT/log.txt"
exec > >(tee -a "$LOG") 2>&1
FRAMES=${FRAMES:-}
MEM_SECONDS=${MEM_SECONDS:-30}
export TMPDIR="$OUT/tmp"
mkdir -p "$TMPDIR"
echo "noPlayout M1 timing kit: $OUT"

json_str() { printf '"%s"' "$(printf '%s' "$1" | tr -d '"\\' | tr '\n' ' ')"; }
# 1 -> true, 0 -> false, else null. A function, not an inline `case` inside $(...): macOS /bin/bash
# 3.2 ends the substitution at the first `1)` and writes the rest literally (invalid results.json).
json_pin() { if [ "$1" = 1 ]; then echo true; elif [ "$1" = 0 ]; then echo false; else echo null; fi; }

# --- Machine and session -----------------------------------------------------------------
SESSION=$(launchctl managername 2>/dev/null || echo unknown)
MACHINE=$(printf '{"model":%s,"cpu":%s,"memBytes":%s,"os":%s,"build":%s,"session":%s,"kit":%s}' \
  "$(json_str "$(sysctl -n hw.model)")" \
  "$(json_str "$(sysctl -n machdep.cpu.brand_string)")" \
  "$(sysctl -n hw.memsize)" \
  "$(json_str "$(sw_vers -productVersion)")" \
  "$(json_str "$(sw_vers -buildVersion)")" \
  "$(json_str "$SESSION")" \
  "$(json_str "$(cat "$KIT/VERSION" 2>/dev/null || echo unknown)")")
echo "machine: $MACHINE"
TIMER=$("$BIN/noplayout-output" --bench-timer)
echo "timer: $TIMER"
KITV=$(cat "$KIT/VERSION" 2>/dev/null || echo unknown)
# The effective timing profile from engine logs (ADR 0109): the engine's own
# `timing profile: rt=<v> (<default|explicit>) pin=<v> (<default|explicit>)` line, one per child
# launch; distinct values joined with `;`, `unknown` when no log carries it. Read, never assumed.
# (Twin of the helpers in m2-timing.command, kept in step by hand.)
EXPECTED_PROFILE="rt=tc-pacer (default) pin=1 (default)"
profile_from_logs() { # <engine.log…>
  local p
  p=$(cat "$@" 2>/dev/null | grep -ao 'timing profile: rt=[^ ]* ([a-z]*) pin=[^ ]* ([a-z]*)' | sed 's/^timing profile: //' | sort -u | paste -sd';' -)
  if [ -n "$p" ]; then printf '%s' "$p"; else printf 'unknown'; fi
}
profile_line() { # <profile string>
  if [ "$1" = "$EXPECTED_PROFILE" ]; then
    printf 'first-air profile (engine default, ADR 0109 / D-049): rt=tc-pacer pin=1'
  else
    printf 'timing profile from the engine logs: %s (NOT the first-air default %s)' "$1" "$EXPECTED_PROFILE"
  fi
}
profile_json() { # <profile string>
  printf '{"timingProfile":%s,"expected":%s,"firstAirProfile":%s}' "$(json_str "$1")" "$(json_str "$EXPECTED_PROFILE")" "$([ "$1" = "$EXPECTED_PROFILE" ] && echo true || echo false)"
}

# --- S2: paint-path cost -------------------------------------------------------------------
S2=$("$BIN/noplayout-output" --bench-s2)
echo "s2: $S2"

# --- S1a: pacing through the real renderer and the oracle ----------------------------------
S1A="[]"
if [ "${SKIP_S1A:-0}" != 1 ]; then
  rows=()
  # Each variant token: `<rt-policy>[+pin][+guard|+noguard]` or `default` (ADR 0085, ADR 0087,
  # ADR 0106, ADR 0109). The output and renderer read NOPLAYOUT_RT_POLICY /
  # NOPLAYOUT_CEF_PIN_FRAMES / NOPLAYOUT_CEF_PUMP_GUARD_US and log what they got in engine.log;
  # the engine's `timing profile:` line says whether each value was its default or explicit.
  # An explicit token exports both variables (unset = the engine's default, not qos/pin-off).
  for variant in ${S1A_VARIANTS:-tc-pacer+pin}; do
    if [ "$variant" = default ]; then
      rt="" pin=""
    else
      rt=${variant%%+*}
      pin=0
      case "$variant" in *+pin*) pin=1 ;; esac
    fi
    guard=10500
    case "$variant" in *+noguard*) guard=0 ;; esac
    for rate in 60000/1001 50; do
      for mode in A B; do
        n=${FRAMES:-$([ "$rate" = 50 ] && echo 30000 || echo 35964)}
        echo "s1a: mode $mode rate $rate 1920x1080, $n frames, variant $variant (rt ${rt:-engine default}, pin ${pin:-engine default}, pump guard $guard us)"
        export NOPLAYOUT_RATE=$rate NOPLAYOUT_SIZE=1920x1080 NOPLAYOUT_CEF_PUMP_GUARD_US=$guard
        if [ "$variant" = default ]; then
          unset NOPLAYOUT_RT_POLICY NOPLAYOUT_CEF_PIN_FRAMES
        else
          export NOPLAYOUT_RT_POLICY=$rt NOPLAYOUT_CEF_PIN_FRAMES=$pin
        fi
        # The S1a rows are first-air judgments (D-038, ADR 0104: A 59.94 on macOS arm64 may
        # show up to 3 attributed repeats per 10 min); the fault checks and CI keep zero.
        export NOPLAYOUT_ORACLE_FIRST_AIR=1
        R=$(PORT=18690 bash "$KIT/scripts/dev-oracle-run.sh" "$mode" "$n" | tail -1)
        unset NOPLAYOUT_RATE NOPLAYOUT_SIZE NOPLAYOUT_RT_POLICY NOPLAYOUT_CEF_PIN_FRAMES NOPLAYOUT_CEF_PUMP_GUARD_US NOPLAYOUT_ORACLE_FIRST_AIR
        case "$R" in "{"*) ;; *) R='{"error":"no report"}' ;; esac
        rowdir="$OUT/s1a-$mode-${rate%%/*}-$variant"
        mv "$TMPDIR/np-oracle-$mode" "$rowdir" 2>/dev/null
        rm -rf "$rowdir/dump"
        profile=$(profile_from_logs "$rowdir/engine.log")
        echo "s1a: mode $mode rate $rate variant $variant: timing profile $profile"
        rows+=("{\"mode\":\"$mode\",\"rate\":\"$rate\",\"size\":\"1920x1080\",\"frames\":$n,\"variant\":\"$variant\",\"rtPolicy\":$(if [ -n "$rt" ]; then json_str "$rt"; else echo null; fi),\"cefPin\":$(json_pin "$pin"),\"cefPumpGuardUs\":$guard,\"timingProfile\":$(json_str "$profile"),\"kit\":$(json_str "$KITV"),\"session\":$(json_str "$SESSION"),\"report\":$R}")
      done
    done
  done
  S1A="[$(IFS=,; echo "${rows[*]}")]"
fi

# --- S2 memory: process tree RSS, 1 and 2 channels, Basketball on-air set ------------------
# Sum of RSS over the engine and every descendant (output, renderers, CEF helpers), in KiB.
tree_rss() {
  ps -A -o pid=,ppid=,rss= | awk -v roots="$*" '
    { pid[NR]=$1; ppid[NR]=$2; rss[NR]=$3 }
    END {
      n = split(roots, r, " "); for (i = 1; i <= n; i++) keep[r[i]] = 1
      do { added = 0
        for (i = 1; i <= NR; i++) if (!(pid[i] in keep) && (ppid[i] in keep)) { keep[pid[i]] = 1; added = 1 }
      } while (added)
      for (i = 1; i <= NR; i++) if (pid[i] in keep) total += rss[i]
      print total + 0 }'
}

start_channel() { # <index>; sets STARTED_PID (runs in this shell so `wait` can reap it)
  local i=$1 port=$((18700 + $1)) d="$TMPDIR/mem-$1"
  mkdir -p "$d"
  NOPLAYOUT_DATA_DIR="$d/data" NOPLAYOUT_UI_TOKEN="mem$i" "$BIN/noplayout-engine" --port "$port" >"$d/engine.log" 2>&1 &
  STARTED_PID=$!
}

load_on_air_set() { # <index>
  local port=$((18700 + $1)) d="$TMPDIR/mem-$1" layer=10
  for _ in $(seq 1 100); do grep -q "PageLoaded" "$d/engine.log" && break; sleep 0.2; done
  sleep 2
  for g in bball-scorebug bball-ticker bball-sponsor-bug; do
    local m
    m=$(NOPLAYOUT_UI_TOKEN="mem$1" "$BIN/noplayout-engine" ctl --port "$port" import "$KIT/fixtures/basketball-ograf-package/$g" |
      sed -n 's/.*"manifestUrl":"\([^"]*\)".*/\1/p')
    r=$(NOPLAYOUT_UI_TOKEN="mem$1" "$BIN/noplayout-engine" ctl --port "$port" load $layer "$m")
    case "$r" in *'"statusCode":200'*) ;; *) echo "memory: load $g on channel $1 FAILED: $r" ;; esac
    NOPLAYOUT_UI_TOKEN="mem$1" "$BIN/noplayout-engine" ctl --port "$port" play $layer >/dev/null
    layer=$((layer + 10))
  done
}

stop_channel() { # <index> <pid> <channels>; keeps the engine log (a recovery in the memory
  # phase, like the M2 mini's 504 "renderer lost before result" on 2026-11-28, needs it)
  curl -s -X POST -H "x-noplayout-token: mem$1" "http://127.0.0.1:$((18700 + $1))/api/v1/internal/shutdown" >/dev/null
  wait "$2" 2>/dev/null
  cp "$TMPDIR/mem-$1/engine.log" "$OUT/memory-$3ch-engine-$1.log" 2>/dev/null
  rm -rf "$TMPDIR/mem-$1"
}

pressure() { sysctl -n kern.memorystatus_vm_pressure_level 2>/dev/null || echo 0; }
swap_used() { sysctl -n vm.swapusage 2>/dev/null | sed -n 's/.*used = \([0-9.]*\)M.*/\1/p'; }

MEM="[]"
if [ "${SKIP_MEMORY:-0}" != 1 ]; then
  rows=()
  for channels in 1 2; do
    echo "memory: $channels channel(s), Basketball on-air set, ${MEM_SECONDS}s"
    pids=()
    for i in $(seq 1 "$channels"); do start_channel "$i"; pids+=("$STARTED_PID"); done
    for i in $(seq 1 "$channels"); do load_on_air_set "$i"; done
    swap0=$(swap_used)
    max=0 sum=0 n=0 pmax=0
    for _ in $(seq 1 "$MEM_SECONDS"); do
      sleep 1
      kb=$(tree_rss "${pids[@]}")
      [ "$kb" -gt "$max" ] && max=$kb
      sum=$((sum + kb)) n=$((n + 1))
      p=$(pressure); [ "$p" -gt "$pmax" ] && pmax=$p
    done
    swap1=$(swap_used)
    procs=$(ps -A -o pid=,ppid= | awk -v roots="${pids[*]}" '
      { pid[NR]=$1; ppid[NR]=$2 } END { n=split(roots,r," "); for(i=1;i<=n;i++) k[r[i]]=1
      do { a=0; for(i=1;i<=NR;i++) if(!(pid[i] in k) && (ppid[i] in k)) { k[pid[i]]=1; a=1 } } while(a)
      c=0; for (x in k) c++; print c }')
    for i in $(seq 1 "$channels"); do stop_channel "$i" "${pids[$((i - 1))]}" "$channels"; done
    rows+=("{\"channels\":$channels,\"processes\":$procs,\"rssMaxMiB\":$((max / 1024)),\"rssMeanMiB\":$((sum / (n > 0 ? n : 1) / 1024)),\"swapUsedMiBBefore\":${swap0:-0},\"swapUsedMiBAfter\":${swap1:-0},\"pressureLevelMax\":$pmax}")
    echo "memory: ${rows[${#rows[@]}-1]}"
  done
  MEM="[$(IFS=,; echo "${rows[*]}")]"
fi

# The memory rows run one engine per channel (M1 has one channel per engine), so a 2-channel
# row counts the engine and UI twice: an upper bound. Preview browsers arrive with the UI (M3)
# and are not in these numbers.

# --- S7a: recovery at paint level (K1, K2, K2g, K3a, K4, cold; cases; static-scene control) --
# The numbers are labelled provisional unless REFERENCE=1 *and* this is the GUI (Aqua) session:
# the binding run is the M2 Mac mini's (D-020/D-021). See docs/spikes/S7a-recovery.md.
S7A='"skipped"'
S7A_RC=null
S7A_PROFILE=unknown
if [ "${SKIP_S7A:-0}" != 1 ]; then
  ref=""
  if [ "${REFERENCE:-0}" = 1 ] && [ "$SESSION" = Aqua ]; then ref=--reference; fi
  kinds=""
  if [ -n "${S7A_KINDS:-}" ]; then kinds="--kinds $S7A_KINDS"; fi
  cases="--cases"
  if [ "${S7A_CASES:-1}" = 0 ]; then cases=""; fi
  # S7a runs the ENGINE's default timing profile (ADR 0109: both diagnostic variables unset, so
  # the engine sets tc-pacer, pin 1 on macOS arm64 itself); what ran is read back from the engine
  # logs below, never assumed. 1080p59.94 (ADR 0111: the size is explicit too).
  unset NOPLAYOUT_RT_POLICY NOPLAYOUT_CEF_PIN_FRAMES
  export NOPLAYOUT_SIZE=1920x1080
  echo "s7a: ${S7A_RUNS:-20} runs per kind (${S7A_KINDS:-all kinds}), static-scene ${S7A_STATIC_SECONDS:-600}s, cases ${cases:-skipped}, ${ref:-provisional}, engine default timing profile (both variables unset, ADR 0109), 1920x1080, kit $KITV, session $SESSION"
  # S7A_KEEP_LOGS (default 1): the harness keeps its work dir (NOPLAYOUT_S7A_KEEP) so the engine
  # logs can be copied out below; $TMPDIR is still removed at the end (no cef-cache kept).
  if [ "${S7A_KEEP_LOGS:-1}" = 1 ]; then export NOPLAYOUT_S7A_KEEP=1; fi
  # shellcheck disable=SC2086 # $ref, $kinds and $cases are empty or fixed words
  "$BIN/noplayout-conformance" s7a --bin "$BIN" --host "$BIN/host" --fixtures "$KIT/fixtures" \
    --work "$TMPDIR/s7a" --runs "${S7A_RUNS:-20}" --static-seconds "${S7A_STATIC_SECONDS:-600}" \
    $kinds $cases $ref --out "$OUT/s7a.json"
  S7A_RC=$?
  echo "s7a: exit $S7A_RC"
  unset NOPLAYOUT_SIZE
  if [ "${S7A_KEEP_LOGS:-1}" = 1 ]; then
    n=0
    for f in "$TMPDIR"/s7a/*/engine.log; do
      [ -f "$f" ] || continue
      cp "$f" "$OUT/s7a-engine-$(basename "$(dirname "$f")").log" && n=$((n + 1))
    done
    echo "s7a: $n engine log(s) kept as $OUT/s7a-engine-*.log"
    S7A_PROFILE=$(profile_from_logs "$OUT"/s7a-engine-*.log)
  else
    S7A_PROFILE=$(profile_from_logs "$TMPDIR"/s7a/*/engine.log)
  fi
  echo "s7a: $(profile_line "$S7A_PROFILE")"
  if [ -s "$OUT/s7a.json" ]; then S7A=$(cat "$OUT/s7a.json"); else S7A='{"error":"no s7a report"}'; fi
fi

# s7a is the conformance tool's own JSON; what it ran under sits beside it (s7aRun: the
# engine-default profile as read from its engine logs, the kit, the session, the exit code).
printf '{"kit":"noplayout-m1-timing","kitVersion":%s,"stamp":"%s","machine":%s,"timer":%s,"s2":%s,"s1a":%s,"memory":%s,"s7a":%s,"s7aRun":{"variant":"engine-default","profile":%s,"exit":%s,"kit":%s,"session":%s,"size":"1920x1080","staticSeconds":%s},"notes":"memory rows: one engine per channel (upper bound); no preview browsers in M1"}\n' \
  "$(json_str "$KITV")" "$STAMP" "$MACHINE" "$TIMER" "$S2" "$S1A" "$MEM" "$S7A" "$(profile_json "$S7A_PROFILE")" "$S7A_RC" "$(json_str "$KITV")" "$(json_str "$SESSION")" "${S7A_STATIC_SECONDS:-600}" >"$OUT/results.json"
[ "${KEEP_TMP:-0}" = 1 ] || rm -rf "$TMPDIR"
echo "results: $OUT/results.json"
echo DONE
