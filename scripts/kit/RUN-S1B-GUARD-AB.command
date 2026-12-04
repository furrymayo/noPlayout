#!/bin/bash
# noPlayout M2 timing kit: the D-038 first-air row (1080p59.94 A, 10 minutes) twice under
# `tc-pacer+pin`, first as RUN-S1B runs it, then with the CEF pump guard on (`+guard`, ADR 0104:
# the pump's 10 ms idle wait is kept off the begin-frame deadline). The A/B for the 15 s cadence
# of 4.5–8 ms late begin-frames that S1b run 4 left as the D-038 row's only failures (step errors
# and the between-events band; S1b doc "Reference run 4"). About 25 minutes with the alpha
# reference. Double-click in Finder on the reference Mac, Aqua session.
cd "$(dirname "$0")" || exit 1
S1B_VARIANTS="tc-pacer+pin tc-pacer+pin+guard" S1B_ROWS=d038 SKIP_FORMATS=1 REFERENCE=${REFERENCE:-1} SKIP_S7B=1 SKIP_S3=1 SKIP_FAULTS=1 exec bash ./m2-timing.command
