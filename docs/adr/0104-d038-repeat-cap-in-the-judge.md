# 0104. D-038 in the judge: the first-air repeat cap for mode A at 59.94 on macOS arm64; every repeat attributed to CEF; the 30 s task off; the pump guard (off)

- **Status:** proposed (accepted when Caleb approves the PR); the bar itself is Caleb's D-038
  (main 17192d6, "cap 3, keep zero")
- **Date:** 2026-12-02
- **Deciders:** Franky (t_39294c1e); the bar is Caleb's (D-038)
- **Related:** PLAN.md §5.5, §5.6, §6.1 (R1); `docs/01-decisions.md` D-038, D-036, D-039–D-044; ADR 0085,
  0087 (variants, the decision rule), 0102 (Chromium background services off, the renderer's
  lateness lines); `docs/spikes/S1a-paint-pacing.md` §"Reference run 3" and §"D-038";
  `docs/spikes/results/s1a-attribution-m2mini-20261201T202253Z.{json,txt}`;
  `crates/noplayout-oracle/src/analyze.rs` (`RepeatBar`, `D038_REPEAT_CAP_PER_10_MIN`),
  `crates/noplayout-renderer/src/cef_host.rs` (`QUIET_DISABLED_FEATURES`),
  `crates/noplayout-renderer/src/main.rs` (`PUMP_GUARD`), `scripts/s1a-attribute.py`
  (the D-038 ledger), `scripts/m1-timing.command` / `m2-timing.command` (`+guard`)

## Context

Reference run 3 (M2 mini, 2026-12-01, kit `m1-62-ga9d89a2`, Aqua, 8 rows of 10 minutes) left
mode A at 59.94 with 3 and 1 single-frame repeats (`tc-pacer+pin`, `tc-pacer`), 0 skips and 0
timecode errors in both, and one clean mode-A row at 50 (`tc-pacer+pin`). Caleb ruled D-038:
for first air, mode A at 1080p59.94 on macOS arm64 may show **at most 3 single-frame repeats
per 10-minute run**, each logged with its cause, with 0 skips, 0 timecode errors, 0 tears or key
mismatches; the lag band is not relaxed; zero repeats stays the target; the ruling is
conditional on every remaining repeat being CEF's (UI-thread or begin-frame stall), not an
engine defect, and must hold at the receiver in S1b too.

## Diagnosis: every mode-A repeat in run 3 is CEF's

`scripts/s1a-attribute.py` now prints a **D-038 ledger** per row: each repeat (frame, row time)
with a cause class from the renderer's own stamped 1 Hz stats (`paints`, `begin-frames issued`,
`late max`) and its `late begin-frame` lines, on the row's clock. The engine log interleaves the
active and standby renderers' stats; the script separates them by counter continuity and takes
the stream running at the output rate (the standby issues one begin-frame in six). Classes:

- `cef-ui-thread-stall`: a `late begin-frame` line within 1.5 s (the engine's begin-frame
  thread raised the slot on time; the browser UI thread issued it late), or the stream's 1 Hz
  `late max` in that second ≥ 2.5 ms (steady rows sit at 0.5–1.6 ms).
- `cef-paint-miss`: begin-frames on time (`late max` under 1.6 ms), but the second produced
  fewer paints than begin-frames: Chromium's compositor produced no frame for one of them.
- `unattributed`: neither (mode B has no begin-frame instrument; the one mode-B hold at
  t+599.8 s is in the row's last second).

Run 3, the mode-A rows (`docs/spikes/results/s1a-attribution-m2mini-20261201T202253Z.txt`):

| row | repeat (frame, row time) | class | evidence |
|---|---|---|---|
| A 59.94 `tc-pacer+pin` | 918, t+17.3 s | cef-paint-miss | t+16.6 s: issued 60, paints 59, late max 523 µs |
| A 59.94 `tc-pacer+pin` | 1668, t+29.8 s | cef-ui-thread-stall | begin-frames +7154 µs @29.5 s, +7039 and +7847 µs @29.8 s |
| A 59.94 `tc-pacer+pin` | 1669, t+29.8 s | cef-ui-thread-stall | same stall; the output held two slots, dn 3 catch-up |
| A 59.94 `tc-pacer` | 117, t+4.0 s | cef-paint-miss | t+3.7 s: issued 60, paints 59, late max 1513 µs |
| A 50 `tc-pacer` | 78, t+4.0 s | cef-paint-miss | t+3.7 s: issued 50, paints 49, late max 1523 µs |
| A 50 `tc-pacer` | 1369, 1370, t+29.8 s | cef-paint-miss | t+29.7 s: issued 50, paints 48, late max 1544 µs |
| A 50 `tc-pacer+pin` | — | — | 0 repeats |

The 7 step errors of A 59.94 `tc-pacer+pin` are the same t+29.5–29.9 s stall seen through the
page's stamp (sub-period steps of ±6.6, −7.3, −26.1 ms at dn 1: a begin-frame issued late
carries a late `rAF` timestamp) and the latency-mode exit after the hold at 918 (−P at dn 1);
the one at 3453 (t+59.6 s, −6.4 ms) is the 15 s periodic late issue (+5.2 ms lines at 59.6,
74.6, 89.6 … s). None is an engine event: in every one the engine's begin-frame thread raised
the slot on time (the renderer's `late begin-frame` line measures exactly the UI thread's
delay after that) and the output's `pacer 1 Hz` counters show `slots_skipped 0`, `late_max`
0–2 µs, `stale 0`. The engine's part of the pipeline has no defect to fix; the zero bar for an
engine cause stands and is met.

