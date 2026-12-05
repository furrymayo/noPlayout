# 0107. The renderer's begin-frame lead becomes 1.25 periods (proposed): the pump guard's paint cliff lands before the cut-off

- **Status:** proposed — **Caleb decides**; the code default stays 1.0 until he approves (the kit runs
  1.25 through `+lead125` / `RUN-D043-SENDER-LEAD125.command` meanwhile)
- **Date:** 2026-12-05
- **Deciders:** franky (card t_39294c1e), on Rayleigh's ask after S1b run 7 (`RUN-LEAD-AB`); Caleb approves or declines
- **Related:** ADR 0106 (the pump guard on by default; amendment 2026-12-05 named the cliff and made the lead a kit knob), ADR 0104 (D-038 in the judge), ADR 0085 (paint-to-slot pinning, the begin-frame thread), PLAN §5.2 ("one frame to start; S1 tunes it"), D-046 (the cap counts frames; run order), S1b doc "Reference run 7" and "D-043 run 2", `scripts/kit/RUN-LEAD-AB.command`, `RUN-D043-SENDER-LEAD125.command`

## Context

Mode A's renderer issues slot k's begin-frame on its own thread at `T_k − lead` (ADR 0085; lead = one
period since PLAN §5.2) and delivers the painted frame to the output inside a `cef.pump()`
(`CefDoMessageLoopWork`; `OnAcceleratedPaint` runs there) that CEF requests when the paint is ready. The
output airs the latest paint published before its cut-off, 1 ms before `T_k`. ADR 0106's guard defers any
pump requested within 10.5 ms of the *next* begin-frame to that begin-frame + 0.5 ms, because on macOS a
pump that starts with nothing to deliver holds the UI thread for ~10.00 ms and would issue the begin-frame
late (the 15 s wobble: 6 step errors and a 7.13 ms lag band in run 5's guard-off row).

With lead 1.0 the next begin-frame is at `T_k` itself, so the guard window `[T_k − 10.5, T_k]` contains
the cut-off `T_k − 1`. A paint whose pump request lands in that window is delivered at `T_k + 0.5 + ~1.2`
= **+2.7 ms after the cut-off**: one slot held, the next paint supersedes it (a hold + Δn 2 skip pair).
The request lands there when the paint is ready ≥ ~6.2 ms after its begin-frame; the mini's paints take
~5–6.4 ms, so the per-second worst paint sits 0–1.4 ms inside the edge all row long (`paint margin min`
8.32–11.01 ms, median 9.72, over 567 seconds; 8.32 = 10.5 − 1 − 1.2 is the edge) and the tail past it
falls off a cliff — nothing between "8.3 ms early" and "2.7 ms late".

**Run 7 read it directly** (kit m1-178, the renderer's `deferred pump carried N paint(s): deferred X us
by the guard, pump took Y us` line from ADR 0106's amendment). Default-lead row: 2 repeats, both with a
carried line in the event's second whose deferral is the whole guard (**11,029 / 10,670 µs**) and a short
pump (1,186 / 1,127 µs), and a `late paint:` of **+2.70 / +2.63 ms** — the predicted 1 + 0.5 + 1.2. The
row passed the D-038 bar as frames (2 of 3, D-046) with both frames spent on the guard. D-043 run 2 had the
same two (+2.48 / +2.56 ms); runs 5 and 6 had none. About one cliff frame per 10-minute row on average,
with a high variance, out of a 3-frame budget: the row's pass is a coin toss on our own geometry.

`+lead125` row: the cliff is gone. An edge deferral at t+60.0 s (**11,661 µs**, pump 1,032 µs) carried its
paint with **no hold and no `late paint:`**, because the next begin-frame is at `T_k − 4.17 ms` and the
deferred paint publishes at ≈ `T_k − 2.6 ms`, 1.6 ms before the cut-off. The per-second worst margin moved
by exactly 0.25 P (median 9.72 → 13.91 ms). The lead does not change how often the edge is hit (begin-frame
to next begin-frame is one period whatever the lead; 14 vs 23 carried lines), only where the deferred paint
lands. That row failed `repeats` 4 of 3 on two Chromium 2-slot stalls (+19.6 / +18.6 ms, 58 paints for 60
begin-frames, no rAF through the hold, no carried line near either) — the species run 6 and D-043 run 2
also had on the default lead (2 in 40 minutes there; 2 in this one 10-minute row, both in its first minute).
One row cannot separate that from chance, and no mechanism links the lead to it: the compositor sees the
same one-period begin-frame cadence; only the page's slot arithmetic changes, and tc errors were 0.

## Options considered

1. **Lead 1.25 periods as the default (this ADR).** Removes the cliff by geometry, keeps the guard and
   its reason intact (ADR 0106: 0 late begin-frames in every guard row since), changes nothing in the
   output or the judge. Cost: the page's rAF runs 20.9 ms before air instead of 16.7 (invisible: the
   page draws the slot's content by slot number, and run 7's tc/step/band are unchanged), and the
   deferred paint's spare is 1.6 ms, which a ~10 ms idle pump would eat — but every pump that carried a
   ready paint was short (4 of 4 edge deferrals: 1.0–1.3 ms; every ~10 ms pump in both rows started
   with the queue idle). Bound stays 0.5–1.4 (above ~1.4 a paint can land before the previous slot's
   cut-off and air early).
2. **Keep 1.0 and spend the budget on the cliff.** Observed 0, 0, 2, 2 cliff frames per 10-minute row;
   with the Chromium stalls (2 frames each, ~0.5 per row) the row fails roughly two times in five.
3. **A shorter guard (7 ms).** Moves the cliff ~3.5 ms out instead of past the cut-off, and lets a 10 ms
   pump issue a begin-frame up to 3 ms late (rAF jitter inside the band, but the wobble's mechanism is
   back). ADR 0106 §4 declined it: one lever at a time. Not built.
4. **Let a pump with pending work run inside the guard.** The run-7 rule of thumb (a ready paint's pump
   is short) would make it safe, but it is a guess per pump with a late begin-frame as the price of a
   wrong one; n = 4. The lead gets the same result without the guess. Not built.
5. **Find the ~10 ms idle wait in `CefDoMessageLoopWork` and remove it.** The root of both the wobble
   and the cliff; a CEF/Chromium source question (research, not a mini run). Open; see below.

## Decision (proposed)

1. **`NOPLAYOUT_BEGIN_FRAME_LEAD_PERIODS` unset → 1.25 periods** (today 1.0), in `noplayout_core::program`;
   the accepted range 0.5–1.4 and the junk → default rule stay; the engine's `begin-frame lead` line and
   the renderer's `program page … (begin-frame lead N us)` line keep saying what ran. Kit token `+lead100`
   gives the old value for an A/B. **Not applied until Caleb approves**; until then the kit's
   `RUN-D043-SENDER-LEAD125.command` and the `+lead125` token run the row at 1.25 with the code untouched.
2. **Pass criteria for the change, on the next mini rows:** `late paint:` lines of +2–3 ms with a carried
   line at the guard's edge in the same second → **0**; carried lines at the edge still appear (the edge
   is hit as often as before) and carry their paint with no hold; `paint margin min` per second ≈ 13–14
   ms; 0 late begin-frames, `pumps forced 0`; tc 0 and the between-events band unchanged (~1.7 ms). A
   Chromium 2-slot stall (+18–22 ms, `0 superseded`, 58 paints for 60 begin-frames) is not this change's
   to fix and is recorded as its own species.
3. **The Chromium stall stays open** as the failure mode left on the D-038 row: 2 frames each, ~0.5 per
   10-minute row on the default lead, untraced on the mini so far (`RUN-TRACE` is the instrument; at that
   rate a traced row catches one about half the time). Whether its rate depends on the lead is measured,
   not argued: every row from here on is tallied by species in the S1b doc.

## Consequences

- With the cliff gone, the D-038 row's repeats are Chromium's alone; the 3-frame cap then absorbs one
  stall per row, not two. The bar itself (D-038, D-046) is untouched.
- `s1a-attribute.py` classes each repeat `guard-cliff` or `cef-paint-miss` from the `late paint:` and
  carried lines, so the species tally is mechanical from kit m1-176 on.
- Option 5 is the way to retire the guard altogether; it is a sourced question for research (where the
  10.00 ms idle wait in CEF's external-pump `DoMessageLoopWork` on macOS comes from, at the CEF/Chromium
  version the renderer links), not a mini run.
