#!/bin/bash
# noPlayout M2 timing kit: the D-038 first-air row (1080p59.94 A, 10 minutes) twice under
# `tc-pacer+pin` with the pump guard on (the default), first with the begin-frame lead at its
# default of 1.0 period, then at 1.25 periods (`+lead125`). The A/B for the D-043 run 2 finding
# (S1b doc "D-043 run 2"): at the default lead the paint's pump request lands about 1 ms outside
# the 10.5 ms pump guard, so a paint 1–2 ms later than usual has its pump deferred past the next
# begin-frame and misses the output's cut-off by ~2.5 ms (two of that run's three events, both
# `+2.5 ms` late paints). A longer lead moves the paint's pump away from the guard window without
# touching the guard. Pass/fail is the same first-air judge on both rows; the comparison is the
# `late paint:` lines (count and lateness) and the renderer's `deferred pump carried N paint(s)`
# lines, which name a paint the guard held back. This changes no default: that is Caleb's call
# on the numbers. About 25 minutes with the alpha reference. Double-click in Finder on the
# reference Mac, Aqua session, screen left alone.
cd "$(dirname "$0")" || exit 1
S1B_VARIANTS="tc-pacer+pin tc-pacer+pin+lead125" S1B_ROWS=d038 SKIP_FORMATS=1 REFERENCE=${REFERENCE:-1} SKIP_S7B=1 SKIP_S3=1 SKIP_FAULTS=1 exec bash ./m2-timing.command
