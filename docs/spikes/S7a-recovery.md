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
same with `kill-renderer` (K1); it is a conformance case, not a default kind. `k3a-mid-intro`
(also selectable, not default) is `hang 3000` on the active alone 800 ms into the `long-intro`
fixture's 4 s intro: K3a with the play outstanding on both pages, D-030's 1 s watch, then warm
onto the beating standby; judged warm-only like `kill-mid-intro`, on the **2,000 ms** mid-action
K3a line (PLAN §2.13.5: the K3a line plus D-030's window; its detection is ≈ 1.5 s of active
silence by design, so the steady-state 1,000 ms line cannot apply). Select kinds with
`S7A_KINDS` (e.g. `S7A_KINDS=kill-mid-intro`); the default runs all eight.

The render helpers are listed before the `play` so the kill lands on time; a CEF renderer has
two `--type=renderer` helpers and one can end on its own in the 800 ms. The harness kills every
listed helper it still finds and tolerates the missing ones (noted on stderr and as
`goneAtKill` / `killedPids` in the run's `interrupted`); it errors the run only when none was
left to kill (no injection), and it fails the run as an engine finding when a supervisor record
arrived between the listing and `t0` (`recordsBeforeInjection`): the active page's renderer
ended on its own before the injection. That record check covers all three mid-intro kinds
(`kill-mid-intro-k1` and `k3a-mid-intro` too; the K3a injection's own record comes ≈ 1.5 s after
`t0`). From the kit, `S7A_KEEP_LOGS=1` copies each S7a engine's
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

## ADR 0079 mid-intro gate: M2 Mac mini (D-027), binding

Kit `m1-22-g8034648` (code head 8034648), 2026-12-01 10:51 UTC, `RUN-MID-INTRO-GATE.command`
(`REFERENCE=1`, Aqua, engine logs kept): the three mid-intro kinds and `K2g-static` ×20, all 21
cases; S1a, memory and the static-scene control were not part of this gate (they passed on
20261130T204303Z, engine code unchanged since). Results:
`docs/spikes/results/{m1-timing,s7a}-m2mini-20261201T105125Z.*`.

| Kind | Runs | Path | Detect p50 / max (ms) | t0→t1 p50 / p95 / max (ms) | Held slots max | Gaps > 100 ms | Fail line | Verdict |
|---|---|---|---|---|---|---|---|---|
| `kill-mid-intro` (K2) | 20/20 | warm ×20 | 13 / 16 | 19 / 25 / 32 | 0 | 0 | 500 | **pass** |
| `kill-mid-intro-k1` | 20/20 | warm ×20 | 11 / 14 | 14 / 21 / 25 | 0 | 0 | 500 | **pass** |
| `k3a-mid-intro` | 20/20 | warm ×20 | 1,487 / 1,558 | 1,496 / 1,553 / 1,565 | 91 | 0 | 2,000 | **pass** (20/20 within; the kit predates the line and printed "recorded") |
| K2g (rAF stopped) | 20/20 | warm ×20 | 317 / 619 | n/a (static picture) | 0 | 0 | — | recorded |

Every mid-intro run had the `play` still pending at the injection, the standby still before it,
the play committed 200 at step 0, nothing quarantined and 0 errors. On `kill-mid-intro` both
listed render helpers were alive and killed in every run (`goneAtKill` and
`recordsBeforeInjection` empty), and each kept engine log shows 20 promotions, 20 exits all
caused by the harness, no cold path and no K3b. The `k3a-mid-intro` engine log shows the D-030
sequence each run: "K3a with an action outstanding: watching both pages" when the 500 ms beat
deadline was seen, then the warm promotion 0.91–1.05 s later (the window ends at 1.5 s of
silence and is ruled on the next 100 ms tick); held slots 83–91 are that window (the output
repeats the last frame). The `K2g-static` run-1 tail (619 ms; runs 2–20 264–366 ms) and the
`k2g-gpu-stall-raf-stopped` case (607 ms) are the D-026 page-load grace: in both logs the first
`PaintStall` came 1,435 / 1,416 ms after the fresh page's `PageLoaded`, inside the 1,500 ms
grace, and was ignored; the next stall report ≈ 250 ms later fired K2g (the series log has that
one ignored report and no other). A series' first injection follows the engine start's page load
by ≈ 1.3 s, later runs by ≥ 10 s, so only run 1 (and a one-run case) can land in the grace: a
harness-timing artefact, not a detector drift.

## ADR 0102 re-run: M2 Mac mini, 2026-12-01 (PLAN §8.1, renderer change), binding

Kit `m1-62-ga9d89a2` (PR #7 head a9d89a2: ADR 0102 Chromium switches, ADR 0103, renderer
stats), 2026-12-01 22:10 UTC, `RUN-S7A.command` (`REFERENCE=1`, Aqua), straight after S1a run 3.
Results: `docs/spikes/results/s7a-m2mini-20261201T221040Z.json`. **Pass**: 18/18 functional
cases, every kind 20/20 on its intended path, 0 errors, no gap over 100 ms (the kit did not keep
engine logs for this run, so K3b counts are not asserted); the 600 s
static-scene control had 0 recoveries (9–10 paints a second, 35,993 slots, no window without a
dumped slot).

| Kind | Runs | Path | Detect p50 / max (ms) | t0→t1 p50 / p95 / max (ms) | Held slots max | Fail line | Verdict |
|---|---|---|---|---|---|---|---|
| K1 | 20/20 | warm ×20 | 9 / 19 | 14 / 26 / 28 | 0 | 500 | **pass** |
| K2 | 20/20 | warm ×20 | 12 / 14 | 20 / 26 / 27 | 0 | — | recorded |
| K2g (rAF advancing) | 20/20 | warm ×20 | 359 / 373 | 373 / 381 / 382 | 21 | — | recorded |
| K2g (rAF stopped) | 20/20 | warm ×20 | 338 / 614 | n/a (static picture) | 0 | — | recorded (run-1 614 ms is the D-026 grace, as on 20261201T105125Z) |
| K3a | 20/20 | warm ×20 | 511 / 548 | 519 / 558 / 558 | 31 | 1,000 | **pass** |
| K4 | 20/20 | warm ×20 | 656 / 802 | 659 / 747 / 811 | 47 | 1,000 | **pass** |
| cold (`NOPLAYOUT_STANDBY=0`) | 20/20 | cold ×20 | 8 / 10 | 308 / 331 / 364 | 19 | — | recorded |

Within a few ms of the 11-28 reference everywhere (K1 max 28 vs 19 ms, inside the 500 ms line;
the rest equal or better): the ADR 0102 switches and the renderer's stats/late lines cost the
recovery path nothing measurable. This run predates the merge of main 78160a0 (ADR 0079) into
the branch; D-027 asks for a fresh mini S7a on the merged head before PR #7 merges (folded into
RUN-ALL).

