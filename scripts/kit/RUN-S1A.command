#!/bin/bash
# noPlayout M2 pacing: S1a run 3 (ADR 0102, the renderer with Chromium's background services off
# and its own lateness lines in engine.log). A and B at 59.94 and 50, 10 minutes per row, under
# tc-pacer+pin and tc-pacer (the pacer is clean in both, so the compositor pin is compared on/off;
# S1a doc §"Next run"), 8 rows, about 1 h 25 min. Double-click in Finder on the reference Mac
# between shows. Results land in results/<host>-<UTC>/ beside this file; the window prints DONE.
cd "$(dirname "$0")" || exit 1
REFERENCE=${REFERENCE:-1} SKIP_S7A=1 SKIP_MEMORY=1 S1A_VARIANTS=${S1A_VARIANTS:-"tc-pacer+pin tc-pacer"} \
  exec bash ./m1-timing.command
