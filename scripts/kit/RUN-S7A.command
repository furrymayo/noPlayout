#!/bin/bash
# noPlayout M2: S7a on this head (recovery at paint level: K1, K2, K2g, K2g-static, K3a, K4, cold
# and the ADR 0079 mid-intro kinds; 20 runs each, the cases, the 10-minute static-scene control),
# about 55 min, engine logs kept. PLAN §8.1 / D-027: a renderer or recovery change needs S7a on
# the same head as the S1a rows. Double-click in Finder on the reference Mac between shows.
# Results land in results/<host>-<UTC>/ beside this file; the window prints DONE.
cd "$(dirname "$0")" || exit 1
REFERENCE=${REFERENCE:-1} SKIP_S1A=1 SKIP_MEMORY=1 S7A_KEEP_LOGS=${S7A_KEEP_LOGS:-1} exec bash ./m1-timing.command
