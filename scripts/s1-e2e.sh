#!/bin/bash
# Real CEF engine + built operator UI in WebKit. All state is disposable.
set -euo pipefail
. "$HOME/OrgWork/bin/shims/env.sh"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
OUT="${1:?usage: bash scripts/s1-e2e.sh <evidence-folder>}"
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
SCRATCH="$HOME/.hermes/profiles/franky/cache/scratch"
mkdir -p "$SCRATCH"
DATA="$(mktemp -d "$SCRATCH/s1e2e-XXXXXXXX")"
trap 'rm -rf "$DATA"' EXIT
unset NOPLAYOUT_UI_TOKEN NOPLAYOUT_DEV_ORIGIN NOPLAYOUT_RENDERER NOPLAYOUT_OUTPUT
# No fixed port, no contact with another running engine. The engine rebinds this port;
# a race is a startup failure, never permission to attach to the competing process.
PORT="$(node -e 'const s=require("node:net").createServer();s.listen(0,"127.0.0.1",()=>{console.log(s.address().port);s.close()})')"
cargo build -p noplayout-core --bin noplayout-engine
cargo build -p noplayout-output
cargo xtask bundle
if [ ! -d web/node_modules ]; then (cd web && npm ci); fi
# app.ts bakes this development origin into the UI: always rebuild for our chosen port.
(cd web && VITE_NOPLAYOUT_ORIGIN="http://127.0.0.1:$PORT" npm run build)
node web/browser-tests/s1-e2e.mjs --dist "$ROOT/web/dist/ui" --port "$PORT" \
  --engine "$ROOT/target/debug/noplayout-engine" --data-dir "$DATA" --out "$OUT/report.json"
