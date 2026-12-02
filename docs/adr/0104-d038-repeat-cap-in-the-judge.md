# 0104. D-038 in the judge: the first-air repeat cap for mode A at 59.94 on macOS arm64; every repeat attributed to CEF; the 30 s task off; the pump guard (off)

- **Status:** proposed (accepted when Caleb approves the PR); the bar itself is Caleb's D-038
  (main 17192d6, "cap 3, keep zero")
- **Date:** 2026-12-02
- **Deciders:** Franky (t_39294c1e); the bar is Caleb's (D-038)
- **Related:** PLAN.md §5.5, §5.6, §6.1 (R1); `docs/01-decisions.md` D-038, D-036; ADR 0085,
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
4. **`SegmentationPlatformFeature` off** in the browser process (ADR 0102 list).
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
   a mini A/B says otherwise.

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
