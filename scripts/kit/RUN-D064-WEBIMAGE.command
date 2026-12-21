#!/bin/bash
# Double-click in Finder; leave noComms running.
set -euo pipefail
KIT="$(cd "$(dirname "$0")" && pwd)"
if [ ! -f "$KIT/scripts/lib/d064-kit.py" ]; then
  KIT="$(cd "$KIT/../.." && pwd)"
fi
export S7A_KEEP_LOGS="${S7A_KEEP_LOGS:-1}"
exec /usr/bin/python3 "$KIT/scripts/lib/d064-kit.py" "$@"
