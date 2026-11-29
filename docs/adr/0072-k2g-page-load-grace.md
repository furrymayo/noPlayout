# 0072. K2g page-load grace

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-29
- **Deciders:** Caleb (D-026, the grace itself); franky (the value and where it lives; rework C
  t_aa650fa5 of PR #2)
- **Related:** PLAN.md §2.13.1 (K2g), §8.1; D-019, D-025 (2), D-026; ADR 0066, 0068, 0069

## Context

On the CI runners (macos-arm64 above all, also macos-x64 and linux), the paint-stall probe
(K2g, E-057) fired on scenes nobody had stalled. The paints of the active renderer stop for
350–1100 ms while a page loads: the active's own page at renderer start, or, much more often,
the standby's page while it is rebuilt next to the active on a 3-vCPU runner. A false K2g there
promotes or cold-restarts a healthy renderer, and the conformance step fails. The macos-arm64
lane failed 3 of 3 push runs on this signature (D-025 (2) escalation), and Caleb chose a
page-load grace (D-026) over a larger runner or an informational lane.

## Decision

1. The supervisor ignores a `PaintStall` for the active incarnation while less than
   **`PAGE_LOAD_GRACE` = 1.5 s** has passed since the latest `PageLoaded` from **either**
   renderer (active or standby). It logs `K2g ignored: within the page-load grace` and does not
   latch the stall, so nothing else changes.
2. The output's probe judge is unchanged: a continuing stall is re-reported every 250 ms. A
   real stall that persists past the grace is therefore caught by **grace + 250 ms** after the
   load at the latest (unit test `a_real_stall_that_persists_past_the_grace_is_still_caught`).
   Outside the window K2g detection is unchanged (`with_no_page_load_or_after_the_grace_…`).
3. The 250 ms probe deadline and the probe rule stay as they are.
4. All platforms, all lanes.

### Why 1.5 s, not 1 s

CI data (kept engine logs of the policy-off runs): of the false K2g reported within 2.5 s of a
`PageLoaded`, about 26 came within 1.0 s, 12 more between 1.0 and 1.43 s, and 3 between 1.7
and 2.2 s. 1.0 s would leave a third of them; 1.5 s covers all but 3. The cost: a real GPU
stall that starts during a page load is caught up to 1.75 s after the load instead of
250 ms. Pages load only at renderer start and standby rebuild, never on a take, and in both
cases the output already holds the last frame (D-026).

### Why the supervisor, not the output

The output does not see `PageLoaded`; the supervisor sees it from both renderers. The judge in
the output stays a pure timing judge.

## Consequences

- S7a injects K2g at least 11 s (`SPACING`) after the last recovery, well past any standby
  rebuild's `PageLoaded`, so the reference series should be unchanged. D-026's condition: the
  S7a K2g series on the M2 mini (Aqua) shows detection and outage unchanged versus run
  20261128T191521Z. Result: see Outcome.
- K2g stalls far from any page load (seen on macos-arm64 CI 6–128 s after the last load, with
  the renderer painting at ~8/s under timer coalescing) are not covered by this ADR.

## Outcome

Pending the M2-mini K2g series and the CI runs at the final head.