## D-027 run on the merged head: M2 Mac mini, 2026-12-02, binding for the kinds that completed

Kit `m1-91-g12fa36a` (PR #7 head 12fa36a: main 78160a0 / ADR 0079 merged, ADR 0104), 2026-12-02
16:11 UTC, first step of `RUN-ALL.command` (`REFERENCE=1`, Aqua, `S7A_KEEP_LOGS=1`). Results:
`docs/spikes/results/s7a-m2mini-20261202T161131Z.json`; engine logs kept at
`~/OrgWork/engineering/t_39294c1e/` (not in the repo). 18/18 functional cases, no gap over
100 ms anywhere, the 600 s static-scene control 0 recoveries (9–10 paints a second, 36,015 slots).

| Kind | Runs | Path | Detect p50 / max (ms) | t0→t1 p50 / p95 / max (ms) | Held slots max | Fail line | Verdict |
|---|---|---|---|---|---|---|---|
| K1 | 20/20 | warm ×20 | 10 / 13 | 14 / 20 / 24 | 0 | 500 | **pass** |
| K2 | 20/20 | warm ×20 | 11 / 16 | 21 / 25 / 26 | 0 | — | recorded |
| K2g (rAF advancing) | 20/20 | warm ×20 | 360 / 369 | 372 / 378 / 378 | 21 | — | recorded |
| K2g (rAF stopped) | 20/20 | warm ×20 | 347 / 606 | n/a (static picture) | 0 | — | recorded (run-1 606 ms = the D-026 grace, as before) |
| K3a | 20/20 | warm ×20 | 509 / 558 | 514 / 561 / 564 | 31 | 1,000 | **pass** |
| K4 | 20/20 | warm ×20 | 614 / 765 | 619 / 736 / 778 | 45 | 1,000 | **pass** |
| cold (`NOPLAYOUT_STANDBY=0`) | 20/20 | cold ×20 | 7 / 13 | 303 / 315 / 315 | 18 | — | recorded |
| kill-mid-intro (ADR 0079) | 19/20 | warm ×19, **1 error** | 13 / 16 | 16 / 27 / 28 | 0 | 500 | **FAIL (1 error)** |

Every kind within a few ms of 20261201T221040Z. **The kill-mid-intro error is attributed from the
kept series log** (`s7a-engine-s7a-kill-mid-intro.log`); an error of this shape was seen before
(the t_8ef3c83e investigation) with no log kept:

- Run 1 of the series, the first `play` of the matchup graphic in a renderer launched 5 s
  earlier. The harness listed the active renderer's render helpers (pids 29118/29119 under
  29111) before the `play`, waited `MID_INTRO` (800 ms), then found nothing to kill: "every
  listed render pid had exited before the kill; 0 process(es) under pid 29111".
