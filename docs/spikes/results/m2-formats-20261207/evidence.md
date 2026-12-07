# D-050 follow-up (t_10d659cd): unit and local evidence, 2026-12-07

Branch `m2/formats` off main `bbccb85`. Paths redacted to `<path>` (ADR 0112).

## 1080p50 A — attribution (kit m1-200 engine logs, 2026-12-05)

`paint margin min` from the engine's 1 Hz pacer line, median over the row's seconds:

| Row | Lead | Overhang past one period | Margin p50 | Held slots / late paints | Verdict |
|---|---|---|---|---|---|
| 1080p59.94 A | 1.25 P = 20.85 ms | 4.17 ms | 14.05 ms | 0 | pass |
| 1080p50 A | 1.25 P = 25.00 ms | 5.00 ms | 0.02 ms | 4015 / 4015 | fail (3986 events) |
| 1080p29.97 A | 1.25 P = 41.71 ms | 8.34 ms | 1.93 ms (one window early) | 0 | pass |
| 1080p25 A | 1.25 P = 50.00 ms | 10.00 ms | 3.99 ms (one window early) | 0 | pass |

Mechanism and decision: ADR 0114. The pump guard (ADR 0106) is unchanged.

## UHD — root cause (local paint-dump, `scripts/dev-oracle-run.sh A 300`, `NOPLAYOUT_SIZE=3840x2160`)

Before (main `bbccb85`): 780 frames judged, **780 unreadable, 11 700 ramp errors**. A temporary page
probe (reverted, never committed) logged the window at 3840×2160 and the graphic's slot at 1920×1080.
The cause was `renderCharacteristics` hard-coded to 1920×1080 at 59.94 in `ChannelState`. ADR 0111
amendment.

After (this branch), 780 frames each:

| Size | Rate | Unreadable | Ramp errors |
|---|---|---|---|
| 3840×2160 | 60000/1001 | 0 | 0 |
| 3840×2160 | 50/1 | 0 | 0 |
| 1920×1080 | 60000/1001 | 0 | 0 |
| 1920×1080 | 50/1 | 0 | 0 |

These local runs judge decoding only. Their repeat counts come from a shared, headless build Mac under
parallel cargo load, where timers coalesce (AGENTS.md), so they say nothing about timing. Timing is
judged on the mini by `RUN-FORMATS.command`. Engine log on the 50 Hz runs:
`begin-frame lead 1.2085 periods (24170833 ns, default: one period + 4.17 ms)`.

## Unit tests, RED (old defaults, stubs compiled) → GREEN

```
running 3 tests
test program::tests::begin_frame_lead_knob_defaults_scales_and_rejects_junk ... ok
test program::tests::default_lead_keeps_the_5994_geometry_at_every_rate ... FAILED
test hostbus::tests::load_render_characteristics_follow_the_channel_format ... FAILED
---- program::tests::default_lead_keeps_the_5994_geometry_at_every_rate stdout ----
assertion `left == right` failed: 50/1
  left: 25000000
 right: 24170833
---- hostbus::tests::load_render_characteristics_follow_the_channel_format stdout ----
assertion `left == right` failed: 1920x1080 at 50/1
  left: Object {"frameRate": Number(59.94005994005994), "resolution": Object {"height": Number(1080), "width": Number(1920)}}
 right: Object {"frameRate": Number(50.0), "resolution": Object {"height": Number(1080), "width": Number(1920)}}
test result: FAILED. 1 passed; 2 failed
```

```
running 3 tests
test program::tests::default_lead_keeps_the_5994_geometry_at_every_rate ... ok
test program::tests::begin_frame_lead_knob_defaults_scales_and_rejects_junk ... ok
test hostbus::tests::load_render_characteristics_follow_the_channel_format ... ok
test result: ok. 3 passed; 0 failed
```

Oracle at both sizes (pattern unchanged; characterization plus the 12-05 page as a negative control):

```
test tests::pattern_decodes_at_both_sizes_and_a_half_scale_page_never_reads ... ok
```

## Eight-format run on the M2 mini (`RUN-FORMATS.command`), 2026-12-07

Kit `m1-241-gacd1681` (this branch at acd1681), results folder `<host>-20261207T120135Z`, Aqua session,
pin 1, engine default profile (`rt=tc-pacer (default) pin=1 (default)`), alpha references at both
sizes, ten-minute rows. **noComms running throughout** (D-053; every row's `coLoad` shows `nocommsd`
up at start and end). Machine: Mac14,3 (M2, 8 GB), macOS 27.2.1, NDI 6.3.2.0. Bench timer: preciseWait
p95 0.002 ms. Raw files here, redacted (ADR 0112): `formats-m2mini-20261207T120135Z-results.json.gz`,
`-log.txt`, the 1080p59.94 and 2160p29.97 rows' `engine.log.gz` / `frames.csv.gz` / `receiver.log`,
`-attribution.txt.gz` (`scripts/s1a-attribute.py` over every row) and `-1080p59.94-rejudge.md`.

