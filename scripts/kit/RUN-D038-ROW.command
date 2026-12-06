#!/bin/bash
# noPlayout M2 timing kit: the D-038 first-air row alone (1080p59.94 A, 10 minutes, 35,964
# judged frames) under the kit's default variant `tc-pacer+pin` (D-049, ADR 0113) with the renderer's defaults
# (CEF pump guard on, ADR 0106), with the D-036 alpha reference. The cheapest evidence row for
# the D-038 bar after a build change: about 13 minutes. The receiver now places every
# `arrivalGaps` finding (`arrivalGapAt` in report.json, an `arrival gap:` line in receiver.log,
# `arrivalUs` in frames.csv), so a same-host gap can be set against engine.log for that second.
# Double-click in Finder on the reference Mac, Aqua session; the window prints DONE.
cd "$(dirname "$0")" || exit 1
S1B_ROWS=d038 SKIP_FORMATS=1 REFERENCE=${REFERENCE:-1} SKIP_S7B=1 SKIP_S3=1 SKIP_FAULTS=1 exec bash ./m2-timing.command
