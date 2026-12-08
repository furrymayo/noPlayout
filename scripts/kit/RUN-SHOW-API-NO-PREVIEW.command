#!/bin/bash
# Measurement row (Franky asks for it): the API show with the Playout preview monitors off.
# Double-click in Finder only when asked; keep noComms running. No keys or mouse events are sent.
set -euo pipefail
KIT="$(cd "$(dirname "$0")" && pwd)"
if [ ! -f "$KIT/scripts/lib/show-kit.py" ]; then
  KIT="$(cd "$KIT/../.." && pwd)"
fi
export S7A_KEEP_LOGS="${S7A_KEEP_LOGS:-1}"
export SHOW_PREVIEW=0
exec python3 "$KIT/scripts/lib/show-kit.py" "$@"
