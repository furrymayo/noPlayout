# 0068. S7a harness and recovery judging: standby apply grace, oldest-probe paint stall, receiver crops

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-28
- **Deciders:** franky (rework B t_820e54ac of PR #2)
- **Related:** PLAN.md §2.13.1, §2.13.3a, §2.13.5, §2.13.6; E-057; ADR 0065, 0066, 0067

## Context

Building and running the S7a paint-level harness (M1 task 8) on the Mac Studio, on the M2 mini
over SSH and on CI turned up three places where PLAN fixes the behaviour but not the way it is
measured. Each one produced wrong results until it was decided:

1. **Standby eligibility against which seq.** §2.13.3a makes a standby *Not ready* when it is
   rebuilding, not `Synced`, not beating, diverged or absent. The first build compared the
   standby's `lastAppliedSeq` with the newest *dispatched* seq. Pages beat every 100 ms, so a
   kill within one beat of an action found a live, synced, beating standby one seq behind,
   called it Not ready and went cold (S7a case 6: 3 of 3 runs on the Mac Studio).
2. **When K2g's paint stall starts.** E-057 says the output reports `PaintStall` when a probe
   goes unanswered for 250 ms. The renderer re-probes every 100 ms and each probe overwrites
   the ring's probe slot. Timing from the latest probe never reached 250 ms (K2g never fired).
   Timing from the oldest unanswered probe but clearing it only on a paint newer than the
   latest probe fired K2g on slow hosts while paints flowed, because a probe's paint arrived
   after the next re-probe (CI macos-arm64: false K2g across conformance).
3. **What "the expected state" is for t1** (§2.13.5) on a Basketball graphic whose clock and
   ticker move. An exact-frame oracle cannot judge a running clock.

## Decision

1. The host bus keeps the dispatch time of each seq and reports `settled_seq`: the newest seq
   dispatched at least `STANDBY_APPLY_GRACE` (500 ms, the beat deadline) ago. Eligibility
   compares the standby's applied seq with `settled_seq`. A standby that is still behind after
   the grace is Not ready, as before. A promotion inside the grace is still behind the bus
   barrier (§2.14), so the in-flight action reaches the promoted copy before anything new.
2. The output judge times a stall from the oldest unanswered probe, armed at the first paint
   after activation. A paint answers every probe requested before it was painted. When the
   latest probe was requested after that paint, it becomes the oldest open probe.
3. Receiver checks crop the scorebug's score and clock regions from the slot dump. They
   compare those crops with renders from a second, never-killed reference engine (same build,
   same GPU), not with stored goldens. A clock is correct within ±1 displayed unit
   (`formatGameClock`: M:SS from one minute, SS.t below) plus 100 ms of tick and paint slack.
   `s7a --calibrate-scorebug` re-derives the regions and proves they separate 10 from 267 and
   10:00 from 9:59. Case 8's late joiner is a host-bus `preview` page that reads the flags it
   is given. What a second rendering page would show stays open: M1 has no capture for it.
4. Before a second kill, the harness waits 11 s past the previous recovery, so the second kill
   tests the flagged warm path rather than §2.13.1's 10 s loop guard. A standby counts as ready
   only when it is a replacement: newer than every promoted or restored copy, with the last
   recovery record settled.
5. **No host-stall exemption for K2g (considered, rejected).** CI macos-arm64 fires K2g on
   starved runners: a probe was judged 209 ms after it was due, the pacer was late by 112 ms,
   and the last paint was 608 ms old. Discounting gaps of ≥ 100 ms between the output's
   once-per-slot checks as "host stall" was tried. It hid an injected K2g on that runner. On
   the Mac Studio it moved K2g detection from 608 ms to 3.5 s, because a stopped GPU process
   also stalls the output's loop there (555–707 slots skipped during the injection). A gap in
   the output's checks therefore does not tell a host stall from a GPU stall. K2g stays as
   E-057 specifies. The arm64 runner's false recoveries go to the D-024 conformance policy
   (ADR 0066) instead.

## Consequences

- An action dispatched under 500 ms before a K1 no longer forces a cold restore. Eligibility
  can now call a standby that has not yet applied that action Exact. The barrier delivers the
  action before promotion completes, so the presented state is still exact.
- K2g detection on a real stall stays between 250 and 350 ms (unit test), and a slow host's
  paint lag no longer reads as a stall. A stopped GPU process can also stall the output's own
  loop (Mac Studio), which delays the judgment past 250 ms: 608 ms there, and K2g p50 360 ms
  on the reference mini. The S1a rows log the output's 1 Hz counters (late max), so a
  reference run shows how often the output itself stalls.
- Receiver judgments depend on a reference engine on the same machine. A machine that cannot
  run two engines cannot run them. The kit's machines can.
- The PLAN contradiction in case 6 (second K1 ≤ 100 ms after `Synced` should be warm, but
  falls inside the loop guard) is not resolved here. The harness records the second kill's
  path without asserting it (raised on PR #2).
