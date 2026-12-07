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
`S1B_VARIANTS` (default `tc-pacer+pin` since reference run 1: the variant S1a run 3 chose; since ADR 0109 it is also
the engine's own default for its children on macOS arm64, superseding ADR 0087's `qos` default). Before ADR 0111 the
2160p rows ran at 1080p geometry (`geometryNote`, `TODO(M4)`) and were information about the rate only; since ADR 0111
they export `NOPLAYOUT_SIZE=3840x2160`, record requested and received geometry, and a mismatch is `pass:false`
(`invalid:"geometry mismatch"`), never a 2160p pass.

## Knobs

`FRAMES` (per row), `S1B_MODE`, `SKIP_FORMATS=1` (only the four A/B rows), `REFERENCE=1`
(refused as evidence outside Aqua), `KEEP_TMP=1`. Direct: `NOPLAYOUT_RATE=50 NDI_LAYOUT=fill-key
scripts/dev-ndi-oracle-run.sh B 6000`, with `ALPHA_REF=<ref report>` for the differential
round trip.

`S1B_VARIANTS` (default `tc-pacer+pin`; the S7b and fault rows run the engine default, since ADR 0109 `tc-pacer` + pin on macOS arm64, read back from the engine log's `timing profile:` line): the pacing variants of ADRs 0085–0087, the same tokens and the
same mapping as the M1 kit's `S1A_VARIANTS` (`qos` | `tc-pacer` | `tc-both`, each with an optional
`+pin`; `<rt-policy>` → `NOPLAYOUT_RT_POLICY`, `+pin` → `NOPLAYOUT_CEF_PIN_FRAMES=1`). Every S1b
row (the four A/B rows and the eight-format pass) runs once per token and records `variant`,
`rtPolicy` and `cefPin` beside its report; the row directories carry the variant
(`s1b-<label>-<mode>-<variant>`). Three tokens triple the S1b time. S7b and the fault check run
the engine default only (both variables unset, so ADR 0109 applies) and record the profile the engine logged in the results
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

### Reference run 2: M2 Mac mini, 2026-12-03, kit `m1-115-g56a0cef`, variant `tc-pacer+pin` (all 12 rows)

`RUN-ALL.command` 20261203T023049Z in Caleb's Aqua session (PR #7 head 56a0cef; S7a first, run
20261203T013835Z, see `S7a-recovery.md`; the CPU-loaded kill-mid-intro check last, run
20261203T051337Z-loaded). The whole suite completed: all 12 S1b rows with a report, the reference
block (6 references), faults in-process + e2e, S3 (1 and 4 channels), S7b. The kit wrote 11 row
folders: the A/B block and the formats block both judge 1080p50 A under the same folder name, and
`mv` nested the second inside the first (`…/np-ndi-oracle-A`); `results.json` has both rows, the
copy below has the nested row as `s1b-1080p50-A-tc-pacer+pin-2`, and the kit now suffixes a repeated
row name.
Results in `results/`: `m2-timing-m2mini-20261203T023049Z.{json,log}` (the kit's `results.json`
had the `":.3"` bc defect fixed in fc97ce7; repaired on the copy), `s1b-attribution-…{json,txt}`,
`s7b-m2mini-…json`, `faults-{inprocess,e2e}-m2mini-…log`, `s7a-m2mini-20261203T013835Z.json`,
`s7a-loaded-m2mini-20261203T051337Z.json`. Engine and receiver logs kept at
`~/OrgWork/engineering/t_39294c1e/engine-logs-20261203T023049Z.tar.gz` (not in the repo).

| Row (mode, rate) | Repeats | Skips | Timecode | Step errors | Lag band / limit (ms) | Output counters | Receiver | Verdict |
|---|---|---|---|---|---|---|---|---|
| 1080p59.94 A (A/B block) | 1 (D-038 ≤ 3) | 1 | 0 | 5 | 24.0 / 4.2 | held 1, skipped 0, blocked 0 | 1 arrival gap 43.7 ms | FAIL: skips, lag band, step errors |
| 1080p59.94 A (formats block) | 3 (D-038 ≤ 3) | 1 | 0 | 17 | 58.6 / 4.2 | held 5, skipped 0, blocked 0 | clean | FAIL: skips, lag band, step errors |
| 1080p59.94 B | 3 | 40 (37 declared conversion) | 1 | 0 | 33.3 / 20.9 | held 5, skipped 0, **blocked 3** | 1 arrival gap 64.0 ms, 1 key tc | FAIL |
| 1080p50 A (A/B block) | 0 | 0 | 0 | 2 | 9.8 / 5.0 | held 0, skipped 0, blocked 0 | clean | FAIL: lag band, step errors |
| 1080p50 A (formats block) | 2 | 0 | 0 | 2 | 42.4 / 5.0 | held 2, skipped 0, blocked 0 | clean | FAIL: repeats, lag band, step errors |
| **1080p50 B** | **0** | **0** | **0** | **0** | **0.1 / 25.0** | held 1 | clean | **PASS** |
| 1080p29.97 A | 1 | 0 | 0 | 1 | 38.9 / 8.3 | held 1 | clean | FAIL: repeats, lag band |
| 1080p25 A | 1 | 0 | 0 | 11 | 51.1 / 10.0 | held 1 | clean | FAIL: repeats, lag band, step errors |
| 2160p59.94 A (1080p geometry) | 5 | 3 | 1 | 3 | 56.8 / 4.2 | held 5, skipped 0, **blocked 3** | 1 arrival gap 81.1 ms, 1 key tc | FAIL |
| 2160p50 A (1080p geometry) | 1 | 0 | 0 | 1 | 23.2 / 5.0 | held 1 | clean | FAIL: repeats, lag band |
| **2160p29.97 A** | **0** | **0** | **0** | **0** | **1.7 / 8.3** | held 0 | clean | **PASS** |
| 2160p25 A | 0 | 0 | 0 | 9 | 11.5 / 10.0 | held 1 | clean | FAIL: lag band, step errors |

Alpha round trip: `differential` in all 12 rows, 0 errors (judged one-sided by this kit; the
two-sided rule of cde1e86 re-judges run 1 within 1.8e-12 LSB and is in the next kit). `disconnects`
0, `unpaired` 0, `fillKeyTcMismatch` 0 everywhere. **`slots_skipped` is 0 in every row and the
pacer's `late max` is 0–2 µs: cause (b) is gone at the receiver under `tc-pacer+pin`**, as S1a
runs 2 and 3 predicted.

**Every residual event classified** (`scripts/s1b-causes.py`, which now has a fourth column; the
attribution script classifies a "skip with no lag step" from the output's counters in that second
and no longer assumes the pacer):

| Row | (a) late paint (CEF) | (b) late pacer wake | (c) mode-B selector | (d) NDI send path | unattributed |
|---|---|---|---|---|---|
| 1080p59.94 A (A/B) | 7: 1 repeat + its catch-up skip, 5 sub-period steps | 0 | 0 | 0 | 0 |
| 1080p59.94 A (formats) | 20: 3 repeats + 1 catch-up skip (dn 2, −51.6 ms), 16 sub-period steps | 0 | 0 | 0 | 0 |
| 1080p59.94 B | 5: 3 holds, 2 catch-up skips | 0 | 37 declared 60→59.94 conversion skips | 1: skip + the timecode error | 0 |
| 1080p50 A (A/B) | 2 sub-period steps | 0 | 0 | 0 | 0 |
| 1080p50 A (formats) | 4: 2 repeats (t+29.3 s), 2 sub-period steps | 0 | 0 | 0 | 0 |
| 1080p50 B | 0 | 0 | 0 | 0 | 0 |
| 1080p29.97 A | 2: 1 repeat, 1 ±P step | 0 | 0 | 0 | 0 |
| 1080p25 A | 12: 1 repeat, 11 sub-period steps | 0 | 0 | 0 | 0 |
| 2160p59.94 A | 8: 5 repeats, 2 catch-up skips, 1 sub-period step | 0 | 0 | 1: skip + the timecode error | 0 |
| 2160p50 A | 2: 1 repeat, 1 ±P step | 0 | 0 | 0 | 0 |
| 2160p29.97 A | 0 | 0 | 0 | 0 | 0 |
| 2160p25 A | 9 sub-period steps | 0 | 0 | 0 | 0 |

What the run says, per cause:

- **(d) is new at the receiver: the NDI send path dropped frames twice in the run**, once in each
  of two 59.94 rows. The output's `submit_blocked` steps 0 → 3 in the same second as the oracle's
  "skip (dn ≥ 2) with no lag step" + timecode error (2160p59.94 A: counters at 04:00:42.9–44.0 UTC,
  event at t+482.7 s; 1080p59.94 B at 02:50:53). `submit_blocked` counts a snapshot offered to a
  lane whose NDI send call was still in flight (`sink.rs` `Lane::offer`, newest wins): the SDK's
  send blocked for 3 slots (50–65 ms), the queued frames were dropped at the sender, the receiver
  saw an arrival gap of 64 / 81 ms (4–5 periods) and one timecode step on both planes. The pacer
  was on time (`slots_skipped` 0, `late max` 1–2 µs), the renderer painted (no hold in that
  second), so this is neither the pacer nor CEF. What blocked the SDK call is not in the logs:
  the output stamps no per-event line for a blocked send and does not record the in-flight time.
  Run 1 had `submit_blocked` 0 in all 7 rows. Next step (instrumentation, not a fix): one line per
  blocked submit with the lane, the in-flight duration and the UTC stamp, and the lane's
  `in_flight_since` histogram in the 1 Hz line; then decide whether a queue depth of 2 on the NDI
  lane (one frame of latency instead of a drop when the SDK blocks once) is worth an ADR. Both
  events are on the same mini that also runs the receiver (loopback); a second-machine receiver
  (the interop bench item) separates the SDK's send path from the receiver's load.
