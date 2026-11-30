#!/bin/bash
# noPlayout M2 timing kit: a quick look at S1b (the four A/B rows at 1 minute each, no formats
# pass; about 8 minutes). Not evidence (REFERENCE stays off): for a first look at a new build.
cd "$(dirname "$0")" || exit 1
FRAMES=3600 SKIP_FORMATS=1 SKIP_S7B=1 SKIP_S3=1 SKIP_FAULTS=1 exec bash ./m2-timing.command
