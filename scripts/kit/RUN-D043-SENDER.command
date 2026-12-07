#!/bin/bash
# noPlayout M2 timing kit: the D-043 second-machine row, SENDER side (this Mac = the sender under
# test; the receiver is RUN-D043-RECEIVER.command on another Mac with the same kit folder, D-043,
# ADR 0094 §8). Nothing is judged here: the D-038 first-air row's `arrivalGaps` verdict comes
# from the receiver on the other machine, where a gap is the sender's or the network's and counts.
#
# Three phases; 1 and 2 in the order the receiver expects (start the RECEIVER first, then this):
#   0. real graphic (D-048/D-049), about 20 s, before anything is sent: a short-lived engine with the
#      row's exact profile plays the Basketball scorebug (its intro awaits Web Animations
#      `finished`, which the canvas oracle page never uses) alone; `play` must answer 200 with no
#      recovery, or the row is NOT first-air evidence whatever the receiver says
#      (`realGraphic.pass` in sender.json, exit 5).
#   1. reference: `noplayout-oracle send-ref` (the plain reference sender, no noPlayout output
#      code) as NDI source "<NAME> Reference" for REF_SECONDS (default 60 s), so the receiver
#      judges the alpha round trip differentially (D-036, ADR 0103) against the real network path;
#   2. row: the engine with the kit's renderer and output process plays fixtures/frame-oracle in
#      mode A at 1080p59.94 as NDI source "<NAME>" (one BGRA source, Fill + Alpha, Unshaped, the
#      S1b row's layout) under the kit's default variant `tc-pacer+pin` (the first-air profile,
#      D-049, ADR 0113) with the renderer's defaults (CEF pump guard on, ADR 0106), for SEND_SECONDS (default
#      780 s = 13 min: the receiver's 120-frame warm-up + 35,964 judged frames is 602 s, the rest is
#      its find and lead-in). Return in this window stops the row early;
# No local receiver, no `ndi-check`. The base name is "NOPLAYOUT D043" (not "NOPLAYOUT Main"), so
# a RUN-BENCH engine left running cannot be mistaken for this sender by the receiver's exact
# name match. Do not open "<NAME>" in Studio Monitor or OBS during the row: the oracle is to be
# its only receiver. Logs (engine.log carries the output's 1 Hz counters, the blocked-send and
# late-lane-wake lines, the renderer's stats) and sender.json go to
# results/<host>-<UTC>-d043-sender/. Double-click in Finder, Aqua session; the window prints DONE.
# Knobs: NAME, REF_SECONDS, SEND_SECONDS, PORT (default 18693), S1B_VARIANT (default tc-pacer+pin;
# the same tokens as S1B_VARIANTS in m2-timing.command), REAL_GRAPHIC=0 skips phase 0 (not
# first-air evidence then).
set -u
KIT="$(cd "$(dirname "$0")" && pwd)"
cd "$KIT" || exit 1
BIN="$KIT/bin"
export NOPLAYOUT_BIN="$BIN" NOPLAYOUT_HOST_DIR="$BIN/host"
NAME=${NAME:-NOPLAYOUT D043}
REF_SECONDS=${REF_SECONDS:-60}
SEND_SECONDS=${SEND_SECONDS:-780}
PORT=${PORT:-18693}
RATE=60000/1001
STAMP=$(date -u +%Y%m%dT%H%M%SZ)
HOST=$(scutil --get LocalHostName 2>/dev/null || hostname -s)
OUT="$KIT/results/$HOST-$STAMP-d043-sender"
mkdir -p "$OUT/data"
LOG="$OUT/log.txt"
exec > >(tee -a "$LOG") 2>&1
echo "noPlayout D-043 sender: $OUT"
echo "kit: $(cat "$KIT/VERSION" 2>/dev/null || echo unknown); session: $(launchctl managername 2>/dev/null || echo unknown); $(sysctl -n hw.model) $(sw_vers -productVersion)"
echo "sources this machine will advertise: \"$NAME Reference\" (phase 1), then \"$NAME\" (phase 2)"
echo "start RUN-D043-RECEIVER.command on the other Mac FIRST; it waits for these names."

