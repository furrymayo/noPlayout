#!/bin/bash
# Run the real 30-step show against an already-running engine. Never shell-trace credentials.
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
exec python3 "$SCRIPT_DIR/lib/show-driver.py" "$@"