- **(a) is the rest, in two shapes, both timed, neither random.** (1) **The ~29 s start-up
  stall is still there** (ADR 0102's SegmentationPlatform switch is in this kit): a 3-slot paint
  stall at t+29.1–29.3 s in 1080p59.94 A (formats) and 2160p59.94 A, each 3 repeats + one
  catch-up skip of 3 frames (−51.6 / −50.1 ms), a 2-slot stall at t+29.3 s in 1080p50 A
  (formats: both of that row's repeats), and a 1-slot hold at t+29.3 s in the B row; the
  renderer's begin-frame was 4.9–6.2 ms late at 29.1 s with `pump 0 ms ago`, so the UI thread was
  not held by a long task, the paint itself did not arrive. The task is not named yet: the
  `--trace-startup` hook (`NOPLAYOUT_CEF_EXTRA_SWITCHES`, 478990d) exists for a one-row 60 s run
  on the mini. (2) **A 15-second cadence of late begin-frames**, phase-locked to the row's start
  (t ≡ 14.1 mod 15 s in both 1080p59.94 A rows: 14.1, 104.1, 119.1, …, 599.1 s), normally
  +4.9 ms (below any effect), sometimes +8.3–8.7 ms, and then the rAF stamp jumps (a sub-period
  ± step pair) or, at +8.7 ms (t+479.1 s, A/B row), the paint misses the cut-off and the slot is
  held (the row's one repeat). `pump 0 ms ago, handled 0 ms` on every one of them: the UI thread
  was idle, the begin-frame timer itself woke late. The same phase in two rows started minutes
  apart says it is a timer inside the renderer process (Chromium's or ours), not a system-wide
  one; a Perfetto trace of the renderer with `base`/`toplevel` categories over 45 s names it.
  The B rows and the 29.97 rows show 0 late begin-frames: in mode B the engine issues none (a
  non-measurement), at 29.97 P/4 = 8.3 ms so a 4.9 ms wake is not logged.
- **Under `+pin` every late paint costs a repeat *and* a catch-up skip.** The pin pairs each hold
  with a matched skip so the paint-to-air depth does not ratchet (ADR 0085; run 2 of S1a showed
  the ratchet without it). So the two 59.94 A rows meet D-038's repeat cap (1 and 3 ≤ 3) and
  fail its `skips 0` bar on exactly the catch-up skips of those repeats — one skip per hold event,
  no skip without a hold. The viewer sees one freeze-and-jump either way; without the pin the
  same event is a freeze with a permanent +1 frame of latency. How D-038 counts a hold+skip pair
  is Caleb's call (see the card memo); this kit changes nothing.
- **The lag band is the repeats, measured a second way.** Band = P + jitter (24 ms) for one
  hold, 3P + jitter (58.6 ms) for the 3-slot stall; between-steps band 5.3–8.4 ms and p01–p99
  1.6 ms in every A row, so the steady latency jitter at the receiver is 1.6 ms and the band is
  made entirely of the hold/skip events and the rAF-stamp step pairs. For keyed graphics fill and
  key move together (`fillKeyTcMismatch` 0), so a repeat is a one-frame freeze and jump on both
  planes with no fill/key offset and no added steady latency. 1080p50 A (0 repeats, band 9.8 vs
  5.0) and 2160p25 A (0 repeats, 11.5 vs 10.0) fail the band on rAF-stamp step pairs alone (an
  11 ms late begin-frame at 50 Hz), which is cause (a) without a hold.
- **(c): mode B at 59.94** is again the 60→59.94 conversion: 37 declared skips (ideal 36 per
  35,964; `paint/s` 59.2–61.5), plus 2 catch-up skips and the one (d) event = 40 > 37. Repeats 3
  (zero bar in B, by design). Nothing to fix in the selector (relocks 1 at start, stale 0).
- **1080p50 B passed clean again** (held 1 in warm-up, 0 events) and **2160p29.97 A passed**
  (0 events, band 1.7 ms): the first clean mode-A row at the receiver. 1080p50 A is 0/0/0 and
  fails only the band on two step pairs.

**Faults.** In-process: 2 passed, 0 failed (the kit's "exit 0 (0 ok)" counted `^test .* ok$`
lines, which `--nocapture` splits; the kit now prints the harness's own `test result` line). The
e2e `block` case fired (KEY arrival gap 322 ms, `unpaired` 17, `keyTimecode` 1, `SenderStall`
raised) and **failed on its own assertion**: it counted `"blocking KEY submit"` in the engine log
while the hook prints `Plane::label()` in lower case (`blocking key submit`), so it read 0 lanes
blocked; fixed in this PR. The e2e engine ran the output's default variant (`qos` at the time; since ADR 0109 the engine sets `tc-pacer` + pin on macOS arm64 and CI sets `qos`/`0` explicitly): its timing
rows are not asserted outside `NOPLAYOUT_ORACLE_STRICT`, so this does not change its verdicts;
the default variant itself is the formats ADR's question, not this spike's.

**S3.** 1 channel: outputs 56 % CPU, `slots_skipped` 1, `submit_blocked` 0, no recovery event. 4
channels on the 8 GB M2 mini: outputs 202 % CPU mean, every one of the four pacers skipped 82–96
slots and had 61–78 blocked sends in ~62 s with `late max` 66–111 ms, and the `bball-ticker` load
stalled the active renderer's paint for 379 / 383 ms on channels 2 and 4 (`PaintStall` → K2g warm
promotion at 04:41:15 and 04:41:27, 9 and 21 s after start), so the in-flight load answered 504
"renderer lost before result" (ADR 0062/0079's designed outcome under a K2g). The two other
channels loaded without a stall. Memory was not sampled (the kit has no memory row), so "memory
pressure" is not shown; what is shown is CPU starvation of all four outputs. `held` is not a
quality signal in S3 (the Basketball set is static between actions: 70 % of slots held at 1
channel too). Read: 4 × 1080p59.94 channels with 8 renderers is over this machine's line; 2 is the
number to measure next (a `S3_CHANNELS` row and a memory sample belong in the kit).

**S7a (D-027, merged head, 20261203T013835Z): PASS** — K1, K3a, K4, kill-mid-intro `pass`, K2 /
K2g / K2g-static / cold `recorded`, 20/20 each with 0 errors, 21 cases with 0 failures; the
first-play K2g stall of run 20261202T161131Z is gone with the harness priming. **S7b at the
receiver: PASS** (K1, K2, K2g, K3a, K4 `pass`, K2g-static and cold `recorded`). **CPU-loaded
kill-mid-intro ×20 + k1 ×20: 40/40 warm, 0 errors** (max 53 / 16 ms), labelled `provisional`
by design (`REFERENCE=0`); the x64 double fault of t_8ef3c83e does not reproduce on the mini under
(cores − 1) hogs.

### Re-judge of runs 2 and 3 under D-039 / D-040 (Caleb, 2026-12-03; ADR 0104 amendment)

`scripts/rejudge-d039.py <results json> --md` applies the judge's D-039 pairing to the committed
reports and bounds the D-040 band from below (between-steps band and the non-held `lagWorst`
frames; exact from the next run on, which writes `frames.csv` per row). Only the D-038 row
(1080p59.94 A) changes bar; every other row's verdict is unchanged.

Run 2 (this run, `m2-timing-m2mini-20261203T023049Z.json`), the three 59.94 A rows:

| row | repeats (cap) | skips: paired / unpaired | events (matched) | band whole → between events ≥, ms (limit) | stepErr (on catch-ups) | tc | failures before → after | verdict |
|---|---|---|---|---|---|---|---|---|
| S1b 1080p60000 A tc-pacer+pin | 3 (3) | 1: 1 / 0 | 1 (1) | 58.6 → ≥ 7.10 (4.17) | 17 (1) | 0 | stepErrors, lagBand, skips → stepErrors, lagBand | FAIL → FAIL |
| ↳ hold @1632 x3 → catch-up @1635 dn 2 back 3 → matched | | | | | | | | |
| S1b 1080p59.94 A tc-pacer+pin | 1 (3) | 1: 1 / 0 | 1 (1) | 24.0 → ≥ 8.40 (4.17) | 5 (0) | 0 | stepErrors, lagBand, skips, arrivalGaps → stepErrors, arrivalGaps, lagBand | FAIL → FAIL |
| ↳ hold @28617 x1 → catch-up @28618 dn 2 back 1 → matched | | | | | | | | |
| S1b 2160p59.94 A tc-pacer+pin | 5 (3) | 3: 2 / 1 | 2 (2) | 56.8 → ≥ 8.37 (4.17) | 3 (2) | 1 | repeats, timecode, keyTimecode, stepErrors, lagBand, skips, arrivalGaps → timecode, keyTimecode, stepErrors, arrivalGaps, repeats, skips, lagBand | FAIL → FAIL |
| ↳ hold @1636 x3 → catch-up @1639 dn 2 back 3 → matched | | | | | | | | |
| ↳ hold @8589 x2 → catch-up @8591 dn 2 back 2 → matched | | | | | | | | |
| ↳ unpaired skip @28814 dn 2 Δlag +0.0 ms (no lag step: wrong-tc frame or send-side drop) | | | | | | | | |

Run 3 of S1a (`m1-timing-m2mini-20261201T202253Z.json`), the two A 59.94 rows (20-minute rows,
cap 6):

| row | repeats (cap) | skips: paired / unpaired | events (matched) | band whole → between events ≥, ms (limit) | stepErr (on catch-ups) | tc | failures before → after | verdict |
|---|---|---|---|---|---|---|---|---|
| S1a A 60000/1001 tc-pacer+pin | 3 (6) | 0: 0 / 0 | 2 (2) | 40.0 → ≥ 6.60 (4.17) | 7 (2) | 0 | repeats, stepErrors, lagBand → stepErrors, lagBand | FAIL → FAIL |
| ↳ hold @918 x1 → catch-up @920 dn 1 back 1 → matched | | | | | | | | |
| ↳ hold @1668 x2 → catch-up @1671 dn 1 back 2 → matched | | | | | | | | |
| S1a A 60000/1001 tc-pacer | 1 (6) | 0: 0 / 0 | 1 (0) | 18.4 → ≥ 16.80 (4.17) | 0 (0) | 0 | repeats, lagBand → lagBand | FAIL → FAIL |
| ↳ hold @117 x1 → catch-up none within 4 → UNMATCHED | | | | | | | | |

Read: D-039 clears `skips` on both 1080p59.94 A rows (every skip is a paired catch-up) and
`repeats` is within the cap; the unpaired skip in the 2160p row is the NDI send-path drop of
cause (d). The rows still fail `lagBand` and `stepErrors` on the 15 s phase-locked late paint
stamp (6.5–7.1 ms late, Δn 1, frame on air in its slot) — see ADR 0104's amendment for the
numbers and the question that leaves for Caleb. **Under D-042** (net return across the event
window, ADR 0104 second amendment) every pairing and verdict in both tables stands; the script
now also lists an event's intermediate sub-period frames among its catch-ups (`@1346 dn 1 back
0; @1347 dn 1 back 2`), so "stepErr (on event frames)" reads 3 for run 3's `tc-pacer+pin` row,
2 for run 2's 1080p50 A and 1080p25 A.

### Run 3 (quick), trace rows and the S3/faults run: M2 Mac mini, 2026-12-03, kit `m1-130-g9ab8b4d`

Three short runs by Caleb from the Aqua session, mini otherwise idle. Results:
`m2-timing-m2mini-20261203T184853Z.{json,log}` (S1b quick: four 60 s rows, 3,600 frames each, `tc-pacer+pin`,
both D-036 references), `s1b-attribution-m2mini-20261203T184853Z.{json,txt}`,
`m2-timing-m2mini-20261203T182144Z.{json,log}` + `faults-{inprocess,e2e}-m2mini-20261203T182144Z.log`
(S3 at 1/2/4 channels with the memory sample, both fault checks),
`trace-m2mini-20261203T172836Z{,-row1,-row2}.{log,json}` + `s1a-attribution-m2mini-20261203T172836Z-trace.*`
(two 240 s A 59.94 `tc-pacer+pin` rows with Chromium's startup trace). The kit judged one-sided
alpha and pre-D-039 skips; the re-judge below is `scripts/rejudge-d039.py` on the reports.

**S1b quick rows, re-judged under D-039 / D-040** (the first row is the D-038 row):

| row | repeats (cap) | skips: paired / unpaired | events (matched) | band whole → between events ≥, ms (limit) | stepErr (on catch-ups) | tc | failures before → after | verdict |
|---|---|---|---|---|---|---|---|---|
| S1b 1080p60000 A tc-pacer+pin | 0 (3) | 0: 0 / 0 | 0 (0) | 4.0 → 3.97 exact (4.17) | 0 (0) | 0 | — → — | PASS → PASS |
| S1b 1080p60000 B tc-pacer+pin | 1 (0) | 5: 1 / 4 | 1 (1) | 21.7 → n/a (whole row) (20.88) | 0 (0) | 0 | repeats, lagBand, skips → same | FAIL → FAIL |
| ↳ hold @1631 x1 → catch-up @1632 dn 2 back 1 → matched; unpaired skips @378/1345/2306/3267 = declared 60→59.94 conversion skips (cause c) | | | | | | | | |
| S1b 1080p50 A tc-pacer+pin | 2 (0) | 0: 0 / 0 | 1 (1) | 44.4 → n/a (whole row) (5.00) | 1 (1) | 0 | repeats, stepErrors, lagBand → same | FAIL → FAIL |
| ↳ hold @1343 x2 → catch-up @1346 dn 1 back 2 → matched (t+26.9 s: the launch-locked stall, cause a, renderer late begin-frames 5, max 6.6 ms, output `held` 2) | | | | | | | | |
| S1b 1080p50 B tc-pacer+pin | 0 (0) | 0: 0 / 0 | 0 (0) | 0.1 → n/a (whole row) (25.00) | 0 (0) | 0 | — → — | PASS → PASS |

Read, plainly: **the D-038 row passed this 60 s run outright** — 0 repeats, 0 skips, 0 timecode
errors, 0 step errors, whole-row band 3.97 ms ≤ 4.17 (p01–p99 band smaller still), the
differential alpha round trip 0 errors with max deviation ≈ 1e-14 LSB from the reference. With no
event, the D-040 between-events band is the whole-row band exactly, so the re-judge is decided
without `frames.csv`. It is a 60 s row (3,600 frames): the 10-minute bar (35,964 slots) is still
owed, and the run shows what the row looks like when the launch-locked ~27–30 s stall does not
land inside it (the 59.94 A row had no late begin-frame > 4.5 ms at all; the 50 A row, launched
next, caught it at t+26.9 s). The 1080p50 B row passed clean again; 59.94 B is the conversion
cadence as before plus one hold. The alpha references ran, `ndiRuntime` in `results.json` read
"not found" because the 1 s probe prints no version line when it finds no source — the log line
says found; fixed in the kit (the field now comes from the first connected row).

**Trace rows** (diagnosis only, 240 s A 59.94, `tc-pacer+pin`, trace on; not measurement rows):
row 1 0 repeats / 0 skips, 8 step errors, band 7.4 (between steps 4.1); row 2 3 repeats (476,
1667/1668), 1 skip (477), 13 step errors, band 43.3 (between steps 8.3). The attribution places
every event on the renderer's own late begin-frame lines: row 2's repeats are the UI-thread
stall at t+9.9 s (+9.9 ms) and the launch-locked stall at **t+29.5–29.9 s** (+7.1, +7.0, +4.6,
+9.3 ms, `pump 0 ms ago` → timer woke late, UI thread idle); every sub-period step in both rows
sits on a late begin-frame of the **15 s cadence** (t+14.6, 29.5, 59.7/59.8, 89.6, 104.6, 119.5,
134.5, 209.5, 239.5 s; +4.5–8.3 ms). The task names are still owed: Chromium wrote each
`chrome-trace.json` (120 MB) mode 0600 as the GUI user, so the dev box cannot read them over SSH
until they are `chmod a+r` (one command for Caleb, in the memo); `RUN-TRACE.command` now does
that itself. Pairing note for the judge: row 2's hold @476 and its dn 2 catch-up @477 are
adjacent, but the lag return is split with the sub-period step at 475 (−9.4, +16.7, −6.6 ms:
net +0.7), so the first D-039 cut (per-step m = round(−Δlag/P) = 0) called the skip unpaired.
Caleb ruled **D-042** (main db5ddd3): the pairing reads the net return across the event window,
bounded to one late-stamped Δn 1 frame before the hold (ADR 0104, second amendment). Re-judged
under D-042 (`scripts/rejudge-d039.py --report … --mode A --rate 60000/1001`): row 2 is 2 matched
events (@476 ×1 with lead @475; @1667 ×2), 1 paired / 0 unpaired skips, `skips` clears; both
rows still fail `stepErrors` and `lagBand` (between events ≥ 8.35 / 7.35 exact ms against 4.17)
on the 15 s late stamps.

**Faults** (`…182144Z`): in-process exit 0 (2 passed: `block` and the clean cases, differential
alpha; "0 ok" earlier was the cargo summary of a filtered run, not a count of checks), end-to-end
exit 0 (1 passed, 304 s; injection fired, `block` detected with unpaired 17 / 319 ms KEY gap,
`keyMismatch` 0 under the fixed `tc-bump`). The fixed fault harness is therefore verified on the
real receiver. **S3** is in `S3-monitor-cost.md` §Results (0 load failures at 4 channels this run).

Pending (as of run 4; the bench items closed 2026-12-04 as D-045, ADR 0009 bench result, and the
guard A/B ran as run 5): the D-010 switcher check and second-machine interop (bench items); the pump-guard A/B on
the D-038 row (`RUN-S1B-GUARD-AB.command`, below). Done since run 2: the 2-channel S3 row with
the memory sample (`S3-monitor-cost.md`), the fault harness verified on the receiver, the
blocked-send line in the output (`blocked send: lane … took … ms, n frames displaced`, 33e2993),
the 10-minute D-038 row under D-042 with `frames.csv` (run 4, below) and the two Chromium task
names (below).

### Reference run 4: M2 Mac mini, 2026-12-04, kit `m1-141-g62041f7`, variant `tc-pacer+pin` (all 12 rows, `frames.csv`)

`docs/spikes/results/m2-timing-m2mini-20261204T011318Z.{json,log}`,
`s1b-attribution-m2mini-20261204T011318Z.{json,txt}` (`scripts/s1a-attribute.py` +
`s1b-causes.py`), `s1b-rejudge-d042-m2mini-20261204T011318Z.md` (`scripts/rejudge-d039.py
--all-rows --frames-dir`, exact from each row's `frames.csv`), and the D-038 row's frames
themselves, `s1b-frames-m2mini-20261204T011318Z-1080p59.94-A.csv.gz` (35,964 rows). Aqua, no
show running, references on, 10 minutes per row, ~1 h 50. Engine and receiver logs with the
`frames.csv` of every row are card evidence (`~/OrgWork/engineering/t_39294c1e/runs/`).

**The D-038 row (1080p59.94 A, first row of the A/B block), judged exactly under D-039/D-040/D-042
from `frames.csv`:** 35,964 frames, **2 repeats (cap 3)** in **one matched event** (hold @1666 ×2 →
catch-up @1669 dn 2, net return 2 periods), **0 unpaired skips, 0 timecode errors, 0 key
mismatches, 0 tears, 0 arrival gaps, alpha round trip 0 errors of 539,460 cells** (max deviation
2e-14 LSB). It fails on two checks only: **`stepErrors` 6** (1 of them on the event's own
catch-up) and the **between-events band 8.28 ms against 4.17**. Those are three ±4.5–7.8 ms
step pairs at frames 3454/3455, 7054/7055 and 28629 (t+57.6, 117.7, 477.6 s of the row =
launch+62.2, 122.3, 482.2 s), and each coincides with one of the active renderer's late
begin-frame lines (+4574, +8232, +7274 µs; `pump took` 10001–10002 µs) — the 15 s cadence.
Both 1080p59.94 A rows and the 2160p59.94 A row (0 events, 3 step errors, band 8.28 exact)
show the same thing: **with no stall at all the row still fails the band and the step rule on
the 15 s late stamps alone.** The second 1080p59.94 A row (formats block): 3 repeats in 2
matched events, 1 paired skip, band 8.47, 6 step errors. Every other verdict: unchanged by the
exact re-judge (12 of 12 rows FAIL before and after; the full table is the `.md` above).

**The one event is the ~30 s task.** The hold @1666 is at launch+32.40 s. In that second the
active renderer's 1 Hz line shows `pump max 11757 us` with the begin-frame on time (`late max`
532 µs) and one paint fewer than begin-frames issued (59 of 60): a `cef.pump()` that ran an
11.8 ms Chromium task right after a begin-frame delivered that slot's paint after the cut-off,
cause (a) late paint. The standby renderer (launched 2.29 s after the active) logged the same
pump, `late begin-frame +4263 us … pump took 11747 us`, 30.2 s after its own launch. Both are
the task named below.

**Attribution (per-cause table, `s1b-causes.py`):** 0 unattributed in all 12 rows. (a) late
paint carries every A-row repeat, paired skip and step pair (renderer late begin-frames 0–41 per
row, max 8.2–25.3 ms); (b) late pacer wake 0 in all rows (`slots_skipped` 0, pacer `late max`
0–2 µs); (c) mode-B selector 37 of the 1080p59.94 B row's 39 skips (the 60 → 59.94 conversion
cadence, dn 2 every ~960 frames, Δlag −16.7 ms each: the cap of 38 holds); the 1080p50 B row's
2 repeats and 3 skips (2 paired, 1 unpaired) are late paints, (a); (d) **1080p59.94 B, one skip with a timecode error at @1629–1633: `submit_blocked` 0 → 3
in that second, pacer clean, receiver arrival gap 67.4 ms — but no `blocked send` line.** The
line (33e2993) fires only when the displaced slots fell inside a `submit`; here they fell while
the sender thread was *between* submits, so the SDK did not hold it: the thread did not run for
~3 periods (a scheduling hole, not an NDI block). The output now counts the two apart
(`displaced_in_submit` / `displaced_waiting`, per lane on the 1 Hz line as `displaced
in-submit/waiting fill n/m, key n/m`) and logs the second kind as `late lane wake: lane … slot k
waited … ms, n frames displaced before take` (≤ 1/s per lane, like the blocked-send line);
`s1a-attribute.py` reads both and says when a kit predates them. In mode B the hold ×3 at @1629
was matched with its catch-up (@1631 dn 4, @1633 dn 1) under D-042.

**The two Chromium tasks are named** (`scripts/trace-tasks.py` on the two 230 s traces of run 3's
`RUN-TRACE`, `docs/spikes/results/trace-m2mini-20261203T172836Z-row{1,2}-tasks.txt`; the
120 MB traces themselves are card evidence):

- **~30 s: `components/segmentation_platform/internal/database/storage_service.cc:192
  ExecuteDatabaseMaintenanceTasks`, posted with a 30 s delay (`task_delay_us` 30,000,000),
  10.6 ms (row 1, t+30.17 s) and 10.9 ms (row 2, t+30.13 s) on `CrBrowserMain`,** the only task
  over 4 ms on that thread in either 230 s row apart from start-up (row 1: 4 slices ≥ 3 ms, two
  of them in the first 0.2 s; row 2: 7, five of them mojo `simple_watcher.cc:Notify` ≤ 4.2 ms).
  In row 2 the four late begin-frames at launch+30.15–30.52 s (two with `pump took` 17.2–17.4 ms)
  sit on it; the trace's own `segmentation_platform` slices show the whole service alive
  (`ukm_database_impl.cc:InitDatabase` at t+0.06 s, `shopping_user_model.cc:ExecuteModelWithInput`
  at t+5.1 s, the maintenance at t+30.1 s, 39 slices per row). **Both traced rows ran with
  `--disable-features=…,SegmentationPlatformFeature` on the browser command line** (the renderer's
  `chromium switches:` line and the trace's own `cr-command_line` metadata agree), so **ADR 0104's
  decision 4 did not remove the task on CEF 156 (`156.0.8078.100`)**: the name was the C++
  identifier, not the registered feature name `SegmentationPlatform` (resolved 2026-12-04, Robin;
  ADR 0104 §Correction, S1a doc §"The ~30 s task is named" for the dev-box before/after). The next
  kit carries `SegmentationPlatform,SegmentationPlatformUkmEngine`; until a mini row confirms it,
  the task costs the D-038 row one 2-slot event per launch, inside the cap.
- **15 s: not a task.** Every other late begin-frame in both rows (4 of 5 in row 1 at
  launch+7.1, 62.3, 92.1, 107.1 s; 9 of 13 in row 2 at 10.6, 15.2, 60.3, 120.2, 135.2, 210.2 and
  three at 240.1–240.2 s) has **nothing ≥ 1.5 ms on any thread of any Chromium process within
  ±0.3 s** (tracing service excluded), and each sits on a `pump took 10000–10010 us`: the message
  pump's idle wait on macOS landing on the begin-frame, as the S1a doc says, now shown per line.
  Something fires on a 15 s timer with no traced work; what wakes the pump is beside the point,
  the pump wait is. The engineering answer is the **pump guard** (ADR 0104 point 5, ships off);
  `RUN-S1B-GUARD-AB.command` runs the D-038 row twice, `tc-pacer+pin` then `tc-pacer+pin+guard`,
  so the next mini session answers it on the real row (~25 min).

**What this means for the D-038 bar (for Caleb):** the row meets D-038's repeat cap and D-039's
zero unpaired skips; the two checks it fails measure the same three ±4.5–7.8 ms stamp steps on
frames that aired in their slots. Options, not decided here: (i) the pump guard removes the late
stamps (A/B above) and the row passes as written; (ii) if it does not, Caleb rules on the step
rule and the band for the D-038 row as the D-039/D-040 memo asked (count a sub-period step pair
whose frame aired on time, or not); (iii) the row fails as written. No threshold is widened in
this PR.

### Reference run 5 (guard A/B): M2 Mac mini, 2026-12-04, kit `m1-152-g00c2773`, the D-038 row twice

`RUN-S1B-GUARD-AB.command`, Aqua, `REFERENCE=1`, 2026-12-04T11:08Z (results folder
`<host>-20261204T110805Z`): the D-038 row (1080p59.94 A, 10 minutes, 35,964 judged frames) under
`tc-pacer+pin`, pump guard off then on, with the D-036 references first. Results
`m2-timing-m2mini-20261204T110805Z.{json,log}`, attribution
`s1b-attribution-m2mini-20261204T110805Z.{json,txt}`, exact re-judge from `frames.csv`
`s1b-rejudge-d042-m2mini-20261204T110805Z.md`, both rows' `frames.csv` (gzip). ADR 0106 is the
decision this run drove.

| row | repeats (cap 3) | skips paired / unpaired | events | tc | step errors | band whole → between events (4.17) | arrival gaps | output | renderer | failures |
|---|---|---|---|---|---|---|---|---|---|---|
| `tc-pacer+pin` (guard off) | 0 | 0 / 0 | 0 | 0 | **6** | 7.1 → **7.13** | 1 (40.1 ms) | held 0, skipped 0, blocked 0 in the judged window, late max 8 µs | 4 late begin-frames: +7.0 / +4.3 / +6.6 / +6.8 ms at t+29.9 / 30.1 / 134.9 / 359.9 s, each `pump 0 ms ago took 10 00x us` | stepErrors, lagBand, arrivalGaps |
| `tc-pacer+pin+guard` | 0 | 0 / 0 | 0 | 0 | **0** | 1.7 → **1.72** | 1 (36.7 ms) | held 0, skipped 0, blocked 0, displaced 0/0, late max 4 µs | 0 late begin-frames (1 Hz late max 1.6 ms), pumps deferred | **arrivalGaps only** |

- **The guard clears the 15 s cadence.** Every one of the guard-off row's six step errors is a
  ±6.3–6.8 ms stamp pair on a late begin-frame whose iteration shows `pump 0 ms ago took
  10 00x us` (the attribution's four cause columns: 6 late paint / 0 / 0 / 0, 0 unattributed).
  With the guard on there is no late begin-frame in ten minutes, and ADR 0104 decision 5's risk
  (a deferred pump holding a paint past the cut-off) did not appear: `held 0`, 0 events. **ADR
  0106 makes the guard the renderer's default** (`+noguard` for an A/B).
- **No launch+30 s event in either row**: the `SegmentationPlatform` fix (ADR 0104 §Correction)
  holds on the mini. The guard-off row's t+29.9/30.1 s late begin-frames are the pump idle-wait
  shape with nothing held, the 15 s cadence's second tick, not the 10–12 ms maintenance task.
- **The alpha round trip** passed both rows against the reference (0 errors of 539,460, max
  deviation 2e-14 LSB), and `fillKeyTcMismatch` 0, tears 0, disconnects 0.
- **The one remaining failure, `arrivalGaps` (1 per row, 36.7 and 40.1 ms = 2.2–2.4 periods), is
  not placed in time by this run.** The receiver reported the count and the maximum only;
  `frames.csv` had no arrival column and `receiver.log` no gap line. What the run does rule out for
  the judged window of both rows: the pacer (`late max` 4–8 µs, `slots_skipped 0`), the renderer
  (every frame in its slot, timecode steps clean), the lane (`held 0`, `displaced 0/0`) and the
  SDK send call (`submit_blocked 0`; the guard-off row's one `blocked send` of 34 ms at slot 165 is
  before the page loaded, inside the receiver's lead-in). Left: the NDI SDK's own threads on
  either side of the loopback, or the oracle's capture thread scheduled late — the same-host
  question ADR 0094 §8 names. **Since this run the receiver places every gap** (`arrivalGapAt` in
  `report.json`, an `arrival gap:` line in `receiver.log`, `arrivalUs` in `frames.csv`), so the
  next same-host row can be set against `engine.log` for that second. Whether same-host
  `arrivalGaps` counts against the first-air row, and how to separate the receiver host from the
  sender (the kit's second-machine `RUN-BENCH` interop row), is put to Caleb in ADR 0106 §Decision 6
  and the card memo; no rule is changed here.
- **Verdict for the D-038 row as written:** every D-038 bar and every §5.5 A-row threshold is met
  on the guard row (0 repeats, 0 unpaired skips, 0 tc, 0 tears/key mismatch, 0 step errors, band
  1.72 ≤ 4.17, alpha clean); it fails the one ADR 0094 receiver-only row (`arrivalGaps`). The
  10-minute row under the new defaults is `RUN-D038-ROW.command` (~13 min).

### Reference run 6 (`RUN-D038-ROW`): M2 Mac mini, 2026-12-04, kit `m1-157-g312f2ab`, the D-038 row under the defaults

`RUN-D038-ROW.command`, Aqua, `REFERENCE=1`, 2026-12-04T14:55Z (results folder
`<host>-20261204T145544Z`, mini booted 17 minutes earlier): the D-038 row (1080p59.94 A, 10 minutes,
35,964 judged frames) under `tc-pacer+pin` with the renderer's defaults after ADR 0106 (pump guard on
at 10,500 µs, `PUMP_STARVED` 66 ms), D-036 references first. Results
`m2-timing-m2mini-20261204T145544Z.{json,log}`, attribution
`s1b-attribution-m2mini-20261204T145544Z.{json,txt}`, exact re-judge from `frames.csv`
`s1b-rejudge-d042-m2mini-20261204T145544Z.md`, the row's `frames.csv` (gzip, with `arrivalUs`).

| row | repeats (cap 3) | skips paired / unpaired | events | tc | step errors (on event frames) | band whole → between events (4.17) | arrival gaps (max) | alpha | output | renderer | failures |
|---|---|---|---|---|---|---|---|---|---|---|---|
| `tc-pacer+pin` (guard on) | **2** | 0 / 0 | 1 matched (hold @543 ×2 → catch-up @546, Δn 1, lag back 2 periods) | 0 | **1 (1)** | 34.5 → **1.73** | **0** (21.6 ms) | 0 errors of 539,460, ref deviation 2e-14 LSB | held 2, superseded 1, skipped 0, blocked 0, displaced 0/0, late max 7 µs | 0 late begin-frame lines (1 Hz late max 1.59 ms), 36,058 begin-frames / 36,045 paints, pumps deferred 548 forced 0, pump max 10.1 ms | **stepErrors only** |

- **The one event, placed.** Wall clock 14:56:20.2Z, active renderer launch+13.7 s, page+11.1 s,
  judged frame 543 (9.1 s into the judged window). `frames.csv`: slot 542 carries page frame 665
  (stamp 11240.3 ms); 543 and 544 hold 665 (lag +16.7, +33.4 ms); 545 carries 666 (stamp 11256.9 ms,
  one period after 665, so its `rAF` ran on time and the frame reached `OnPaint` two slots late, lag
  still +33.4); 546 carries 667 (stamp 11306.5 ms, **three periods** after 666: no `rAF` ran for the
  two begin-frames issued while 666 was in flight) and the lag is back (−32.9 ms, Δn 1). The judge
  reads 546 as the event's catch-up (D-042 net return 2 periods, matched) and, by the §5.5 step rule
  as written, as a `stepErrors` count (Δn 1 with Δs = 3P): `stepErrorsInEvents` 1 = `stepErrors` 1.
- **Cause: (a) late paint inside Chromium's pipeline; nothing on our side moved.** For the second
  containing the hold the active renderer's stats line reads `begin-frames issued 718 (+60, late max
  529 µs this second)`, `paints 705 (+58)`, `pump max 10048 µs`, `pumps deferred 48 (+1) forced 0`:
  sixty begin-frames went out on time, fifty-eight paints came back. The pacer: `late max 0 µs`,
  `skipped 0`, `submit_blocked 0`. The engine log has no other line in that second (no probe, no
  blocked send, no lane wake, standby renderer at its 10 paints/s). The attribution's four cause
  columns: 3 late paint (the two held slots and their catch-up) / 0 / 0 / 0, 0 unattributed.
  Compare run 4's event: the same two-slot hold on the now-removed t+30 s maintenance task, caught
  up by a Δn 2 skip (the page painted through the hold); that row failed on the 15 s cadence as well.
  This one is at page+11.1 s, a time no earlier row has an
  event at (run 5's guard row: 0 events in 10 minutes), and this run has no Chromium trace, so the task
  is not named. Not the 15 s cadence (page+11.1 ≠ 14.1 mod 15, and the guard row has no late
  begin-frame at all) and not the 30 s task.
- **The guard did not cause the miss.** A deferral re-arms the pump at `until + 500 µs`, i.e. just
  after the begin-frame it was protecting, so one deferral can delay a paint's delivery by at most the
  guard window (≤ 11 ms, well under one slot) and never by two slots (33 ms); the row's 548 deferrals
  (about one per second, the loop's natural `PUMP_FALLBACK` beat against the 16.7 ms begin-frame
  grid) produced 0 held slots in the other 599 seconds, and the hold second's count (+1) is the quiet
  seconds' rate; `forced 0` says the `PUMP_STARVED` bound never engaged, so paint delivery was never
  starved. What the stats cannot do is timestamp that one deferral against frame 543 (the counter is
  cumulative, printed at 1 Hz); the bound argument stands on its own. If a per-deferral timestamp is
  wanted it is a one-line addition to the renderer's late-lines channel, not done here.
- **Every bar D-038 / D-039 / D-040 / D-042 / D-043 name is met:** repeats 2 ≤ 3 in one event, 0
  unpaired skips, 0 tc, 0 tears, 0 key mismatch, 0 `fillKeyTcMismatch`, alpha 0 errors, between-events
  band 1.73 ≤ 4.17, 0 arrival gaps on this (same-host) row, 0 disconnects. **The row fails as written
  on `stepErrors` 1, and that one step error is the counted event's own catch-up frame** (`stepErrorsInEvents`
  1). D-040 excludes "each counted event's own step" from the band; the §5.5 step-rule *count* was left
  as written (ADR 0104 first amendment, flagged there as the open question). Whether the count follows
  the band on the D-038 row is Caleb's call, put in the card memo with these numbers; no rule is changed
  here. The point the question turns on: **a catch-up out of a hold is a §5.5 step error by
  construction whenever the lag returns in one frame** (the page stamp advanced `held` periods more
  than the output did: Δs − Δn·P = held·P ≥ P > P/4), whichever shape it takes — run 4's Δn 2 skip
  @1669 (`stepErrorsInEvents` 1 of 6) and run 6's Δn 1 stamp jump @546 (1 of 1) both count. So with the
  step-rule count as written, a D-038 event whose return lands in one frame fails the row through
  `stepErrors`, and the ≤ 3 cap can in practice only be met by a row with 0 events; run 6 is the first
  row where that is the *only* failing check.
- **Arrival gaps:** 0 in ten minutes on the same host (max gap 21.6 ms = 1.3 periods), with the new
  placement in force (`arrivalGapAt []`). Per D-043 the D-038 row's `arrivalGaps` verdict is taken
  from the `RUN-BENCH` second-machine interop row, still owed.
- **D-044 (Caleb, 2026-12-04, main 72baa14; ADR 0104 third amendment): the row passes.** The
  step-rule count follows D-040 on the D-038 row: `stepErrorsJudged = stepErrors − stepErrorsInEvents`
  = 1 − 1 = 0, so `stepErrors` clears and nothing else was failing — **PASS (partial, D-038)**, the
  first 10-minute D-038 row to pass outright (`s1b-rejudge-d044-m2mini-20261204T145544Z.md`, exact from
  `frames.csv`; the judge's own tests cover the shape as `stall-exit`). Runs 2–5 keep every verdict
  under the same re-judge (`s1b-rejudge-d044-m2mini-*.md`): their D-038 rows fail on step errors outside
  events (the 15 s cadence) or on same-host `arrivalGaps`. What is still owed for the row is the
  second-machine arrival-gap verdict (D-043): the kit pair `RUN-D043-SENDER.command` (M2 mini) +
  `RUN-D043-RECEIVER.command` (second Apple-silicon mini, the kit's own oracle), `BENCH.md` §C, ADR
  0106 amendment. Its receiver judges the full D-038 bar over a real network hop with `frames.csv`;
  `arrivalGaps 0` there closes the row.

### D-043 run 1 (`RUN-D043-SENDER` / `RUN-D043-RECEIVER`): M2 mini → second mini, 2026-12-04, kit `m1-172-gec655bb` — FAIL, attributed

Sender `<host>-20261204T182818Z-d043-sender` (M2 mini, NDI 6.3.2, Aqua, booted ~4 h,
the kit folder rsync'd to the Desktop and AirDropped to the second mini minutes before), receiver
`<host>-20261204T182809Z-d043-receiver` (Apple-silicon mini "Mac18,5", 16 GB, NDI
runtime 6.4.0.2, the kit's own arm64 oracle, source picked by exact name). Raw files in
`results/d043-receiver-m4mini-20261204T182809Z-*` (report, results, receiver.log, log, ref,
frames.csv.gz) and `results/d043-sender-m2mini-20261204T182818Z-*` (engine.log.gz, log, send-ref.log);
attribution `results/d043-attribution-20261204T182809Z.{txt,json}` from `scripts/d043-attribute.py`.

**Receiver verdict (first-air judge, 120 + 35,964 frames):** FAIL — repeats 51 (cap 3) in 50 events,
skips 50 (49 paired, 1 unpaired), tc 1, step errors 2 (1 in events), arrival gaps 2 (64.8 ms @ t+380 s,
16,012 ms @ t+611 s), disconnects 1; judged band 1.72 ms (limit 4.17), tears 0, key mismatch 0, alpha
0 errors of 539,460, source period 16.700 ms ok. **Sender:** held 48 by t+109 s, 57 by t+724 s (63 at
the engine's stop), slots skipped 0, submit blocked 0, pacer late max 2.26 ms (one-off at start),
active renderer 60 begin-frames and 60 paints every second with late max ≤ 0.56 ms (1.5 ms in two
seconds), pumps forced 0, one late begin-frame line in the whole run (the standby's start-up).

**Attribution (every event placed, 0 unclassified):**
- **(a) late paint, 51 of 51 repeats.** All 50 receiver events match a sender hold increment within
  ±1.5 s (the held frame's `tcUs` against the supervisor's `OutputStats` line); each is a hold of one
  slot (one of two) followed by a Δn 2 skip — the paint for the held slot reached the ring after the
  cut-off and the next paint superseded it. In every hold second the active renderer issued its 60
  begin-frames on time and painted 60 times: the lateness is inside Chromium between the begin-frame
  and the OSR paint, not in our begin-frame thread, the pacer (late max 2.3 ms, skipped 0) or the
  selector (mode A, fixed cut-off). `pump max` 10.00x ms in 11 of the 25 hold seconds is the guard's
  normal deferral signature (`forced 0`), the same as run 6; it does not separate hold seconds from
  quiet ones.
- **(b) late pacer wake 0, (c) selector 0.**
- **The shape is the finding.** 48 of the 51 repeats sit in seven bursts inside the first 112 s
  (t+4.8, 21.1, 37.9, 54.7, 71.6, 88.4, 104.8 s; 3–13 events per burst, each 0.2–2.5 s wide), **999
  frames apart = 16.67 s = 1 / (60.00 − 59.94) Hz**: a 60.00 Hz clock beating against the 59.94 Hz
  programme. The only 60.00 Hz clock on a Mac mini is its display. After t+112 s: one repeat at
  t+238 s, two at t+454 s, nothing else inside the judged window (the sender's later holds at t+609,
  657 and 724 s fall in the receiver's 16 s loss and after its DONE). Run 6 on the same sender
  binaries (m1-157 → m1-172 changed only `check_again`/`rebuild` in the output, never on the frame
  path; the kit's scripts and docs) had 1 event in 10 minutes with the mini's screen idle. The reading
  that fits: something redrew the M2 mini's screen at 60 Hz for the first ~2 minutes of the row (the
  AirDrop / Finder copy and its progress UI are the known candidates; the transfer was in flight when
  the row started) and WindowServer's per-refresh compositing contended with Chromium's GPU process,
  pushing a paint past the 1 ms cut-off once per beat. Not proven from this run — the sender wrote
  `held`/`superseded` counts, not paint-vs-cut-off margins, and the macOS log was not readable over
  SSH — so the next kit measures it directly: `late paint:` lines (held slot, lateness of the paint
  against the held cut-off, superseded count) and `paint margin min` per second in the pacer 1 Hz
  line (`crates/noplayout-output/src/late.rs`). A periodic dip in the minimum margin at 16.7 s is
  the fingerprint; a flat margin with holds would point elsewhere.
- **Arrival gap 64.8 ms @ t+380 s: receiver side or network.** Sender tc continuous across it (1
  period), no hold in that second; the next four frames arrived 3.1 / 1.3 / 1.4 / 6.2 ms apart (a
  burst of frames that had been sent on time), then 16.9 / 16.7 ms. Frames queued somewhere between
  the sender's `send_video_async` and the oracle's capture thread for ~65 ms and were delivered
  together — the ADR 0094 §8 shape, on a real hop this time.
- **Arrival gap 16,012 ms @ t+611 s + the disconnect: the receiver lost the connection; the sender
  never stopped.** Receiver's last frame before the gap tc 18:39:21.9Z, first after 18:39:37.9Z (959
  periods missing). Sender `NdiSenderStats` receivers 1 → 0 at 18:39:24.8Z (the SDK's loss timeout
  after the receiver went silent) → 1 at 18:39:38.3Z (reconnect) → 0 at 18:39:43.6Z (the receiver's
  DONE); the engine ran on until Caleb closed the window at 18:41:31Z, two minutes later. So **the
  receiver was still in its judged window (279 frames left) and the sender was still sending**: this is
  not the window-closing artifact. Which side let go is not recorded (the receiver's connection events
  had no wall time); the next kit prints them. The 1 unpaired skip and the 1 tc error are the gap's
  edge (959 periods in one step).

**Verdict:** the row fails, and the failure is not the output/sender path — it is late paints out of
Chromium in a 16.7 s beat during the first two minutes, plus one receiver-side 16 s connection loss.
Confounded run: redo with the M2 mini's screen left alone (no copy/AirDrop in flight, nothing moving),
both windows left open until each prints DONE, the second mini on Ethernet if it can be, and the kit's
new per-hold measurement in the log. If run 2 shows the same beat with an idle screen, it is a real
display-rate contention and the fix lives on the renderer side (ADR 0106 follow-up), not in the pacer.

**Two instrumentation defects found by this run, fixed in the next kit:** the output's and renderers'
1 Hz lines were torn by the engine's tracing lines sharing `engine.log` (180 of 689 pacer lines
mangled, 12 of 50 events unattributable from the output's own line; the supervisor's `OutputStats`
copy was whole and is what the attribution used) — the lines are now written with one `write(2)`;
and `RUN-D043-SENDER`'s progress lines ran at 120 s labelled 60, 120, … because bash 3.2 returns 1
for a `read -t` timeout — now stamped from the clock.

### D-043 run 2 (`RUN-D043-SENDER` / `RUN-D043-RECEIVER`): M2 mini → second mini, 2026-12-05, kit `m1-176-g2e91311` — FAIL (repeats 4 of cap 3 as frames; one 44.5 ms arrival gap), attributed

Sender `<host>-20261205T120453Z-d043-sender` (M2 mini, NDI 6.3.2, Aqua, screen left
alone, both windows to DONE per BENCH.md §C), receiver `<host>-20261205T120446Z-d043-receiver`
(Apple-silicon mini "Mac18,5", 16 GB, NDI runtime 6.4.0.2, the kit's own arm64 oracle, exact name;
the run-1 file prefix `m4mini` is kept for that machine). Raw files in
`results/d043-receiver-m4mini-20261205T120446Z-*` and `results/d043-sender-m2mini-20261205T120453Z-*`
(now with `sender.json`); attribution `results/d043-attribution-20261205T120446Z.{txt,json}` from
`scripts/d043-attribute.py` (unchanged).

**Receiver verdict (first-air judge, 120 + 35,964 frames):** FAIL on `repeats` and `arrivalGaps` —
repeats **4** (cap 3) in **3** events (holds @5357 ×1, @5393 ×1, 36 frames apart at t+89.4/90.0 s; @25028
×2 at t+417.6 s), skips 2 both paired (0 unpaired), tc 0, step errors 1 (in events 1, judged 0), between-events
band 1.73 ms (limit 4.17), tears 0, key mismatch 0, alpha 0 errors of 539,460 (differential, ref max
deviation 2e-14 LSB), source period 16.700 ms ok, **disconnects 0**, arrival gaps **1**: 44.5 ms at frame
29124 (t+485.9 s, tc 12:14:06.678Z). **Sender:** held 4 (2 by t+93 s, 4 by t+420 s), superseded 3, slots
skipped 0, submit blocked 0, pacer late max 0 µs the whole run, 0 blocked sends, 0 late lane wakes, 0 late
begin-frames; receivers 1 from 12:05:58Z to the receiver's DONE at 12:16:02Z.

**Attribution (every event placed, 0 unclassified):**
- **(a) late paint, 4 of 4 repeats, and the three `late paint:` lines say how late:** slot 5640 held ×1,
  paint published **+2.48 ms** after the 1 ms cut-off; slot 5676 held ×1, **+2.56 ms**; slot 25311 held ×2,
  **+22.17 ms** (that second: 58 paints for 60 begin-frames — two rAFs produced no picture, the next came
  out two slots late; the run-6 shape). In every hold second the active renderer issued 60 begin-frames
  (late max ≤ 1.5 ms), `pumps forced 0`. (b) late pacer wake 0 (late max 0 µs), (c) selector 0.
- **The two +2.5 ms events are the pump guard's doing, not Chromium's — a cliff, not a tail.** The
  pacer's `paint margin min` (worst paint of each second against the cut-off) over the row's 730 seconds
  is 8.46–11.03 ms (median 9.70, 10 seconds in [8, 9)), and then nothing between 8.46 ms early and 2.5 ms
  late. Geometry: slot k's begin-frame goes out at `T_k − lead` (one period), slot k+1's at `T_k`; the paint
  is delivered inside a `cef.pump()` that CEF requests (`on_schedule_message_pump_work`), and ADR 0106's
  guard defers any pump requested within 10.5 ms of the next begin-frame to `begin-frame + 0.5 ms`. A paint
  normally ready at `T_k − 10.7` (margin 9.7) has its pump requested ~1 ms earlier, 11.5–12 ms before the
  begin-frame at `T_k`: outside the guard by 1–1.5 ms. A paint 1–2 ms later than usual lands inside it, the
  pump is deferred to `T_k + 0.5`, a ~1 ms pump delivers the paint at `T_k + 1.5…2` = **+2.5 ms after the
  cut-off** — the observed +2.48 and +2.56 (0.08 ms apart), and the cliff at 8.46 = 10.5 − 1 (cut-off) − ~1
  (request-to-publish). Both hold seconds also show `pumps deferred +2` and one a `pump max 10.00x ms`.
  Circumstantial from this run (the deferral counter is a 1 Hz total); the next kit's renderer prints
  `deferred pump carried N paint(s): deferred X us by the guard, pump took Y us` on exactly this case,
  which makes it a direct reading. The +22 ms event is not the guard (a deferral is bounded at guard +
  0.5 ms ≈ 11 ms); it is the Chromium late paint run 6 had, and the cap's job.
- **Arrival gap 44.5 ms @ frame 29124: downstream of the sender, not separable further from this run.**
  Sender tc continuous (1 period), that second's pacer line `held 4` unchanged, `late max 0 us`, `paint
  margin min 9.36 ms`, renderer late max 1.5 ms, pump max 1.3 ms, `NdiSenderStats` receivers 1 throughout,
  no connection event at the receiver (`disconnects 0`). Frames 29124/29125/29126 arrived **44.5 / 1.1 /
  4.4 ms** apart: three frames sent on time, held somewhere between the sender runtime's send thread and
  the oracle's capture thread, released together (the run-1 64.8 ms shape). Frame 29122 was already 6.5 ms
  late with 29123 bunched 5.6 ms behind it. Candidates: the second mini's network (Wi-Fi vs Ethernet —
  asked), its NDI receive thread or the oracle's capture thread (OBS + DistroAV also receives NDI on that
  host), or the M2 runtime's send thread; the sender-side evidence rules out everything up to `send_video_async`.
  Under D-043 a gap on this row counts as written. To separate the network from the receiver host next
  time, the receiver would need the SDK's per-frame `timestamp` (set by the sender's runtime at submit)
  beside `arrivalUs` — not in this kit.

**The cap question this run raises (D-038 says "≤ 3 single-frame repeats", D-039 counts "one event" per
hold + catch-up):** 3 events but 4 repeated frames (one hold is two slots). The judge compares repeated
frames (`repeats` 4) with the cap, so the row fails `repeats`; counted as events (3) it would pass that
check. Runs 2–6 never had to tell these apart. Caleb's call, as options, in the card memo; the judge is
unchanged here.

**Verdict:** the sender path is clean (pacer, lane, SDK submit, 0 blocked sends) and the 16.7 s beat of
run 1 is gone with the screen idle, so run 1 was the AirDrop confounder. Run 2 fails as written on
(1) `repeats` 4 vs 3 — resolved either by Caleb's cap reading or by the begin-frame lead A/B
(`RUN-LEAD-AB.command`: `+lead125` moves the paint's pump request ~4 ms away from the guard window
without touching the guard, which would have absorbed the two +2.5 ms events and left 1 event / 2 repeats;
dev-box timing from a gateway shell is not evidence, so this is for the mini) — and (2) one 44.5 ms
arrival gap at the second-machine receiver, which D-043 counts; it needs the wired/Wi-Fi answer and a
rerun under the same hands-off rules.

### Reference run 7 (`RUN-LEAD-AB`): M2 Mac mini, 2026-12-05, kit `m1-178-gc1672dc`, the D-038 row at lead 1.0 then `+lead125` — the cliff read directly

`<host>-20261205T133907Z` (Aqua, M2 untouched, guard on at 10,500 µs in both rows,
`tc-pacer+pin`; Caleb's D-046 ruling: the cap counts frames). Raw files `results/m2-timing-m2mini-20261205T133907Z.{json,log}`,
`results/s1b-frames-m2mini-20261205T133907Z-1080p59.94-A[-lead125].csv.gz`, and — new for this run — the
two engine logs `results/s1b-engine-m2mini-20261205T133907Z-1080p59.94-A[-lead125].log.gz`, because the
`late paint:` and `deferred pump carried` lines are the evidence. Attribution
`results/s1b-attribution-m2mini-20261205T133907Z.{txt,json}` from `scripts/s1a-attribute.py`, which now
reads both lines: a hold with a `late paint:` of a few ms and a `carried` line whose deferral is the whole
guard (≥ 9.5 ms, i.e. the pump request landed at the guard's edge) is classed **`guard-cliff`**; a hold
of a period or more with `0 superseded` and no such line is **`cef-paint-miss`**; the row summary prints
every carried line at the edge and every `late paint:`.

| row | repeats (frames) | events | `late paint:` | carried at the edge | other | judge |
|---|---|---|---|---|---|---|
| lead 1.0 (default) | **2** | 2 × 1-slot: @25600 (t+429.1 s), @34402 (t+575.9 s) | slot 25881 ×1 **+2.70 ms**, 1 superseded; slot 34683 ×1 **+2.63 ms**, 1 superseded | **2 of 14**: deferred 11,029 µs, pump 1,186 µs (t+429.1); deferred 10,670 µs, pump 1,127 µs (t+575.9) — one per event, same second | skips 2 both paired, unpaired 0, tc 0, step 0, band 1.73 (whole 18.3), tears 0, arrivalGaps 0 (max 21.7), alpha 0, disconnects 0 | **PASS** (partial, D-038, 2 of 3) |
| `+lead125` | **4** | 2 × 2-slot: @891 (t+16.9 s), @3426 (t+59.2 s) | slot 1070 ×2 **+19.64 ms**, 0 superseded; slot 3605 ×2 **+18.64 ms**, 0 superseded | **2 of 23**: t−0.6 s (10,142 µs, pump 1,265 µs, before the judged window) and **t+60.0 s (11,661 µs, pump 1,032 µs) — no hold, no late paint** | skips 0, tc 0, step 2 (both in events → judged 0), band 1.70 (whole 35.0), tears 0, arrivalGaps 0 (max 22.1), alpha 0, disconnects 0 | FAIL `repeats` (4 of 3) |

Both rows: pacer `late max` 0–1 µs, `slots_skipped 0`, `submit_blocked 0`, 0 blocked sends, 0 late lane
wakes, 0 `late begin-frame` lines, 1 Hz begin-frame late max ≤ 1.6 ms, `pumps forced 0`.

**1. The cliff model holds exactly, on the direct reading.** Each of the default row's two events has,
in its own second, a `deferred pump carried 1 paint(s)` line whose deferral is the whole guard
(11.0 and 10.7 ms = `until` ≈ 10.5 ms + the 0.5 ms re-arm) and whose pump was short (1.19 / 1.13 ms); the
`late paint:` lines place the paint **+2.70 / +2.63 ms after the cut-off** = 1 ms (cut-off) + 0.5 ms
(re-arm) + ~1.2 ms (pump), the geometry ADR 0106's amendment predicted. The other 12 carried lines of the
row are a different thing and harmless: deferrals of 6.2–8.1 ms (a timer's pump request, nothing to
deliver yet) whose pump then ran the ~10.00 ms idle wait, and the *next* slot's paint arrived inside it
(hence "carried") with 7–9 ms to spare. Rule of thumb from both rows: **a pump requested by a ready paint
is short (all 4 edge deferrals: 1.0–1.3 ms); every ~10 ms pump started with the queue idle.**

The edge is where the pacer's per-second worst margin sits: over the default row's 567 seconds
`paint margin min` is 8.32–11.01 ms (p05 9.28, median 9.72), and 8.32 = 10.5 (guard) − 1 (cut-off) − ~1.2
(pump) is the edge itself. The latest normal paint of a typical second is ~1.4 ms inside it; a paint
~1.4 ms later than a second's worst falls off, and nothing lands in between — twice in 36,000 slots here,
twice in D-043 run 2, zero in runs 5 and 6.

**2. `+lead125` removes the cliff, and the carried line at t+60.0 s is the proof:** an edge deferral
(11.66 ms, pump 1.03 ms) carried its paint with no hold and no `late paint:`, because at lead 1.25 the
next begin-frame — the thing the guard defers to — is at `T_k − 4.17 ms`, so the deferred paint publishes
at ≈ `T_k − 2.6 ms`, 1.6 ms before the cut-off. The lead does **not** change how often the edge is hit:
begin-frame to next begin-frame is one period whatever the lead, so a paint ~6.2 ms after its begin-frame
lands at the edge in either row (the per-second worst margin moved by exactly the lead change, 9.72 →
13.91 ms median, 0.25 P = 4.17 ms; the deferral counts are of the same order, 14 vs 23 carried lines);
it only decides whether the deferred paint lands before or after the cut-off.

**3. The `+lead125` row's two events are not the guard and not the lead's geometry: they are the
Chromium 2-slot stall of run 6 (@543) and D-043 run 2 (@25028).** Both are `held x2`, `0 superseded`,
**+19.6 / +18.6 ms** (more than a period), in a second where the active renderer issued 60 begin-frames
and painted **58**; the catch-up stamp jumps 3 periods (no rAF ran through the hold: CEF drops a
begin-frame that arrives while a frame is still pending, so one frame took > 2 P somewhere in the
renderer/GPU path). No carried line within 1.5 s of either, no late begin-frame, `pumps forced 0`. That is
cause (a) late paint, Chromium's, and it was never the lead's: tally of this species on the default-lead
D-038 rows so far — run 5 guard row 0, run 6 **1** (t+9 s), D-043 run 2 **1** (t+418 s), this run's row 1
**0**: 2 in 40 minutes; the `+lead125` row had **2 in 10 minutes, both inside its first minute** (t+17,
t+59 s), as run 6's was. One row cannot tell a lead effect from chance (at the default rate, two or more
in a 10-minute row happens about one time in ten), and no mechanism links the lead to it (the compositor
sees the same one-period begin-frame cadence; only the page's slot arithmetic changes, and tc was 0).
It is the failure mode left once the cliff is gone, it costs 2 frames of the 3-frame budget each time,
and it is untraced on the mini (no `RUN-TRACE` row has caught one yet).

**Verdict.** The default row passes the D-038 bar as frames (2 of 3) with both of its frames spent on
our own guard's cliff; `+lead125` spends none on the cliff and failed on two Chromium stalls that the
default row happened not to have. Proposed as the default in ADR 0107 (Caleb's approval; the code
default stays 1.0 until then; the kit's `RUN-D043-SENDER-LEAD125.command` runs the two-mini row at 1.25
without a default change). Script change: `s1a-attribute.py` classes `guard-cliff` / `cef-paint-miss`
from the `late paint:` and `carried` lines (kits from m1-176); earlier runs are unaffected (no such lines).

### D-043 run 3 (`RUN-D043-SENDER-LEAD125` / `RUN-D043-RECEIVER`): M2 mini → second mini, 2026-12-05, kit `m1-180-ge0345be`, lead 1.25 — **PASS**; D-043 closed

Sender `<host>-20261205T161708Z-d043-sender` (M2 mini, kit m1-180, Aqua, hands off,
`tc-pacer+pin+lead125`: rt tc-pacer, pin, guard 10,500 µs, **begin-frame lead 1.25 periods** —
`beginFrameLeadPeriods 1.25` in `sender.json`), receiver `<host>-20261205T161702Z-d043-receiver`
(the second Apple-silicon mini "Mac18,5", NDI runtime 6.4.0.2, kit m1-176's oracle — the receiver side is
unchanged since m1-176 — on Ethernet, **OBS quit**; exact-name match `<host> (NOPLAYOUT D043)`).
Both windows reached DONE (receiver 16:28:15Z, sender 16:31:14Z). Raw files
`results/d043-receiver-m4mini-20261205T161702Z-*` and `results/d043-sender-m2mini-20261205T161708Z-*`;
attribution `results/d043-attribution-20261205T161702Z.{txt,json}` from `scripts/d043-attribute.py` (unchanged).

**Receiver verdict (first-air judge, 120 + 35,964 frames): `pass: true`, failures `[]`.** Repeats **0**
(cap 3), events 0, skips 0 (unpaired 0), tc 0, step errors 0 (judged 0), tears 0, key mismatch 0, alpha
round trip **0** errors of 539,460 (differential, ref max deviation 2e-14 LSB; reference phase 60 s,
3,596 frames, round-trip max 2.667 LSB absolute as in runs 1–2), source period 16.700 ms ok,
**`arrivalGaps` 0** (max arrival gap 23.1 ms, limit ≥ 2 P), **disconnects 0** (one `connection:` line, the
connect at 16:18:12.195Z), fill/key tc mismatch 0, lag band judged **2.32 ms** (limit 4.17; see below).
**Sender:** `held 1` the whole row (slot 218, `late paint:` **+1.38 ms**, at 16:18:13.8Z — inside the
receiver's 120-frame warm-up, before the judged window; `1 superseded`), slots skipped 0, submit blocked
0, pacer late max **2 µs**, 0 blocked sends, 0 late lane wakes, 0 `late begin-frame` lines, `pumps forced
0`; `NdiSenderStats` receivers 1 from 16:18:13.5Z to the receiver's DONE (16:28:17.6Z → 0). The final
pacer line (`slots 46947 held 14`) is the shutdown second itself (16:31:14.09 API stop → 16:31:14.49 engine
stopped): the renderers were exiting while the pacer finished its last 1 Hz; not programme, not judged.

**Attribution:** nothing to attribute — 0 events, 0 gaps, 0 unclassified. The run is the first two-mini
row with **no late paint of any species in the judged window**: no guard cliff (ADR 0107's pass
criterion 2: `late paint:` +2–3 ms with an edge `carried` line → **0**; 24 carried lines over the row,
deferrals 3.0–8.1 ms, every one carried its paint with no hold; `paint margin min` per second 13.15–15.30 ms
= the lead-1.0 rows' 9.7 moved by 0.25 P, as predicted) and no Chromium 2-slot stall (the species run 6,
D-043 run 2 and run 7's `+lead125` row had; 0 in these 10 minutes — tally on lead-1.25 rows now 2 in 20
min, on lead-1.0 D-038 rows 2 in 40 min, still not separable from chance and still untraced).

**The band (2.32 ms vs ~1.7 in every other row) is the sender's, one frame wide, and not the lead.**
`lagUs` = `tcUs − sUs`: the pacer's tc stamp against the page's painted s-clock, both stamped on the M2 —
the receiver host and the network do not enter it (arrival time is `arrivalUs`, judged separately as
`arrivalGaps`). The row's lag histogram is the usual two-lobe shape at −1.1 and +0.4 ms around the median
(p01–p99 band **1.63 ms**, as in runs 2 and 7); 35,963 of the 35,964 frames span **1.70 ms**. The one
frame outside it is **7084** (t+118.2 s judged, tc 16:20:13.967Z) at **−1.83 ms**: its page s-clock stepped
**18.9 ms** from the frame before and **14.4 ms** to the frame after (one rAF timestamp 2.2 ms late, the
next on schedule), while tc stepped 16.683 ms on both sides and arrival +17.5 ms (ordinary). The active
renderer's stats second covering it reads **begin-frames `late max 2222 us`** against ≤ 1.56 ms in every
other second of the row: one begin-frame timer wake 2.2 ms late on the M2 (below the `late begin-frame`
line's threshold, hence "0 late begin-frames" in the summary). With the lead at 1.25 the paint still
reached the output 13.15 ms before the cut-off (that second's `paint margin min`; no hold, no `late
paint:`). At lead 1.0 the same wake would have left ~9 ms and still aired. So: host scheduling on the M2,
one frame, absorbed by the lead's margin; the same-host `+lead125` row (run 7) had band 1.70, so the lead
itself does not widen the band.

**Verdict.** The D-038 row **passes at the second machine, as written, with 0 of the 3-frame budget
spent**: repeats 0, arrival gaps 0, alpha 0, disconnects 0, band inside the limit. With run 6 (same-host,
PASS partial under D-044) and run 7's default row (same-host, PASS as frames) this closes **D-043**: the
arrival-gap verdict for the D-038 row comes from this second-machine row and is 0. ADR 0107 is accepted
(**D-047**, Caleb, 2026-12-05): lead 1.25 is the code default from this commit's successor; this row ran
at 1.25 through the kit knob and counts as the new default's evidence (same lead, same binaries).

### Reference run 8 (`RUN-PUMP-HINT-AB`, ADR 0132): M2 Mac mini, 2026-12-07, kit `m1-234-g7152468`, the D-038 row with the CEF pump-hint round-up off then on — **CEF sent no positive hint; the round-up never acted**

`<host>-20261207T110213Z` (Aqua, hands off, **noComms running alongside, D-053** — the first reference
run under the production load), two 10-minute 1080p59.94 A rows of 35,964 judged frames under
`tc-pacer+pin` with the engine's other defaults (guard 10,500 µs ADR 0106, lead 1.25 ADR 0107, pin 1),
D-036 alpha reference: `+nohintceil` (`NOPLAYOUT_CEF_PUMP_HINT_ROUND_UP=0`, today's schedule) then
`+hintceil` (`=1`); each engine log reads the knob back (`pump hint round-up ... off` / `on`) and
`results.json` records `cefPumpHintRoundUp` false / true. Raw files
`results/m2-timing-m2mini-20261207T110213Z.{json,log}`,
`results/s1b-frames-m2mini-20261207T110213Z-1080p59.94-A-{nohintceil,hintceil}.csv.gz`,
`results/s1b-engine-m2mini-20261207T110213Z-1080p59.94-A-{nohintceil,hintceil}.log.gz`; attribution
`results/s1b-attribution-m2mini-20261207T110213Z.{txt,json}`; pump report
`results/pump-triggers-m2mini-20261207T110213Z.{md,json}` (`scripts/pump-triggers.py`, active renderer,
steady window = after the first 30 s, 9.53 min per row).

**Spins per minute by trigger (active renderer; a spin is a pump of ≥ 9.9 ms):**

| row | `hint+` | `hint0` | `fallback` | `probe` | all | pumps/min (all) | seconds holding a spin |
|---|---|---|---|---|---|---|---|
| round-up off | **0** (0 pumps) | 32.1 | 0 | 0 | **32.1** | 17,762 | 36.7 % |
| round-up on | **0** (0 pumps) | 31.9 | 0 | 0 | **31.9** | 17,773 | 36.4 % |

Standby renderer: 5.6 / 4.5 spins/min (off / on), from `hint0` (1.6 / 1.2) and the 33 ms fallback
(4.0 / 3.4; an idle standby is pumped mostly by the fallback); again 0 `hint+` pumps.

**D-038 row metrics (first-air judge, both `pass: true`):**

| row | repeats (cap 3) | events | skips | tc | step errors (judged) | band judged (limit 4.17) | tears / key | arrival gaps (max) | alpha | late begin-frames | carried lines |
|---|---|---|---|---|---|---|---|---|---|---|---|
| round-up off | 2 (partial) | 1 × 2-slot @12215 (t+205.8 s) | 0 | 0 | 1 (0) | 0.73 ms (whole 33.5) | 0 / 0 | 0 (22.7 ms) | 0 of 539,460 | 0 | 19 |
| round-up on | **0** | 0 | 0 | 0 | 0 (0) | 1.72 ms | 0 / 0 | 0 (18.1 ms) | 0 of 539,460 | 0 | 21 |

Both rows: pacer `late max` ≤ 14 µs, `slots_skipped 0`, `submit_blocked 0`, `pumps forced 0`, 1 Hz
begin-frame late max ≤ 1.6 ms, disconnects 0, fill/key tc mismatch 0.

**1. Fix 2 had nothing to act on.** In ~170,000 active-renderer pumps per row, and in the standby's,
CEF never passed a positive delay to `OnScheduleMessagePumpWork`: the dev box's zero (ADR 0132) holds on
the mini. The round-up only touches `ms > 0`, so the two rows ran the same pump schedule, and this A/B is
in effect an A/A repeat: spin rates 32.1 vs 31.9/min, seconds holding a spin 36.7 vs 36.4 %, the
difference is noise. Every steady-window spin on the active renderer followed a `hint0` ("now") request,
and almost all of them (293 of 306 / 290 of 304) were not deferred by the guard and started a few µs after
CEF asked (median 5–6 µs, p90 11–15 µs, all `hint0` spins): the pump ran at once, went idle inside
`MessagePumpExternal::Run`, and waited out the 10 ms slice. That is the case Robin's fix 3 addresses (CEF
honouring `Quit()` / reporting its next delayed task on exit); no host-side schedule can avoid it.

**2. The spin is a fixed 10.0 ms.** Steady-window spins took 9,999–10,102 µs (active) and
10,000–10,051 µs (standby); per-second `pump max` was bimodal again (one second in ~1,200 per row at
2.1–2.4 ms, none between 2.4 and 9.9 ms). ADR 0106's 10.5 ms guard therefore has ~0.4 ms
of headroom over the hold it protects against, and the data gives no case for shrinking it. With the
guard on there was no late begin-frame in either row.

**3. noComms load (D-053) did not change the spin picture.** The share of renderer stats-seconds with
a ≥ 9.9 ms pump (both renderers, after 30 s, the only form older logs allow) is 21.6 / 21.0 % here
against 17.7–22.5 % in five rows taken before D-053, when the kits said to stop noComms (run 7's two
rows, the 12-05 formats 1080p59.94 row, both 12-06 D-043 sender rows). The D-038 metrics are in line
with those rows (run 7 default row band 1.73, D-043 12-06 band 1.72).

**4. The off row's one event is the Chromium 2-slot stall, not the pump schedule.** @12215 is
`cef-paint-miss`: `held x2`, `0 superseded`, the next paint **+17.64 ms** after the cut-off, catch-up
stamp jumps 3 periods (the step error is the event's own, judged 0), no guard deferral within 1.5 s, no
late begin-frame — the species of run 6, run 7's `+lead125` row and D-043's 12-06 row. The round-up
cannot have caused or prevented it (it did nothing in either row). One new detail from the trigger
line: in that same second the active renderer's `fallback` count went from 2 to 3 — its only 33 ms
fallback pump of the steady window, i.e. CEF had not asked for a pump for 33 ms around the stall — next
to a 10.03 ms `hint0` spin that the guard did not defer. One case, so a lead, not a finding: the next
stall on a row with stats on will say whether a missing pump request (work posted while `Run` was
executing, never announced to the host) is part of this species.

**Verdict.** The round-up's default stays **off** (ADR 0132 decision 6, second branch): CEF 156.0.31 sends
no positive hints here, so the knob is inert; it stays in the tree, off, to re-check after a CEF bump.
The `pump triggers` instrumentation stays as the baseline for fix 3. ADR 0106 and 0107 are unchanged,
and nothing in this run argues for shrinking the guard.
