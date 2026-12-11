#!/bin/bash
# Finder, between shows only. Leave noComms running.
set -u
KIT="$(cd "$(dirname "$0")" && pwd)"
if [ ! -f "$KIT/scripts/lib/s1-clock-load.py" ]; then KIT="$(cd "$KIT/../.." && pwd)"; fi
export NOPLAYOUT_BIN="$KIT/bin" NOPLAYOUT_HOST_DIR="$KIT/bin/host"
export S7A_KEEP_LOGS="${S7A_KEEP_LOGS:-1}"
HELPER="$KIT/scripts/lib/s1-clock-load.py"
if ! /usr/bin/python3 "$HELPER" preflight; then echo FAIL; echo DONE; exit 1; fi
STAMP=$(date -u +%Y%m%dT%H%M%SZ)
export S1_CLOCK_OUT="$KIT/results/host-$STAMP-s1clock"
mkdir -p "$KIT/results"
if ! mkdir "$S1_CLOCK_OUT"; then echo FAIL; echo DONE; exit 1; fi
interrupted() {
  trap '' HUP INT TERM
  /usr/bin/python3 "$HELPER" finish --out "$S1_CLOCK_OUT"
  echo FAIL; echo DONE; exit 130
}
trap interrupted HUP INT TERM
S1_CLOCK=1 S1B_ROWS=d038 FRAMES=35964 S1B_VARIANTS=tc-pacer+pin SKIP_FORMATS=1 REFERENCE=${REFERENCE:-1} SKIP_S7B=1 SKIP_S3=1 SKIP_FAULTS=1 \
  bash "$KIT/m2-timing.command"
RC=$?
/usr/bin/python3 "$HELPER" finish --out "$S1_CLOCK_OUT"
CLOCK_RC=$?
if [ "$RC" = 0 ] && [ "$CLOCK_RC" = 0 ]; then echo PASS; RC=0; else echo FAIL; RC=1; fi
echo DONE
exit "$RC"
