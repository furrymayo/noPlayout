# R5: the 1080p25 A and 1080p29.97 A rows at the current code (re-review round 3)

Card t_c66e2f41, answering re-review t_6d1aa9d9 R5 (an evidence gap, not a code defect). D-050
(Caleb, 2026-12-06) disposes **1080p50 A** and the **four 2160p rows** only; it does not name
1080p25 A or 1080p29.97 A, and nothing here claims it does. This file is the documented
code/evidence equivalence rationale for those two rows. It is **not** a current-code measurement;
the measurement remains follow-up t_10d659cd's eight-row run (after this PR merges), which this
does not duplicate or replace. Neither row gates first air (D-038: 1080p59.94 A only).

## The measured rows

Kit m1-200 = `0d69a1a`, M2 mini, Aqua, `REFERENCE=1`, 2026-12-05 21:04Z
(`m2mini-20261205T210428Z-formats-*`), engine default profile (log: `rt=tc-pacer (default) pin=1
(default)`), fill-alpha, 10 minutes each:

| Row | Frames | Repeats (cap) | Skips | Step errors | Lag band (limit) | Report | Re-judged exactly from `frames.csv` (round-3 script) |
|---|---|---|---|---|---|---|---|
| 1080p25 A | 15,000 | 0 (0) | 0 | 0 | 1.7 ms (10.00) | pass, no failures, `frameRateOk`/`resolutionOk` | PASS → PASS |
| 1080p29.97 A | 17,982 | 0 (0) | 0 | 0 | 1.7 ms (8.34) | pass, no failures, `frameRateOk`/`resolutionOk` | PASS → PASS |

Both rows are judged as written in §5.5 (no D-038 exception: their rate is not 60000/1001, so the
first-air predicate is false under every version of the judge, before and after ADR 0110 and its
round-2/3 amendments). Re-judge commands: `scripts/rejudge-d039.py --report <row>-report.json
--frames <row>-frames.csv --rate 25|30000/1001 --mode A` on the committed files.

## What changed between the measured code and the PR head

`git diff 0d69a1a..HEAD` (26 commits to 76eae28, plus this card's round-3 commits), restricted to
what an S1b row executes (`scripts/m2-timing.command` → `scripts/dev-ndi-oracle-run.sh` →
`noplayout-engine` + output process + CEF renderer playing `fixtures/frame-oracle`, judged by
`noplayout-oracle receive`):

| Area | Changed? | Effect on a 25 / 29.97 A row |
|---|---|---|
| `fixtures/frame-oracle`, `web/`, every fixture | no | — |
| Output process, NDI, frames, engine crates | no | — |
| `Cargo.lock`, manifests, toolchain, xtask, CEF | no | — |
| `noplayout-core::timing_profile` | docs and tests only; `FIRST_AIR_RT_POLICY = TcPacer` and `FIRST_AIR_PIN_FRAMES = "1"` are the same constants | none: the row ran tc-pacer, pin 1, as now |
| `noplayout-proto` | hand-written `Debug` that redacts the Hello token | log text only |
| `noplayout-app` | honours a preset UI token | the app is not in the S1b path |
| `noplayout-oracle` dump CLI (`main.rs`, `dump.rs`) | row identity for the dump path | S1a only; S1b uses `receive` |
| `noplayout-oracle::receiver::judge` (round 3) | the geometry (D-038 bar) needs the rate to agree too | only the first-air bar; these rows never take it (above) |
| `tests/conformance` S7b | S7b judge | not an S1b row |
| Scripts | `m2-timing.command` results.json pin field (bash 3.2) and s7b-rejudge; comments | the measured row's report and frames are unaffected |
| **Renderer, `cef_host::PIN_SWITCHES`** | pin 1 now appends `disable-threaded-animation` besides `run-all-compositor-stages-before-draw` (ADR 0113) | **the only change that reaches the rendered frames** — see below |

### Why the added switch is inert for the frame-oracle page

`--disable-threaded-animation` makes Chromium run CSS animations, transitions and Web Animations on
Blink's main thread instead of the compositor thread (ADR 0113; build-Mac CDP sampling in
`d049/`). The frame-oracle graphic (`fixtures/frame-oracle/graphic.mjs`) has none: it draws every
patch, the ramp and the moving box into a 2D `<canvas>` from its own `requestAnimationFrame`
callback, with a static inline style and no `animate()`, `@keyframes`, `transition`, `transform`
or `will-change` anywhere in the fixture. With no animation registered, there is nothing for the
compositor thread to own, so the switch changes no work on this page; the first switch, which does
drive the frame schedule, is unchanged.

## The empirical cross-check, and its limit

The same switch set is measured at 59.94 on the current code: the two-mini D-043 row on kit m1-212
= 5a39b17 (pin 1 with ADR 0113) passed the D-038 bar with one matched event (one late paint, a
2-slot hold, 2 repeats, cap 3), band between events 1.72 ms, against D-043 run 3 on pin 1 without
the switch (0 repeats). Single late paints appear on both sides of the change across the D-038
history (STATUS: kit m1-157 run 6, 2026-12-04, before ADR 0113, 2 repeats in one matched event), so that row does not show a
regression attributable to the switch; but one 10-minute row cannot prove the absence of one, and
the 25 / 29.97 rows have a cap of **0** repeats, so one late paint would fail them. That is the
residual risk of this disposition, stated plainly.

## Disposition

- **1080p25 A and 1080p29.97 A: pass carried forward by code equivalence** for this PR's M2
  evidence: the measured pass (0 repeats, 0 skips, 1.7 ms band) stands for the current head because
  the only change reaching their frames is inert for the page they render. This is a rationale, not
  a fresh measurement, and it is labelled so wherever the rows are cited.
- **Not** covered by D-050, and not a claim about 1080p50 A or 2160p (D-050 stands).
- The measurement at the current default stays with t_10d659cd's eight-row run; if that run fails
  either row, the row is failed and this rationale is withdrawn, not argued.
- Caleb may instead rule these two rows under PLAN §6.1 (e.g. *not passed until t_10d659cd*); that
  ruling would supersede this file.

Not hardware timing evidence beyond the committed kit m1-200 rows; no mini was used by this card.
