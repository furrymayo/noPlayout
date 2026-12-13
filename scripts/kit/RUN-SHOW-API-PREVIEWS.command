#!/bin/bash
# Double-click in Finder; keep noComms running. No keys or mouse events are sent.
# RUN-SHOW-API with the Playout preview monitors forced on (D-056 option A acceptance).
set -euo pipefail
KIT="$(cd "$(dirname "$0")" && pwd)"
if [ ! -f "$KIT/scripts/lib/show-kit.py" ]; then
  KIT="$(cd "$KIT/../.." && pwd)"
fi
export S7A_KEEP_LOGS="${S7A_KEEP_LOGS:-1}"
export SHOW_PREVIEWS="on"
exec python3 "$KIT/scripts/lib/show-kit.py" "$@"