- The engine log says why: at 16:41:51.935, before the harness's kill, the output reported
  `PaintStall inc 1 probe 11: oldest unanswered 255 ms ago, last paint 368 ms ago, slots
  skipped 2` and the supervisor fired **K2g on its own** ("paints stopped reaching the ring
  inc=1"), promoted the standby warm (`new_inc=2`) and killed renderer 29111 (no grace, SIGKILL).
  Runs 2–20 then kill a renderer that has already played the graphic once: K2 ×19, all warm,
  max 28 ms.
- So the error is not a harness race or an ADR 0079 commit-path fault: it is a **~370 ms paint
  stall on a cold renderer's first play of the matchup intro**, long enough for K2g (probe
  unanswered > 250 ms), and the engine recovered warm. The likeliest stall is the page decoding
  the package's assets at `play` (not traced; a renderer trace of a first play would settle it).
  On air this reads as a short freeze at the first play after a start plus a warm promotion
  (~370 ms of held slots). Not a fail-line change: the kind's line stands at 500 ms and runs
  2–20 are inside it.
- Options, for Caleb (PLAN §8.1, this is the renderer's first-load behaviour, not an engine
  defect): (1) harness: a priming `play`/`stop` of the matchup before run 1 of every kind, so
  the series measures the steady state (the cold first-play then needs its own named check);
  (2) engine: pre-render on `load`, i.e. have the page run the intro's first frame off-air when
  a graphic is loaded, so `play` finds decoded assets; (3) accept and document the first-play
  stall as a known cold-start cost. Recommendation: (1) now, (2) as an M3 candidate; no
  threshold change.
- Supporting observation (Background SSH session, **not evidence**): the kit `m1-113-gbbd3996`
  S3 function check on the mini (`S3_SECONDS=5`) showed the same shape — K2g at the first play
  of the basketball set in the 1-channel engine (`last paint 361 ms ago`), and with 4 engines
  starting at once two `load`s came back `504 renderer lost before result` (K2g → promotion →
  loop guard, the standby not yet ready). The Aqua S3 of 20261202T170349Z had no PaintStall at
  all, so the Aqua number for the first-play stall is the S7a one above (~370 ms).

The S1b/faults/S3/S7b part of this RUN-ALL was interrupted (S1b report, S3 hang): see
`S1b-receiver-pacing.md` §"Reference run 1".

## D-027 run on the merged head: M2 Mac mini, 2026-12-03, binding

Run 20261203T013835Z (kit `m1-115-g56a0cef` = PR #7 head 56a0cef, Caleb's Aqua session, first step
of `RUN-ALL.command`), `docs/spikes/results/s7a-m2mini-20261203T013835Z.json`; engine logs kept at
`~/OrgWork/engineering/t_39294c1e/s7a-20261203T013835Z.tar.gz`. **PASS**: K1, K3a, K4 and
`kill-mid-intro` `pass`, K2 / K2g / K2g-static / cold `recorded`, 20/20 each with 0 errors; 21 cases,
0 failures; static control 0 recoveries. `kill-mid-intro` 20/20 warm (max 29 ms): the first-play
K2g stall of 20261202T161131Z is gone with the harness priming (Rayleigh's call, test only).

## Loaded check: the kill-mid-intro kinds under CPU load (planned, evidence only)

Why: since ADR 0079 landed, 7 of 14 macos-x64 CI attempts failed a `kill-mid-intro*` case, in
the shape "K1 warm promotion → K2g on the promoted renderer 40–60 ms after the replacement
standby comes up → standby `NotReady` → cold → pending `play` 504" or "K1 straight to cold"
(both the active's paint and the standby's beat ~920 ms stale). arm64 and linux: 14/14 ok; the
mini: never. The reading is runner starvation during the replacement standby's launch (a fresh
Chromium competing with the just-promoted active on 4 vCPUs), with the cold restore and the 504
the designed outcome (ADR 0062/0079); the contention is partly self-inflicted, since the engine
relaunches the standby immediately after a warm promotion.

