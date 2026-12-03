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

## Why differential, against a plain reference sender

The question the receiver row exists to answer is "does noPlayout's own `premul → straight →
re-premul` conversion and wire packing deliver the ramp intact?". Through a lossy codec the
absolute answer mixes two things: noPlayout's conversion and SpeedHQ's level error, which
depends on the runtime version, the FourCC and the machine. The alternatives Caleb was
offered each lose something: a fixed measured tolerance (≤ 3 LSB) would widen the threshold
and go stale with the next runtime; marking the row informational would stop checking the
conversion at all. A differential check keeps the 1 LSB bound and moves it onto the part
noPlayout controls: send the **same ideal ramp** through the **same codec, FourCC, size and
rate** from a sender with **no noPlayout output code in the path**, measure what the codec
does to it on this machine at this moment, and hold noPlayout's samples to within 1 LSB of
that. Any difference beyond 1 LSB is then noPlayout's (a conversion, fill-type or packing
fault), whichever direction it goes. The reference must be plain, not a second noPlayout
output, or a conversion bug would be in both runs and cancel out.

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
   (one cell of one judged frame, `a ≥ 16`) as `|err − ref_mean[i]| ≤ 1.0` LSB, **two-sided**
   ("within 1 LSB of the reference sender's error", D-036). The constant is the same 1.0 LSB
   the absolute rule uses and is not configurable. Without `--alpha-reference` the absolute
   rule `err ≤ 1.0` applies exactly as before (it is the same rule with `ref_mean = 0`, since
   `err ≥ 0`). The report says which: `alphaRoundTripMode: "absolute" | "differential"` and,
   when differential, `alphaRoundTripReference: {path, layout, fill, size, rate, byStep:
   [{nominal, meanErr, samples}]}` and `alphaRoundTripMaxRefDev` (the largest
   `|err − ref_mean[i]|` over the run, the number the 1 LSB is applied to); every step of
   `alphaRoundTripByStep` carries `minErr` and `maxErr`, so a report can be re-judged offline.
   The failure name stays `alphaRoundTrip`. *(Amended 2026-12-02, t_bbf8a157: the first cut
   judged `err ≤ ref_mean[i] + 1.0`, one-sided, which also admitted a sample better than the
   plain sender by more than 1 LSB, i.e. pixels that differ from the reference's. A
   tightening, not a widening; S1b run 1 (20261202T170349Z) re-judged under the two-sided rule
   still passes every row with a report, max deviation 1.8 × 10⁻¹² LSB, see §Evidence.)*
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

## Pass criteria

From D-036 and comment 3600 on t_2d28b380, with nothing added or loosened. `err` is
`|re-premultiplied value − nominal|` for one sample: the 8 × 8-centre mean of one ramp
cell `i` in one judged frame, judged for `a = 17·i ≥ 16` (steps 1…15, PLAN §5.5).

| Path | Rule per sample | Pass |
|---|---|---|
| Dump (lossless paint dump, `analyze.rs`) | `err ≤ 1.0` LSB | unchanged, no reference |
| NDI receiver with a reference (S1b rows, end-to-end fault check's clean case, in-process clean runs) | `\|err − ref_mean[i]\| ≤ 1.0` LSB, `ref_mean[i]` = the plain sender's mean `err` at step `i` through the same codec, FourCC, size and rate on the same machine | `alphaRoundTripErrors = 0` and `alphaRoundTripMode = "differential"` (`alphaRoundTrip` not in `failures`) |
| NDI receiver without a reference | `err ≤ 1.0` LSB (the absolute rule) | reported as `"absolute"`; through SpeedHQ it fails, and that is reported, not excused |

- `1.0` is `ROUND_TRIP_LSB`, the one constant for both rules, not configurable.
- A reference is only used when its layout, fill type, size and rate equal the row's, it
  has 16 steps, and every judged step has ≥ 60 samples (the kit makes 300 judged frames);
  otherwise `receive` exits 2 before receiving.
- The reference run's own verdict is informational (its sender is not under test); only its
  per-step means are used.

## How to run

**On the mini, from the kit (the evidence path).** The check is part of the M2 suite, so
`RUN-ALL.command`, `RUN-S1B.command` and `RUN-S1B-QUICK.command` all run it: the reference
block first, then every S1b row (and, in RUN-ALL / RUN-S3-AND-FAULTS, the fault check) judged
differentially. `RUN-S1B-QUICK.command` is the short look: references at 59.94 and 50 plus the
four A/B rows at 1 minute each, about 8 minutes, not timing evidence (the alpha rows don't
depend on timing). Read in `results/<host>-<UTC>/`: `ref-<layout>-<fill>-<rate>.json` (the
references), `results.json` → `alphaReference` (summary per reference), and per S1b row
`report.receiver.alphaRoundTripMode`, `alphaRoundTripErrors`, `alphaRoundTripChecked`,
`alphaRoundTripMaxRefDev`.

**By hand, on any Mac with the NDI runtime**, from an unpacked kit (`B=bin`, and
`export NOPLAYOUT_BIN=$PWD/bin NOPLAYOUT_HOST_DIR=$PWD/bin/host`) or a dev checkout with
release binaries (`B=target/release`):

```sh
# 1. The reference: the plain sender (stops when its stdin ends, here after 120 s) and the
#    receiver judging 300 frames after a 120-frame warm-up.
sleep 120 | $B/noplayout-oracle send-ref --layout fill-alpha --fill unshaped \
  --rate 60000/1001 --size 1920x1080 &
