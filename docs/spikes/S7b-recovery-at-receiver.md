# S7b: recovery measured at an NDI receiver (PLAN §2.13.1, §5.4, M2 task 9)

Status: **harness built; results pending the reference run** (`RUN-S7B.command` on the M2 mini,
Aqua, `REFERENCE=1`, about 35 minutes). Not exercised on the mini in this card (the function
check budget went to S1b and the fault check). Windows and Linux: `pending (D-019)`,
`TODO(M6)`.

## What runs

`noplayout-conformance s7b` (ADR 0096), from `m2-timing.command`:

- **S7a's matrix at the receiver:** K1, K2, K2g (rAF advancing), K2g-static, K3a, K4 and the
  cold path, `S7B_RUNS` (default 20) each, on S7a's scene (Basketball scorebug, ticker, sponsor
  bug, the frame oracle, `probe-static`) with the engine sending **Separate Fill & Key** over
  NDI (`NOPLAYOUT s7b <kind> <pid>` FILL / KEY) and no dump. The receiver is a separate
  process, `noplayout-oracle receive --stream`, writing one JSON line per received FILL and KEY
  frame (arrival on the shared monotonic clock, timecode, decoded patches, probe) and the
  connect/disconnect events. **t0** is the harness's monotonic reading before the injection
  (as S7a); **t1** is the arrival of the first FILL frame whose pixels decode to the expected
  probe state, fresh and continuous, that stays correct for 2 s. Held frames, wrong frames,
  the largest arrival gap and the gaps over 100 ms are from the same stream; the KEY plane's
  largest gap over the window is recorded beside them.
- **K5 slow** (`block-fill@1500:300`, fault-inject output build): the FILL plane's gap at the
  receiver (expected about 300 ms), the KEY plane untouched (largest gap < 100 ms), the KEY
  frames that arrived during the FILL gap (the unpaired ones), `SenderStall` in the engine log,
  whether Health's 1 Hz row showed `slow`, and that nothing was recycled.
- **K5 stuck** (`block-key@1500:3000`): the KEY gap opens → `SenderStuck` at 2 s → the engine
  recycles the output process; measured at the receiver: the supervisor's K5/output record and
  its detection from t0 (= the last KEY arrival before the gap, ADR 0096), the outage to the
  first correct FILL frame, each plane's gap until frames arrive again (the receiver's
  reconnect), the receiver's connect/disconnect events, the output generation before and
  after. Plus one **informational** try of a same-name second sender (`… KEY`) from the harness
  while the first is wedged: creation, submits, connections (§5.4: the design does not depend
  on it).
- **K6** (`kill-output`): the same measurements with t0 before the request; the renderers must
  be untouched (`activeInc` unchanged).

## Knobs

`S7B_RUNS`, `S7B_KINDS` (e.g. `K1,K3a`; `none` for K5/K6 only), `S7B_K5=0`, `S7B_K6=0`,
`REFERENCE=1`; direct: `noplayout-conformance s7b --runs 5 --kinds K1 --k5 1 --k6 1
--fault-output <fault-inject noplayout-output> --out s7b.json`. `NOPLAYOUT_S7B_KEEP=1` keeps the
work directory (engine logs, receiver streams).

## Fail lines

S7a's, measured at the receiver: warm K1 outage ≤ 500 ms, warm K3a and K4 ≤ 1,000 ms, 20 of 20
runs each on the expected path, 0 errors (`--reference` only; otherwise "provisional"). Plus
the M2 done-when: **no arrival gap > 100 ms at the receiver for K1–K4** (a series with one
FAILs under `--reference`). K2, K2g and cold are recorded (K2g-static: detection only). K5 and
K6 have no fail line of their own in §2.13.5: K5 stuck is reported as an output failure, not a
renderer recovery (§5.4 "Cost"), with its measured recycle and reconnect times; the cases fail
only when the mechanics are wrong (no stall / no recycle / a second recycle / the KEY plane
stalling in the slow case / the picture not back within 25 s).

## Results

### Reference run: M2 Mac mini, 2026-12-03, kit `m1-115-g56a0cef`, binding

Run 20261203T023049Z (the S7b step of `RUN-ALL.command`, Caleb's Aqua session, PR #7 head 56a0cef),
`docs/spikes/results/s7b-m2mini-20261203T023049Z.json`. **PASS at the receiver**: K1, K2, K2g, K3a,
K4 `pass`, K2g-static and cold `recorded`, 20/20 each with 0 errors, every run on its designed path.
Receiver outage max per kind: K1 33 ms, K2 36 ms, K2g 394 ms, K3a 587 ms, K4 761 ms, cold 360 ms
(detected max 10 / 13 / 368 / 572 / 744 / 13 ms); K5 slow (block-fill 300 ms), K5 stuck and K6
(kill-output) with no failures. Linux and Windows rows pending (D-019).

Expected from S7a before the run: the K1–K4 outages plus the receiver's own
pipeline (SDK receive and decode, a few ms on loopback); for K5 stuck and K6, §5.4's estimate
is 1–3 s for receivers to rediscover and reconnect after the sources vanish and reappear,
which is the number this harness measures.
