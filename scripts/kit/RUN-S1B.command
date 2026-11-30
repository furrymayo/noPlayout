#!/bin/bash
# noPlayout M2 timing kit: S1b only (A and B at 59.94 and 50, then the eight formats in S1B_MODE,
# default A; 10 minutes per row, about 2 h). Double-click in Finder on the reference Mac.
cd "$(dirname "$0")" || exit 1
REFERENCE=${REFERENCE:-1} SKIP_S7B=1 SKIP_S3=1 SKIP_FAULTS=1 exec bash ./m2-timing.command
