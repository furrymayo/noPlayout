# 0077. K2g cases: `pending` when the GPU stall never reached the paint path

- **Status:** proposed (accepted when Caleb approves the PR); the decision itself was confirmed
  by Caleb (D-029, "0077 yes")
- **Date:** 2026-11-29
- **Deciders:** franky (architect, under D-019 and the D-025 (1) precedent; rework C t_aa650fa5
  of PR #2); Caleb (D-029)
- **Related:** PLAN.md §2.13.1 (K2g), §2.13.6, §8.1; D-019, D-025 (1), D-026, D-027; ADR 0066,
  ADR 0069, ADR 0072

## Context

The two K2g cases (`recovery/k2g-gpu-stall-raf-advancing`, `…-raf-stopped`) stop the active
renderer's GPU process (SIGSTOP of its `--type=gpu-process` helper) and expect a warm K2g
promotion. On the macos-x64 runner Chromium can't initialise its GPU process
(`GLDisplayEGL::Initialize failed`, `Exiting GPU process due to errors during initialization`,
about three times per renderer, in every x64 run) and falls back. In 12 of the 18 macos-x64
runs of PR #2 that ran the K2g cases, at least one case ended with `no K2g record within 20 s`
(14 case failures). In 13 of those 14 traces the output kept receiving fresh paints for the
whole window after the stop: `paintSeq` climbed by about 170 over the 20 s (about 8–9 paints/s),
the same rate as before the stop. The stopped process was a live GPU process of the active
renderer (its browser logged `GPU process exited unexpectedly: exit_code=9` when the harness
killed it). So on those runs the paints did not go through that process: there was no stall,
and the detector was right not to fire. The case failed on the injection's assumption, not on
the detector. The 14th (head 1b9a869) is different: paints froze and nothing was detected, on
macos-arm64 too at that head (both cases, both runs); that was a real miss, and under this ADR
it would still FAIL.

The diagnostic added with this ADR confirms the mechanism: on the first x64 run with it (push
46299797014) the stopped helper was the renderer's only GPU process and was running with
`--use-gl=disabled`, i.e. Chromium had given up on GL after the EGL failures and composites in
software without it. The same run's `raf-advancing` case reported pending with 100 fresh
paints after the stop; its `raf-stopped` case detected the stall normally.

CI linux has the same class of problem for a different reason (software OSR answers the probe
from its cached frame), and reports its K2g cases `pending (D-019)` statically (D-025 (1),
ADR 0069). The macOS K2g gate is the M2-mini S7a series (D-026, D-027), where the stall always
bites.

## Decision

1. When a K2g run has **no K2g record** after 20 s, the harness counts the fresh paints
   (distinct, increasing `paintSeq` in the output's dump) from **1 s after the stop** to the end
   of the window (`paintsAfterStop` in the run JSON).
2. A K2g **case** whose run has no record and **`paintsAfterStop` ≥ 10** reports
   `pending (ADR 0077): the GPU-process stall did not stop paints on this runner (N fresh
   paints after the stop; GPU process not in the paint path, STATUS.md)`. It is listed under
   `pending` in report.json and the summary, never counted as passed.
3. A run with no record and paints **frozen** (< 10) is a real miss and stays a **FAIL**. A
   run with a record is judged as before. The probe, its 250 ms deadline, the D-026 grace and
   the S7a timing series (`series`, used on the M2 mini) are unchanged: on the reference a
   stall that doesn't bite is still an error.
4. The rule is evidence-based, not per lane: it applies wherever the evidence shows the stall
   never reached the paint path. In the data that is macos-x64 only (on macos-arm64 every
   missed K2g, all at head 1b9a869, had frozen paints). Linux stays statically pending
   (ADR 0069).
5. Diagnostics: on macOS the injection now logs the stopped pid, all GPU helpers found, and
   the stopped helper's GL/ANGLE switches.

### Why 1 s and 10 paints

A bitten stall freezes `paintSeq` at once (0 new paints; the K2g detection on the mini takes
about 360 ms). 1 s leaves any paint already in flight out. At the slowest rate seen on a
starved macOS runner (about 8 paints/s) 19 s gives about 150, so 10 is far below what an
unbitten stall shows and far above what a bitten one does.

## Consequences

- The macos-x64 lane's conformance step can pass with its K2g cases `pending`, like linux.
  K2g detection on macOS is then covered by the M2-mini S7a series (D-026 condition, D-027
  gate) and by macos-arm64 (informational, D-027), where the stall bites.
- This narrows what "x64 conformance really passes" means for the K2g cases. Caleb confirmed
  it (D-029). Reverting it means reverting this ADR's harness change; the x64 K2g FAIL would
  then show in about two thirds of runs (the lane stays informational).
- Rejected: forcing software GPU flags on CI x64 (CI would run a configuration air never runs);
  stopping the browser process instead (that is K4, not K2g).
