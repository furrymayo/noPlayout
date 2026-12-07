# 0132. Pump triggers and spins on the 1 Hz line; CEF's pump hint rounded up behind a knob (Robin's fix 2), off until the mini A/B

- **Status:** proposed (accepted when Caleb approves the PR). The instrumentation is unconditional
  (stats on); the round-up knob ships **off**, and the M2-mini A/B (`RUN-PUMP-HINT-AB.command`, S1b
  reference run 8, 2026-12-07) found nothing for it to act on, so the proposed default stays **off**
- **Date:** 2026-12-07
- **Deciders:** franky (card t_07a40c9c), from Robin's research (card t_2151b1d8); Caleb approves or declines
- **Related:** ADR 0106 (the pump guard, on by default; unchanged), ADR 0107 (begin-frame lead 1.25,
  D-047; unchanged), ADR 0102 (renderer stats lines, the 20-per-second line budget), ADR 0085 (the
  begin-frame thread), S1b doc "Reference run 7"; Robin's report
  `~/OrgWork/research/2026-12-05-cef-external-pump-10ms-hold.md` (outside the repo)

## Context

Robin's report (2026-12-05) traced the ~10.00 ms UI-thread hold to CEF itself:
`MessagePumpExternal::Run` (CEF 156.0.31, `libcef/browser/browser_message_loop.cc`) only leaves on its
0.01 s time slice, and its `Quit()` is a no-op, so a `CefDoMessageLoopWork()` that goes idle with a
Chromium delayed task due inside the slice (or nothing queued) busy-spins until 10 ms have passed. No
setting or switch turns it off. ADR 0106's 10.5 ms guard and ADR 0107's 1.25-period lead are the
workaround and stay as they are; retiring either needs Robin's fix 3 (CEF honours `Quit()`, upstream or
a CEF build) or fix 4, both out of scope here.

Robin's fix 2 is host-only: CEF's `OnScheduleMessagePumpWork(delay_ms)` passes
`delta.InMilliseconds()` (truncated), so a pump at `now + delay_ms` usually starts before the delayed
task is ripe, goes idle with it due inside the slice, and spins. Pumping at `delay_ms + 1` should let
the task run on the pump it asked for. Robin's prediction: most 10 ms pumps come from positive hints
today; fallback- and immediate-triggered pumps keep some. She asked for the measurement first.

## Decision

1. **Every pump carries its trigger** (`PumpTrigger`): `hint+` (CEF hint > 0 ms), `hint0` (hint ≤ 0:
   "now"), `fallback` (nobody asked: `PUMP_FALLBACK` 33 ms after the last pump, and the first pump),
   `probe` (the E-057 paint probe). The pending pump is a `PumpPlan`; the earliest request owns it, as
   the old `next_pump.min(at)` did, and a guard deferral (ADR 0106) moves the pump later but keeps its
   trigger, so a spin is charged to whoever asked for the pump.
2. **A spin is a pump of 9.9 ms or more** (`PUMP_SPIN_MIN`). On the mini `pump max` is bimodal (under
   2 ms, or 10.000 ms and up; nothing between 2 and 9.9 ms in 1,203 seconds of run 7), so the threshold
   separates the two without tuning.
3. **With `NOPLAYOUT_RENDERER_STATS` on**, each renderer adds, in the same write(2) as its `stats:`
   line, a line `pump triggers (<slot> <active|standby>): hint+ P/S, hint0 P/S, fallback P/S, probe P/S
   (...), hint round-up on|off, spin lines suppressed N` (cumulative pumps/spins since the renderer
   started), and one `pump spin (<slot>): took N us, trigger T (hint M ms, started ±X us after asked+M
   ms), deferred D us by the guard` line per spin, under its own 20-per-second budget (the late-line
   budget, ADR 0102, is now a shared `LineBudget`). The `hint` detail says how late or early the spun
   pump started against what CEF asked for: the direct test of the truncation argument.
4. **The round-up**: at the `Wake::Pump(ms)` arm, a hint `ms > 0` schedules the pump at `now + ms + 1`
   when `NOPLAYOUT_CEF_PUMP_HINT_ROUND_UP=1`; `0` or unset (`PUMP_HINT_ROUND_UP = false`) keeps
   `now + ms`. `ms ≤ 0` is "now" either way. Any other value is ignored with a note. The renderer logs
   the knob at start next to the guard's line.