**The ~30 s task is named** (dev box, Chromium's own trace, `--trace-startup` via
`NOPLAYOUT_CEF_EXTRA_SWITCHES`, Perfetto `TraceProcessor`): the only task over 4 ms on the
browser UI thread (`CrBrowserMain`) in a 4-minute row is
`components/segmentation_platform/internal/database/storage_service.cc:192
ExecuteDatabaseMaintenanceTasks`, posted with a 30 s delay at browser start, 9.7 ms at
t+30.098 s; 5,318 other tasks, p50 1.25 ms, p90 1.43 ms. `SegmentationPlatformFeature` is now
in `QUIET_DISABLED_FEATURES` (ADR 0102's mechanism; the unit test checks the merge). The
remaining late issues (the 15 s cadence, 5–8 ms) are not a task: they sit on a
`cef.pump()` (`CefDoMessageLoopWork`) that took 10.0 ms, the message pump's idle wait on macOS
(in about one second of four; `pump max` on the 1 Hz line), and the paint misses are inside
Chromium's compositor (`cc`) with the begin-frame on time.

## Decision

1. **The judge carries D-038 as a named bar.** `analyze::RepeatBar::{Zero, D038FirstAir}`;
   `Spec::repeat_bar()` is `D038FirstAir` only for a **first-air judgment** (`Spec::first_air`,
   set by `NOPLAYOUT_ORACLE_FIRST_AIR=1`, which the kit exports for its S1a and S1b rows and
   nothing else) of mode A at 60000/1001 judged on macOS arm64
   (`cfg!(target_os = "macos", target_arch = "aarch64")`), `Zero` everywhere else — so the
   fault-detector tests (`noplayout-output`'s `oracle_tests`, `ndi_oracle_tests`,
   `select_tests`, the end-to-end `ndi_oracle.rs`, the kit's fault check) still fail an
   injected single repeat as `repeats` on every host.
   `D038_REPEAT_CAP_PER_10_MIN = 3`, counted per started block of 35,964 judged slots (a
   20-minute row gets 6). The `repeats` check is `repeats > repeat_cap`; every other check is
   unchanged, including `lagBand` and `stepErrors`. The report gains `repeatAt` (frame,
   timecode µs of each repeat), `repeatBar`, `repeatCap` and `partial` (= pass with repeats
   > 0: §6.1's "partial"). The same code judges S1b at the receiver (`receiver.rs` uses
   `analyze`), so the bar holds there too; the kit's S1b rows at A 59.94 report it.
   Tests: `d038_repeat_bar_selection`, `d038_cap_applies_to_the_repeat_count_only`.
2. **Each allowed repeat is logged with its cause** by `scripts/s1a-attribute.py`'s D-038
   ledger (above), from the row's `engine.log`; the kit keeps those logs.
3. **The lag band is not touched** (`P/4` in mode A). See "Consequences" for what this means.
4. **The segmentation platform off** in the browser process (ADR 0102 list). First written as
   `SegmentationPlatformFeature`, which is the C++ identifier and did nothing; the registered
   names are `SegmentationPlatform` and `SegmentationPlatformUkmEngine` (§Correction 2026-12-04).
5. **The CEF pump guard exists and is off by default.** `PUMP_GUARD` (10.5 ms): the UI loop
   defers `cef.pump()` when the next announced begin-frame deadline is inside the guard, so
   the 10 ms pump idle wait cannot land on a begin-frame. `NOPLAYOUT_CEF_PUMP_GUARD_US`
   (0 = off, 10500 = reference) and the kit variant token `+guard` (`S1A_VARIANTS` /
   `S1B_VARIANTS`, recorded as `cefPumpGuardUs`) are for a mini A/B. The 1 Hz line reports
   `pumps deferred`. Dev-box A/B (4-minute A 59.94 rows, Aqua, not isolated — builds ran on
   the box, so indicative only): guard off, 9 late begin-frames and 13 held slots; guard on,
   0 late begin-frames, but 1 and 3 held slots of a new kind (hold + skip pairs with the
   begin-frame on time and `paints = issued`): a deferred pump also defers paint delivery
   (`OnAcceleratedPaint` runs inside the pump), and a paint finishing in the last 10.5 ms of
   the slot then misses the cut-off. The mini meets D-038 without the guard; it stays off until
   a mini A/B says otherwise. **Superseded 2026-12-04 by ADR 0106:** the mini A/B (S1b run 5,
   two 10-minute D-038 rows) cleared the 15 s late begin-frames with no held slot, and the guard
   is now on by default (`+noguard` is the kit's off token).

## Consequences

- **Status of R1 at 1080p59.94 is "partial (D-038)"** (STATUS.md, this ADR): the judge
  passes A 59.94 on the mini with up to 3 attributed CEF repeats; zero remains the target
  (CEF #4311 timed begin-frames, or another fix).
- **What the 18–40 ms band is.** The band is max − min of (output timecode − paint stamp)
  over the row. A steady mode-A row sits at 1.6–2.1 ms (A 50 `tc-pacer+pin`: 2.1 ms; the
  p01–p99 band of every mode-A row is 1.58–1.6 ms). A single-frame repeat puts that frame one
  period late: +16.68 ms on one sample, and the band's maximum is that sample. 18.4 ms =
  P + the 1.7 ms jitter (A 59.94 `tc-pacer`: one repeat); 40.0 ms = 2P + jitter (A 59.94
  `tc-pacer+pin`: the two back-to-back repeats at 1668–1669, a 33 ms hold). **The band over
  the limit is the repeats measured a second way, not a separate defect**: the band between
  steps (the same statistic with the repeat frames' steps removed) is 5.0–5.5 ms, and the
  detrended and p01–p99 bands 1.6 ms. For keyed graphics it means: fill and key move together
  (key mismatch 0, both planes from one paint), the steady fill-to-air latency does not
  change, and each allowed repeat is a one-frame (16.7 ms) freeze of the graphic followed by
  a jump — a motion hitch on a crawl or an animated element, invisible on a static lower
  third. No added latency, no fill/key offset, no tear.
- **A consequence Caleb should know:** because the band includes the repeat frames, **a row
  that passes `repeats` under D-038 still fails `lagBand` (and often `stepErrors`) on the same
  events**: in run 3 both A 59.94 rows fail `lagBand` at 18.4 and 40.0 against 4.2 ms. As the
  judge stands, "partial (D-038)" is therefore `repeats` within the cap with `lagBand` still
  red for the same cause, which the report shows side by side (`lagBandMs`,
  `lagBandBetweenStepsMs`, `repeatAt`). Judging the band between steps (or the p01–p99 band)
  for the D-038 row would make the two checks agree; that is a change to the band and goes to
  Caleb, so it is not made here. A `stepErrors` of the sub-period kind (a late `rAF` stamp
  with the frame on air on time) is likewise the same stall; left as is.
- **Mode B at 59.94 is not chosen (D-038).** Its 39–40 skips are the 60→59.94 rate
  conversion: 36,444 judged slots × (1 − 59.94/60) = 36.4 declared skips (the judge's limit
  is `ceil(frames/1000) + 1` = 38), plus the 1–2 catch-up skips paired with the t+29.8 s
  holds. The declared ones are one every ~1,000 slots with `relocks 0`, `stale 0`; with the
  30 s task off the rows sit at the limit.
- Not changed: PLAN §5.5 thresholds for every other row, the default variant (ADR 0085's
  decision rule; the pin decision still waits for a run without the start-up transient), the
  settle-gate proposal (memo on the card, Caleb's call).

## Amendment 2026-12-03: D-039 and D-040 (Caleb, main d843926)

Caleb ruled the two open questions above:

- **D-039 (a): a hold and its matched catch-up are one event.** The pin (ADR 0085) holds a
  late paint one slot and catches up on the next; counting that catch-up as a skip against
  "0 skips" would fail every allowed repeat on its own catch-up. The judge now pairs them
  (`analyze::pair_events`): a hold is Δn 0 (consecutive holds extend one event); its catch-up
  is a frame within `D039_CATCH_UP_WINDOW = 4` judged frames of the last held slot whose lag
  comes back by `m ≥ 1` periods (`m = round(−Δlag / P)`, at most the slots still held). The
  catch-up has two shapes in the runs, both paired: a **Δn ≥ 2 skip** when the page kept
  painting through the hold (the output aired the newest paint and dropped the ones between:
  run 2 formats row, hold @28617, Δn 2 −16.8 ms @28618), and a **Δn 1 frame whose stamp jumps
  (held + 1) periods** when the UI thread stalled and painted nothing (run 3, hold @918, Δn 1
  −16.7 ms @920; run 2 A/B row, three holds @1632–1634, Δn 2 −51.6 ms @1635 = 3 slots back). A
  skip pairs only if it dropped no more than it caught up (`Δn − 1 ≤ m`). Everything else is
  **unpaired**: a pacer slot skip or an NDI send-path drop (Δn ≥ 2 with the lag not moving: run
  2's 2160p59.94 A @28814), a skip with no hold, an over-catch-up, a catch-up outside the
  window. On the D-038 row the `skips` check is `skipsUnpaired == 0`; `repeats` stays the held
  slot count (a three-slot hold is three against the cap); every other row keeps `skips == 0`
  or the mode-B rule. Report: `skipsPaired`, `skipsUnpaired`, `events` (first 64: `holdAt`,
  `heldSlots`, `catchUpAt` = (frame, Δn, slots back), `matched`), `eventsTotal`.
- **D-040: the D-038 row's band is judged between events.** `lagBandRule: betweenEvents` on
  that row only: the same max − min with the held frames of each **matched** event left out
  (`lagBandBetweenEventsMs`, judged as `lagBandJudgedMs`); every other row stays `wholeRow`.
  An unmatched hold, a sub-period step, a drift and `fillKeyTcMismatch` stay in; no limit
  changed. The §5.5 step rule is also unchanged: a Δn 1 stall exit is still a `stepErrors`
  count; `stepErrorsInEvents` says how many of a row's step errors sit on an event's own
  catch-up, so that question can be put with a number.
- **Re-judge of runs 2 and 3** (`scripts/rejudge-d039.py` over the committed reports; the
  between-events band is a lower bound from `lagBandBetweenStepsMs` and the non-held
  `lagWorst` frames, enough to decide every row; from this change on the kit writes the
  per-frame `frames.csv`, `NOPLAYOUT_ORACLE_FRAMES_OUT`, so later re-judges are exact):

  | row | repeats (cap) | skips paired / unpaired | events | band whole → between events (limit) | stepErrors (on catch-ups) | before → after |
  |---|---|---|---|---|---|---|
  | S1a run 3, A 59.94 `tc-pacer+pin` | 3 (6, 20-min row) | 0 / 0 | 2 matched (@918 ×1, @1668 ×2) | 40.0 → ≥ 6.6 (4.17) | 7 (2) | repeats, stepErrors, lagBand → **stepErrors, lagBand** |
  | S1a run 3, A 59.94 `tc-pacer` | 1 (6) | 0 / 0 | 1 unmatched (@117, lead-in; offset persists) | 18.4 → ≥ 16.8 (4.17) | 0 | repeats, lagBand → **lagBand** |
  | S1b run 2, 1080p59.94 A (A/B block) | 3 (3) | 1 / 0 | 1 matched (@1632 ×3) | 58.6 → ≥ 7.1 (4.17) | 17 (1) | stepErrors, lagBand, skips → **stepErrors, lagBand** |
  | S1b run 2, 1080p59.94 A (formats) | 1 (3) | 1 / 0 | 1 matched (@28617 ×1) | 24.0 → ≥ 8.4 (4.17) | 5 (0) | stepErrors, lagBand, skips, arrivalGaps → **stepErrors, lagBand, arrivalGaps** |
  | S1b run 2, 2160p59.94 A | 5 (3) | 2 / **1** | 2 matched + 1 unpaired (NDI send-path drop @28814) | 56.8 → ≥ 8.4 (4.17) | 3 (2) | 7 checks → repeats, skips, timecode, keyTimecode, stepErrors, lagBand, arrivalGaps |

  **D-039 does what it was meant to:** every skip in the two 1080p59.94 A rows is a paired
  catch-up, so `skips` clears and `repeats` (1, 3) is within the cap. **The rows still fail
  `lagBand` and `stepErrors`, now on one remaining cause: the 15 s phase-locked late paint
  stamp.** With the events out, the band is 6.6–8.4 ms against 4.17 because of single frames
  whose `rAF` stamp is 6.5–7.1 ms late and the next on time (Δn 1, −7 ms then +7 ms; A/B row at
  t+117.1, 252.1, 372.1, 417.1, 492.1 s; formats row at 402.1, 417.1, 477.1, 597.1 s; 2160p at
  357.2 s — all ≡ 12.1 s mod 15 after warm-up, the lateness the renderer logs as `pump 0 ms
  ago`, timer woke late). Each such frame is two `stepErrors` (the late stamp and the return);
  that is 16 of the A/B row's 17 (13 from the 15 s lateness, 3 the ±4.4–4.7 ms steps at
  t+27.1 s just ahead of the start-up hold) and all 5 of the formats row's. The frame itself aired in
  its slot with the right content (no repeat, no skip): the band failure is the meter reading
  CEF's timer lateness, not a visible artefact — but the same lateness, when it exceeds the
  pin's cut-off, is what makes the holds. Naming that 15 s task is what `RUN-TRACE.command`
  on the mini is for; no threshold is changed here, and whether a 7 ms late stamp with the
  frame on air on time should count against the D-038 row's band and step rule is a question
  for Caleb, put in the card memo with these numbers.
- **D-041:** the mini's planning number is 2 channels (M6-Mac's memory gate is judged at 2);
  the kit's S3 block runs 1, 2 and 4 channels with the memory sample (kit 3f92fe4).

## Amendment 2026-12-03 (later): D-042, pairing on the net lag return (Caleb, main db5ddd3)

**The case.** Trace row 2 of 2026-12-03 (240 s A 59.94 `tc-pacer+pin`, diagnosis row) has a
hold @476 and a Δn 2 catch-up @477, adjacent, with the lag return split by the frame before the
hold: −9.4 ms @475 (the paint's `rAF` stamp 9.4 ms late, the frame on air in its slot), +16.7 @476
(the late paint held once, the same stamp), −6.6 @477 (the next on-time paint, one paint
skipped). Per step, the first D-039 cut read the catch-up as `m = round(6.6 / 16.68) = 0` slots
back and called the skip unpaired; across 475–477 the lag is back within +0.7 ms, and the hold
and its catch-up are physically one event. Caleb ruled **(b): pair on the net lag return across
the event window** (D-042; memo 2026-12-03, options a/b).

**The rule** (`analyze::pair_events`, mirrored by `scripts/rejudge-d039.py`):

- An event opens at a hold (Δn 0); holds within the window extend it (`heldSlots`).
- The event is **matched at the first frame, within `D039_CATCH_UP_WINDOW = 4` judged frames of
  the last held slot, where the net lag change since before the event is within the per-frame
  tolerance** `D042_RETURN_TOLERANCE_PERIODS = 0.25` periods (P/4 = 4.17 ms at 59.94: the §5.5
  step rule's and the lag-step diagnostic's threshold). The net is the sum of every judged
  frame's Δlag from the first held slot through the frame in question (the **strict window**).
- **Lead frame (the bounded part D-042 asked for):** when the strict window does not return, the
  sum may include at most `D042_LEAD_FRAMES = 1` frame *before* the first held slot, and only a
  **late-stamped neighbour**: the immediately preceding judged frame, Δn 1, whose own lag step is
  a sub-period step (`P/4 < |Δlag| < P`), not already used by another matched event (a frame's
  step counts in at most one event). The lead frame is then an event frame (`leadAt` in the
  report) and, with the held slots, is left out of the D-040 between-events band up to the frame
  the lag is back on. A skip (Δn ≥ 2) before a hold is never a lead: the two defects stay a drop
  and an unmatched hold even when the lag is at its level again.
- A Δn ≥ 2 skip inside a matched window is **paired** only if the window's skips together
  dropped no more frames than the slots held (`Σ(Δn − 1) ≤ heldSlots`); otherwise the event is
  an over-catch-up: unmatched, its skips unpaired.
- **Nothing else is loosened.** Unpaired, and failing `skips` on the D-038 row as before: a
  skip with no hold in its window (a pacer slot skip, an NDI send-path drop, a drop before a
  hold); a window whose net return stays outside P/4 (half way back and the offset persists;
  12 ms of 16.7 back, which the first cut's per-step `round()` paired and this rule does
  not — the tolerance went from P/2 per step to P/4 net, a tightening); a catch-up outside the
  window. The §5.5 step rule is unchanged: the late stamp at 475 and the catch-up at 477 are
  both still `stepErrors` (now counted in `stepErrorsInEvents`, which lists step errors on an
  event's own frames: lead and catch-ups).
- Report: `events[].leadAt` (when used), `catchUpAt` = (frame, Δn, slots back *so far*, net
  across the window; every frame after the last held slot with its own lag step or a skip, and
  the frame the lag is back on last).

**Tests** (`tests.rs`, model shapes): `split-lead` (the 475/476/477 shape: one event, lead
@499, skip paired, band between events clean, 2 step errors both the event's own);
`split-trail` (the split on the trailing side: hold, Δn 2 to a late-stamped paint, then on time;
matched at the third frame); `drop` (a lone skip stays unpaired); `half-return` and
`short-return` (8 and 12 ms of the period back, no net return: unpaired, unmatched, `lagBand`
fails under both rules); `drop-then-hold` (the lag at its level again, but the skip is no lead:
unpaired); the D-039 shapes unchanged. On the D-038 bar the split shapes clear `repeats`,
`skips` and `lagBand` and still fail `stepErrors`. `scripts/rejudge-d039.py` gives the same
events, counts and bands as the judge on all twelve shapes from `frames.csv` (exact path, new:
`--frames-dir <kit run>` / `--report … --frames …`).

**Re-judge under D-042** (`scripts/rejudge-d039.py`, reports only; the trace rows via
`--report`): runs 2 and 3 keep every verdict and every pairing of the table above (their
catch-ups returned within P/4 per step already); `stepErrorsInEvents` rises by one where a
matched event's window holds an intermediate sub-period step that is now listed as the event's
own (run 3 A 59.94 `tc-pacer+pin` 2 → 3; run 2 1080p50 A 1 → 2; 1080p25 A 1 → 2). The trace
rows (diagnosis rows, not measurement):

| row | repeats (cap) | skips paired / unpaired | events | band whole → between events (limit) | stepErrors (on event frames) | before → after |
|---|---|---|---|---|---|---|
| trace row 1 | 0 (3) | 0 / 0 | 0 | 7.4 → 7.35 exact (4.17) | 8 (0) | stepErrors, lagBand → **stepErrors, lagBand** |
| trace row 2 | 3 (3) | 1 / 0 | 2 matched (@476 ×1 with lead @475; @1667 ×2) | 43.3 → ≥ 8.35 (4.17) | 13 (4) | stepErrors, lagBand, skips → **stepErrors, lagBand** |

The 476/477 skip is paired (`skips` clears on row 2); both rows still fail on the 15 s
phase-locked late stamps (`stepErrors`, and the band between events ≥ 8.35 / 7.35 ms against
4.17), the open question above. The kit on the mini at the time of this change (`m1-141`)
judges the first D-039 cut; its rows write `frames.csv`, so they are re-judged exactly under
D-042 offline (`--frames-dir`) and the next kit carries the rule.

## Correction 2026-12-04: decision 4 did not remove the ~30 s task (S1b run 4, trace task names)

**Decision 4 (`SegmentationPlatformFeature` off) is ineffective on CEF 156 (`156.0.8078.100`).**
Both 230 s traces of `RUN-TRACE` (kit `m1-130`, which carries the switch) ran with
`--disable-features=…,SegmentationPlatformFeature` on the browser command line — the renderer's
`chromium switches:` line and the trace's own `cr-command_line` metadata agree — and
`storage_service.cc:192 ExecuteDatabaseMaintenanceTasks` still ran on `CrBrowserMain` 10.6 /
10.9 ms at t+30.17 / 30.13 s, with the rest of the service alive around it (39
`segmentation_platform` slices per row: `ukm_database_impl.cc:InitDatabase` at t+0.06 s,
`shopping_user_model.cc:ExecuteModelWithInput` at t+5.1 s). The feature name is either gone in
this Chromium or does not gate the service. S1b run 4's D-038 row shows the cost on the mini: one
2-slot hold at launch+32.4 s inside an 11.8 ms `cef.pump()`, matched catch-up, so one D-038
event per launch, inside the cap (`S1b-receiver-pacing.md` §"Reference run 4";
`scripts/trace-tasks.py` output in `docs/spikes/results/trace-m2mini-20261203T172836Z-row*-tasks.txt`).
The `QUIET_DISABLED_FEATURES` entry stays (harmless) until the switch that does stop the service
is known — a research question, not decided here.

**Resolved 2026-12-04 (Robin, `~/OrgWork/research/2026-12-03-chromium156-segmentation-platform-disable.md`;
Chromium `156.0.8078.100` read at the tag).** The feature exists and still gates the factory
(`segmentation_platform_service_factory.cc:157`: disabled → `DummySegmentationPlatformService`,
which builds no `StorageService`, so the 30 s maintenance task is never posted). The name passed
was never the feature's name: `kSegmentationPlatformFeature` is declared with the 3-argument
`BASE_FEATURE(kSegmentationPlatformFeature, "SegmentationPlatform", …)`, so its registered name is
**`SegmentationPlatform`**, and `--disable-features` ignores an unknown name without a word.
Decision 4 is now **`SegmentationPlatform,SegmentationPlatformUkmEngine`** in
`QUIET_DISABLED_FEATURES`: the second (2-argument declaration, name = identifier minus `k`) also
stops the service's separate UKM SQLite database (`ukm_database_impl.cc:InitDatabase` at t+0.06 s
and a UI-posted cleanup task at **t+120 s**, which a first-air row reaches and the 230 s traces
show the start of). Neither flag is maintenance-only; the 30 s delay is a hard-coded constant, so
the service goes, not the task.

*Audit of the rest of the list (same tag):* `kOptimizationGuideModelExecution`, `kOptimizationHints`
(`optimization_guide_features.cc:60/98`), `kMediaRouter` (`chrome/browser/media/router/
media_router_feature.cc:47`) and ADR 0105's `kMacAppCodeSignClone`
(`chrome/browser/mac/code_sign_clone_manager.mm:513`) are all 2-argument declarations, so the
names in use are the registered ones. Only the segmentation entry was wrong. The unit test
`disabled_features_use_registered_names_not_identifiers` rejects a `kName` entry.

*Acceptance:* judged on the trace, not on the command line echoed in its metadata.
`scripts/trace-tasks.py` now counts the slices posted from `segmentation_platform/` sources on any
thread; the bar is **0** through the whole trace (no `InitDatabase`, no `shopping_user_model`, no
`storage_service.cc:192`, no UKM cleanup at t+120 s). Dev-box before/after on the same box, same
day: kit `m1-150` (old name) vs the build with the registered names — see `S1a-paint-pacing.md`
§"The ~30 s task is named" for the numbers. The mini's confirmation is the next `RUN-TRACE` or any
S1b row's `engine.log` (the renderer's `chromium switches:` line shows the new names; the stall at
launch+30 s should be gone from the row's events).

**The 15 s cadence is confirmed not to be a Chromium task, per line:** 13 of the 18 late
begin-frames in the two traced rows (every one not on the 30 s task) have nothing ≥ 1.5 ms on
any thread of any Chromium process within ±0.3 s, and each sits on a `pump took 10.00x ms` —
the pump's idle wait, as diagnosed above. In run 4 the D-038 row (10 minutes, 35,964 frames,
2 repeats in one matched event, 0 unpaired skips, 0 tc, alpha 0 errors) fails **only** on three
±4.5–7.8 ms step pairs on those late begin-frames (`stepErrors` 6, between-events band 8.28 vs
4.17); the 2160p59.94 A row fails the same two checks with no event at all. The A/B of decision
5's pump guard on the real row is the next kit run (`RUN-S1B-GUARD-AB.command`); if the guard
does not take the late stamps out, the step rule and the band for the D-038 row are Caleb's
call (the open question of the first amendment), and the row fails as written until then.

**Run 6 (kit `m1-157`, the D-038 row under the ADR 0106 defaults, 2026-12-04) sharpens the open
question:** the row meets every bar D-038/D-039/D-040/D-042 name (2 repeats in one matched event, 0
unpaired skips, 0 tc, between-events band 1.73 ms, 0 arrival gaps, alpha clean) and fails **only** on
`stepErrors` 1 = `stepErrorsInEvents` 1, the counted event's own catch-up. A catch-up out of a hold
is a §5.5 step error by construction when the lag returns in one frame (Δs − Δn·P = held·P > P/4),
whichever shape it takes (run 4's Δn 2 skip @1669, run 6's Δn 1 stamp jump @546), so with the count
as written a D-038 event fails the row through the step rule and the ≤ 3 cap is in practice met only
by 0 events. D-040 already leaves "each counted event's own step" out of the band; whether the
step-rule *count* on the D-038 row follows it (`stepErrors − stepErrorsInEvents`, every other row as
written) is put to Caleb in the card memo. Nothing is changed by this note. Numbers in
`S1b-receiver-pacing.md` §"Reference run 6".

## Amendment 2026-12-04: D-044, the step-rule count follows D-040 on the D-038 row (Caleb, main 72baa14)

**Decision (Caleb, option a of the run-6 memo).** On the D-038 first-air row a step error on a counted
event's own frames — its hold, its D-042 lead frame, its catch-up — *is* the event, already counted
against the ≤ 3 repeat cap, and is not counted again: the `stepErrors` check judges
`stepErrorsJudged = stepErrors − stepErrorsInEvents`. A step error outside every event still fails the
row. Every other row keeps the §5.5 step rule as written. **What a step error is does not change**
(|Δs − Δn·P| > P/4 on a Δn ≥ 1 frame): `stepErrors` still carries the full count, so a UI-stall exit or
a late lead stamp is still visible as a step error in every report and attribution.

**In the judge** (`analyze.rs`, dfb3ebf): `Report::step_rule` is `StepRule::OutsideEvents` on the
D-038 bar (`RepeatBar::D038FirstAir`: first air, mode A, 60000/1001, macOS arm64 judge) and
`StepRule::Written` everywhere else; `Report::step_errors_judged` is what `fail("stepErrors")` reads.
`stepErrorsInEvents` is unchanged: a *matched* event's lead frame and catch-up frames (a held slot is
Δn 0, so it is never a step error). An unmatched hold has no catch-up frames, so nothing of it is
excluded — and its row fails `skips` or `lagBand` anyway. `scripts/rejudge-d039.py` mirrors the rule
(`stepErr (on event frames) → judged` column) and agrees with the judge on all twelve model shapes.

**Tests** (`tests.rs`, `d039_d040_apply_to_the_d038_row_only`): `stall-exit` (a 2-slot UI stall, its
Δn 1 exit stamped 3P on) and the D-042 split shapes `split-lead` / `split-trail` now **pass (partial)**
on the macOS arm64 judge — `stepErrors` 1 (1) → judged 0 and 2 (2) → 0 — and still fail `stepErrors`
on every other judge; the new shape `stall-exit+late-stamp` (the same event plus one 6 ms late stamp
2,500 frames away, no hold) fails `stepErrors` everywhere, judged 2 on the D-038 bar and 3 elsewhere;
`late-stamp` (no event) is unchanged; A 50, A 60 and B 59.94 rows report `StepRule::Written` and a
stall exit's step error counts on them.

**Re-judge of runs 2–6 under D-044** (offline, `scripts/rejudge-d039.py`; runs 4–6 exactly from the
committed `frames.csv`; files `docs/spikes/results/s1b-rejudge-d044-m2mini-<stamp>.md`):

| run (kit) | D-038 row | repeats (cap 3) | skips paired / unpaired | events | stepErrors (own) → judged | band between events (4.17) | before → after |
|---|---|---|---|---|---|---|---|
| 2, `m1-115` (20261203T023049Z) | 1080p59.94 A row 1 | 3 | 1 / 0 | 1 matched | 17 (1) → 16 | ≥ 7.10 | FAIL → **FAIL** (stepErrors, lagBand) |
| 2 | 1080p59.94 A row 2 | 1 | 1 / 0 | 1 matched | 5 (0) → 5 | ≥ 8.40 | FAIL → **FAIL** (arrivalGaps, stepErrors, lagBand) |
| 2 | 2160p59.94 A | 5 | 2 / 1 | 2 matched | 3 (2) → 1 | ≥ 8.37 | FAIL → **FAIL** (tc, repeats, skips, stepErrors, lagBand) |
| 3 QUICK, `m1-130` (20261203T184853Z) | 1080p59.94 A (60 s) | 0 | 0 / 0 | 0 | 0 (0) → 0 | 3.97 exact | PASS → **PASS** |
| 4, `m1-141` (20261204T011318Z) | 1080p59.94 A row 1 (10 min) | 2 | 1 / 0 | 1 matched | 6 (1) → 5 | 8.28 exact | FAIL → **FAIL** (stepErrors, lagBand: the 15 s cadence) |
| 4 | 1080p59.94 A row 2 | 3 | 1 / 0 | 2 matched | 6 (2) → 4 | ≥ 8.47 | FAIL → **FAIL** (stepErrors, lagBand) |
| 4 | 2160p59.94 A | 0 | 0 / 0 | 0 | 3 (0) → 3 | 8.28 exact | FAIL → **FAIL** (arrivalGaps, stepErrors, lagBand) |
| 5 guard off, `m1-152` (20261204T110805Z) | 1080p59.94 A (10 min) | 0 | 0 / 0 | 0 | 6 (0) → 6 | 7.13 exact | FAIL → **FAIL** (arrivalGaps, stepErrors, lagBand) |
| 5 guard on | 1080p59.94 A (10 min) | 0 | 0 / 0 | 0 | 0 (0) → 0 | 1.72 exact | FAIL → **FAIL** (arrivalGaps only, same host) |
| **6, `m1-157` (20261204T145544Z)** | **1080p59.94 A (10 min, defaults)** | **2** | **0 / 0** | **1 matched** | **1 (1) → 0** | **1.73 exact** | **FAIL → PASS (partial, D-038)** |

Runs 2–5 keep every verdict: their D-038 rows fail on step errors *outside* events (the 15 s late
begin-frames, gone with the guard) or on the same-host `arrivalGaps` row (D-043). Run 6 is the first
10-minute D-038 row that passes outright under the rules as ruled — 2 repeats in one event, 0
unpaired skips, 0 tc, 0 tears, 0 key mismatch, band 1.73 ms between events, alpha clean, 0 arrival
gaps on the same host — **pending the second-machine arrival-gap verdict (D-043, `RUN-BENCH`
interop row)**. Every non-D-038 row in those runs is unchanged (`StepRule::Written`).
