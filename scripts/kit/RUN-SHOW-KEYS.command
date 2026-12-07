#!/bin/bash
# Double-click in Finder; keep noComms running. Terminal Accessibility is needed once.
set -euo pipefail
KIT="$(cd "$(dirname "$0")" && pwd)"
# Source-tree smoke is non-keystroke only; installed kits find scripts beneath this folder.
if [ ! -f "$KIT/scripts/lib/show-kit.py" ]; then
  KIT="$(cd "$KIT/../.." && pwd)"
fi
export S7A_KEEP_LOGS="${S7A_KEEP_LOGS:-1}"
exec python3 "$KIT/scripts/lib/show-kit.py" --keys "$@"