5. **Kit**: `m2-timing.command` takes `+hintceil` / `+nohintceil` (exports the knob as 1 / 0; neither
   token leaves it unset) and records `cefPumpHintRoundUp` per S1b row. `RUN-PUMP-HINT-AB.command` runs
   the D-038 row (1080p59.94 A, 10 min) at `tc-pacer+pin+nohintceil` then `tc-pacer+pin+hintceil`,
   guard and lead at their defaults (~25 min). `scripts/pump-triggers.py <results folder>` reports
   spins per minute by trigger (active renderer, after a 30 s settle), the share of seconds holding a
   spin (Robin's 23 % metric), the hint histogram of spun `hint+` pumps and the D-038 row metrics.
6. **What the A/B decides** (Caleb, on the mini numbers):
   - round-up default **on** only if `hint+` spins are a material share of all spins on the OFF row and
     the ON row cuts them without a D-038 regression (repeats, step errors, lag band, arrival gaps);
   - if `hint+` pumps are rare or absent on the mini (see the dev-box note below), fix 2 has nothing to
     act on: the knob stays off (or is removed in a later change) and the instrumentation stays, as the
     baseline for fix 3;
   - whatever the result, ADR 0106's guard and ADR 0107's lead do not change here. If the spin
     breakdown shows the guard window could shrink, that is a separate proposal for Caleb.

## Exploratory dev-box observation (not evidence)

Dev box (Mac Studio, gateway shell, so timer-coalesced; the dump-path `dev-oracle-run.sh` at
1080p59.94 A, two ~1-minute runs, knob off then on, kit `t_07a40c9c` working tree, 2026-12-07). The
judge's results there are meaningless (source period 58 ms against 16.7). The trigger counts are
plain counts:

| run | renderer | hint+ pumps/spins | hint0 | fallback | probe |
|---|---|---|---|---|---|
| off | a (active) | 0/0 | 2811/14 | 88/3 | 17/0 |
| off | b (standby) | 0/0 | 2409/4 | 1030/13 | 8/0 |
| on | a (active) | 0/0 | 1606/8 | 57/1 | 17/0 |
| on | b (standby) | 0/0 | 1386/8 | 517/5 | 1/0 |

**CEF sent no positive hint at all** in ~9,950 pumps; every spin (56 in the two runs) followed a "now"
request (34; those the guard did not defer mostly started 3–9 µs after CEF asked) or the 33 ms
fallback (22). If the mini
agrees, Robin's prediction does not hold on this CEF build and fix 2 cannot help. The likely reason,
inferred and not verified in source: `ScheduleDelayedWork` only reaches the host when a delayed task is
posted while the pump's `Run` is not executing, and in this mode almost all UI-thread work runs inside
`CefDoMessageLoopWork`. Inside `Run` the delayed task is the one the spin waits out, and nothing tells
the host about it when `Run` returns. That is exactly the gap fix 3's exit-time
`OnScheduleMessagePumpWork(ceil ms)` would close. The mini run decides; this note only explains why
the knob ships off.

## M2-mini A/B result (2026-12-07, S1b reference run 8)

`RUN-PUMP-HINT-AB.command`, kit m1-234-g7152468, Aqua, noComms running alongside (D-053), the D-038
row twice with guard 10.5 ms, lead 1.25 and pin 1; `results/pump-triggers-m2mini-20261207T110213Z.md`,
full write-up in the S1b doc.

| row | `hint+` pumps / spins | spins/min, active (all = `hint0`) | seconds holding a spin | D-038 judge |
|---|---|---|---|---|
| round-up off | **0 / 0** | 32.1 | 36.7 % | pass (partial): 2 repeats, one Chromium 2-slot stall (`cef-paint-miss`), band 0.73 ms, arrival gaps 0 |
| round-up on | **0 / 0** | 31.9 | 36.4 % | pass: 0 repeats, band 1.72 ms, arrival gaps 0 |

- **CEF sent no positive hint on the mini either** (≈170,000 active pumps per row, plus the standby's).
  The round-up never ran, so the two rows had the same pump schedule; the differences between them are
  run-to-run noise, and the off row's event is the Chromium stall species, not the pump.
- Every steady-window spin on the active renderer followed a "now" request and lasted 10.0–10.1 ms;
  ~95 % started a few µs after CEF asked, not deferred by the guard. Only fix 3 (inside CEF) reaches
  them.
- **Decision 6 outcome:** second branch. The knob's default stays **off**. It stays in the tree, inert,
  so the A/B can be repeated in one double-click after a CEF bump (a later CEF may send positive hints);
  removing it is a separate change if Caleb prefers. The trigger instrumentation stays as fix 3's
  baseline.
- **Guard (ADR 0106):** the spin is a fixed 10.0 ms, so the 10.5 ms guard has ~0.4 ms of headroom; the
  data gives no case for shrinking it, and no proposal is made. ADR 0106 and 0107 are unchanged.
- noComms load did not change the spin rate measurably (share of stats-seconds with a spin, both
  renderers: 21.0–21.6 % here vs 17.7–22.5 % in five rows before D-053).

## Consequences

- With stats on, the stderr volume per renderer grows by one line per second plus at most 20 spin
  lines per second (a few per minute observed). Stats off (production default): no new output, and
  the per-pump cost is a counter increment.
- The pump schedule is unchanged with the knob off: `PumpPlan::request` keeps the earliest time, the
  guard deferral, the fallback and the probe exactly as before; only the trigger is remembered.
- The `pump triggers` line gives fix 3 (if Caleb takes it upstream) its before/after baseline.

## Rollback

Unset or `0` is today's schedule. To remove: revert this ADR's commit; the kit tokens are inert
without the renderer side.
