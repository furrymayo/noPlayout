#!/bin/bash
# noPlayout M2 timing kit: the D-043 second-machine row, RECEIVER side. Run this on the OTHER
# Mac (Apple silicon, NDI runtime installed, this kit folder copied over), not on the sender.
# It is the D-038 first-air row (1080p59.94 A, 10 minutes, 35,964 judged frames) judged by
# `noplayout-oracle receive` on this machine from the sender RUN-D043-SENDER.command puts on the
# network. Here a gap in arrival is the sender's or the network's, never this receiver's own
# host sharing a CPU with the sender, so the row's `arrivalGaps` verdict counts (D-043; same-host
# S1b rows report it but cannot separate the two, ADR 0094 §8).
#
# Two phases, matching the sender's: (1) the alpha round-trip reference (D-036, ADR 0103): the
# plain reference sender "<NAME> Reference" is received for 300 judged frames and its report is
# the row's `--alpha-reference`; if it does not appear within REF_FIND seconds the row is judged
# with the absolute 1 LSB rule and says so (`alphaRoundTripMode`); (2) the row: source "<NAME>"
# (exact name match: "<host> (<NAME>)" only, so OBS or Studio Monitor on this machine and
# "NOPLAYOUT Main FILL/KEY" from a bench engine are never picked), FIRST_AIR judgement (D-038,
# D-039/040/042/044) with `frames.csv` (`arrivalUs` per frame) for an exact offline re-judge
# (the repo's scripts/rejudge-d039.py --frames-dir; not shipped in the kit). Start THIS first, then the sender; it waits up to FIND
# seconds for each source. Results: ONE self-contained folder, results/<host>-<UTC>-d043-receiver/
# (log.txt, ref.json, ref.log, report.json, receiver.log, frames.csv, results.json, ~5 MB), made by
# this script: nothing already under results/ is read or needed, so the kit folder can be copied
# over without it. At DONE the folder is revealed in Finder for AirDrop back to the M2 mini.
# The kit folder usually arrives here by AirDrop or a USB stick, which can quarantine the files
# (Gatekeeper then kills the ad-hoc-signed oracle) and may drop the execute bit: this script
# clears both on the one program it runs, bin/noplayout-oracle, before anything else; the
# .command itself needs `chmod +x` once (BENCH.md §C step 1) or Finder will not run it.
# Double-click in Finder, Aqua session (a gateway/SSH shell coalesces timers: not evidence).
# Knobs: NAME (default "NOPLAYOUT D043", the sender's default), FRAMES (default 35964), FIND
# (default 600 s for the row), REF_FIND (default 900 s for the reference), REFERENCE (default 1).
set -u
KIT="$(cd "$(dirname "$0")" && pwd)"
cd "$KIT" || exit 1
BIN="$KIT/bin"
NAME=${NAME:-NOPLAYOUT D043}
FRAMES=${FRAMES:-35964}
FIND=${FIND:-600}
REF_FIND=${REF_FIND:-900}
RATE=60000/1001
STAMP=$(date -u +%Y%m%dT%H%M%SZ)
HOST=$(scutil --get LocalHostName 2>/dev/null || hostname -s)
OUT="$KIT/results/$HOST-$STAMP-d043-receiver"
mkdir -p "$OUT"
LOG="$OUT/log.txt"
exec > >(tee -a "$LOG") 2>&1
echo "noPlayout D-043 receiver: $OUT"

