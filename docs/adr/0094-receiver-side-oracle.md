# 0094. Receiver-side oracle: `noplayout-oracle receive`, what it judges beyond the dump path, and how its evidence is layered

- **Status:** proposed (accepted when Caleb approves the PR); the alpha round-trip finding in
  §Consequences is decided by D-036, see ADR 0103
- **Date:** 2026-11-30
- **Deciders:** M2 worker C (t_2d28b380), under Franky's M2-D1…D8
- **Related:** PLAN.md §5.5 (the oracle, the threshold table, the eight injected faults), §7 M2
  task 7 and done-when, §2.13.1; ADR 0048, ADR 0082, ADR 0083, ADR 0084; D-019, D-020

## Context

M1's oracle (`noplayout-oracle`) decodes the output process's paint dumps. M2 task 7 asks for
the same analysis at an NDI receiver, "a separate receiver process", plus the receiver-only
checks (resolution, `FrameRate`, timecode steps and FILL/KEY equality, the alpha round trip
`premul → straight → re-premul` within 1 LSB for `a ≥ 16`), with the eight injected faults run
again against `NdiSink`. M2-D1…D8 settle the wire (BGRA / BGRX, KEY R = G = B = A, `tc(k)` on
every frame) but not how the receiver is packaged, how FILL and KEY are paired at the receiver,
what "arrival gap" means on the receiver's clock, what the round trip compares when the fill
type is Shaped, or how a fault can be proven to trip its detector when the receiver's own
timing depends on the host session (AGENTS.md: headless macOS shells coalesce timers).

## Decision

1. **Packaging.** The receiver is a subcommand of the existing binary, `noplayout-oracle
   receive --name … [--layout fill-alpha|fill-key] [--fill shaped|unshaped] --mode A|B
   [--rate] [--frames N] [--warmup 120] [--stream FILE]`, not a new crate or binary: the kit
   already ships `noplayout-oracle`, the decoder and thresholds are the same code, and a
   second binary would duplicate the argument surface. The crate gains `noplayout-ndi` (the
   grafton receiver) and `noplayout-frames` (the shared monotonic clock for arrival times).
   `noplayout-ndi` re-exports grafton's `Source` so the oracle never names the SDK crate.
2. **What the receiver reads.** Pixels and timecodes only (PLAN §5.5): the `<noplayout …/>`
   metadata is never parsed. Frames before the first *readable* FILL frame are the lead-in (the
   page loading) and are dropped, as the dump path drops its lead-in slots; the 120-frame
   warm-up and the `N` judged frames count from there.
3. **Pairing.** KEY frames are paired to FILL frames by timecode, as a switcher pairs them
   (§5.4 "the receiver or switcher pairs by timecode or by arrival"); that gives the dump path's
   `keyMismatch` and `unpaired`. The receiver adds the other direction, `fillKeyTimecode`: a
   judged KEY frame whose decoded `(n, tc)` has no FILL frame with the same `(n, tc)`. A KEY
   from the previous paint (injection 4) trips both.
