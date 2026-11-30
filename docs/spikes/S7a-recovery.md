# S7a — recovery at paint level (M1 task 8)

**Status: supervisor, failure kinds and the paint-level harness are built. The binding run on
the reference M2 mini (D-020/D-021, 2026-11-28, Aqua) passes every S7a fail line: 20/20 runs per
kind, all warm, K1 max 19 ms, K3a max 594 ms, K4 max 780 ms. Mac Studio numbers are provisional.
Windows/Linux timing is pending (D-019).**

## What exists

`crates/noplayout-core/src/supervisor.rs` runs an active and a warm standby renderer per channel
(§2.13.3) and owns the output process:

| Kind | Detector (§2.13.1) | Implemented | Injected by S7a |
|---|---|---|---|
| K1 | active renderer process exits | yes | `kill-renderer` (SIGKILL) |
| K2 | active page's render process ends (`PageTerminated`) | yes | SIGKILL of the `--type=renderer` child |
| K2g | output `PaintStall`, oldest unanswered paint probe ≥ 250 ms (E-057, ADR 0068) | yes | SIGSTOP of the `--type=gpu-process` child, rAF advancing and stopped |
| K3a | active page silent for 500 ms (2 s while a `load` is pending) | yes | `hang 3000` (page busy-loop) |
| K3b | poison action → quarantine, cold restore without it (ADR 0067) | yes | functional only (`recovery/poison-action`) |
| K4 | no Pong for 500 ms, or CEF UI-thread latency > 500 ms (ipc-thread probe) | yes | `hang-ui 1500` |
| K5 stuck / K6 | `SenderStuck` ≥ 2 s / output exit or hang → output recycle (ADR 0067) | yes | functional only (`recovery/output-recycle`, `block-key@120:3000`) |

