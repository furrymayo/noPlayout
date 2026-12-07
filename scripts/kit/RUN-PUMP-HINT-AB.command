#!/bin/bash
# noPlayout timing kit: the CEF pump-hint round-up A/B (ADR 0132, Robin's fix 2 for the 10 ms
# pump spin). The D-038 first-air row (1080p59.94 A, 10 minutes, 35,964 judged frames) twice
# under `tc-pacer+pin` with the renderer's other defaults unchanged (pump guard 10.5 ms ON,
# ADR 0106; begin-frame lead 1.25 periods, ADR 0107): first round-up OFF (`+nohintceil`, today's
# behaviour), then ON (`+hintceil`), NOPLAYOUT_CEF_PUMP_HINT_ROUND_UP 0 / 1.
# Each renderer logs a 1 Hz `pump triggers` line (pumps and 10 ms spins per trigger: hint+,
# hint0, fallback, probe) and one `pump spin` line per spin; scripts/pump-triggers.py reads
# them. Pass/fail is the same first-air judge on both rows.
# About 25 minutes with the alpha reference. noComms stays running (D-053: reference runs are taken
# under the production load). Double-click in Finder on the reference Mac, Aqua session, screen
# left alone; the window prints DONE.
cd "$(dirname "$0")" || exit 1
S1B_VARIANTS="tc-pacer+pin+nohintceil tc-pacer+pin+hintceil" S1B_ROWS=d038 SKIP_FORMATS=1 REFERENCE=${REFERENCE:-1} SKIP_S7B=1 SKIP_S3=1 SKIP_FAULTS=1 exec bash ./m2-timing.command
