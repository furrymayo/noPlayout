#!/bin/bash
# Double-click in Finder; keep noComms running. The API show three times in a row with the
# renderer diagnostics on (ADR 0178, D-057): NOPLAYOUT_RENDERER_DIAG=1 and a 1 Hz vm_stat CSV
# in each results folder. Every run is attempted; the exit code is non-zero if any failed.
set -uo pipefail
KIT="$(cd "$(dirname "$0")" && pwd)"
if [ ! -f "$KIT/scripts/lib/show-kit.py" ]; then
  KIT="$(cd "$KIT/../.." && pwd)"
fi
export S7A_KEEP_LOGS=1
FAILED=0
SUMMARY=""
for RUN in 1 2 3; do
  echo "=== diag run $RUN of 3 ==="
  LOG="$(mktemp -t show-diag-run)"
  python3 "$KIT/scripts/lib/show-kit.py" --diag "$@" 2>&1 | tee "$LOG"
  CODE=${PIPESTATUS[0]}
  FOLDER="$(sed -n 's/^Show results: //p' "$LOG" | tail -1)"
  rm -f "$LOG"
  [ "$CODE" -eq 0 ] || FAILED=1
  SUMMARY="$SUMMARY
run $RUN: exit $CODE, results ${FOLDER:-<none>}"
done
echo "=== RUN-SHOW-API-DIAG summary ===$SUMMARY"
if [ "$FAILED" -ne 0 ]; then
  echo "FAIL at least one diag run did not pass; keep every results folder"
  exit 1
fi
echo "PASS all three diag runs"