# shellcheck disable=SC1003 # the tr set is a double quote and a backslash
json_str() { printf '"%s"' "$(printf '%s' "$1" | tr -d '"\\' | tr '\n' ' ')"; }
now() { date -u +%Y-%m-%dT%H:%M:%SZ; }
# A top-level scalar or array field of a one-line report (the report's keys are unique at the
# top level; nested per-step objects use other names).
jv() { printf '%s' "$2" | sed -E -n "s/.*\"$1\":(\[[^]]*\]|[^,}]*).*/\1/p" | head -1; }

# --- Machine, session, evidence label (as m2-timing.command) ----------------------------------
SESSION=$(launchctl managername 2>/dev/null || echo unknown)
LABEL="provisional: not REFERENCE=1; not a pass"
if [ "${REFERENCE:-1}" = 1 ]; then
  if [ "$SESSION" = Aqua ]; then
    LABEL="reference run (REFERENCE=1, Aqua session, D-020; receiver on a second machine, D-043)"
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

# --- The copied kit: quarantine + execute bit on the one program this script runs ---------------
# AirDrop / USB copies carry com.apple.quarantine (Gatekeeper kills the ad-hoc-signed oracle with
# "killed" or a "cannot be opened" dialog) and may lose the execute bit. Both fixed here, once.
ORACLE="$BIN/noplayout-oracle"
[ -f "$ORACLE" ] || { echo "kit incomplete: $ORACLE is missing (copy the whole kit folder, bin/ included)"; echo DONE; exit 4; }
if xattr -p com.apple.quarantine "$ORACLE" >/dev/null 2>&1; then
  xattr -d com.apple.quarantine "$ORACLE" 2>/dev/null && echo "kit: cleared the quarantine mark on bin/noplayout-oracle (copied kit)"
fi
if [ ! -x "$ORACLE" ]; then
  chmod +x "$ORACLE" 2>/dev/null && echo "kit: restored the execute bit on bin/noplayout-oracle (copied kit)"
fi
[ -x "$ORACLE" ] || { echo "kit: $ORACLE is not executable and chmod +x failed; run: chmod +x $ORACLE"; echo DONE; exit 4; }

# --- NDI runtime -------------------------------------------------------------------------------
NDI=$("$BIN/noplayout-oracle" receive --name "NOPLAYOUT probe $$" --find-timeout 1 --frames 1 2>&1 | head -5)
case "$NDI" in
  *"skipped: NDI runtime not found"*)
    echo "ndi: $NDI"
    echo "no NDI runtime on this Mac (it is /usr/local/lib/libndi.dylib on the minis): nothing can be received"
    printf '{"kit":"noplayout-d043-receiver","stamp":"%s","machine":%s,"ndiRuntime":"not found","reference":{"skipped":"no NDI runtime"},"row":{"skipped":"no NDI runtime"}}\n' \
      "$STAMP" "$MACHINE" >"$OUT/results.json"
    echo DONE; exit 3 ;;
  ""|*"Permission denied"*|*"Killed"*|*"killed"*|*"cannot be opened"*|*"Operation not permitted"*|*"Bad CPU type"*)
    echo "ndi: the oracle did not run (${NDI:-no output}); a quarantined or non-executable kit copy looks like this."
    echo "In Terminal on this Mac: xattr -cr $KIT; chmod +x $KIT/*.command $ORACLE   then double-click again"
    printf '{"kit":"noplayout-d043-receiver","stamp":"%s","machine":%s,"ndiRuntime":"probe failed","probe":%s,"reference":{"skipped":"oracle did not run"},"row":{"skipped":"oracle did not run"}}\n' \
      "$STAMP" "$MACHINE" "$(json_str "$NDI")" >"$OUT/results.json"
    echo DONE; exit 4 ;;
  *) NDI_VERSION=$(printf '%s' "$NDI" | grep -o 'NDI runtime [^)]*' | head -1 | sed 's/NDI runtime //')
     echo "ndi: runtime found${NDI_VERSION:+ ($NDI_VERSION)}" ;;
esac

# --- Phase 1: the alpha round-trip reference at this receiver (D-036) ------------------------
# Looked for in 15 s finds up to REF_FIND. If the ROW source "<NAME>" is visible instead (the
# sender was started first and its reference phase is over), the reference is skipped and the row
# is judged with the absolute rule rather than missing the row too.
REF="$OUT/ref.json"
REF_START=$(now)
echo "reference: waiting up to ${REF_FIND}s for \"$NAME Reference\" (start RUN-D043-SENDER.command on the sender now) from $REF_START"
REF_RC=2; waited=0; REF_NOTE=""
: >"$OUT/ref.log"
while :; do
  "$BIN/noplayout-oracle" receive --name "$NAME Reference" --layout fill-alpha --fill unshaped --mode A --rate "$RATE" \
    --size 1920x1080 --frames 300 --warmup 120 --find-timeout 15 --lead-in-timeout 30 --frame-timeout 15 \
    >"$REF" 2>>"$OUT/ref.log"
  REF_RC=$?
  case "$(tail -1 "$REF" 2>/dev/null)" in "{"*) break ;; esac
  if tail -3 "$OUT/ref.log" | grep -q "not found within"; then
    waited=$((waited + 15))
    if tail -3 "$OUT/ref.log" | grep -q "($NAME)\""; then
      REF_NOTE="skipped: \"$NAME\" (the row) was already on the network after ${waited}s; the sender was started before this receiver"
      echo "reference: $REF_NOTE"; break
    fi
    if [ "$waited" -ge "$REF_FIND" ]; then REF_NOTE="not found within ${REF_FIND}s"; break; fi
    [ $((waited % 60)) -eq 0 ] && echo "reference: still waiting (${waited}s)"
    continue
  fi
  REF_NOTE="receiver error (exit $REF_RC)"; break # found but failed: no retry, the row still runs
done
REF_END=$(now)
R=$(tail -1 "$REF" 2>/dev/null)
ALPHA_MODE="absolute (no reference)"
case "$R" in
  "{"*)
    ALPHA_MODE="differential: ref.json"
    echo "reference: received $(jv sourcesFound "$R"), alpha round trip max $(jv alphaRoundTripMaxErr "$R") LSB; receiver rows (informational, its sender is not under test): $(jv failures "$R"); exit $REF_RC at $REF_END"
    REFJ="{\"source\":$(json_str "$NAME Reference"),\"start\":\"$REF_START\",\"end\":\"$REF_END\",\"receiveExit\":$REF_RC,\"maxErr\":$(jv alphaRoundTripMaxErr "$R"),\"informationalFailures\":$(jv failures "$R"),\"path\":$(json_str "$REF")}" ;;
  *)
    echo "reference: no report ($REF_NOTE); the row judges the alpha round trip absolutely (1 LSB), not differentially"
    rm -f "$REF"; REF=""
    REFJ="{\"source\":$(json_str "$NAME Reference"),\"start\":\"$REF_START\",\"end\":\"$REF_END\",\"receiveExit\":$REF_RC,\"error\":$(json_str "$REF_NOTE")}" ;;
