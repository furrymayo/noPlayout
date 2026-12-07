# 0114. The default begin-frame lead is one period plus 4.17 ms: the 59.94 geometry at every rate

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-07
- **Deciders:** franky (card t_10d659cd, D-050 follow-up "50 A / 4k A"); Caleb approves or declines
- **Related:** D-050 (1080p50 A stays required, attribute and fix it, 59.94 values unchanged, no threshold
  change, no mode-B substitute), ADR 0107 / D-047 (lead 1.25 periods, proven at 59.94 on the D-038 row),
  ADR 0106 (the CEF pump guard, 10.5 ms, unchanged here), ADR 0085 (paint-to-slot pinning), ADR 0086 and
  `noplayout-output/src/select.rs` (mode A's arrival windows), D-038 / D-043 run 3 (the first-air row),
  STATUS R5 (kit m1-200, 2026-12-05: the 1080p50 A fail), PLAN §5.2 ("one frame to start; S1 tunes it")

## Context

Kit m1-200 (2026-12-05, single mini) failed 1080p50 A: 3986 repeat/skip events in 10 minutes, band
20.4 ms, about 19 % of slots held, each hold a paint 0–3 ms past the cut-off. 1080p59.94, 29.97 and 25 A
passed on the same kit. D-050 names the two 59.94-sized suspects, the pump guard (ADR 0106, 10.5 ms) and
the lead (ADR 0107, 1.25 periods), and asks whether either should scale with the period.

**Attribution.** In mode A the output's selector tiles the timeline into arrival windows
`(T_{k−1} − 1 ms, T_k − 1 ms]` and airs the newest paint in slot k's window in slot k (`select.rs`,
ADR 0086). The renderer issues slot k's begin-frame at `T_k − lead`, and the paint arrives a few ms
later. So the **overhang** `lead − P` sets where paints land relative to the *previous* slot's cut-off
`T_{k−1} − 1 ms`, and that is what decides the row:

