# 0074: S7a clock checks time from the engine's issue of the action, not the harness's send

- Status: proposed (accepted when Caleb approves the PR)
- Deciders: franky (rework C, C5)
- Date: 2026-11-29

## Context

`recovery/basketball-startclock-warm` failed intermittently (C5): after a warm K1 the clock in
the slot was 3 displayed units (0.3 s) from the expected value, outside the ±1-unit window that
D-015 Q1's same-state guarantee allows. Seen on the Mac Studio once, on macos-x64, and on
macos-arm64 in push runs 46268182150 and 46273109866.

The card named three possible causes: live-copy skew between active and standby, sampling across
the switch slot, or reference timing. The C5 diagnostics (commit eea4058) record the active's
own clock before the kill and each page's lag when it received `startClock`. On arm64 push run
46273109866:

| reading | slot shows | expected | offset |
|---|---|---|---|
| active, +11.7 s, before the kill | 48.5 | 48.2 | +3 units |
| promoted standby, +21.1 s, after the kill | 39.1 | 38.8 | +3 units |

Both pages received `startClock` 0.3 ms after the engine stamped it. The harness saw a 301 ms
host stall in that run. The offset is the same before and after the switch, so it is neither
skew nor switch-slot sampling, and the pages started the clock when the engine issued it. That
leaves the gap between the harness's origin (`t0`, taken *before* it sent `ctl custom
startClock`) and the engine's issue: a stall there shifts every later reading by the same
amount. CI at the head with this ADR confirms or refutes it (the failure now prints the gap).

## Decision

1. The ctl answer's `dispatched` object gets the action's `slot` (`ts.slot`: the first output
   slot after the engine issued it, §4.3), when the output clock is known. This is an additive
   field: older clients ignore it.
2. S7a's startclock cases take the clock origin from that slot: the middle of the frame before
   `T_k`, so the origin error is ±½ frame (±8 ms at 59.94). The harness falls back to its own
   send time when there is no slot.
3. The ±1 displayed-unit window is unchanged. The case still judges the active before the kill
   (diagnostic only) and the promoted standby after it (pass or fail) against the same origin.

## Consequences

- A real same-state fault (standby skew, a replayed clock that restarts) still shows as an
  offset after the kill that the active did not have before it.
- A failure prints how long after the harness's send the engine issued the action, so a stall
  before issue shows up in the failure itself.

## Outcome

To be filled in from CI at the final head.
