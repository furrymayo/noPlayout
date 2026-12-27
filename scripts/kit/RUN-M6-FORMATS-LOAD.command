#!/bin/bash
# Between shows only; no profile reuse. Default: one 30-minute row.
set -eu
KIT="$(cd "$(dirname "$0")" && pwd)"
if [ ! -f "$KIT/scripts/lib/format-load-run.py" ]; then KIT="$(cd "$KIT/../.." && pwd)"; fi
exec /usr/bin/python3 "$KIT/scripts/lib/format-load-run.py" "$@"