# shellcheck disable=SC1003 # the tr set is a double quote and a backslash
json_str() { printf '"%s"' "$(printf '%s' "$1" | tr -d '"\\' | tr '\n' ' ')"; }
now() { date -u +%Y-%m-%dT%H:%M:%SZ; }

# --- NDI runtime (the output process needs it; without it there is nothing to send) ----------
NDI=$("$BIN/noplayout-oracle" receive --name "NOPLAYOUT probe $$" --find-timeout 1 --frames 1 2>&1 | head -5)
case "$NDI" in
  *"skipped: NDI runtime not found"*) echo "ndi: $NDI"; echo "no NDI runtime on this Mac: nothing to send"; echo DONE; exit 3 ;;
  *) echo "ndi: runtime found ($(printf '%s' "$NDI" | grep -o 'NDI runtime [^)]*' | head -1))" ;;
esac

# --- The row's profile (phase 0 and phase 2 run exactly this) -------------------------------
variant=${S1B_VARIANT:-tc-pacer+pin}
rt=${variant%%+*}
pin=0 guard=10500 lead=1.25
case "$variant" in *+pin*) pin=1 ;; esac
case "$variant" in *+noguard*) guard=0 ;; esac
# `+lead<NNN>` → begin-frame lead N.NN periods. Default 1.25 (ADR 0107, D-047; the kit sets it explicitly so the
# row says what ran); `+lead100` is the pre-D-047 value for an A/B (RUN-LEAD-AB.command).
case "$variant" in *+lead[0-9][0-9][0-9]*) lead=$(printf '%s\n' "$variant" | sed -n 's/.*+lead\([0-9]\)\([0-9][0-9]\).*/\1.\2/p') ;; esac
export NOPLAYOUT_UI_TOKEN=d043 NOPLAYOUT_DRIVE_MODE=A
# Explicit profile (ADR 0109: unset would be the engine's own default) and geometry (ADR 0111).
export NOPLAYOUT_RATE=$RATE NOPLAYOUT_SIZE=1920x1080 NOPLAYOUT_RT_POLICY=$rt NOPLAYOUT_CEF_PIN_FRAMES=$pin NOPLAYOUT_CEF_PUMP_GUARD_US=$guard NOPLAYOUT_BEGIN_FRAME_LEAD_PERIODS=$lead
export NOPLAYOUT_NDI_LAYOUT=fill-alpha
export RUST_LOG="${RUST_LOG:-info,noplayout_core::supervisor=debug}" NOPLAYOUT_RENDERER_STATS=1
E="$BIN/noplayout-engine"

# --- Phase 0: a real graphic plays under this profile (D-048/D-049) ----------------------------
# The canvas oracle page the row plays cannot show a graphic whose `play` never returns (the
# compositor pin's failure of 2026-12-05: the Basketball fixtures await Web Animations `finished`).
# So before anything is on the network under the row's name, a short-lived engine with EXACTLY the
# row's profile and environment (only the NDI source name differs, "<NAME> check", which the
# receiver's exact-name match ignores) imports the Basketball scorebug, loads it alone on layer 20,
# plays and stops it. `play` must answer 200, and no recovery may happen during the check (K2 /
# K2g / K3 / K6 record, warm promotion, cold restore; a standby rebuild is not one): a `play` that
# only finished on a replacement renderer is not a clean play. Otherwise the row is NOT first-air
# evidence whatever the receiver says (`realGraphic.pass` in sender.json, exit 5). The check
# engine's log is engine-realgraphic.log. REAL_GRAPHIC=0 skips it (then not first-air evidence).
ctl() { "$E" ctl --port "$PORT" "$@"; }
RG_FIX=fixtures/basketball-ograf-package/bball-scorebug
RG_LOG="$OUT/engine-realgraphic.log"
RG_PASS=false RG_NOTE="" RG_LOAD='"not run"' RG_PLAY='"not run"' RG_STOP='"not run"' RG_SECS=null RG_REC=""
if [ "${REAL_GRAPHIC:-1}" != 1 ]; then
  RG_NOTE="skipped (REAL_GRAPHIC=0): this row is not first-air evidence"
