#!/bin/bash
# noPlayout M2: the kill-mid-intro kinds under artificial CPU load (t_8ef3c83e next step 1).
# Evidence run, not a reference row: `kill-mid-intro` (K2 800 ms into the matchup intro) and
# `kill-mid-intro-k1` (K1 at the same point), 20 runs each, with (cores - 1) `yes` hogs running
# for the whole series; engine logs kept. About 15 min. Question it answers: does the warm
# promotion survive a loaded host, or does the replacement standby's launch starve the promoted
# renderer into a K2g -> cold -> 504 double fault (the macos-x64 CI shape A)? If K2g-after-
# promotion appears here it is a product issue on loaded hosts; if every run stays a warm K1/K2
# record it is x64-runner-only.
# Results land in results/<host>-<UTC>-loaded/ beside this file; `load.txt` there records the
# hog count and the load averages before, during and after. The window prints DONE.
cd "$(dirname "$0")" || exit 1
KIT="$(pwd)"
NCPU=$(sysctl -n hw.ncpu)
HOGS=${HOGS:-$((NCPU - 1))}
[ "$HOGS" -ge 1 ] || HOGS=1
pids=()
cleanup() {
  for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done
  wait 2>/dev/null
}
trap cleanup EXIT INT TERM
echo "loaded S7a: starting $HOGS CPU hogs on $NCPU cores"
for _ in $(seq 1 "$HOGS"); do
  yes >/dev/null &
  pids+=($!)
done
sleep 5
before=$(uptime)
REFERENCE=0 SKIP_S1A=1 SKIP_MEMORY=1 RUN_TAG=loaded \
  S7A_KINDS=kill-mid-intro,kill-mid-intro-k1 S7A_RUNS=${S7A_RUNS:-20} S7A_STATIC_SECONDS=0 \
  S7A_CASES=0 S7A_KEEP_LOGS=1 bash ./m1-timing.command
rc=$?
during=$(uptime)
cleanup
pids=()
sleep 5
after=$(uptime)
OUT=$(ls -td "$KIT"/results/*-loaded 2>/dev/null | head -1)
if [ -n "$OUT" ]; then
  {
    echo "hogs: $HOGS of $NCPU cores (yes >/dev/null, default priority), for the whole S7a series"
    echo "before (hogs running 5 s): $before"
    echo "after the series (hogs still running): $during"
    echo "hogs stopped, 5 s later: $after"
    echo "m1-timing.command exit: $rc"
  } >"$OUT/load.txt"
  echo "loaded S7a: $OUT/load.txt"
fi
echo DONE
