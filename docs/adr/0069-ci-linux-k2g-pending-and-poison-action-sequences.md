# 0069. CI linux K2g cases are pending (D-019); a poison action may be seen as K2g/K3a before K3b

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-28
- **Deciders:** franky (rework C t_aa650fa5 of PR #2); Caleb for D-025 (1)
- **Related:** D-019, D-025; PLAN.md §2.13.1, §2.13.6, §8.1; E-057; ADR 0057, 0067, 0068

## Context

1. **K2g on CI linux.** The harness stops the process that hosts `VizCompositorThread` (the GPU
   process) and the picture freezes, but CEF's software OSR path on the linux lane (xvfb,
   llvmpipe) repaints the cached frame without the GPU process. Every 100 ms probe
   `invalidate` gets an `OnPaint` within about 33 ms (renderer stats), so E-057's paint probe
   (ADR 0057) cannot see a GPU stall there and `recovery/k2g-gpu-stall-raf-advancing` and
   `…-raf-stopped` fail on linux. K2 (render-process kill) passes there. D-019 already puts
   the Linux recovery gates after air. Caleb chose in D-025 (1) not to change the probe and to
   mark these cases pending.
2. **The poison action on linux** (`recovery/poison-action`, b20da57 push run). ADR 0067 §1
   expects `[K3b/cold]`: the live `showMessage` freezes the active page, K3a's beat deadline
   (500 ms) passes with the action unanswered, and the supervisor quarantines it and restores
   cold. On linux the frozen page stops *painting* before it misses its beat, so K2g (250 ms
   probe) or K3a can fire first and promote the standby warm. The standby holds the same live
   action, freezes too, and K3b then fails the promoted copy. The outcome is the same: the
   action is quarantined, the flag is shown, the graphic answers afterwards and nothing replays.

## Decision

1. On `cfg(target_os = "linux")`, the two K2g cases are not run. They report
   `pending (D-019): CEF software OSR answers the paint probe from its cached frame (STATUS.md)`:
   a `pend` line in the summary, a `pending` list in `report.json` (`{name, why}`), the case
   counted neither as ok nor as FAIL. `cargo xtask preflight` shows the pending count. macOS
   and Windows behaviour is unchanged (Windows has no injection yet; that is also D-019).
   A real-GPU Linux check of K2g joins the post-air Linux gate (D-025 (1)).
2. `recovery/poison-action` accepts exactly two record lists:
   - `[K3b/cold]`, or
   - `[K2g/warm | K3a/warm, K3b/cold]` where the K3b record's `failedInc` equals the warm
     record's `newInc` (the promoted copy).

   Anything else fails, including a warm promotion followed by a K3b that failed the replaced
   copy, a K2 first, a cold first, or any record after the K3b one. On either list the harness
   still asserts the K3b record's quarantine of `showMessage` on layer 10, its flag text, that
   the graphic answers afterwards and that no record follows.
3. Note on ADR 0067 §1 (K3b detection), which stays as written: on linux a poison action stops
   paints before beats, so K2g or K3a may promote first and K3b fires on the promoted copy.
   The detector is unchanged; only the sequence the harness accepts widens.

## Consequences

- CI linux no longer fails on a stall it cannot observe, and the summary says so on every run;
  nothing is silently counted as passed. Linux K2g stays unverified until the post-air gate.
- The poison case passes on both orderings and still fails a replay or a wrong quarantine.
  The extra warm promotion costs one standby rebuild before the cold restore; that is visible
  in the records and the operator sees the same quarantine flag.
- Thresholds (250 ms probe, 500 ms beat) and the probe rule are unchanged.
