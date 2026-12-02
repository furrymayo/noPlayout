# S1b: receiver-level pacing, mode A vs mode B through NDI (PLAN §5.6, M2 task 8)

Status: **harness built; reference run 1 (2026-12-02, variant `qos`) interrupted: 7 of 12 rows
reported, every residual event attributed (§"Reference results"), harness defects fixed; the
binding run under `tc-pacer+pin` is pending.** The binding runs are 10 minutes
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
`S1B_VARIANTS` (default `tc-pacer+pin` since reference run 1: the variant S1a run 3 chose; `qos` is still the engine default, ADR 0087 §3). Until M4's settings store the channel
format is 1080p, so the 2160p rows run at 1080p geometry and say so (`geometryNote`,
`TODO(M4)`); they are information about the rate, never a 2160p pass.

## Knobs

`FRAMES` (per row), `S1B_MODE`, `SKIP_FORMATS=1` (only the four A/B rows), `REFERENCE=1`
(refused as evidence outside Aqua), `KEEP_TMP=1`. Direct: `NOPLAYOUT_RATE=50 NDI_LAYOUT=fill-key
scripts/dev-ndi-oracle-run.sh B 6000`, with `ALPHA_REF=<ref report>` for the differential
round trip.

`S1B_VARIANTS` (default `tc-pacer+pin`; the S7b and fault rows stay on the engine default `qos`): the pacing variants of ADRs 0085–0087, the same tokens and the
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

### Reference run 1: M2 Mac mini, 2026-12-02 (interrupted), kit `m1-91-g12fa36a`, variant `qos`

`RUN-ALL.command` 20261202T170349Z in Caleb's Aqua session (PR #7 head 12fa36a; S7a first, see
`S7a-recovery.md`), interrupted by Ctrl-C after 2 h 46 m in S3. **Of the 12 S1b rows, 7 have a
report**; the 25 and 29.97 rows (4) have an empty `report.json`, the faults step exited 101
twice, S3 hung, S7b never ran. No `results.json`. Results in `results/`:
`s1b-rows-m2mini-20261202T170349Z.json` (the 11 per-row reports as the kit wrote them),
`s1b-attribution-m2mini-20261202T170349Z.{json,txt}` (`scripts/s1a-attribute.py`, which now
handles receiver-anchored rows), `m2-timing-m2mini-20261202T170349Z.log`,
`faults-{inprocess,e2e}-m2mini-20261202T170349Z.log`. Engine and receiver logs kept at
`~/OrgWork/engineering/t_39294c1e/` (not in the repo).

**The rows ran the kit's S1b default variant `qos`**, not the `tc-pacer+pin` that S1a run 3 chose
(the only variant with a passing row and 0 slot skips / 0 timecode errors). That is the first
finding, and the reason the rows look worse than S1a run 3 at the receiver.

| Row (mode, rate) | Repeats | Skips | Timecode | Step errors | Lag band / limit (ms) | Receiver rows | Verdict |
|---|---|---|---|---|---|---|---|
| 1080p59.94 A (A/B block) | 4 | 2 | 1 | 6 | 50.2 / 4.2 | 1 arrival gap (48.7 ms), 1 key tc | FAIL |
| 1080p59.94 A (formats block) | 2 | 1 | 1 | 11 | 33.9 / 4.2 | 1 arrival gap (45.1 ms), 1 key tc | FAIL |
| 1080p59.94 B | 5 | 40 (38 declared conversion) | 0 | 0 | 53.0 / 20.9 | clean | FAIL (repeats, band, skips 40 > 37) |
| 1080p50 A | 4 | 2 | 1 | 4 | 60.1 / 5.0 | 1 arrival gap (49.3 ms), 1 key tc | FAIL |
| **1080p50 B** | **0** | **0** | **0** | **0** | **0.1 / 25.0** | **clean** | **PASS** |
| 2160p50 A (1080p geometry) | 3 | 1 | 1 | 1 | 60.1 / 5.0 | 1 arrival gap (61.2 ms), 1 key tc | FAIL |
| 2160p59.94 A (1080p geometry) | 1 | 0 | 0 | 3 | 18.4 / 4.2 | clean | FAIL (lag band; repeats 1 ≤ 3 under D-038) |
| 1080p29.97 A, 1080p25 A, 2160p29.97 A, 2160p25 A | — | — | — | — | — | receiver killed at 422–484 s with 10,500 of 15,120 frames in | no report |

Alpha round trip: `differential` in every row with a report, 0 errors, max 2.667 LSB (the codec's
own offset, carried by the reference). `submit_blocked` 0, `disconnects` 0, `unpaired` 0,
`fillKeyTcMismatch` 0 in every row: **the NDI send path and the receiver added nothing.**

