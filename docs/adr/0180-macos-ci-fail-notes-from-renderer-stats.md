# 0180. macOS CI conformance FAILs carry the renderer's measured rate for that case

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-14
- **Deciders:** Caleb (D-065, "label"), franky (card t_19b58d5e; diagnosis card t_894015c0)
- **Backfilled:** no
- **Related:** D-027 (macOS conformance informational; the M2-mini S7a run is the macOS gate),
  ADR 0071 (a punctual pacer only exposes a renderer that can't keep up), ADR 0076 (the
  informational conformance step and its kept logs), ADR 0132 (the `NOPLAYOUT_RENDERER_STATS`
  stats + pump-triggers pair, one write(2)), ADR 0176 (CI triggers), PLAN §8.1

## Context

The hosted macOS runners can't render our CEF pages in real time. Measured on main and on a probe
branch (t_894015c0): the active renderer manages about 7 paints/s on arm64 and 9 on x64, its frame
clock issues 17–25 begin-frames/s against the channel's 59.94, and the runner's timers wake about
120 ms late. K2g ("paints stopped reaching the ring") is built to catch exactly that, so the
supervisor recovers correctly and the harness sees recoveries it did not inject. Linux CI on the
same harness: 59.9 begin-frames/s, timers well under 1 ms late, 0 FAILs in 51 main runs.

The macOS conformance steps are informational (D-027), so the FAILs don't gate, but each red lane
invited the same diagnosis again, and nothing in the job told a reader whether a given FAIL was
this starvation or something new.

## Options considered

1. **Label each macOS FAIL with the renderer's own measurement for that case** (chosen, D-065).
2. **A self-hosted Apple Silicon runner with a real GPU** running the full harness. Declined by
   Caleb: the M2/M4 kit runs stay the real-hardware gate (D-027).
3. **Drop conformance from the hosted macOS lanes.** Loses the pin step's and the recovery paths'
   functional signal; row exclusion.
4. **Loosen the K2g budget or the clock window on CI.** Tunes the detector against air hardware;
   rejected in D-027.

## Decision

- **report.json rows carry their wall-clock window.** Every row in `results` gains
  `windowUtcMs: [from, to]` (UTC ms, the clock the renderer stamps its stats lines with). Cases run
  one after another, so a row's window starts where the previous row's ended (the first starts at
  the harness's start). S7a's CI cases print their rows in one burst after all of them ran, so
  `s7a::cases::ci` stamps each case's own run window into its `info.windowUtcMs` and the row takes
  that one. No verdict, row, tolerance, budget or clock window changes.
- **`scripts/ci-conformance-notes.py`** (Python stdlib) reads `target/conformance/report.json` and
  the kept engine logs (`NOPLAYOUT_RENDERER_STATS=1` and `NOPLAYOUT_CONFORMANCE_KEEP_LOGS=1`, both
  already set in CI). For each FAIL row it takes the active renderer's 1 Hz `stats` + `pump
  triggers` pairs inside the row's window, from every engine log, and reports:
  - the frame clock: begin-frames issued per second (median), against the channel's rate from the
    engine's `channel format … rate="N/D"` line;
  - paints per second (median);
  - timer lateness: the seconds whose `late max` was 50 ms or more, and the median;
  - harness host stalls in the window (`logs/host-stalls.log`).

  A rate sample is two consecutive lines of the same renderer process on one slot, both `active`,
  0.5–5 s apart, with counters that did not go down. The stats lines carry no process identity
  and a replacement's counters can catch up with the dead process's, so every renderer launch in
  the log (the engine's `launched kind="renderer"` line, or the renderer's own `channel … slot …
  up on CEF` line, matched by its prefix because other processes' writes can land inside it)
  ends every slot's history: a renderer on another slot loses one sample, never gains a wrong
  one. A counter drop is still treated as a new renderer too.
  Each stats line reports the second since that renderer's previous line (a renderer's first
  line: the 1 s before it). A second counts for a case only when all of it lies inside the
  case's window, so a second straddling two cases counts for neither and no second counts for
  two adjacent cases; a host stall counts for the case it ended in.
- **The verdict is the frame clock alone.** A median below 90 % of the channel rate reads
  "renderer under real-time rate in this case: …; K2g and recoveries are expected on this runner".
  Otherwise the note reads "renderer kept real time in this case (…): not explained by runner
  starvation", so a real regression on macOS is not waved through. The paint rate is reported but
  not judged: a page with nothing moving paints about 10 times a second on healthy hardware too
  (the paint probe). Fewer than 2 rate samples, a log with no channel rate, or a row with no window
  gives no verdict and says why.
- **CI:** on the macOS lanes only, the informational result step and the pin result step append the
  notes to the job summary when their conformance step did not succeed. Each FAIL stays listed as
  **FAIL**. A notes-script error is reported in the summary and never fails the step.

## Consequences

- A red macOS informational lane says, per FAIL, whether the renderer was starved while that case
  ran, from the renderer's own counters. Main's 2026-12-14 arm64 run, re-read this way: 18.2 of
  59.94 begin-frames/s, 7 paints/s, timer late in 1,275 of 1,277 seconds.
- The note is information, not a gate or a waiver: the D-027 mini gate and the M2/M4 kit runs stay
  the macOS acceptance, and nothing here can turn a FAIL into a pass.
- The script depends on the stats/trigger line formats and the `channel format` line; its tests
  format the renderer's actual Rust literal and check the engine's tracing call, so a format change
  breaks the Linux lane's `scripts/tests` run rather than silently emptying the notes.
- `s7a --cases` output (the mini kit's S7a series) also gains `info.windowUtcMs`; nothing reads it
  there.
- Reversible: drop the two `ci.yml` calls; the report field is additive.
