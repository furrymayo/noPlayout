#!/bin/bash
# Between shows only. Leaves other applications, including noComms, untouched.
set -eu
KIT="$(cd "$(dirname "$0")" && pwd)"
if [ ! -f "$KIT/scripts/lib/soak-run.py" ]; then KIT="$(cd "$KIT/../.." && pwd)"; fi
export NOPLAYOUT_BIN="$KIT/bin" NOPLAYOUT_HOST_DIR="$KIT/bin/host"
# exec preserves SIGINT and the Python driver's bounded cleanup/partial evidence.
exec /usr/bin/python3 "$KIT/scripts/lib/soak-run.py" "$@"