$B/noplayout-oracle receive --name "NOPLAYOUT Reference" --layout fill-alpha --fill unshaped \
  --mode A --rate 60000/1001 --size 1920x1080 --frames 300 --warmup 120 > ref.json
# 2. noPlayout through the same codec, judged against it (exit 0 pass, 1 fail, 2 error,
#    3 no runtime; the report is the last line).
ALPHA_REF=$PWD/ref.json NOPLAYOUT_RATE=60000/1001 scripts/dev-ndi-oracle-run.sh A 3600
```

**Without a runtime (CI, this dev box):** `cargo test -p noplayout-oracle receiver_tests`
runs the rule on synthetic frames (both sides of the band, the reference loader's refusals).
With a runtime, `cargo test -p noplayout-output ndi_oracle_tests -- --test-threads=1
--nocapture` runs the in-process layer (plain sender, then the real `NdiSink`, judged
differentially); without one it prints `skipped: NDI runtime not found`.

**Re-judging a report offline.** Per judged step, a report passes the two-sided rule iff
`maxErr − ref_mean ≤ 1` and `ref_mean − minErr ≤ 1`. Reports from before `minErr` existed
(kits up to m1-115) carry `maxErr` and `meanErr`; where they are equal every sample equals the
mean, which is how S1b run 1 below was re-judged.

## Evidence

- Mini, NDI 6.3.2.0, function check (2026-12-01, worker G): noPlayout's per-step means equal
  the plain sender's at every step (Fill+Alpha 0.178 … 2.667 LSB), 0 errors over 27,000
  cells.
- Mini, in-process clean runs (629581f): 0 errors of 4,425 cells, differential.
- S1b run 1 (`20261202T170349Z`, interrupted; `docs/spikes/results/s1b-rows-…`): all 7 rows
  with a report are differential with 0 errors (450,000 samples per row at 50, 539,460 at
  59.94). Re-judged under the two-sided rule: the largest `|err − ref_mean|` at any step of any
  row is 1.8 × 10⁻¹² LSB (floating-point noise; every step has `maxErr = meanErr = ref_mean`).
- Dev box (no runtime): the rule's unit tests pass; the NDI layers print `skipped`.

## Known limitations

1. **Paired by ramp step, not sample by sample.** The reference and noPlayout runs are two
   separate senders and sessions, so their frames don't line up; each noPlayout sample is
   compared with the reference's mean at the same step. That is sound while the codec is
   deterministic on the static ramp (run 1: zero spread within a step on both sides). If a
   future runtime adds spread, the ± 1 LSB band around the mean gets stricter, not looser.
2. **`err` is unsigned** (`|value − nominal|`, as PLAN §5.5 and ADR 0094 define it). A fault
   that put noPlayout's value the same distance from nominal on the other side of the codec's
   error would pass. A level or fill-type bug doesn't do that; recorded, not fixed.
3. **Same machine, same runtime, one decoder.** Send and receive both run on the machine
   under test through the SDK's own decoder. What another decoder (Studio Monitor, OBS +
   DistroAV, the switcher) does is the D-010 bench check and the interop matrix (`BENCH.md`),
   with Caleb at the bench.
4. **The reference's pacing is not judged**, so a reference run's `arrivalGaps`/`frames`
   failures are informational; they don't affect its per-step means.
5. **1080p geometry only.** References are made at 1920 × 1080; the 2160p S1b rows run at
   1080p geometry until M4's settings store (TODO(M4)). When they run at 2160p they need
   2160p references; a mismatched size is refused (exit 2), so this fails loudly.
6. **No injected alpha fault at the receiver.** The fault cases set the round trip aside
   (ADR 0094 §7); the rule's fault detection is covered by the pure tests (a wrong level, a
   wrong fill type, a sample outside the band on either side), not by an NDI fault case.
7. **Needs the NDI runtime for real evidence.** This dev box has none; real-codec runs are
   on the M2 mini (via the kit). Kit m1-115, staged before this amendment, judges with the
   one-sided first cut; its reports can be re-judged offline as above, and the next kit
   carries the two-sided rule.

## Consequences

- The receiver now measures the codec's level error on the machine under test instead of
  assuming one; noPlayout is held to "within 1 LSB of a plain sender through the same codec,
  per sample, either side", which is what D-036 asks and what a switcher would see.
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