| Rate | P (ms) | Overhang at 1.25 P (ms) | `paint margin min` p50 per second, m1-200 engine log | Row |
|---|---|---|---|---|
| 59.94 | 16.68 | 4.17 | 14.05 ms (to slot k's cut-off: every paint in its own window) | pass |
| 50 | 20.00 | 5.00 | 0.02 ms; 4015 held slots = 4015 late paints | **fail** |
| 29.97 | 33.37 | 8.34 | 1.93 ms (to slot k−1's cut-off: every paint one window early) | pass |
| 25 | 40.00 | 10.00 | 3.99 ms (likewise one window early) | pass |

At 59.94 every paint arrives after slot k−1's cut-off and ~14 ms before its own. At 29.97 and 25 every
paint arrives *before* slot k−1's cut-off. That is consistently one window early, so the cadence is
clean and the latency is one slot shorter. At 50 Hz the 5 ms overhang puts the arrivals right on slot
k−1's cut-off (median margin 0.02 ms), so paints flap between windows. Each one that lands just after it
is a hold followed by a catch-up. That gives the m1-200 signature: holds 0–3 ms past a cut-off and a
band of one period (20.4 ms). The pump guard is not involved. Its deferral target is the *next*
begin-frame, which is also `T_k − overhang`. The guard tracks CEF's absolute 10.00 ms idle wait
(ADR 0107 option 5), not a fraction of a frame. Dec 1 passed 1080p50 A at lead 1.0 (overhang 0, arrivals
well after slot k−1's cut-off), which fits this attribution and adds nothing to the guard's case.

## Options considered

1. **Keep 1.25 periods, change nothing.** 1080p50 A keeps failing. Rejected by D-050.
2. **Scale the guard with the period.** It doesn't touch the cause (the arrivals sit on the cut-off
   whatever the guard does), and the guard's 10.5 ms matches an absolute CEF wait. Rejected.
3. **A per-rate ratio table (for example 1.25 at 59.94, 1.0 or 1.15 at 50).** It works, but each rate
   then carries its own tuned number with no reason behind it, and 50 Hz has no measurement at any
   value except 1.0 (Dec 1, before the guard existed, so not comparable). Rejected in favour of 4.
4. **Hold the overhang, not the ratio: lead = P + 4 170 833 ns.** At 59.94 this is
   `round(1.25 × 16 683 333) = 20 854 166 ns`, the same to the nanosecond, so the D-038 row's proven
   geometry is unchanged. At every other rate it puts each paint at the same place relative to both
   cut-offs as at 59.94. The ratio becomes 1.2085 at 50, 1.1250 at 29.97 and 1.1043 at 25, all inside
   ADR 0107's accepted 0.5–1.4. **Chosen.**

## Decision

1. **`NOPLAYOUT_BEGIN_FRAME_LEAD_PERIODS` unset → lead = one period + `BEGIN_FRAME_LEAD_OVERHANG_NS`**
   (4 170 833 ns, `noplayout_core::program`). Junk or out of range still falls back to that default with a
   warning. A ratio in 0.5–1.4 still sets the lead as a ratio, so A/B tokens keep meaning what they say
   (`+lead100` = 1.00 P, `+lead125` = 1.25 P, at any rate). `DEFAULT_BEGIN_FRAME_LEAD_PERIODS` (1.25)
   stays as ADR 0107's record of the 59.94 value.
2. **59.94 is byte-identical.** Unit test `default_lead_keeps_the_5994_geometry_at_every_rate` pins
   20 854 166 ns at 60000/1001 and that this equals `round(1.25 × P)`. It also pins 24 170 833 / 37 537 499
   / 44 170 833 ns at 50 / 29.97 / 25, each ratio inside 1.0–1.4. RED on the old default (25 000 000 at
   50), GREEN on this one. The ADR 0106 guard (10 500 µs) is not touched.
3. **The lead that ran is always logged.** The engine now always logs its `begin-frame lead <ratio>
   periods (<ns> ns, <source>)` line, not only when the variable is set. The kit's `m2-timing.command`
   no longer exports 1.25 when no `+lead` token is given, so the engine default runs. Each S1b row records
   `beginFrameLeadPeriods` (the token's ratio, `null` for the default) and `beginFrameLead` (what the
   engine log says ran).
4. **Pass criteria, on the eight-row run (`RUN-FORMATS.command`, pin 1, D-050):** 1080p50 A passes the
   standard bar (no D-038 exception, ADR 0110) with `paint margin min` per second well clear of 0, ideally
   ≈ 13–14 ms as at 59.94. 1080p59.94 A is unchanged. 1080p29.97 and 25 A pass again. They now air every
   paint in its own window instead of one early, so their latency grows by one slot (the lag band judges the spread, not the absolute latency) and the
   STATUS R5 carry-forward is replaced by a fresh measurement.

## Consequences

- One rule instead of a per-rate table. A later change to the 59.94 lead (a new D-038 tuning) moves every
  rate with it.
- 29.97 and 25 change behaviour (latency one slot longer, paints no longer one window early) although
  they passed before. That's deliberate: the old pass relied on landing early by luck, with 1.9 ms median
  margin at 29.97. The eight-row run re-measures them, and a fail there is reported to Caleb, not tuned
  away.
- The kit's existing rows that set `+lead125` explicitly (`RUN-D043-SENDER-LEAD125`, `RUN-LEAD-AB`) run
  at 59.94, where 1.25 P is the default, so their meaning is unchanged.
- If 1080p50 A still fails on the mini at this lead, the overhang hypothesis is wrong for 50 Hz and the
  row goes back to Caleb as a §6.1 question. No threshold is widened and mode B is not substituted.

## Result (2026-12-07)

`RUN-FORMATS.command` on the M2 mini (kit m1-241, pin 1, engine default lead, noComms running):
1080p50 A **passes** the standard bar (0 events, band 1.60 ms; paint margin p50 0.02 → 17.19 ms), and
1080p29.97 and 1080p25 A pass again (0 events, bands 1.70 / 1.60 ms) as fresh measurements that replace
D-051's carry-forward. 1080p59.94 ran the same lead to the nanosecond (20 854 166 ns, margin p50 13.99 vs
14.05 ms on 12-05); its `repeats` fail (4 of cap 3) is two Chromium 2-slot paint stalls unrelated to the
lead, and D-055 keeps first air at *partial pass*. Evidence:
`docs/spikes/results/m2-formats-20261207/evidence.md`.
