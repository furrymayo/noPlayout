#!/bin/bash
# noPlayout M2: S7a on this head (recovery at paint level: K1, K2, K2g, K3a, K4, cold; 20 runs each,
# the cases, the 10-minute static-scene control), about 55 min. PLAN §8.1: a renderer change (ADR
# 0102) needs S7a on the same head as the S1a rows. Double-click in Finder on the reference Mac
# between shows. Results land in results/<host>-<UTC>/ beside this file; the window prints DONE.
cd "$(dirname "$0")" || exit 1
REFERENCE=${REFERENCE:-1} SKIP_S1A=1 SKIP_MEMORY=1 exec bash ./m1-timing.command