The fidelity record and standby eligibility (§2.13.3a, E-052, E-058, ADR 0065) gate promotion.
Eligibility checks the standby against the bus's `settled_seq`: an action dispatched under
500 ms ago is in flight, not behind (ADR 0068); so is an older action the standby is still
running while the channel has not finished it either (the beat's `acceptedSeq` +
`outstanding` against the bus's `in_flight`, ADR 0079), which keeps the standby eligible
through intros and outros longer than 500 ms. All of it is in `/api/v1/health` under
`supervisor`.

## The harness

`noplayout-conformance s7a` (in the kit, run by `m1-timing.command`). The setup is the
Basketball on-air set (scorebug, ticker cycling, sponsor bug) plus both recovery-probe
fixtures. **t0** is the harness's monotonic reading just before injection. **t1** is the first
output slot whose dump decodes to the expected state (oracle, plus Basketball reference crops)
and stays correct for 2 s. M1 has no NDI, so t1 is the output slot time, not a receiver's
arrival. Each kind runs 20 times, plus the cold path (`NOPLAYOUT_STANDBY=0`). Every run records
held slots and arrival gaps over 100 ms.

**`kill-mid-intro` (ADR 0079, M2).** The Basketball matchup (full screen, ≈ 1,400 ms intro) is
loaded on layer 5, under the on-air set and the two patches, and the standby is waited for;
`play` is issued and 800 ms into the intro the active's render subprocess is killed (K2), with
the `playAction` still unanswered on both replicas. Judged by the rules above plus: the path
must be **warm** (before ADR 0079 the standby read Not ready here and the kill went cold, ≈ 330
ms on the mini), the interrupted `play` must commit **200 with `currentStep: 0`** from the
promoted page (the engine makes no 504 for a live action it still holds pending), and the
matchup must read loaded / step 0 / nothing pending afterwards; fail line 500 ms (the warm K1
line). Each run reloads the matchup so every intro starts at step 0. `kill-mid-intro-k1` is the
same with `kill-renderer` (K1); it is a conformance case, not a default kind. Select kinds with
`S7A_KINDS` (e.g. `S7A_KINDS=kill-mid-intro`); the default runs all eight.

The render helpers are listed before the `play` so the kill lands on time; a CEF renderer has
two `--type=renderer` helpers and one can end on its own in the 800 ms. The harness kills every
listed helper it still finds and tolerates the missing ones (noted on stderr and as
`goneAtKill` / `killedPids` in the run's `interrupted`); it errors the run only when none was
left to kill (no injection), and it fails the run as an engine finding when a supervisor record
arrived between the listing and `t0` (`recordsBeforeInjection`): the active page's renderer
ended on its own before the injection. From the kit, `S7A_KEEP_LOGS=1` copies each S7a engine's
log into the results folder (`s7a-engine-<kind>.log`) so such a run can be read back.

Receiver checks (ADR 0068) crop the score and clock regions and compare them with a never-killed
reference engine on the same machine.

## Reference numbers: M2 Mac mini (D-020/D-021), binding

Kit `m0-48-gdb47698`, 2026-11-28 19:15 UTC, `REFERENCE=1`, started by Caleb in his logged-in
session (`session: Aqua`), nothing else running. Mac14,3, Apple M2, 8 GB, macOS 27.2.1.
Results: `docs/spikes/results/m1-timing-m2mini-20261128T191521Z.json` and `.log`.

| Kind | Runs | Restored | Path | Detect p50 / max (ms) | t0→t1 p50 / p95 / max (ms) | Held slots max | Gaps > 100 ms | Fail line | Verdict |
|---|---|---|---|---|---|---|---|---|---|
| K1 | 20/20 | 20 | warm ×20 | 7 / 13 | 13 / 19 / 19 | 0 | 0 | 500 | **pass** |
| K2 | 20/20 | 20 | warm ×20 | 12 / 16 | 17 / 28 / 28 | 0 | 0 | — | recorded |
| K2g (rAF advancing) | 20/20 | 20 | warm ×20 | 360 / 369 | 373 / 381 / 381 | 22 | 0 | — | recorded |
| K2g (rAF stopped) | 20/20 | n/a | warm ×20 | 309 / 351 | n/a (static picture) | 0 | 0 | — | recorded |
| K3a | 20/20 | 20 | warm ×20 | 513 / 599 | 517 / 575 / 594 | 33 | 0 | 1,000 | **pass** |
| K4 | 20/20 | 20 | warm ×20 | 616 / 768 | 637 / 735 / 780 | 45 | 0 | 1,000 | **pass** |
| cold (`NOPLAYOUT_STANDBY=0`) | 20/20 | 20 | cold ×20 | 8 / 11 | 314 / 343 / 351 | 19 | 0 | — (best effort) | recorded |

All 16 functional cases passed on the reference run (K2/K2g injection, probe declaration cases
and the false-declaration negative control, Basketball cases 1–3 and 5–7, `addPoints` ×257 and
`startClock` warm and cold). The 600 s static-scene control had no recovery and no failure
(9–10 paints a second). The `K2g-static` rows are the *injected* rAF-stopped K2g kind (SIGSTOP
of the GPU child on a static scene), not the static-scene control. Their "outage" is n/a
because a frozen static picture is still the correct picture.

Held slots per run are within one detection window: the output repeats the last good frame
while the failure is detected (K2g ≈ 360 ms ≈ 22 slots, K3a ≈ 33, K4 ≈ 45), as PLAN §2.13.1
intends. No run had an arrival gap over 100 ms.

## Provisional numbers: Mac Studio (M4 Max, macOS 26.3, Aqua session from Terminal)

Kit `m0-48-gdb47698`, 2026-11-28, `results.json` label "provisional: not reference hardware, not
a pass". Other cards were building on the host at the same time (load average 11–32), so these
numbers are noisy.

| Kind | Runs | Path | Detect p50 / max (ms) | t0→t1 p50 / max (ms) | Held slots max | Gaps > 100 ms |
|---|---|---|---|---|---|---|
| K1 | 20 | warm ×20 | 7 / 25 | 16 / 38 | 1 | 0 |
| K2 | 20 | warm ×20 | 8 / 11 | 18 / 23 | 0 | 0 |
| K2g (rAF advancing) | 20 | warm ×20 | 360 / 367 | 373 / 381 | 21 | 0 |
| K2g (rAF stopped) | 20 | warm ×20 | 308 / 548 | n/a (static picture) | 0 | 0 |
| K3a | 20 | warm ×20 | 509 / 603 | 514 / 606 | 34 | 0 |
| K4 | 20 | warm ×20 | 689 / 768 | 697 / 769 | 45 | 1 |
| cold (`NOPLAYOUT_STANDBY=0`) | 20 | cold ×20 | 8 / 63 | 262 / 607 | 35 | 0 |

Against the fail lines, for information only: K1 ≤ 500 ms (max 38) and K3a/K4 ≤ 1,000 ms
(max 606 / 769). The static-scene control ran for 600 s with 9–11 paints per second, no
recovery and no false `PaintStall`. All 16 functional cases below passed.

## Functional cases (CI, every lane, no timing asserted)

`cargo xtask conformance` runs these in `recovery` mode:

| Case | What it checks |
|---|---|
| `k2-render-process-kill`, `k2g-gpu-stall-raf-advancing`, `k2g-gpu-stall-raf-stopped` | one warm promotion each, the picture restored (unix only; on linux the two K2g cases are `pending (D-019)`: software OSR answers the probe from its cached frame, D-025 (1), ADR 0069) |
| `kill-mid-intro-k2`, `kill-mid-intro-k1` | K2 / K1 800 ms into the matchup's ≈ 1.4 s intro: warm, the interrupted `playAction` committed 200 at step 0 by the promoted page, the picture live; the run proves the play was still unanswered at the kill (`playPendingAtKill`) and the standby still before it (unix only; ADR 0079) |
| `k3a-mid-intro` | `hang 3000` on the active alone 800 ms into the `long-intro` fixture's 4 s intro (ADR 0079 × D-030): K3a with the play outstanding on both pages opens the 1 s watch, the standby keeps beating, the watch ends **K3a, warm** onto the standby still mid-intro; play 200 at step 0, nothing quarantined, picture live. Detection ≈ 1.5 s of silence by design (D-030), so the 1,000 ms K3a line is reported, not applied. The matchup is too short for this case: at 800 ms in, its standby copy finishes (≈ 1.4 s) before the window ends and K3a is ruled on "standby past the action", which the old rule promoted too (unix only) |
| `poison-action` (recovery mode) | `[K3b/cold]`, or on a paints-first host `[K2g\|K3a/warm, K3b/cold]` with the K3b failing the promoted copy; `showMessage` on layer 10 quarantined and flagged, the graphic answers, nothing replays (ADR 0067, 0069) |
| `probe-static-declared-exact` | declared `time: none` → Exact after the rebuild, unflagged second kill |
| `probe-timed-undeclared-inexact` | undeclared → Ready-inexact, `self` flagged, clock behind by ≈ the replay age |
| `probe-timed-false-declaration-caught` | negative control: a false `time: none` claims Exact, and the harness sees the clock shortfall |
| Basketball cases 1, 2, 3, 5 (§2.13.6) | kill → rebuild → wait → second kill; indicator before each kill; per-timer flags |
| `case6-expired-message-{immediate,after-guard}`, `case7-message-control-{immediate,after-guard}` | second kill ≤ 100 ms after the replacement is ready → cold (loop guard); ≥ 10 s after the promotion → warm; flags on both (case 6 the timed message, case 7 none, never the clock); case 8 (a late host-bus page carries the replacement's flags) in `after-guard` (ADR 0070) |
| `addpoints-257-{warm,cold}`, `startclock-{warm,cold}` | receiver crops: 267 on fresh paints for 2 s; the clock exact (warm) or flagged with L (cold) |
| `static-scene` | 60 s in CI (600 s in the kit): no false `PaintStall`, and the paint probe gets a paint (`invalidate` under external begin-frame) |
| `poison-action`, `output-recycle`, `warm-and-loop-guard`, `cold-no-standby` | K3b, K5 stuck/K6, loop guard, cold path |

Not covered: what a second *rendering* page shows in case 8, because M1 has no capture for it
(`TODO(M3)`, the web outputs; ADR 0070). The receiver reference engine never runs beside the
case under test: it renders its crops before the case and judges clock samples after it.

## Coverage

| OS | Warm fail lines | Cold times | Functional cases |
|---|---|---|---|
| macOS arm64, M2 mini (reference, D-020) | **pass** (K1 max 19 ms; K3a 594; K4 780); `kill-mid-intro` not yet run there (ADR 0079, M2) | 314 p50 / 351 max | pass (16/16, reference run); the two `kill-mid-intro` cases not yet run there |
| macOS arm64, Mac Studio | provisional (above) | provisional (above) | pass (kit run) |
| Windows 11 | pending (D-019) | pending (D-019) | injection pending (D-019) |
| Linux | pending (D-019) | pending (D-019) | CI linux |
