# S1b: receiver-level pacing, mode A vs mode B through NDI (PLAN §5.6, M2 task 8)

Status: **harness built; results pending the reference run.** The binding runs are 10 minutes
per row on the M2 Mac mini (D-020) from the kit's `RUN-S1B.command` in Caleb's Aqua session.
A 2-minute function check from an SSH session on the mini is below; its timing numbers are
not evidence (PLAN §5.7, AGENTS.md: headless shells coalesce timers). Windows and Linux:
`pending (D-019)`, `TODO(M6)`.

## What runs

`m2-timing.command` (from `cargo xtask kit`) runs `scripts/dev-ndi-oracle-run.sh` per row:
engine, output process and the real CEF renderer play `fixtures/frame-oracle`; the output
converts each slot once and sends it over NDI as Fill+Alpha (`NOPLAYOUT s1b <mode> <pid>`,
Unshaped, the M2-D1 default); a separate `noplayout-oracle receive` process on the same
machine finds the source, drops the unreadable lead-in (the page loading), declares a
120-frame warm-up and judges `N` frames from **pixels and timecodes only** (PLAN §5.5, ADR
0094): the dump path's rows (Δn classes, tears, KEY/alpha mismatch, timecode steps, source
period, step check, lag band, the B-row skip rule) plus the receiver's (geometry, `FrameRate`,
FourCC, arrival gaps > 2 periods, FILL/KEY timecode equality for the same paint, the alpha
round trip on the ramp, judged differentially, see below). The output's last 1 Hz counters are
printed beside each report for §5.5's agreement check (`slots_skipped`, `pair_partial` must
agree with the oracle).

### The reference block (D-036, ADR 0103)

Before the first S1b row, and only when the runtime is present, the kit runs the plain
reference sender `noplayout-oracle send-ref` (the ideal frame-oracle ramp, `tc(k)` on every
frame, no noPlayout output code) and a `noplayout-oracle receive` on this machine for each
layout / fill / rate the rows use: Fill+Alpha Unshaped at every S1b rate (59.94 and 50; 29.97
and 25 too with the formats pass), FILL + KEY Unshaped and Shaped at the fault check's rate.
Each is 300 judged frames at 1080p after the 120-frame warm-up and is saved as
`ref-<layout>-<fill>-<num>_<den>.json` in the results folder (e.g.
`ref-fill-alpha-unshaped-60000_1001.json`). The reference run's own verdict is informational
(the kit prints its `failures`, typically `arrivalGaps` under load, and never judges them: that
sender is not under test); its per-step **mean** round-trip error is what the rows use. Every
S1b row then passes `--alpha-reference` (through `ALPHA_REF` in `dev-ndi-oracle-run.sh`) and the
end-to-end fault check finds the files through `NOPLAYOUT_ALPHA_REF_DIR`. A row without a
reference runs the absolute rule, and its report says so.

Rows (ADR 0097): A and B at 59.94 and 50, 10 minutes each (35,964 / 30,000 frames), then the
eight formats of §2.10.1 in `S1B_MODE` (default A), the whole set once per pacing variant in
`S1B_VARIANTS` (default `qos` only; ADR 0087 §3). Until M4's settings store the channel
format is 1080p, so the 2160p rows run at 1080p geometry and say so (`geometryNote`,
`TODO(M4)`); they are information about the rate, never a 2160p pass.

## Knobs

`FRAMES` (per row), `S1B_MODE`, `SKIP_FORMATS=1` (only the four A/B rows), `REFERENCE=1`
(refused as evidence outside Aqua), `KEEP_TMP=1`. Direct: `NOPLAYOUT_RATE=50 NDI_LAYOUT=fill-key
scripts/dev-ndi-oracle-run.sh B 6000`, with `ALPHA_REF=<ref report>` for the differential
round trip.