What the kit runs: `RUN-S7A-LOADED.command` (last step of `RUN-ALL.command`, `SKIP_LOADED=1`
leaves it out): `(cores − 1)` `yes` hogs at default priority for the whole series,
`kill-mid-intro` and `kill-mid-intro-k1` 20 runs each, no static control, no cases, engine logs
kept, `REFERENCE=0` (the rows are labelled provisional: an artificial load is not a D-020
reference condition). Results land in `results/<host>-<UTC>-loaded/` with `load.txt` (hog
count, load averages before/during/after).

How it is read: per run, the record (`K1`/`K2` warm vs `K2g`/cold) and, in the kept engine logs,
whether a second fault follows the warm promotion inside the replacement standby's start-up.
Any K2g-after-promotion on the mini = a product issue on loaded hosts → a design card (defer or
de-prioritise the standby relaunch after a warm promotion); 40/40 warm = x64-runner-only, and
x64 conformance stays informational. No threshold moves on this evidence.

Result, run 20261203T051337Z-loaded (last step of the same RUN-ALL, 7 `yes` hogs on the 8-core M2,
`docs/spikes/results/s7a-loaded-m2mini-20261203T051337Z.json`): **40/40 warm, 0 errors, 0 cold**
(`kill-mid-intro` max 53 ms, `kill-mid-intro-k1` max 16 ms), rows labelled `provisional` by design.
The x64 double fault does not reproduce on the mini under CPU load: runner-only (t_8ef3c83e closes).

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
| `kill-mid-intro-k2`, `kill-mid-intro-k1` | K2 / K1 800 ms into the matchup's ≈ 1.4 s intro: warm, the interrupted `playAction` committed 200 at step 0 by the promoted page, the picture live; the run proves the play was still unanswered at the kill (`playPendingAtKill`) and the standby still before it (unix only; ADR 0079). `kill-mid-intro-k2` also accepts a `K2g` record, flagged as `acceptedRecord` in its info: on a starved runner the 250 ms paint probe can beat the render-process-terminated event (CI macos-x64, review S2 of PR #9); the S7a series stays strict |
| `k3a-mid-intro` | `hang 3000` on the active alone 800 ms into the `long-intro` fixture's 4 s intro (ADR 0079 × D-030): K3a with the play outstanding on both pages opens the 1 s watch, the standby keeps beating, the watch ends **K3a, warm** onto the standby still mid-intro; play 200 at step 0, nothing quarantined, picture live. Detection ≈ 1.5 s of silence by design (D-030), so the case asserts no timing; the S7a kind `k3a-mid-intro` is judged on the 2,000 ms mid-action K3a line (PLAN §2.13.5). The matchup is too short for this case: at 800 ms in, its standby copy finishes (≈ 1.4 s) before the window ends and K3a is ruled on "standby past the action", which the old rule promoted too (unix only) |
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
| macOS arm64, M2 mini (reference, D-020) | **pass** (K1 max 19 ms; K3a 594; K4 780); ADR 0079 mid-intro gate 20261201T105125Z **pass**: `kill-mid-intro` max 32 ms, `kill-mid-intro-k1` 25, `k3a-mid-intro` 1,565 (line 2,000) | 314 p50 / 351 max | pass (16/16, reference run; 21/21 on 20261201T105125Z, incl. the three mid-intro cases) |
| macOS arm64, Mac Studio | provisional (above) | provisional (above) | pass (kit run) |
| Windows 11 | pending (D-019) | pending (D-019) | injection pending (D-019) |
| Linux | pending (D-019) | pending (D-019) | CI linux |