esac

# --- Phase 2: the D-038 row at this receiver -------------------------------------------------
if [ -n "$REF" ]; then set -- --alpha-reference "$REF"; else set --; fi
ROW_START=$(now)
echo "row: waiting up to ${FIND}s for \"$NAME\"; then 120 warm-up + $FRAMES judged frames at $RATE, mode A, fill-alpha, first-air judgement (D-038), alpha round trip $ALPHA_MODE; from $ROW_START"
NOPLAYOUT_ORACLE_FIRST_AIR=1 NOPLAYOUT_ORACLE_FRAMES_OUT="$OUT/frames.csv" \
"$BIN/noplayout-oracle" receive --name "$NAME" --layout fill-alpha --mode A --rate "$RATE" \
  --frames "$FRAMES" --warmup 120 --find-timeout "$FIND" --lead-in-timeout 90 --frame-timeout 30 "$@" \
  >"$OUT/report.json" 2>"$OUT/receiver.log"
RC=$?
ROW_END=$(now)
R=$(tail -1 "$OUT/report.json" 2>/dev/null)
case "$R" in
  "{"*)
    echo "row: receiver exit $RC at $ROW_END; source $(jv sourcesFound "$R"), runtime $(jv runtimeVersion "$R")"
    echo "row: frames $(jv frames "$R") judged, received $(jv fillReceived "$R"), lead-in $(jv leadIn "$R"), stopped early: $(jv stoppedEarly "$R")"
    echo "verdict: pass $(jv pass "$R") (partial $(jv partial "$R")); failures $(jv failures "$R")"
    echo "  arrivalGaps $(jv arrivalGaps "$R"), max arrival gap $(jv maxArrivalGapMs "$R") ms, at $(jv arrivalGapAt "$R")"
    echo "  repeats $(jv repeats "$R") (cap $(jv repeatCap "$R")), events $(jv eventsTotal "$R"), skips unpaired $(jv skipsUnpaired "$R"), timecode errors $(jv timecodeErrors "$R"), tears $(jv tears "$R")"
    echo "  step errors $(jv stepErrors "$R") (in events $(jv stepErrorsInEvents "$R"), judged $(jv stepErrorsJudged "$R")), lag band judged $(jv lagBandJudgedMs "$R") ms (limit $(jv lagBandLimitMs "$R"))"
    echo "  alpha round trip errors $(jv alphaRoundTripErrors "$R") of $(jv alphaRoundTripChecked "$R"), disconnects $(jv disconnects "$R"), fill/key tc mismatch $(jv fillKeyTcMismatch "$R")"
    [ -s "$OUT/frames.csv" ] && echo "  frames.csv: $(wc -l <"$OUT/frames.csv" | tr -d ' ') lines (arrivalUs per frame, for the exact offline re-judge in the repo)"
    ROWJ="{\"source\":$(json_str "$NAME"),\"mode\":\"A\",\"rate\":\"$RATE\",\"layout\":\"fill-alpha\",\"frames\":$FRAMES,\"firstAir\":true,\"alphaRoundTripMode\":$(json_str "$ALPHA_MODE"),\"start\":\"$ROW_START\",\"end\":\"$ROW_END\",\"receiveExit\":$RC,\"report\":$R}" ;;
  *)
    echo "row: no report (receiver exit $RC: $(tail -1 "$OUT/receiver.log" | cut -c1-200))"
    ROWJ="{\"source\":$(json_str "$NAME"),\"mode\":\"A\",\"rate\":\"$RATE\",\"layout\":\"fill-alpha\",\"frames\":$FRAMES,\"firstAir\":true,\"alphaRoundTripMode\":$(json_str "$ALPHA_MODE"),\"start\":\"$ROW_START\",\"end\":\"$ROW_END\",\"receiveExit\":$RC,\"error\":\"no report\"}" ;;
esac
printf '{"kit":"noplayout-d043-receiver","stamp":"%s","machine":%s,"ndiRuntime":%s,"reference":%s,"row":%s}\n' \
  "$STAMP" "$MACHINE" "$(json_str "${NDI_VERSION:-found (version not reported)}")" "$REFJ" "$ROWJ" >"$OUT/results.json"
echo "results: $OUT/results.json"
# One self-contained folder to send back to the M2 mini (AirDrop → its results/ folder). Revealed
# in Finder when there is a desktop session; harmless elsewhere.
echo "send back: the whole folder $OUT"
echo "  (right-click it in Finder → Share → AirDrop → the M2 mini; there, move it into /Users/Shared/noplayout-kit-m2/results/)"
[ "$SESSION" = Aqua ] && open -R "$OUT" 2>/dev/null
echo DONE
exit $RC
