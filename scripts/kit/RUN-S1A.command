#!/bin/bash
# noPlayout M2 pacing fix: S1a re-run (the ratchet check), A and B at 59.94 and 50, 10 minutes per
# row, once per pacing variant (qos = defaults, qos+pin = compositor pinned to one frame,
# tc-pacer+pin = pinned plus time-constraint pacer; ADRs 0085-0087), about 2 h 10 min.
# Double-click in Finder on the reference Mac between shows. Results land in results/<host>-<UTC>/
# beside this file; the window prints DONE at the end.
cd "$(dirname "$0")" || exit 1
REFERENCE=${REFERENCE:-1} SKIP_S7A=1 SKIP_MEMORY=1 S1A_VARIANTS=${S1A_VARIANTS:-"qos qos+pin tc-pacer+pin"} \
  exec bash ./m1-timing.command
