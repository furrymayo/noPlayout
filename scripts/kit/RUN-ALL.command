#!/bin/bash
# noPlayout M2 timing kit: everything (S1b 12 rows, the receiver-side fault check, S3, S7b),
# about 2 h 30 min. Double-click in Finder on the reference Mac between shows. The results land
# in results/<host>-<UTC>/ beside this file; the window prints DONE at the end.
cd "$(dirname "$0")" || exit 1
REFERENCE=${REFERENCE:-1} exec bash ./m2-timing.command
