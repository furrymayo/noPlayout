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

CI data: the kept engine logs of seven PR #2 runs without ADR 0071's policy (46199356952,
46204644046, 46204649062, 46210346115, 46211890998, 46211895362, 46219949262), every K2g on a
case that injects none: 67 false K2g. Time from the latest `PageLoaded` (either renderer) to
the supervisor's K2g:

| reported within | false K2g (cumulative) |
|---|---|
| 0.5 s | 17 |
| 1.0 s | 24 |
| 1.5 s | 36 |
| 2.0 s | 37 |
| 2.5 s | 39 |
| later (2.9–129 s) | 28 |

The near-load group ends at about 1.43 s, with three stragglers at 1.7–2.2 s. 1.0 s would
leave 12 of that group's 39; 1.5 s leaves 3. Most of the group (32 of 39) followed the
*standby's* load, not the active's. The cost: a real GPU
stall that starts during a page load is caught up to 1.75 s after the load instead of
250 ms. Pages load only at renderer start and standby rebuild, never on a take, and in both
cases the output already holds the last frame (D-026).

### Why the supervisor, not the output

The output does not see `PageLoaded`; the supervisor sees it from both renderers. The judge in
the output stays a pure timing judge.

## Consequences

- **On-air cost.** Page loads happen only when a renderer starts: engine start, a cold
  restore, and the standby rebuilt after every promotion. For 1.5 s after each, a real GPU stall
  on the active is caught one or more 250 ms re-reports late: worst case, for a stall that
  starts at the load, detection is about grace + 250 ms + the probe's own ~110 ms ≈ 1.9 s,
  past the 1,000 ms K2g fail line (S7a). Outside those windows nothing changes.
- S7a injects runs 2…20 at least 11 s (`SPACING`) after the last recovery, past any standby
  rebuild's `PageLoaded`. Run 1 has no spacing: it fires as soon as the standby is ready, about
  1.2–1.5 s after the standby's load on the static scene, so its first `PaintStall` can fall
  inside the grace. D-026's condition: the S7a K2g series on the M2 mini (Aqua) shows detection
  and outage unchanged versus run 20261128T191521Z. Result: see Outcome.
- 28 of the 67 false K2g came 2.9–129 s after the last load (macos-arm64 and macos-x64
  only; none on linux or windows). There the renderer paints at about 8/s under the runners'
  timer coalescing and one gap passes 250 ms. This ADR does not cover them; whether they still
  fail the arm64 lane is measured at the final head (Outcome).

## Outcome

**M2 mini, Aqua, kit at 2e0d654 (run 20261129T124331Z, `docs/spikes/results/`) versus
20261128T191521Z.** D-026's condition is met.

| series | detection p50 / max | outage p50 / max | path | errors |
|---|---|---|---|---|
| K2g ×20 | 357 / 369 ms (was 360 / 369) | 372 / 382 ms (was 373 / 381) | all warm | 0 |
| K2g-static ×20 | 315 / 523 ms (was 309 / 351) | n/a (static scene) | all warm | 0 |

The K2g-static max is run 1 (523 ms), the grace at work, not noise. Reproduced over SSH on the
same mini with the engine log kept (`NOPLAYOUT_S7A_KEEP=1`; Background session, diagnostic
only): run 1 came in at 630 and 613 ms in two of three short series, 364 ms in the third. In
the 613 ms one the log reads, in order: standby `PageLoaded`; `PaintStall … 263 ms` →
`K2g ignored: within the page-load grace (1490 ms after PageLoaded, D-026)`; the next
re-report 252 ms later → `K2g: paints stopped reaching the ring` → warm promotion. In the
364 ms series the first report came 1502 ms after the load, just outside the grace. Runs 2–20
(spaced) are unchanged: 253–367 ms against 309/351 before.

CI at the final head: see the PR #2 comment and the card's completion.
