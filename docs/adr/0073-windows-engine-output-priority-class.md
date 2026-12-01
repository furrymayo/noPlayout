# 0073: Windows: the engine and the output run in the above-normal priority class

- Status: proposed (accepted when Caleb approves the PR)
- Deciders: franky (rework C, C1 follow-up)
- Date: 2026-11-29

## Context

After the queued `DumpSink` (ADR 0070 §4–5) the Windows `SenderStall` K6 is gone, but
`conformance/weather` still raises a different K6 on the Windows CI lane: "the output process
has not answered" (no Pong for 600–950 ms). Push run 46265179635 failed it twice in a row
(D-024). Across 13 Windows runs on PR #2, weather had a K6 in 5 and failed in 3; no other
case does this.

The engine log of the failing re-run shows, inside one second: the engine missing Pongs from
the output *and* both renderers at once, the renderers' UI threads busy 270–340 ms, and the
harness's host-stall witness waking 1,310 ms late. Weather is the one EBU example that drives a
Lottie animation (lottie-web, JS every frame); the active and the standby both render it, in
a runner without a GPU (4 vCPU). Every normal-priority thread on the host starves, the engine's
supervisor and the output's control thread among them. The output's pacer thread is already
time-critical (`elevate_current_thread`) and stays on time; its control thread is not.

On air the same holds: a heavy graphic must never starve the process that judges the renderers
or the one that answers for the output.

## Decision

On Windows, `noplayout-engine run` and `noplayout-output` put their own process in
`ABOVE_NORMAL_PRIORITY_CLASS` at start (`noplayout_frames::clock::elevate_current_process`).
The renderers are spawned at the normal class (Windows does not pass an above-normal class on
to a child), so CEF keeps the CPU the engine and output do not use. They use little.

macOS and Linux are unchanged. ADR 0071 showed on macOS that a stronger thread policy there
made the renderers' starvation worse; this class change adds no work, it only orders who runs
first, and it is limited to Windows.

No detector, threshold or recovery path changes. The 2026-11-28 S7a reference run (macOS) still
covers the head.

## Consequences

- Regression test: `elevate_current_process_raises_the_class_on_windows_only` (Windows CI
  checks the class; elsewhere the call is a no-op).
- If a Windows host stalls as a whole (hypervisor), nothing in-process helps; the host-stall
  witness tells the two apart in CI logs.
- `TODO(M6)`: Windows on-air timing runs (D-019) confirm the class on real hardware.

## Outcome

CI at the final head: see the PR #2 comment and the card's completion.
