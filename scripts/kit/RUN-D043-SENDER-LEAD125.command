#!/bin/bash
# noPlayout M2 timing kit: RUN-D043-SENDER.command with the begin-frame lead at 1.25 periods
# (`+lead125`, ADR 0107 proposed) instead of the code default 1.0. Everything else is the sender
# row as written there (reference first, then the engine playing the D-038 row for 13 minutes;
# the receiver on the other Mac is RUN-D043-RECEIVER.command, unchanged — it judges what arrives
# and does not care about the lead). The engine log's `begin-frame lead 1.25 periods` line and
# sender.json's `beginFrameLeadPeriods` say what ran. Exists so the two-mini row can be run at 1.25
# before the default changes (the default is Caleb's call on ADR 0107). Double-click in Finder,
# Aqua session, hands off both Macs until both windows print DONE (BENCH.md §C).
cd "$(dirname "$0")" || exit 1
S1B_VARIANT="${S1B_VARIANT:-tc-pacer+pin}+lead125" exec bash ./RUN-D043-SENDER.command
