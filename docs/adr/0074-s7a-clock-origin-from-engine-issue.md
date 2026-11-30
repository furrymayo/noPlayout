# 0074: S7a clock checks judge a paint by its own time; actions are timed from the engine's issue

- Status: proposed (accepted when Caleb approves the PR)
- Deciders: franky (rework C, C5)
- Date: 2026-11-29

## Context

`recovery/basketball-startclock-warm` failed intermittently (C5): after a warm K1 the clock in
the slot was 3 displayed units (0.3 s) from the expected value, outside the ±1-unit window that
D-015 Q1's same-state guarantee allows. Seen on the Mac Studio once, on macos-x64, and on
macos-arm64 in push runs 46268182150 and 46273109866 and PR run 46278795413.

The card named three possible causes: live-copy skew between active and standby, sampling across
the switch slot, or reference timing. The C5 diagnostics (commit eea4058) record the active's
own clock before the kill and each page's lag when it received `startClock`:

| arm64 run | active before the kill | promoted standby after | issue vs harness send | host stall |
|---|---|---|---|---|
| push 46273109866 | +3 units at +11.7 s | +3 at +21.1 s | not recorded | 301 ms |
| PR 46278795413 | +2, +1, +2 at +10.5/+10.8/+11.9 s | +3 at +22.0 s | 0.3 ms | 271 ms |

Both pages applied `startClock` within 0.3 ms of the engine's stamp. The active is off before
the kill by about as much as the standby after it, so it is neither skew nor switch-slot
sampling. In both runs the slot showed *more* time left than expected, which means older
content: the paint in the slot was a few hundred ms old. That fits a starved renderer on a
3-vCPU runner holding its last paint, on the active and the standby alike. The check computed
the expected value at the slot's time, not at the time of the paint it was looking at.

A first fix (0be38c2) moved the clock's origin from the harness's send to the engine's issue.
PR run 46278795413 showed that gap is 0.3 ms, so it was not the cause. The change stays because
it is the right origin.

## Decision

1. The ctl answer's `dispatched` object gets the action's `slot` (`ts.slot`: the first output
   slot after the engine issued it, §4.3), when the output clock is known. An additive field.
   S7a's startclock cases take the clock origin from it (the middle of the frame before `T_k`,
   ±8 ms at 59.94), falling back to the harness's send time.
2. Every S7a clock sample is judged at its paint's time: the expected value is computed at the
   dump index's `paintedAt` of the sampled slot (when the renderer published that paint), not
   at the slot's `T_k`. Without a `paintedAt`, the slot time.
3. A sample whose paint is more than 1 s old at its slot fails ("a held page"), so judging by
   paint time cannot let a frozen page through. Shorter holds are what K2g and the outage
   metrics (held slots, gaps) measure; this check is about state.
4. The ±1 displayed-unit window is unchanged. Failures print the paint's age, the send-to-issue
   gap and the active's own clock before the kill.

## Consequences

- A real same-state fault (standby skew, a replayed clock that restarts or loses time) still
  fails: it shows in fresh paints.
- All S7a receiver clock checks (cases 1–2, startclock warm and cold) use the paint time, so a
  starved CI runner no longer fails them for display latency alone.
- If the page's own 50 ms clock tick is late (timer coalescing) the paint can still carry an
  older value than its paint time; the printed paint age tells the two apart.
- On-air latency from a slow paint is not hidden: K2g and the outage report own it, and the
  1 s cap still fails a held page here.

## Outcome

To be filled in from CI at the final head.
