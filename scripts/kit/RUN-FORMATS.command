#!/bin/bash
# noPlayout M2 timing kit: the eight-format matrix of PLAN §2.10.1 and nothing else (ADR 0111):
# 1080p and 2160p × 59.94, 50, 29.97, 25 in S1B_MODE (default A), 10 minutes per row, each at
# its REAL geometry (NOPLAYOUT_SIZE to the engine, `--size` to the receiver), judged by a separate
# `noplayout-oracle receive` process on this machine, with the D-036 alpha reference at each
# geometry and rate. The engine runs its own first-air timing profile (ADR 0109: both diagnostic
# variables unset; the row records the engine log's `timing profile:` line, S1B_VARIANTS=default).
# A row whose received geometry is not the requested one is `pass:false`, `invalid:"geometry
# mismatch"`: an HD surrogate never counts as a 2160p pass. No A/B block, no S7b, S3 or fault
# check (RUN-ALL.command / the other wrappers). About 1 h 40 min with the references. Results in
# results/<host>-<UTC>/ beside this file (results.json: s1b[] with requestedSize, receivedSize,
# pass, invalid, timingProfile, ndiRuntime, kit, session per row); the window prints DONE.
# Run the repo's scripts/evidence-scan.py over the folder before committing any of it (ADR 0112).
# Double-click in Finder on the reference Mac, Aqua session, between shows, screen left alone.
# Leave noComms running (D-053); each row records that co-load as `coLoad`.
cd "$(dirname "$0")" || exit 1
S1B_ROWS=formats S1B_VARIANTS=${S1B_VARIANTS:-default} REFERENCE=${REFERENCE:-1} SKIP_S7B=1 SKIP_S3=1 SKIP_FAULTS=1 exec bash ./m2-timing.command