| Row | Verdict | Failures | Repeats (cap) | Events | Unpaired skips | tc | Step (judged) | Band judged / whole ms (limit) | Arrival gaps (max ms) | Pacer paint margin p50 | Load avg start→end |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 1080p59.94 | **FAIL** | repeats | **4 (3)**, D-038 bar | 2 | 0 | 0 | 0 | 1.70 / 35.0 (4.17) | 0 (22.1) | 13.99 ms | 1.77→2.31 |
| 1080p50 | **PASS** | — | 0 (0) | 0 | 0 | 0 | 0 | 1.60 / 1.60 (5.00) | 0 (22.1) | 17.19 ms | 2.31→2.57 |
| 1080p29.97 | **PASS** | — | 0 (0) | 0 | 0 | 0 | 0 | 1.70 / 1.70 (8.34) | 0 (34.6) | 30.67 ms | 2.57→2.19 |
| 1080p25 | **PASS** | — | 0 (0) | 0 | 0 | 0 | 0 | 1.60 / 1.60 (10.00) | 0 (41.6) | 37.36 ms | 2.19→1.33 |
| 2160p59.94 | **FAIL** | repeats, tc, keyTc, step, sourcePeriod, lagBand, skips, arrivalGaps | 10 851 (0) | 9 998 | 13 | 289 | 11 115 | 51.6 / 51.6 (4.17) | 32 (52.9) | 10.40 ms | 1.33→5.66 |
| 2160p50 | **FAIL** | repeats, tc, keyTc, step, lagBand, skips, arrivalGaps | 418 (0) | 397 | 72 | 1 | 157 | 61.6 / 61.6 (5.00) | 2 (41.9) | 8.95 ms | 5.66→6.58 |
| 2160p29.97 | **FAIL** | repeats, tc, keyTc, step, lagBand, skips, arrivalGaps | 4 (0) | 4 | 42 | 45 | 4 | 35.0 / 35.0 (8.34) | 18 (108.9) | 23.68 ms | 6.58→4.24 |
| 2160p25 | **PASS** | — | 0 (0) | 0 | 0 | 0 | 0 | 1.60 / 1.60 (10.00) | 0 (45.5) | 30.06 ms | 4.24→3.08 |

Every row received its requested geometry (1920x1080 or 3840x2160) and rate; no row is `invalid`. The
UHD oracle decodes on the wire at 3840×2160 in all four UHD rows (0 unreadable, 0 ramp errors each;
12-05 they received nothing), so every UHD verdict below is a real measurement.

### 1080p50 A: fixed (ADR 0114)

