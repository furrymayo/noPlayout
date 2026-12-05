#!/bin/bash
# noPlayout M2 timing kit: RUN-D043-SENDER.command with the begin-frame lead pinned at 1.25
# periods (`+lead125`). Since ADR 0107 was accepted (D-047, 2026-12-05) 1.25 is the default, so this
# is the same row as RUN-D043-SENDER.command; it is kept because D-043 run 3 was started from this
# file and BENCH.md §C names it. Everything else is the sender row as written there (reference
# first, then the engine playing the D-038 row for 13 minutes; the receiver on the other Mac is
# RUN-D043-RECEIVER.command, unchanged). The engine log's `begin-frame lead 1.25 periods` line and
# sender.json's `beginFrameLeadPeriods` say what ran. Double-click in Finder, Aqua session, hands
# off both Macs until both windows print DONE (BENCH.md §C).
cd "$(dirname "$0")" || exit 1
S1B_VARIANT="${S1B_VARIANT:-tc-pacer+pin}+lead125" exec bash ./RUN-D043-SENDER.command
