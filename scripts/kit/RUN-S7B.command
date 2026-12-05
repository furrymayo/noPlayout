#!/bin/bash
# noPlayout M2 timing kit: S7b only (recovery at the NDI receiver: K1, K2, K2g, K2g-static, K3a,
# K4, cold × 20, then K5 slow, K5 stuck and K6; about 35 minutes). Double-click in Finder.
cd "$(dirname "$0")" || exit 1
REFERENCE=${REFERENCE:-1} SKIP_S1B=1 SKIP_S3=1 SKIP_FAULTS=1 exec bash ./m2-timing.command