12-05 (kit m1-200, lead 1.25 P = P + 5.00 ms at 50 Hz): paint margin p50 **0.02 ms**, 4 015 held, 3 986
events. This run (lead P + 4.17 ms = 1.2085 P, `beginFrameLead` recorded per row): margin p50 **17.19 ms**,
0 held, 0 events, band 1.60 ms. 29.97 and 25 now sit in the right window too (30.67 / 37.36 ms; 12-05 they
passed one window early at 1.93 / 3.99 ms). 59.94 is unchanged by construction (lead 20 854 166 ns in the
row's engine log, margin p50 13.99 ms against 14.05 ms on 12-05).

### 1080p29.97 and 1080p25: fresh passes

Both pass as written (cap 0) on this branch's code with noComms running. These measurements replace the
carry-forward by code equivalence that D-051 kept from PR #13.

### 1080p59.94 A (first-air row): FAIL by one frame, two Chromium 2-slot stalls

**The D-038 exception was applied; this is not an identity regression.** The receiver's report carries
`repeatBar: d038FirstAir`, `repeatCap: 3`, `stepRule: outsideEvents` (step errors judged 0 of 2) and
`lagBandRule: betweenEvents` (band judged 1.70 ms of a whole-row 35.0). The row's identity agrees
everywhere (requested = received 1920x1080, rate 60000/1001, `resolutionOk`/`frameRateOk` true, label
`1080p59.94`, mode A). The offline judge agrees: `rejudge-d039.py --report … --frames …` gives cap 3, events
2 matched, band 1.70 exact, step 2 → 0, `repeats → repeats`, FAIL → FAIL. The row has no top-level `d038`
key (the kit never wrote one), so a reader looking for that key gets `None`. The only failure is
`repeats` 4 > 3: D-046 (A1) counts frames, and each event is a 2-slot hold.

**Both events are the Chromium 2-slot stall** (`cef-paint-miss`), the species already seen in run 6,
D-043 run 2, run 7's `+lead125` row, the 12-06 pin-1 D-043 row and the 12-07 pump A/B hint-off row:

| Event | Judged frame / t+ | Output | Renderer that second |
|---|---|---|---|
| 1 | 544–545, t+11.1 s | `late paint: slot 822 held x2`, next paint **+17.72 ms** after the cut-off, 0 superseded | begin-frames on time (late max 0.52 ms), no `late begin-frame` line |
| 2 | 12223–12224, t+205.9 s | `late paint: slot 12501 held x2`, next paint **+19.16 ms** after the cut-off, 0 superseded | begin-frames on time (late max 1.53 ms), no `late begin-frame` line |

Each catch-up stamp jumps 3 periods (no rAF ran through the hold), no guard deferral within 1.5 s of
either (not the ADR 0106 cliff), pacer late max ≤ 3 µs (not a late pacer wake), 0 unpaired skips,
0 timecode errors. Both seconds also show the active renderer's ~10.0 ms pump spin (`pump max` 10 018 /
10 002 µs), but that spin is in 32.7 % of this row's steady seconds, so two hits is not a link
(~1 in 9 by chance). This kit predates the ADR 0132 trigger lines (PR #14), so the pump's trigger is not
in this log.

**One-off or pattern:** a pattern at a steady rate. Kept 10-minute 1080p59.94 A rows at pin 1 on the M2
from run 5 on (the rows the S1b doc's earlier tally counts, plus the later ones: run 5 ×2, run 6, run 7 ×2, D-043 runs 2 and 3, the 12-06
pin-1 D-043 row, the 12-07 pump A/B ×2, this row): **8 such stalls in 110 minutes**, about 0.73 per
10 minutes. At that rate a 10-minute row draws two or more (4+ frames, over the cap) about 17 % of the
time. Observed: 2 of 11 rows. With noComms running: 3 in 30 minutes; without: 5 in 80 minutes. That
difference is not distinguishable from chance on this sample. Co-load on this row was light (load average
1.8–2.3 on 8 cores; nocommsd used 27 s of CPU in the 10 minutes).

59.94 behaviour is unchanged by this branch: ADR 0114 keeps the 59.94 lead to the nanosecond, and the
ADR 0111 amendment tells a 1080p59.94 channel's graphic exactly what the old hard-coded value told it.

### 2160p (UHD) on the 8 GB M2: 25 passes, 29.97 marginal, 50 and 59.94 over capacity

- **2160p59.94:** the renderer paints 39–45 frames per second against 59.94 slots; 11 175 slots held,
  826 blocked NDI submits, source period 17.4 ms (not ok). Throughput, not timing.
- **2160p50:** 44–52 paints per second against 50; 433 held, 284 superseded, 72 unpaired skips, band
  61.6 ms. At the edge of throughput.
- **2160p29.97:** clean for its first ~530 s, then two windows (t+532–540 s and t+570–595 s) where the
  output's time-constraint pacer thread woke **28–51 ms late** (a host-level scheduling stall, not the
  renderer: no late begin-frames, renderer late max 3.2 ms), 54 slots skipped, and the receiver saw 18
  arrival gaps up to 108.9 ms. The cause of the host stall is not in the logs (no memory-pressure counters
  are recorded); candidates are memory pressure on 8 GB with two 4K renderers plus NDI, and co-load.
- **2160p25:** pass as written.

Mode B would not rescue 50/59.94: it changes which painted frame airs, not how many Chromium paints.

## Dispositions: D-055 (Caleb, 2026-12-07, "Q1c / Q2 a")

- **1080p59.94 A (first air):** keeps its *partial pass* from the two-mini D-043 passes. This row's
  FAIL (4 repeats in 2 Chromium 2-slot stalls, cap 3) and the stall rate above (≈0.73 per 10 min,
  ≈17 % of 10-minute rows over the cap; observed 2 of 11) are recorded in STATUS (R1, R5). Revisit at
  the next CEF bump. No stall-trace card now, no threshold change.
- **UHD on macOS arm64:** 2160p25 A is supported on M2-class (8 GB) hardware. 2160p29.97/50/59.94 A
  need bigger hardware: not passed on M2-class, still in the format list, unexercised on larger
  hardware (PLAN §6.1 R3, ADR 0111 result paragraph).
- **D-051** (1080p25/29.97 carry-forward) is superseded by this run's fresh passes.