else
  mkdir -p "$OUT/data-rg"
  NOPLAYOUT_DATA_DIR="$OUT/data-rg" NOPLAYOUT_NDI_NAME="$NAME check" "$E" --port "$PORT" >"$RG_LOG" 2>&1 &
  RG_PID=$!
  for _ in $(seq 1 150); do grep -q "program page configured" "$RG_LOG" && break; sleep 0.2; done
  if ! kill -0 "$RG_PID" 2>/dev/null; then
    RG_NOTE="the check engine exited before the page was configured"
  else
    sleep 2
    RG_M=$(ctl import "$RG_FIX" | sed -n 's/.*"manifestUrl":"\([^"]*\)".*/\1/p')
    RG_LOAD=$(ctl load 20 "$RG_M" 2>&1)
    rg0=$(date +%s)
    RG_PLAY=$(ctl play 20 2>&1)
    RG_SECS=$(( $(date +%s) - rg0 ))
    RG_STOP=$(ctl stop 20 2>&1)
    sleep 1
    RG_REC=$(sed "s/$(printf '\033')\[[0-9;]*m//g" "$RG_LOG" | grep -aE 'K2: |K2g: |K3a|K3b|K6: |warm promotion|cold restore' | head -3 | cut -c1-160 | tr '\n' ' ')
    case "$RG_PLAY" in
      *'"result":{'*'"statusCode":200'*)
        if [ -z "$RG_REC" ]; then RG_PASS=true; RG_NOTE="play 200 in ${RG_SECS}s, no recovery"
        else RG_NOTE="play 200 in ${RG_SECS}s but only through a renderer recovery: $RG_REC"; fi ;;
      *) RG_NOTE="play did not answer 200 (${RG_SECS}s): $(printf '%s' "$RG_PLAY" | grep -o '"statusCode":[0-9]*\|"statusMessage":"[^"]*"' | tr '\n' ' ')${RG_REC:+; recovery: $RG_REC}" ;;
    esac
  fi
  curl -s -m 10 -X POST -H "x-noplayout-token: d043" "http://127.0.0.1:$PORT/api/v1/internal/shutdown" >/dev/null
  for _ in $(seq 1 60); do kill -0 "$RG_PID" 2>/dev/null || break; sleep 0.5; done
  if kill -0 "$RG_PID" 2>/dev/null; then kill "$RG_PID" 2>/dev/null; sleep 2; kill -9 "$RG_PID" 2>/dev/null; fi
  wait "$RG_PID" 2>/dev/null
  rm -rf "$OUT/data-rg"
fi
RG_PROFILE=$(grep -ao 'timing profile: rt=[^ ]* ([a-z]*) pin=[^ ]* ([a-z]*)' "$RG_LOG" 2>/dev/null | sed 's/^timing profile: //' | sort -u | paste -sd';' -)
if [ "$RG_PASS" = true ]; then
  echo "real graphic: PASS: bball-scorebug $RG_NOTE (load $(printf '%s' "$RG_LOAD" | grep -o '"statusCode":[0-9]*' | tail -1); profile ${RG_PROFILE:-unknown})"
else
  echo "real graphic: FAIL: bball-scorebug $RG_NOTE (profile ${RG_PROFILE:-unknown})"
  echo "FIRST-AIR ROW NOT VALID: a real (Web Animations) graphic did not play cleanly under this profile; the row still runs, but the receiver's verdict will not make it first-air evidence."
fi
RG_J="{\"fixture\":\"basketball-ograf-package/bball-scorebug\",\"layer\":20,\"pass\":$RG_PASS,\"playSeconds\":$RG_SECS,\"timingProfile\":$(json_str "${RG_PROFILE:-unknown}"),\"note\":$(json_str "$RG_NOTE"),\"load\":$(json_str "$RG_LOAD"),\"play\":$(json_str "$RG_PLAY"),\"stop\":$(json_str "$RG_STOP")}"

# --- Phase 1: the plain reference sender (D-036) ----------------------------------------------
REF_FRAMES=$(( REF_SECONDS * 60000 / 1001 ))
REF_START=$(now)
echo "reference: sending \"$NAME Reference\" fill-alpha unshaped $RATE 1920x1080 for ${REF_SECONDS}s ($REF_FRAMES frames) from $REF_START"
"$BIN/noplayout-oracle" send-ref --name "$NAME Reference" --layout fill-alpha --fill unshaped --rate "$RATE" \
  --size 1920x1080 --frames "$REF_FRAMES" >"$OUT/send-ref.log" 2>&1
REF_RC=$?
REF_END=$(now)
echo "reference: sender exit $REF_RC at $REF_END ($(tail -1 "$OUT/send-ref.log" | cut -c1-200))"

# --- Phase 2: the engine, the D-038 row's sender ----------------------------------------------
export NOPLAYOUT_DATA_DIR="$OUT/data" NOPLAYOUT_NDI_NAME="$NAME"
ROW_START=$(now)
echo "row: engine mode A rate $RATE, source \"$NAME\" fill-alpha, variant $variant (rt $rt, pin $pin, pump guard $guard us, begin-frame lead $lead periods), ${SEND_SECONDS}s from $ROW_START"
"$E" --port "$PORT" >"$OUT/engine.log" 2>&1 &
PID=$!
for _ in $(seq 1 150); do grep -q "program page configured" "$OUT/engine.log" && break; sleep 0.2; done
ctl() { "$E" ctl --port "$PORT" "$@"; }
if ! kill -0 "$PID" 2>/dev/null; then
  echo "row: the engine exited before the page was configured; see $OUT/engine.log"
  LOAD='"engine exited"'; PLAY='"engine exited"'; ROW_RC=2
else
  M=$(ctl import fixtures/frame-oracle | sed -n 's/.*"manifestUrl":"\([^"]*\)".*/\1/p')
  LOAD=$(ctl load 10 "$M"); echo "load: $LOAD"
  PLAY=$(ctl play 10); echo "play: $PLAY"
  echo "row: sending; the receiver on the other Mac judges. Return here stops early; otherwise ${SEND_SECONDS}s."
  echo "row: leave this window alone until it prints DONE (the receiver's DONE comes first, about a minute and a half earlier)."
  t=0
  step=60; [ "$step" -gt "$SEND_SECONDS" ] && step=$SEND_SECONDS
  ROW_T0=$(date +%s)
  while [ "$t" -lt "$SEND_SECONDS" ]; do
    # Return stops early (rc 0). On a terminal, `read -t` times out; on /bin/bash 3.2 (what
    # the minis run) that timeout is rc 1, the same as EOF, so the two cannot be told apart by
    # rc (run 1's stats lines came every 120 s labelled 60, 120, …: a timeout rc 1 fell
    # through to the sleep). Without a terminal (a scripted smoke run with stdin from
    # /dev/null) `read` would return EOF at once and race through the window: plain sleep.
    if [ -t 0 ]; then
      it0=$(date +%s)
      read -r -t "$step" _; rc=$?
      if [ "$rc" -eq 0 ]; then echo "row: stopped by hand at $(( $(date +%s) - ROW_T0 ))s"; break; fi
      # Ctrl-D on the terminal is also rc 1 and returns at once: finish the step asleep.
      d=$(( $(date +%s) - it0 )); [ "$d" -lt "$step" ] && sleep $((step - d))
    else
      sleep "$step"
    fi
    t=$(( $(date +%s) - ROW_T0 ))
    [ "$t" -lt "$SEND_SECONDS" ] && echo "row: ${t}s $(grep "output stats" "$OUT/engine.log" | tail -1 | sed 's/.*OutputStats/OutputStats/' | cut -c1-160)"
  done
  ROW_RC=0
fi
ROW_END=$(now)

curl -s -m 10 -X POST -H "x-noplayout-token: d043" "http://127.0.0.1:$PORT/api/v1/internal/shutdown" >/dev/null
for _ in $(seq 1 60); do kill -0 "$PID" 2>/dev/null || break; sleep 0.5; done
if kill -0 "$PID" 2>/dev/null; then
  echo "row: the engine did not stop within 30 s of shutdown; killing it"
  kill "$PID" 2>/dev/null; sleep 2; kill -9 "$PID" 2>/dev/null
fi
wait "$PID" 2>/dev/null
echo "row: engine exit $? at $(now) (row ended $ROW_END)"
STATS=$(grep "output stats" "$OUT/engine.log" | tail -1 | sed 's/.*OutputStats/OutputStats/' | cut -c1-400)
echo "counters: $STATS"
echo "blocked sends: $(grep -c 'blocked send' "$OUT/engine.log"); late lane wakes: $(grep -c 'late lane wake' "$OUT/engine.log"); late begin-frames: $(grep -c 'late begin-frame' "$OUT/engine.log")"
# The engine's own `timing profile:` line (ADR 0109), read back rather than assumed.
PROFILE=$(grep -ao 'timing profile: rt=[^ ]* ([a-z]*) pin=[^ ]* ([a-z]*)' "$OUT/engine.log" | sed 's/^timing profile: //' | sort -u | paste -sd';' -)
echo "timing profile (engine log): ${PROFILE:-unknown}"
# `host` is a label, never this Mac's name (ADR 0112: evidence carries no machine identifiers;
# HOST_LABEL overrides, e.g. m2mini).
printf '{"kit":"noplayout-d043-sender","stamp":"%s","kitVersion":%s,"host":%s,"session":%s,"name":%s,"reference":{"source":%s,"seconds":%s,"frames":%s,"start":"%s","end":"%s","exit":%s},"row":{"source":%s,"mode":"A","rate":"%s","size":"1920x1080","layout":"fill-alpha","variant":"%s","rtPolicy":"%s","cefPin":%s,"cefPumpGuardUs":%s,"beginFrameLeadPeriods":%s,"timingProfile":%s,"seconds":%s,"start":"%s","end":"%s","load":%s,"play":%s,"exit":%s,"lastCounters":%s},"realGraphic":%s}\n' \
  "$STAMP" "$(json_str "$(cat "$KIT/VERSION" 2>/dev/null || echo unknown)")" "$(json_str "${HOST_LABEL:-sender}")" \
  "$(json_str "$(launchctl managername 2>/dev/null || echo unknown)")" "$(json_str "$NAME")" \
  "$(json_str "$NAME Reference")" "$REF_SECONDS" "$REF_FRAMES" "$REF_START" "$REF_END" "$REF_RC" \
  "$(json_str "$NAME")" "$RATE" "$variant" "$rt" "$([ "$pin" = 1 ] && echo true || echo false)" "$guard" "$lead" "$(json_str "${PROFILE:-unknown}")" \
  "$SEND_SECONDS" "$ROW_START" "$ROW_END" "$(json_str "$LOAD")" "$(json_str "$PLAY")" "$ROW_RC" "$(json_str "$STATS")" "$RG_J" >"$OUT/sender.json"
rm -rf "$OUT/data"
echo "results: $OUT/sender.json (engine.log beside it)"
echo "real graphic (D-048/D-049): $([ "$RG_PASS" = true ] && echo PASS || echo "FAIL: not first-air evidence")"
echo DONE
[ "$RG_PASS" = true ] || exit 5
