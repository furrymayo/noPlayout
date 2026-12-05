#!/bin/bash
# noPlayout M2 timing kit: everything, about 3 h 40 min. First S7a on this head (D-027: the
# merged ADR 0079 recovery change and the #3/#5/#10 main merge need a fresh mini S7a before PR #7
# merges; ~55 min, engine logs kept), then the M2 suite (S1b 12 rows with the D-036 alpha
# references, the receiver-side fault check, S3, S7b; ~2 h 30), then the kill-mid-intro kinds
# under CPU load (RUN-S7A-LOADED.command, evidence only, ~15 min; last so the hogs touch no
# reference row). Double-click in Finder on the reference Mac between shows.
# Three results folders land in results/<host>-<UTC>/ beside this file (the loaded one ends in
# `-loaded`); the window prints DONE at the end. SKIP_S7A=1 runs without the first S7a;
# SKIP_LOADED=1 runs without the loaded check.
cd "$(dirname "$0")" || exit 1
if [ "${SKIP_S7A:-0}" != 1 ]; then
  REFERENCE=${REFERENCE:-1} SKIP_S1A=1 SKIP_MEMORY=1 S7A_KEEP_LOGS=1 bash ./m1-timing.command || echo "S7a suite exited $? (continuing with the M2 suite)"
fi
REFERENCE=${REFERENCE:-1} bash ./m2-timing.command || echo "M2 suite exited $? (continuing with the loaded check)"
if [ "${SKIP_LOADED:-0}" != 1 ]; then
  bash ./RUN-S7A-LOADED.command || echo "loaded check exited $?"
fi
echo DONE
