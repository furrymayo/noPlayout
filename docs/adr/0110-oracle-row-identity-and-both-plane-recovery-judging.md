# 0110. Oracle row identity (D-038 bound to the exact 1920 × 1080 row), both-plane S7b recovery judging, and the receiver's per-plane watchdog

- **Status:** proposed (accepted when Caleb approves the PR; effective after the fresh D-027 S7a/S7b on
  this head passes). Refines, without superseding, ADR 0104 §1 (the D-038 bar's selection rule gains
  the row's geometry), ADR 0094 §4 (`incomplete`: the per-plane watchdog) and ADR 0096 §3/§5 (S7b's
  t1 and the source-gap verdict judge both required planes). No threshold, fail line or cap changes.
- **Date:** 2026-12-05
- **Deciders:** fix-up worker (Claude Fable 5.1) on Franky's direction (card t_03812d23), from the
  independent post-merge review's findings R3, R4 and R8 (Codex, card t_dea3084b); Caleb approves or
  declines
- **Related:** ADR 0094 (receiver-side oracle), ADR 0096 (S7b), ADR 0104 (D-038 in the judge, with the
  D-039/D-040/D-042/D-044 amendments), ADR 0106 (arrival gaps placed); D-038, D-039, D-040, D-042,
  D-044 (`docs/01-decisions.md`); PLAN §2.13.1, §2.13.5, §5.5, §7 M2 done-when;
  `crates/noplayout-oracle/src/analyze.rs` (`Spec::first_air_row`), `receiver.rs`,
  `crates/noplayout-oracle/tests/cold_review.rs` (the reviewer's reproduction, kept),
  `scripts/rejudge-d039.py`, `tests/conformance/src/s7b.rs`

## Context

D-038, D-040 and D-044 are written for one row: **1080p59.94, mode A, first air, at the receiver**
(D-038: "for first air, mode A at 1080p59.94 on macOS arm64 may show at most 3 single-frame repeats
per 10-minute run"). ADR 0104 §1 put the bar in the judge as `Spec::repeat_bar()`, selected by
`first_air`, mode, rate and the judge host — **not by geometry**, because `Spec` had none. The
post-merge review (R4) reproduced the consequence with synthetic frames: a 3840 × 2160 59.94 mode-A
row with one paired hold fails strictly, and **passes under `first_air`** (`repeatCap` 3, no failure).
The receiver's `judge` passed its `Spec` to the analyzer without the geometry it had in
`Options.width/height` and in every received frame; the dump path never knew it; the offline re-judge
script gated on mode and rate alone. R5's rows labelled 2160p that actually received 1920 × 1080 make
the point sharper: a label is not an identity, the judged frames are.

The review also traced two gaps in how the receiver and S7b treat the **KEY plane**. (R8) `receiver::
run()` kept one `last_any` timer that either plane reset, so once a readable FILL existed, FILL could
stop forever while KEY streamed and the run never ended — `Options::frame_timeout` promised a timeout
per plane and delivered one for "any". (R3) S7b's series verdict read only the FILL stream's
`gaps_over_100ms`; `keyMaxGapMs` was recorded and never judged; t1 was declared from FILL correctness
and continuity alone; and `max_gap()` measured completed inter-arrival intervals only, so a plane
that never returned was not a gap. The reviewer's probe fed the exact verdict block one clean FILL
run with `key_max_gap_ms = 500` and got `pass`. The Dec 3 historical S7b runs are not affected (their
KEY maxima were under 40 ms); the finding is about what the harness could have missed.

## Decision 2 (R3): S7b judges both required planes; t1 needs the matched, correct pair

S7b's runs send Separate Fill & Key (`--layout fill-key`, ADR 0096 §2), so **KEY is a required
plane of every S7b run**. In `tests/conformance/src/s7b.rs`:

1. **Pure functions.** `judge_run(fill, key, t0, period, stay, want) -> RunJudgement` judges one
   injection from the receiver's two streams; `plane_gaps(arrivals, from, to)` is one plane's gaps
   over a window; `series_verdict(line, gap_rule, reference, runs, records) -> (verdict, runs with
   gaps)` is the series verdict over per-run records. `run_once` and `series` call them; nothing
   else about the harness (injection, spacing, readiness, the K5/K6 cases) changes.
2. **t1 is the matched pair.** t1 is the arrival of the first FILL frame after which the FILL shows
   the expected probe state **and** a KEY frame with the **same timecode** has arrived whose alpha
   patch is the **same paint** as the FILL's (`alphaN == b`: the frame oracle's patch **B**, the
   receiver stream's decoded patches; in the S7b scene the probe's patch P sits over the oracle's A,
   so A carries the probe, not a paint — amended in-PR 2026-12-05 after kit m1-206's S7b found
   pairing on A unreachable on the wire, see Consequences (R3)),
   and the pair stays matched and correct for the existing stability interval (`STAY`, 2 s —
   §2.13.1; no new threshold). A stale KEY (the previous paint's content under this timecode, as
   injection 4 produces), a wrong KEY or a missing KEY does not establish t1: the FILL frame is
   `wrong` in the outage exactly as a FILL with the wrong state is. Implemented by feeding
   `dump::outage_timed` the pair judgement in place of the FILL probe, so the fresh / continuity /
   stays logic S7a and S7b share is unchanged.
3. **Gaps per required plane, including absence.** FILL gaps stay `outage_timed`'s over
   `[t0, t1 + stay]`. KEY gaps are `plane_gaps` over the same window: consecutive KEY arrivals from
   the last one at or before t0, **plus the open interval from KEY's last arrival to the window
   end** — a plane that stops and never returns before the window ends is a gap of the rest of the
   window, not nothing. `keyGapsOver100ms` is recorded per run beside `keyMaxGapMs` (kept; now the
   open-interval-aware maximum), and the summary gains `keyMaxGapMs`.
4. **Verdict.** For the kinds under the done-when's source-gap rule (K1, K2, K2g, K3a, K4), a run
   with a gap over 100 ms on **either** plane counts against the series exactly as a FILL gap did
   (`runsWithGapsOver100ms`; `sourceGapRule` names both planes). The fail lines (K1 ≤ 500 ms,
   K3a/K4 ≤ 1,000 ms), their texts, `recorded (no fail line)` and `provisional …` are unchanged
   (PLAN §2.13.5).
5. **Tests** (synthetic arrival sequences, synthetic clock, no receiver, no sleeping): healthy both
   planes → t1 within two periods of the restore, 0 gaps, `pass`; KEY-only loss of 500 ms with FILL
   healthy → KEY gap counted, `FAIL`; KEY stopping 300 ms after the injection and returning 2.2 s
   later → `FAIL`; KEY never returning → no t1, `FAIL`; stale KEY and wrong KEY content with FILL
   healthy → no t1, `FAIL` (the matched KEY of the same paints is the control); the FILL-gap negative
   still fails; `plane_gaps` includes the open interval, the pre-window arrival and the empty
   window; the series verdict reads both planes and keeps every other outcome (over the line,
   missing run, off reference, no fail line). **RED, honestly stated:** `run_once` needs an engine
   and a receiver, so the baseline's t1 and verdict expressions were first extracted verbatim into
   `judge_run` / `series_verdict` (the reviewer's probe did the same for the verdict block) and the
   tests run against them: with FILL clean, the extracted verdict passed a run whose KEY maximum
   was 517 ms; FILL-only t1 stood with the KEY stale, wrong or absent. The bodies were then replaced
   by the rules above. One test's synthetic scene was lengthened from 5 s to 8 s after the RED run
   so a KEY returning 2.5 s after the injection has its 2 s stay inside the data (the harness polls
   for up to 15 s); no assertion changed.
6. **History.** The Dec 3 S7b runs are not re-labelled: their KEY maxima were under 40 ms, so the
   new rule would have judged them the same. The fresh S7b on this head (R2, separate card) is the
   first run judged under it.

## Consequences (R3)

- A recovery that restores FILL and leaves KEY stale, wrong or absent is an outage until KEY is
  right too; a KEY-only loss over 100 ms fails a K1–K4 series as a FILL loss does.
- Per-run JSON gains `keyGapsOver100ms`; the summary gains `keyMaxGapMs`; `sourceGapRule` and the
  `receiver` description name both planes. Nothing is removed.
- **In-PR amendment (2026-12-05, kit m1-206 S7b `…20261205T233833Z`):** the first build paired KEY
  with the FILL's patch A. In the S7b scene the probe covers A, so no pair could ever match and
  every restore-judged K1–K4/cold run read "not restored within 15 s" (`wrongFrames` ≈ 900,
  `keyMaxGapMs` 0 because t1 was never set) while S7a's paint-side recovery passed 22/22. The unit
  fixtures had A = B = the paint, which hid it. Pairing now uses patch B; the fixtures now decode A
  as the probe, as the wire does, and fail on the old rule. That S7b run is a harness defect, not
  recovery evidence either way; S7b is rerun on the fixed kit.

## Decision 3 (R8): the receiver's watchdog is per required plane

`crates/noplayout-oracle/src/watchdog.rs`, a pure, clock-injected state machine (`observe(plane, now,
readable)`, `mark_done(plane)`, `complete()`, `check(now) -> Option<Stall>`) that `run()` drives
with its own `Instant`s and only reports. The rules, also in the module doc:

1. **Lead-in.** Until a required plane's first frame — FILL: its first *readable* frame (the page
   having loaded, ADR 0094 §2); KEY: any frame — `lead_in_timeout` applies from the start of the
   run. Exceeding it ends the run incomplete **naming the plane(s) never seen**. FILL's text is the
   existing `no readable FILL frame within … (N unreadable received)`; KEY adds `, and no KEY
   frame` or, alone, `no KEY frame within … (FILL readable)`.
2. **Steady state.** After a required plane's first frame, while it is not yet done, more than
   `frame_timeout` since **that plane's own last arrival** ends the run incomplete: `no FILL
   frame for …`, `no KEY frame for …`, `no FILL or KEY frame for …`. A frame of one plane never
   extends the other's timer. An unreadable FILL frame restarts FILL's timer (the plane is
   streaming) but does not end the lead-in.
3. **Completion tail.** A plane that reached its frame target is done and no longer watched: FILL
   when it has `warmup + frames` frames; KEY when a KEY frame at or after the last judged FILL's
   timecode has arrived (the KEY of the last FILL, or a later one). The run finishes when every
   required plane is done; a not-done plane stays bounded by `frame_timeout` from its own last
   arrival, so completion is bounded. The baseline's fixed 300 ms KEY grace is replaced by this
   rule (a healthy KEY closes within a frame; a KEY that stops is `incomplete` naming KEY).
4. **KEY is required** in the Separate Fill & Key layout only (`--layout fill-key`); a Fill+Alpha
   run watches FILL alone, and a stray KEY frame changes nothing for it.
5. **Tests** (pure, synthetic `Instant`s, no sleeping): FILL-only stall while KEY continues →
   incomplete within `frame_timeout` of FILL's last frame naming FILL; KEY-only stall while FILL
   continues → naming KEY; both stall → naming both; healthy progress → never; Fill+Alpha watches
   FILL only; lead-in names the missing plane(s) in each combination; bounded completion (FILL done,
   KEY finishes later → complete, nothing watched after; FILL done, KEY stalls → incomplete within
   `frame_timeout` of KEY's last frame naming KEY). **RED, honestly stated:** `run()` needs an NDI
   runtime, so the seam was added first — the same `Watchdog` API carrying the baseline's single
   `last_any` logic verbatim — and the tests were run against it: the FILL-only, KEY-only,
   Fill+Alpha-stray-KEY, lead-in-naming and completion cases fail there (the both-planes case passes
   on the baseline logic too, as expected). The watchdog body was then replaced by the rules above.

## Consequences (R8)

- `stoppedEarly` now names the silent plane; `incomplete` is reported within `frame_timeout` of
  any required plane's last frame, as `Options::frame_timeout` promised.
- `receiver::run()` no longer has a path that waits forever on a live KEY.
- The S7b harness runs the receiver with `--frame-timeout 120` and `--frames 0` (unbounded), so a
  plane stall there ends the receiver process after 120 s; the harness already treats a dead
  receiver as a setup error (`Rx::alive`).

## Decision 1 (R4): the row identity is explicit, and one predicate carries every exception

1. **`Spec` carries the judged geometry:** `width: Option<u32>`, `height: Option<u32>`; `None` means
   unknown. `analyze::FIRST_AIR_ROW_SIZE = (1920, 1080)`.
2. **One predicate.** `Spec::first_air_row()` (`first_air_row_on(macos_arm64)` for tests) is
   `first_air && width == Some(1920) && height == Some(1080) && mode == A && 60000/1001 && the judge
   is macOS arm64`. `Spec::repeat_bar()` is `D038FirstAir` iff that predicate holds and `Zero`
   otherwise, and the D-039 skip pairing rule, the D-040 between-events band and the D-044 step
   rule are all selected from `repeat_bar` as before — so every D-038/D-040/D-044 exception goes
   through the one predicate, and **unknown identity is strict**. No cap, limit or rule value changes.
3. **All three judging paths populate it.**
   - **Dump / analyze CLI** (`noplayout-oracle <dump-dir>`): from the dump's own FILL frame lines
     (`dump::geometry`: every frame agrees → that size; empty or mixed → unknown). `--size WxH` may
     state it, and is **refused** when the dump's frames disagree. Never assumed to be 1080.
   - **Receiver** (`receiver::judge`): the geometry actually received, and only when every frame of
     every plane is the size the run was told to measure (`--size`, `Options.width/height`);
     otherwise unknown (and `resolution` fails anyway).
   - **Offline re-judge** (`scripts/rejudge-d039.py`): the report's `receiver.width/height`, checked
     against the row label's `<height>p` where there is one — a row labelled 2160p whose report says
     1920 × 1080 is **not** the row (the two disagree → unknown → exception withheld, and the row says
     so in its notes); a dump-path report takes the label's geometry; neither → strict. `first_air`
     is the report's `repeatBar` when present. `--self-test` runs the predicate's checks.
4. **Tests.** The reviewer's probe is kept as `crates/noplayout-oracle/tests/cold_review.rs` (adapted
   only for the explicit geometry and `cargo fmt`; its 1080 positive control asserts the pass on the
   macOS arm64 judge and strict elsewhere, so it runs on every CI lane); on the baseline (829162c) its
   `d038_must_not_relax_2160_row` fails with `pass=true repeats=1 cap=3 bar=D038FirstAir`. New:
   `first_air_row_is_bound_to_1920x1080_a5994_on_macos_arm64` — UHD, unknown and half-known
   geometry, 1080 + mode B, 1080 + 50/60/29.97, not-first-air, and the 1080 row off macOS arm64 are all
   strict on the predicate, on the bar and on the verdict of the pin's repeat shape; the 1080 row on
   macOS arm64 is the positive control. The fault-detector tests keep `first_air: false`.
5. **Re-judge of committed rows.** The 1080 A 59.94 rows of runs 2–6 keep every verdict of ADR 0104's
   tables (their reports say 1920 × 1080 and their labels agree). Run 4's row labelled `2160p59.94`
   (which received 1920 × 1080, R5) is now judged as written — it already failed (`stepErrors`,
   `lagBand`, `arrivalGaps`), so no historical verdict flips; what changes is that the script says
   the exception was withheld and why.

## Consequences (R4)

- `report.json` is unchanged in shape; a row whose geometry is unknown or not 1920 × 1080 reports
  `repeatBar: zero`, `stepRule: written`, `lagBandRule: wholeRow` even under
  `NOPLAYOUT_ORACLE_FIRST_AIR=1`.
- When Caleb authorises another row (the eight-format matrix, R5 / D-019), it is one more arm of the
  one predicate, not a new flag.
- `Spec` constructions in tests gained the two fields (mechanical; the output crate's detector tests
  pass `None`, the model rows in `tests.rs` pass 1920 × 1080 with `first_air: false`).

## Amendment (re-review round 2, 2026-12-06): pair-arrival timing, re-judgeable S7b, strict offline re-judge

Independent re-review t_8827e0ef of fd39c14 reproduced two synthetic oracle safety defects. Neither
changes a historical verdict (every retained run passed or failed under its own oracle as reported);
both could have produced a false PASS. This section is additive; Decisions 1–3 stand except where it
says "supersedes".

### R3: t1 is the restored pair's availability

1. **Rule.** t1 is the **availability** of the first fresh, matched, correct pair after the picture
   broke: `max(FILL arrival, arrival of the KEY with the same timecode and the same paint)`. A KEY
   that arrives after its FILL moves t1 to the KEY's arrival; a KEY that leads its FILL never dates
   t1 before the FILL. The 2 s stay (`STAY`) runs from that availability: every FILL frame arriving
   until `t1 + 2 s` must pair correctly (same matching rule), and **both** planes must have data
   through `t1 + 2 s`; a FILL whose KEY has not been seen yet (and no later-timecode KEY has either)
   is undecided, never good; a FILL whose KEY is known missing (a later KEY has arrived) is a bad
   pair. A future KEY never backdates restoration and never shortens the observation window.
   Unchanged: the per-plane >100 ms gap rule over `[t0, t1 + stay]` with the open interval, the
   K1 500 ms and K3a/K4 1000 ms fail lines, `recorded`/`provisional` labels.
2. **Implementation (supersedes Decision 2 item 2's last sentence).** `judge_run` no longer feeds
   `dump::outage_timed`; it carries the same fresh / continuity / held / wrong accounting itself
   with the pair availability as the candidate time. S7a still uses `outage_timed` unchanged.
   K5 stuck and K6 now restore through `judge_run` too (they used a FILL-only `outage_timed`).
   Per-run JSON gains `t1FillMs` / `t1KeyMs` beside `outageMs` (the later of the two).
3. **Re-judgeable evidence.** Each run (and the K5 stuck / K6 cases) keeps a bounded receiver excerpt
   in `s7b.json` (`rx`: FILL `[arrivalNs, tc, a, b, probe]` from 0.5 s before t0 to `t1 + 3 s`, KEY
   one second wider each side; decoded patches, timecodes and monotonic times only), and the summary
   gains `judge.periodNs` / `judge.stayNs`. `noplayout-conformance s7b-rejudge FILE [--out FILE]`
   re-runs `judge_run` and `series_verdict` from the excerpts, independently of the recorded
   summary; results without excerpts are refused, and a run without its excerpt is never passed.
4. **Tests** call the real `judge_run` / `rx_excerpt` / `rejudge` path: the reviewer's control
   (continuous planes, KEY 700 ms behind: t1 at the KEY, ≈ 901 ms, K1 FAIL; the same run passes the
   1000 ms line, a 900 ms lag fails it), a small KEY lag passes dated at the KEY, KEY leading FILL is
   dated at the FILL, a FILL regression inside `[t1_pair, t1_pair + 2 s]` but after `t1_fill + 2 s`
   breaks the candidate, one missing KEY inside the stay, delayed stale and wrong KEY, short tails on
   either plane (including both planes ending after `t1_fill + 2 s` but before `t1_pair + 2 s`), the
   excerpt round trip, and the offline re-judge (FAIL against a recorded FILL-dated "pass", refusal
   without excerpts). RED: with the FILL-dated rule restored, 4 of the new tests fail; the reviewer's
   `review_probe.rs` fails before and passes after (901.2 ms, FAIL).
5. **History.** The 12-06 S7b (`20261206T134731Z`, kit m1-212) passed under the old rule and kept no
   receiver frames, so it cannot be re-judged; a fresh S7b on the fixed kit replaces it. S7a and the
   D-043 rows are untouched by this change.
6. **Evidence.** Fresh S7b `20261206T214253Z` (kit m1-222 = b218ecc, engine default tc-pacer + pin 1,
   Aqua, M2 mini): `s7b: exit 0`, `s7b-rejudge: exit 0`. K1, K2, K2g, K3a, K4 and cold restored 20/20
   on the expected path, judged at the pair (t1 = max(FILL, KEY)); in 7 of 120 runs the KEY was the
   later plane (by ≤ 1.5 ms). No FILL or KEY gap over 100 ms; outage max K1 38 / K2 99 / K2g 396 /
   K3a 610 / K4 823 / cold 567 ms. K5 slow (300 ms FILL block) no failures, no output recycle; K5
   stuck restored at 3105 ms, K6 at 1202 ms. The
   kit's re-judge agrees with the record on every run, and re-running `s7b-rejudge` on the committed
   redacted `s7b.json.gz` reproduces `s7b-rejudge.json` byte for byte
   (`docs/spikes/results/m2-fixup-20261205/m2mini-20261206T214253Z-s7b-*`).

### R4: a withheld exception is re-judged strictly from the observations

1. **`scripts/rejudge-d039.py`.** When the D-038 exception is withheld (geometry not exactly
   1920 × 1080 or unknown or contradicting the label, mode, rate, `repeatBar: zero`, or a judge host
   other than macOS arm64 via `--judge-host`), repeats, skips, the whole-row lag band and every step
   error are recomputed as written in PLAN §5.5 from the report counters or `frames.csv`; the
   report's own failure list is never kept for those four checks (bar-independent failures are).
   Mode B fractional skips the report cannot decide fail closed (`skips?`). The genuine rows keep
   their verdicts: D-043 Dec 5 run 3 PASS (0 repeats, 2.317 ms), Dec 6 PASS (partial, two repeats,
   1.718 ms between events). `scripts/tests/test_rejudge_d039.py` runs under CI's unittest discover;
   6 of its 11 tests fail against fd39c14's script.
2. **Dump CLI identity.** `dump::geometry` returns `Empty | Uniform(w, h) | Mixed` over every FILL and
   KEY line; `dump::row_identity` lets `--size` only confirm a uniform dump. It is refused when it
   disagrees **or the dump is mixed**, and never stands in for an empty dump (strict). Supersedes
   the gap in Decision 1 item 2, where `--size` stood in for an empty or mixed dump.
   `crates/noplayout-oracle/tests/dump_identity_cli.rs` drives the real binary; 3 of its 5 tests fail
   against fd39c14 (mixed HD/UHD + `--size 1920x1080` selected `d038FirstAir`, cap 3).
