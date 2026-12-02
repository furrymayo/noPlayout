# 0103. The alpha round trip at the NDI receiver is differential against a plain reference sender (D-036); the dump path's 1 LSB bound is unchanged

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-01
- **Deciders:** Caleb (D-036); built by the M2 worker G (Claude Fable 5.1)
- **Related:** D-036 (`docs/01-decisions.md`); ADR 0094 §5 and §Consequences (the finding);
  ADR 0084 (tolerance at an NDI receiver); ADR 0097 (the kit); PLAN.md §5.5 (the alpha round
  trip `premul → straight → re-premul` within 1 LSB for `a ≥ 16`), §7 M2 task 7;
  `crates/noplayout-oracle/src/receiver.rs`, `send_ref.rs`; `scripts/m2-timing.command`,
  `scripts/dev-ndi-oracle-run.sh`; `docs/spikes/S1b-receiver-pacing.md`

## Context

ADR 0094 measured the round trip on the M2 Mac mini (NDI runtime 6.3.2.0, same machine, 640 ×
480 and 1080p alike): full white reads back as **254.33 on BGRX and 252.33 on BGRA** as 8 × 8
cell means, the KEY's luminance within 1 LSB of the ramp at every step, so the re-premultiplied
ramp misses the 1 LSB bound by the codec's level error alone: Fill+Alpha Unshaped max **2.67
LSB**, FILL + KEY Unshaped **1.58 LSB**, FILL + KEY Shaped **1.67 LSB**, decoding otherwise
exact. SpeedHQ is lossy (ADR 0084) and that error is the codec's, not the output process's;
the threshold was not widened and the finding was left for a decision.

Caleb decided (D-036, 2026-12-01):

> Alpha round-trip at the NDI receiver is differential. The 1 LSB `premul → straight →
> re-premul` bound stays as-is on the lossless dump path. At the receiver, a plain reference
> sender (no noPlayout code in the path, same NDI format) sends the same reference ramp
> through the same codec; noPlayout's round-trip error must be within 1 LSB of the reference
> sender's error, per sample. The threshold is not widened.

## Decision

1. **The reference sender** is `noplayout-oracle send-ref` (same binary as the receiver: the
   oracle crate already links grafton-ndi and owns the ramp geometry; it contains no noPlayout
   output code, which is what "plain" means. The one shared piece is `noplayout-ndi`'s runtime
   wrapper, which the receiver uses too: `submit` hands the bytes, size, FourCC and timecode to
   grafton's `VideoFrame` builder unchanged, no pixel code of noPlayout's is in it). Its pixels are the ideal frame-oracle picture
   from the oracle's own reference encoder (`layout::paint`), converted to the layout's wire
   rows inside the oracle: straight colour × α for Unshaped, the premultiplied value for
   Shaped; FILL + KEY gives the KEY as R = G = B = A; BGRA for Fill+Alpha, BGRX for FILL and
   KEY (M2-D1). Every frame carries `tc(k)` like noPlayout's, so the receiver's pairing and
   judged-frame logic run unchanged; frame `k` is paint `n = k + 1` with `s = k · P` µs. It is
   paced by a sleep-until-deadline loop and that pacing is **not judged**. Options: `--name`
   (default `NOPLAYOUT Reference`), `--layout`, `--fill`, `--rate` and `--size` (the
   receiver's tokens), `--frames N` (0 = until stdin ends or the process is interrupted).
2. **The rule.** `noplayout-oracle receive --alpha-reference FILE` takes the receiver's own
   report of a run against `send-ref` with the same layout, fill type, size and rate, reads
   the reference's **mean** round-trip error per ramp step `ref_mean[i]` (every run now
   writes `meanErr` and `samples` per step in `alphaRoundTripByStep`), and judges every sample
   (one cell of one judged frame, `a ≥ 16`) as `err ≤ ref_mean[i] + 1.0` LSB. The constant is
   the same 1.0 LSB the absolute rule uses and is not configurable. Without
   `--alpha-reference` the absolute rule `err ≤ 1.0` applies exactly as before. The report
   says which: `alphaRoundTripMode: "absolute" | "differential"` and, when differential,
   `alphaRoundTripReference: {path, layout, fill, size, rate, byStep: [{nominal, meanErr,
   samples}]}`; the failure name stays `alphaRoundTrip`.
3. **A wrong reference is refused, never adjusted.** A reference whose layout, fill, size or
   rate differ from the receive options, with a wrong number of steps, or with fewer than 60
   samples at any judged step is a hard error (exit 2) before anything is received.
4. **The kit runs the reference first.** `m2-timing.command` makes, before the S1b rows and
   only when the runtime is present, one reference per layout / fill / rate the rows use
   (Fill+Alpha Unshaped at each S1b rate; FILL + KEY Unshaped and Shaped at the fault check's
   rate), 300 judged frames at 1080p, saved as `ref-<layout>-<fill>-<num>_<den>.json` beside
   the results, summarised in `results.json` as `alphaReference: [{layout, fill, rate,
   maxErr, byStep, informationalFailures, receiveExit, path}]`. The reference run's own verdict
   is informational: its `arrivalGaps` / `frames` rows are reported, not judged (that sender is
   not under test); only its alpha fields are used. Every S1b row (`ALPHA_REF` through
   `dev-ndi-oracle-run.sh`) and the end-to-end fault check (`NOPLAYOUT_ALPHA_REF_DIR`) then
   judge differentially; a row without a reference runs absolute and its report says so.
5. **What stays absolute.** The dump path's analysis (`analyze.rs`, the lossless paint dump)
   is untouched: there is no codec there, and 1 LSB is the bound. The KEY-luminance-vs-ramp
   check (`rampErrors`, ADR 0084) is unchanged too.

## Consequences

- The receiver now measures the codec's level error on the machine under test instead of
  assuming one; noPlayout is held to "no worse than a plain sender through the same codec, by
  more than 1 LSB per sample", which is what D-036 asks and what a switcher would see.
- A reference run costs about 10 s per layout / fill / rate (300 judged frames after the
  120-frame warm-up) and runs on the same machine, so a kit run grows by under a minute.
- The fault cases keep setting the round-trip row aside (ADR 0094 §7: it is never an
  injection's detector) but now judge and report it differentially like every other run.
- The in-process layer in `noplayout-output` (`ndi_oracle_tests`) runs the plain reference
  sender in-process before each clean run (`AlphaReference::from_report`) and judges
  differentially too; its fault cases set the round trip aside as before.
- The `send-ref` pacing is unjudged by design; a reference run whose own `arrivalGaps` are
  large still yields valid alpha means (every judged cell is one sample), which is why the
  rule uses the mean, not the worst sample.
