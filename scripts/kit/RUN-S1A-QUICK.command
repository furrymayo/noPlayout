#!/bin/bash
# noPlayout M2 pacing fix: S1a quick look, the same 12 rows as RUN-S1A.command at 1 minute each
# (about 15 min). Not evidence (REFERENCE stays off): a first look at a new build before the full run.
cd "$(dirname "$0")" || exit 1
FRAMES=3600 SKIP_S7A=1 SKIP_MEMORY=1 S1A_VARIANTS=${S1A_VARIANTS:-"qos qos+pin tc-pacer+pin"} \
  exec bash ./m1-timing.command
