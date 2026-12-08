#!/bin/bash
# Double-click between shows; leave noComms running.
set -euo pipefail
KIT="$(cd "$(dirname "$0")" && pwd)"
if [ ! -f "$KIT/scripts/lib/s1-rows.py" ]; then
  KIT="$(cd "$KIT/../.." && pwd)"
fi
export S7A_KEEP_LOGS="${S7A_KEEP_LOGS:-1}"
exec /usr/bin/python3 "$KIT/scripts/lib/s1-rows.py" --keep-logs "$@"
