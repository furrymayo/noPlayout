# 0066. Conformance cases and renderer recoveries: inconclusive, one re-run, two in a row fail

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-28
- **Deciders:** Caleb (D-024, "approve as proposed"); proposed by franky (rework A of PR #2)
- **Related:** D-024; PLAN.md §2.13.1, §7 M1 tasks 8–10, §8.1; ADR 0062 (lost renderers resolve
  as 504); ADR 0064; `tests/conformance/README.md`

## Context

The conformance harness (`noplayout-conformance`) runs every EBU example, the Basketball
graphics, the negative controls and the pixel cases through the real CEF renderer with the
supervisor live. On hosted CI runners the supervisor sometimes recovers the renderer in the
middle of a case. Seen on PR #2:

| Run (head) | Lane | Case | Recoveries |
|---|---|---|---|
| b1ea276, PR | macos-arm64 | `responsive-lower-third` | K3a → cold |
| b4fd92e, PR | macos-x64 | `minimal` | K2g → warm, then K2g → cold (loop guard) |
| b4fd92e, PR | macos-x64 | `weather` | K3a → cold |

Under ADR 0062 the actions in flight on the lost renderer correctly commit as `504 renderer
lost before result`, so the case fails although the graphic did nothing wrong. Before ADR 0062
these recoveries were mostly invisible, because replayed results committed. A recovery is the
supervisor doing its job; it says nothing about the graphic under test. Failing the case for it
makes required lanes flaky, and ignoring it would hide a supervisor or detector problem.

## Decision

1. **A renderer recovery during a case makes that run inconclusive.** "During" means the
   supervisor's recovery records (`/api/v1/health` → `supervisor.records`) grew between the
   start and the end of the case. This applies to conformance cases, negative controls and
   pixel captures. The `recovery` mode, which injects failures on purpose, is not covered.
2. **An inconclusive case re-runs once on a fresh engine.** For the shared-engine groups
   (conformance, negative controls) the fresh engine also runs the rest of the group. Pixel
   captures already use one engine per capture. The re-run's result is the case's result. The
   case's line names the first run's recoveries (`K2g/warm, K2g/cold`).
3. **Two in a row fail.** A recovery in the re-run as well fails the case, naming both runs'
   recoveries.
4. **Every re-run is counted.** The harness prints `re-runs after a renderer recovery (D-024):
   N` with one entry per re-run, and `report.json` carries them under `reruns`. A green lane
   with re-runs is visible, not silent.
5. **The rule is proved on every lane.** Two negative controls kill the renderer
   (`ctl kill-renderer`, K1) during `minimal`. `recovery-once` (killed in the first run only)
   must re-run and pass. `recovery-twice` (killed in both runs) must fail as two in a row.
   These deliberate re-runs are not counted in item 4.
6. **Recoveries seen in CI are findings.** Each one is recorded in STATUS.md with its lane,
   case and kind until it is explained: a detector threshold too tight for a loaded hosted
   runner, or a real renderer stall. Re-running does not close it.
7. **The oracle's sender-stall checks follow the same idea** (franky, same PR; not part of
   D-024). The clean dump must raise no `SenderStall`, and injection 8 (block KEY) must stall
   KEY only. Those stalls are measured on the wall clock while the dump sink writes every slot
   to disk, so a loaded host can stall a plane past 250 ms by itself. This was seen on PR #2
   CI windows (clean run: FILL and KEY 256 ms together) and on a dev Mac at load average
   12–19. A run in which a plane that must stay quiet stalled is re-run, up to three runs in
   all, and each re-run is printed. A fault that really stalls that plane does so every time,
   so it still fails. The oracle verdicts run on the virtual clock, so a host stall does not
   change them; every re-run checks them again.

## Consequences

- A required lane no longer goes red because a hosted runner starved the renderer once. It does
  go red if that happens twice in a row in one case, or if a graphic really fails.
- A real renderer bug that stalls every run of a graphic still fails: both runs recover.
- A recovery that does not disturb the case's results still triggers a re-run. That costs
  time, not correctness.
- Detection lag: a recovery recorded just after a case ends is attributed to the next case,
  which then re-runs. That re-run is counted.
- Not covered: the S7a timing harness and the `recovery` mode, where recoveries are the
  subject under test.