**Every residual event classified** (`scripts/s1b-causes.py` over the attribution JSON; the
per-event evidence is in the `.txt`: oracle index → receiver wall time → the output's 1 Hz
counters and the renderer's late-begin-frame lines in the same second):

| Row | (a) late paint (CEF) | (b) late pacer wake | (c) mode-B selector | unattributed |
|---|---|---|---|---|
| 1080p59.94 A (A/B) | 11: 4 repeats, 6 sub-period steps, 1 catch-up skip | 1: skip dn 3 + the timecode error | 0 | 0 |
| 1080p59.94 A (formats) | 13: 2 repeats, 1 ±P step, 10 sub-period steps | 1: skip dn 3 + the timecode error | 0 | 0 |
| 1080p59.94 B | 7: 5 holds, 2 catch-up skips | 0 | 38 declared 60→59.94 conversion skips | 0 |
| 1080p50 A | 9: 4 repeats, 2 ±P, 2 sub-period steps, 1 catch-up skip | 1: skip + the timecode error | 0 | 0 |
| 1080p50 B | 0 | 0 | 0 | 0 |
| 2160p50 A | 4: 3 repeats, 1 sub-period step | 1: skip + the timecode error | 0 | 0 |
| 2160p59.94 A | 4: 1 repeat, 3 sub-period steps | 0 | 0 | 0 |

- **(b) is the headline: every skip and every timecode error in the A rows is one late wake of
  the `qos` pacer**, one per 10-minute row (4 of the 5 A rows; the fifth had its late wakes in
  the warm-up). Evidence per row: the output's `slots_skipped` steps up (by 1–2) and `late max`
  jumps to 17.7–26.7 ms in the same second as the oracle's dn ≥ 2 skip "entered by a wrong tc
  step" (t+374.3 / 416.4 / 332.2 / 164.7 s against counter steps at 374.5 / 416.9 / 332.5 /
  165.1 s), and the receiver's single arrival gap of 45–61 ms (2–3 periods) is that same slot;
  the `keyTimecode` error is the same frame on the KEY lane. S1a run 2 (12 rows) showed this
  cause at 1–6 per row under `qos` and `qos+pin` and **0 in all 4 `tc-pacer` rows (late max
  0–9 µs)**; run 3 confirmed 0 skips / 0 timecode in all 8 `tc-pacer*` rows. The receiver sees
  what the dump saw. Fix: run S1b under `tc-pacer+pin` (the kit's S1b default is now that
  variant; the engine's own default is unchanged, that decision is not made here).
- **(a) is the rest, and it is the S1a picture again**: repeats are CEF paint misses and
  UI-thread stalls (renderer late begin-frames of 5–11 ms, 16–29 per A row, holds in the same
  second; the t+29.0–29.7 s cluster is in all 5 A rows, as in runs 2 and 3 — ADR 0102's
  SegmentationPlatform switch is in this kit, so that task is not the whole of the 30 s event),
  the step errors are begin-frame issue lateness of 4.3–6.5 ms (sub-period ± pairs). Under
  D-038 the 59.94 A rows' repeats (4, 2) are over the cap of 3 in one row and under it in the
  other; `tc-pacer+pin` in run 3 had 3. Zero remains the target.
- **(c): mode B at 59.94 is the 60→59.94 conversion**, 38 declared skips against the ideal 36
  per 35,964 (a page rAF rate of 60.003 Hz against 59.94, `paint/s` 58.98–61.6) plus 2 hold+skip
  catch-up pairs from late paints; the limit is 37, so the row fails `skips` by one and the band
  (53 ms) on the 5 holds. No selector fault (relocks 1 at start, stale 0, bursts 2).
- **Why 1080p50 B passed clean**: at 50 Hz there is no rate conversion (CEF's compositor runs at
  the output rate, so no declared skips), mode B's selector absorbs paint jitter as long as a
  paint lands in every 20 ms slot (it did: `held` 0, the renderer's paint rate 48.9–50.9/s), and
  this row's `qos` pacer happened to have no late wake in its 10 minutes (`slots_skipped` 0; the
  other B row had 3, all in warm-up). Mode A at 50 fails on the same CEF paint misses as at
  59.94. For §5.6 this says: at 50 Hz mode B is a clean candidate on this kit, and a
  `tc-pacer+pin` B 50 row would remove the one source of luck in this pass; mode A at 50 passed
  once under `tc-pacer+pin` in S1a run 3 (0/0/0, band 2.1). Note the B rows' "0 late
  begin-frames" is a non-measurement: in mode B the engine issues none (`begin-frames issued 0`).
- **The 4 empty rows** are the harness, not the engine: `dev-ndi-oracle-run.sh` waited
  `(N + 120) / 50 + 120` s for every rate and killed the receiver at 422 s (25 Hz: 10,500 of
  15,120 frames in, 724 s needed). Fixed in this PR (wait scaled to the rate; engine watchdog).
- **Faults 101 ×2 and the S3 hang** are harness/test defects fixed in this PR: the in-process
  clean runs judged the alpha round trip absolutely (now differential against an in-process
  reference, 0 errors on the mini); the `tc-bump` fault added a period instead of taking the
  next slot's exact timecode, so the receiver's pairing never collided (`keyMismatch` 0 → 1);
  the `block-key` fault's one-shot fired on the output's fixed counting lane, so the NDI KEY
  sender never blocked (now one shot per lane: `unpaired` 17, 318 ms KEY gap on the mini); S3's
  `stop_channel` sent the shutdown to port 18700+i while the engine listened on 18840+i, and
  `wait` had no bound.

Pending: the full S1b under `tc-pacer+pin` (12 rows), S7b, S3, the fault check — one RUN-ALL on
the next kit. The S1a lag-band finding (the paint-to-air pipeline depth ratchets at unpaired
holds and skips) showed at the receiver as expected: 18–60 ms bands on the A rows, all from the
events above.
