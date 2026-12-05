#!/bin/bash
# noPlayout M2 timing kit: S3 (monitor JPEG + IPC cost at 1, 2 and 4 channels, with memory) and the receiver-side
# fault check (the eight injected faults at the receiver); about 10 minutes. Double-click in Finder.
cd "$(dirname "$0")" || exit 1
REFERENCE=${REFERENCE:-1} SKIP_S1B=1 SKIP_S7B=1 exec bash ./m2-timing.command