4. **Receiver-only rows and their failure labels:** `resolution` (every frame of every plane
   is the expected size), `frameRate` (every frame carries the channel's `num/den`), `fourcc`
   (BGRA for Fill+Alpha, BGRX for FILL and KEY), `arrivalGaps` (two consecutive arrivals of one
   plane more than 2 output periods apart on the receiver's monotonic clock, after warm-up;
   the largest gap is reported per plane), `fillKeyTimecode`, `alphaRoundTrip`, `incomplete`
   (the run ended before `N` frames: no frame for `--frame-timeout`, no readable frame within
   `--lead-in-timeout`, a receiver error) and `frames` (fewer than `N` judged).
5. **Alpha round trip.** Judged per ramp cell (`a = 17·i ≥ 16`) on every judged frame, as
   8 × 8-centre cell means (ADR 0084: never per pixel through the codec). The declared fill
   type decides the arithmetic: **Unshaped** `|c · α / 255 − 17·i| ≤ 1` (the straight colour
   re-premultiplied by the alpha read back); **Shaped** `|c − 17·i| ≤ 1` (the wire already
   carries the premultiplied value; straight = `c · 255 / α` and back is `c`). `c` is the mean
   of B, G and R of the FILL cell; `α` is the alpha byte (Fill+Alpha) or the KEY cell's **G**
   (its luminance, which is what keys the picture and what the decoder reads everywhere; B and
   R of a grey carry the codec's chroma error, measured at 1–2 LSB on the M2 mini). The worst
   error per step, with the colour and alpha read back, is in the report (`alphaRoundTripByStep`)
   so a finding is attributable.
6. **Report shape.** The dump path's `Report` keys stay at the top level (`frames`, `repeats`,
   …, `failures`, `pass`); the receiver adds one `receiver` object (source, layout, fill type,
   runtime version, sources found, connect time, lead-in, frames per plane, geometry, FourCCs,
   rate, the three `…Ok` flags, gaps, `fillKeyTcMismatch`, the round-trip counts, disconnects,
   `stoppedEarly`). Receiver failures are appended to `failures`; `pass` is recomputed.
7. **Evidence in two layers.** (a) `noplayout-output`'s `ndi_oracle_tests`: the dump tests'
   deterministic painter and clock, *paced in real time* so the SDK and the receiver see the
   channel's rate, drive the real pacer, lanes and `NdiSink` on the real runtime; the oracle's
   receiver runs in the same process. Clean FillKey and Fill+Alpha runs must pass the A row
   with the output's counters agreeing; each injection must fail with the dump path's exact
   detector set (plus `fillKeyTimecode` for injection 4, and the KEY plane's `arrivalGaps` for
   injection 8). (b) `crates/noplayout-oracle/tests/ndi_oracle.rs`: a real engine, CEF renderer
   and output process, the receiver as a separate process, and the eight faults from a
   `fault-inject` output build (injection 7 from the fixture, ADR 0095). Decode and receiver
   checks are asserted always; the timing rows only with `NOPLAYOUT_ORACLE_STRICT=1`, because
   a gateway or SSH session fails them on the host timer alone; every fault must still trip its
   detector. Both print `skipped: NDI runtime not found (searched …)` and pass without a
   runtime. The kit's S1b rows judge the timing rows with the binary itself, in Aqua.
8. **`arrivalGaps` in the fault tests** is set aside (printed) when it is the only extra
   failure: it is the one row measured on the wall clock, and a loaded host stalls the receiver
   thread on a clean run too. It is never counted as a fault's detector and never as a pass.

## Consequences

- **Finding, not widened (needs a decision).** On the M2 mini (NDI 6.3.2.0, same machine,
  640 × 480 and 1080p alike) full white reads back as **254.33 on BGRX and 252.33 on BGRA**
  (cell means), the KEY's G within 1 LSB of the ramp. The round trip therefore misses 1 LSB:
  Fill+Alpha Unshaped max **2.67 LSB** (2,950 of 4,425 cells, growing with `a`), FILL + KEY
  Unshaped max **1.58 LSB** (885 of 4,425), FILL + KEY Shaped max **1.67 LSB**. Decoding is
  otherwise exact (0 unreadable, tears, key mismatches, ramp errors). The threshold stays at
  1 LSB, so the clean runs of both tests **fail on the reference machine** until Franky
  decides: (a) a measured tolerance (≤ 3 LSB) recorded here, as ADR 0084 did for the loopback;
  (b) judging the round trip against the received white level (a 1 % darker full white is the
  codec's level mapping, not an alpha defect); or (c) keeping 1 LSB and marking the round-trip
  row `pending` through SpeedHQ. The fault cases set the row aside so the detectors stay
  verifiable meanwhile.
- The receiver's `arrivalGaps` and `incomplete` rows make the S1b report stricter than the
  dump path's; a receiver that cannot keep up fails the run, which is what §5.5 wants.
- `fillKeyTimecode` is a new detector; the dump path has no equivalent because it pairs by
  construction.
