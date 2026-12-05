# 0096. S7b: the receiver is a separate `noplayout-oracle receive --stream` process; t0/t1 for K5 and K6 at the receiver; the same-name second sender is tried from the harness

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-30
- **Deciders:** M2 worker C (t_2d28b380)
- **Related:** PLAN.md §2.13.1 (measurement origin, t1 at an independent receiver), §5.4
  (K5 slow / stuck, "S7b tries it once, as information only"), §7 M2 task 9 and done-when
  ("no source gap > 100 ms for K1–K4"); ADR 0067, ADR 0068, ADR 0082, ADR 0094; D-020

## Context

S7a times recoveries at the output's slot dump (M1 had no NDI). §2.13.1 wants t1 at "an
independent NDI receiver process on the same machine (same monotonic clock)". S7a's harness
reads the dump with a `Tail`; S7b needs the same judgement (fresh, continuous, good, stays 2 s)
on frames that arrive over NDI, plus K5 and K6, which S7a only checks functionally.

## Decision

1. **Receiver.** `noplayout-conformance s7b` starts `noplayout-oracle receive --stream FILE
   --frames 0` (unbounded) per engine as a child process and tails the file: one JSON line per
   received FILL and KEY frame with `arrivalNs` (shared monotonic clock), `tc`, the decoded
   patches A and B, the recovery probe (patch P) and the alpha patch, plus
   `connected`/`disconnected` events. The harness never links the SDK for receiving; the
   receiver is a separate process as §2.13.1 asks. S7a's `outage` is generalised to
   `outage_timed(frames, time, …)`; S7b feeds it the arrival times (`Frame.t_ns`), S7a its
   slot times.
2. **Scene and wire.** S7a's scene (Basketball on-air set, frame oracle, `probe-static`) with
   the engine on Separate Fill & Key (`NOPLAYOUT s7b <kind> <pid>` FILL / KEY), **no dump**:
   with a dump beside NDI, `block-key` fires on whichever KEY lane reaches the slot first
   (part A's note), and K5 must hit the NDI lane.
3. **t0 / t1.** The S7a kinds: t0 as in S7a (`inject` now takes the engine), t1 the arrival of
   the first FILL frame whose pixels decode to the expected state and stay so for 2 s. K6: t0
   before the `kill-output` request. **K5 stuck** (`block-key@1500:3000`, fault-inject output):
   t0 is the arrival of the last KEY frame before the gap, because the hook blocks the sender
   thread right after that frame's submit and the harness cannot see the hook itself; the
   error is at most one period. Recorded per plane: the gap until frames arrive again (the
   receiver's reconnect, §5.4 "est. 1–3 s"), the supervisor's K5/output record and detection
   time, the output generation, the receiver's connect/disconnect events. **K5 slow**
   (`block-fill@1500:300`): the FILL gap (expected about 300 ms), the KEY plane's largest gap
   (must stay under 100 ms), `SenderStall` in the engine log, whether Health's 1 Hz row showed
   `slow`, and that nothing was recycled.
4. **Same-name second sender (informational).** While the KEY plane is wedged and before the
   2 s `SenderStuck`, the harness creates a grafton `Sender` named `… KEY` in its own process,
   submits 45 small frames at about 60 Hz with tiny timecodes (0…44) and records creation
   (ok / error, ms), submits, `connection_count` after them, and drops it before the recycle.
   Nothing in the design depends on the outcome (§5.4); the conformance crate links
   `noplayout-ndi` for this and for the skip line only.
5. **Verdicts.** As S7a (K1 ≤ 500 ms, K3a/K4 ≤ 1,000 ms, `--reference` only), plus the
   done-when's source-gap rule: a K1–K4 series FAILs under `--reference` when any run saw an
   arrival gap > 100 ms. K2g-static is detection only. Without a runtime the harness prints
   the skip line and writes `{"s7b": {"skipped": …}}`.

## Consequences

- S7b's t1 includes the receiver's own pipeline (SDK receive, decode); that is the number
  §2.13.1 asks for, and it is what a switcher would see.
- The receiver stream grows with the run (about 60 lines/s per plane); the harness keeps the
  last 90 s of frames in memory and the file is deleted with the work directory.
- The K5 slot (1500 after the first paint, about 25 s) assumes the scene is on air and the
  receiver judging by then; the case reports "did the injection fire?" with the engine log
  lines if the gap never opens.