`S1B_VARIANTS` (default `qos`): the pacing variants of ADRs 0085–0087, the same tokens and the
same mapping as the M1 kit's `S1A_VARIANTS` (`qos` | `tc-pacer` | `tc-both`, each with an optional
`+pin`; `<rt-policy>` → `NOPLAYOUT_RT_POLICY`, `+pin` → `NOPLAYOUT_CEF_PIN_FRAMES=1`). Every S1b
row (the four A/B rows and the eight-format pass) runs once per token and records `variant`,
`rtPolicy` and `cefPin` beside its report; the row directories carry the variant
(`s1b-<label>-<mode>-<variant>`). Three tokens triple the S1b time. S7b and the fault check run
the default variant only (both variables unset) and say so in the log and the results
(`faults.variant`/`rtPolicy`/`cefPin`, `s7bVariant`). The S1a recipe applies here too: the
variant that passes the quick rows gets the 10-minute rows, e.g.
`S1B_VARIANTS="qos qos+pin tc-pacer+pin" FRAMES=3600 SKIP_FORMATS=1 … RUN-S1B-QUICK.command`
(not evidence), then `S1B_VARIANTS=<winner> RUN-S1B.command` in Aqua.

## Fail lines

The §5.5 threshold table per mode and rate, unchanged: A all formats zero repeats / skips /
backwards / tears / key mismatch / timecode / step errors, lag band ≤ `P_out`/4; B at 59.94 and
29.97 skips ≤ ⌈N/1000⌉ + 1 each exactly Δn = 2 and ≥ 900 apart, band ≤ 1.25 · P̂_src; B at 50 and
25 zero skips. Plus the receiver rows: every frame the expected size, rate and FourCC, no
arrival gap > 2 periods, no FILL/KEY `(n, tc)` disagreement, the alpha round trip for `a ≥ 16`
within 1 LSB of the reference sender's mean error at the same step, per sample (D-036; the
absolute 1 LSB when a row has no reference), the run complete. Counters and oracle must agree.

## Function check: M2 mini, SSH session (not evidence), 2026-11-30

Kit `m1-21-g751f111`, NDI runtime 6.3.2.0, `session: Background`, mode **B at 50**, 1080p,
6,000 frames judged after the warm-up, Fill+Alpha:

| Check | Result |
|---|---|
| Source found, frames received | 1 receiver (`receivers: 1` in the output's counters), 6,120 FILL frames, 0 lead-in |
| Geometry / rate / FourCC | 1920 × 1080, 50/1, BGRA: all ok |
| Decoding | 0 unreadable, 0 tears, 0 key/alpha mismatches, 0 ramp errors; P̂_src 20,000 µs (ok) |
| Pacing (not evidence) | 1,642 repeats, 1,642 skips, 2 timecode errors, lag band 60.0 ms (limit 25), 0 step errors |
| Counters vs oracle | `slots_skipped: 2` = the 2 timecode errors; `held: 1676`, `superseded: 1679`, `pair_partial: 0` |

The mode-B repeat/skip flutter at 50 Hz is the S1a finding 4 seen at the receiver (the
crossing hysteresis, part A's `TODO(M2)` in STATUS.md), here under a coalescing session. The
path itself is clean: every frame decoded, every counter agreed.

A 1080p59.94 mode-A end-to-end run (the fault check's clean case, 1,800 frames, same session):
0 unreadable / tears / key mismatches / ramp errors; 4 repeats, 3 skips, 224 step errors, lag
band 37.7 ms (limit 4.2) — not evidence, same reason.

## Finding: the alpha round trip through SpeedHQ (decided: D-036, ADR 0103)

Measured on the mini, same machine, NDI 6.3.2.0, as 8 × 8-centre cell means: full white reads
back **254.33** on BGRX and **252.33** on BGRA; the KEY's luminance is within 1 LSB of the
ramp at every step. So the re-premultiplied ramp misses the 1 LSB bound: Fill+Alpha Unshaped
max **2.67 LSB** (2,950 of 4,425 cells at 640 × 480; 18,000 of 27,000 at 1080p), FILL + KEY
Unshaped max **1.58 LSB** (885 of 4,425), FILL + KEY Shaped max **1.67 LSB**. The threshold
was not widened. D-036 made the receiver's rule differential: the same ramp from a plain
reference sender through the same codec sets the per-step mean, and noPlayout's samples must
be within 1 LSB of it (the reference block above). The results carry
`receiver.alphaRoundTripMode` and `alphaRoundTripReference` per row, and `alphaReference` at
the top level. The injected-fault tests still set the row aside so detectors stay verifiable.

## Reference results

Pending the reference run (`RUN-S1B.command` on the M2 mini, Aqua, `REFERENCE=1`). The S1a
lag-band finding (the paint-to-air pipeline depth ratchets at unpaired holds and skips, S1a
report) is expected to show at the receiver too until the proposed fixes land; this harness
will measure it where §5.6 says the final decision is made.
