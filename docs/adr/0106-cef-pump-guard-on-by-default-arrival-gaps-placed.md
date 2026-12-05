# 0106. The renderer's CEF pump guard is on by default; the receiver places every arrival gap

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-04
- **Deciders:** franky (card t_39294c1e), on Rayleigh's ask after S1b run 5; Caleb approves with the PR
- **Related:** ADR 0104 (D-038 in the judge; decision 5 introduced the guard, off), ADR 0085 (paint-to-slot pinning), ADR 0094 (receiver-side oracle, `arrivalGaps`), D-038/D-039/D-040/D-042 (the first-air bar and how it is counted), S1b doc "Reference run 5", `scripts/kit/RUN-S1B-GUARD-AB.command`, `RUN-D038-ROW.command`

## Context

ADR 0104 decision 5 added a guard to the renderer's UI loop: `cef.pump()` (`CefDoMessageLoopWork`)
is deferred when the next announced begin-frame deadline is inside `PUMP_GUARD` (10.5 ms),
because on macOS a pump holds the UI thread for ~10.0 ms about one second in four (an idle wait
inside the message pump) and every late begin-frame of a traced row sat on one. It shipped **off**
(`NOPLAYOUT_CEF_PUMP_GUARD_US` unset = 0), with a reason: a deferred pump also defers paint
delivery (`OnAcceleratedPaint` runs inside the pump), and the dev-box A/B had shown a new kind of
hold + skip pair with the guard on. The mini met the D-038 repeat cap without it, so the default
waited for a mini A/B.

S1b run 4 (kit m1-141, 2026-12-04T01:13Z, 12 rows) then left the D-038 row failing on exactly
one thing: three ±4.5–7.8 ms step pairs at launch+62/122/482 s, each on a late begin-frame of the
active renderer (`pump took 10.00x ms`), the 15 s cadence — `stepErrors` 6 and the between-events
lag band 8.28 ms against 4.17. Repeats, skips, timecode, tears, key mismatch, alpha were all clean.
The 2160p59.94 A row failed the same two checks with no event at all. The guard A/B on the real row
was the next kit run.

**S1b run 5** (`RUN-S1B-GUARD-AB.command`, kit m1-152-g00c2773, Aqua, 2026-12-04T11:08Z, two
10-minute 1080p59.94 A rows of 35,964 judged frames under `tc-pacer+pin`, D-036 alpha reference;
`docs/spikes/results/m2-timing-m2mini-20261204T110805Z.{json,log}`, re-judged exactly from
`frames.csv`, `s1b-rejudge-d042-m2mini-20261204T110805Z.md`):

| row | repeats | skips (unpaired) | events | tc | step errors | band, between events (limit 4.17) | late begin-frames | held | arrival gaps | failures |
|---|---|---|---|---|---|---|---|---|---|---|
| guard off | 0 | 0 (0) | 0 | 0 | **6** | **7.13** | 4 (+7.0, +4.3, +6.6, +6.8 ms at t+29.9/30.1/134.9/359.9 s) | 0 | 1 (40.1 ms) | stepErrors, lagBand, arrivalGaps |
| **guard on** | 0 | 0 (0) | 0 | 0 | **0** | **1.72** | 0 (1 Hz late max 1.6 ms) | 0 | 1 (36.7 ms) | arrivalGaps |

Every step error of the guard-off row is a late begin-frame on the renderer UI thread with
`pump 0 ms ago took 10 00x us` (the attribution, `s1b-attribution-m2mini-20261204T110805Z.txt`).
With the guard on there is no late begin-frame in ten minutes, and the risk ADR 0104 named (a
deferred pump delaying a paint past the cut-off) did not show: `held 0`, 0 events. Neither row had
a hold or event at launch+30 s: the `SegmentationPlatform` fix of ADR 0104 §Correction holds on the
mini (the guard-off row's late begin-frames at t+29.9/30.1 s are the pump idle-wait shape, +7.0 and
+4.3 ms with nothing held — the 15 s cadence's second tick, not the 10–12 ms maintenance task that
held slots in runs 3–4).

The guard row's one remaining failure is the receiver's `arrivalGaps 1, maxArrivalGapMs 36.7`
(2.2 periods between two consecutive FILL arrivals, all frames in their right slots: timecode steps
clean, lag band 1.72 ms, `fillKeyTcMismatch` 0, alpha 0 errors of 539,460). The sender side is
clean for the judged window in both rows: pacer `late max` 4 µs, `held 0`, `slots_skipped 0`,
`submit_blocked 0`, displaced 0/0 (the guard-off row's one `blocked send` of 34 ms sits at slot 165,
before the page had loaded — inside the receiver's lead-in, not the judged window). So the gap is
not the pacer, not the renderer and not the SDK send call. What remains is the delivery path on the
same machine: the NDI SDK's own threads (sender or receiver side) or the oracle's capture thread
being scheduled late. **Run 5 cannot say which, and cannot say when:** the receiver reported the
count and the largest gap only; `frames.csv` carried no arrival time, and `receiver.log` no gap
line. Runs 2–4 showed the same shape, one gap of 37–81 ms per 10-minute A row, sitting on a hold
event when there was one and once (run 4's D-038 row) absent.

Is `arrivalGaps` part of the first-air bar? D-038 names 0 skips, 0 timecode errors, 0 tears or key
mismatches and ≤ 3 repeats, "at the NDI receiver (S1b)". PLAN §5.5's threshold table for the A row
lists repeats, skips, backwards, tears, key/alpha mismatch, timecode errors, step errors, the lag
band and unreadable frames — not arrival gaps; §5.5 names "arrival gaps > 2 periods" among what the
decoder reports. ADR 0094 §4 made `arrivalGaps` a receiver-only failing row ("a receiver that
cannot keep up fails the run"), and §8 sets it aside in the fault tests because "it is the one row
measured on the wall clock, and a loaded host stalls the receiver thread on a clean run too". The
S1b rows run the receiver on the same mini as the engine, two renderers and the output. So the
guard row meets every D-038 bar and every §5.5 A-row threshold, and fails one ADR 0094 receiver row
whose meaning on a same-host run ADR 0094 itself qualifies.

**Where the ~10 ms hold comes from (added 2026-12-05).** Robin's research (card t_2151b1d8,
`~/OrgWork/research/2026-12-05-cef-external-pump-10ms-hold.md`) found it: CEF's external message pump
(`MessagePumpExternal::Run`, `libcef/browser/browser_message_loop.cc`, CEF 156.0.31) busy-spins its
hard-coded 10 ms time slice because its `Quit()` is a no-op — `RunUntilIdle` quits at idle, every later
`DoWork` then reports "no work", and the pump treats that as "immediate" until the slice expires. Not a
macOS wait, no switch or flag, and not platform-specific. This ADR's guard remains the right M2 mechanism
(Robin's recommendation: keep 0106 and 0107); the pump-scheduling workaround (`delay_ms + 1` plus trigger
tagging) and the upstream CEF fix are post-M2 cards for Caleb and are not in PR #7. ADR 0107 carries the
detail.

## Options considered

**The guard.**

1. **Keep the guard off by default; the kit turns it on.** Rejected: the renderer's own default is
   what first air runs; a kit-only setting is a measurement of something that does not ship.
2. **On by default, `0` turns it off** — chosen. Run 5 is the mini A/B ADR 0104 asked for, on the
   real row, and it clears the D-038 row's last engine-side failures with no held slot.
3. **Make the guard adaptive (deferral only when a pump has recently run long).** Not now: the
   fixed 10.5 ms guard is inside the external-pump contract (`PUMP_FALLBACK` 33 ms) and one run
   shows no cost; an adaptive rule would need its own A/B.

**The arrival gap.**

4. **Place every gap** — chosen, instrumentation only: the receiver report lists each gap
   (`arrivalGapAt`: judged frame, timecode, size, seconds since the first judged arrival; the first
   16 per plane), `receiver.log` gets an `arrival gap:` line per gap, and `frames.csv` gains an
   `arrivalUs` column (the receiver's monotonic clock; empty on the dump path). The next run can
   set a gap against `engine.log` for that second (pacer line, renderer stats, standby renderer
   activity) and against the sender's `blocked send` / `late lane wake` lines.
5. **Judge same-host `arrivalGaps` as informational on the S1b rows, as the fault tests already do
   (ADR 0094 §8).** Not taken here: it changes what the S1b report fails on, which is Caleb's call,
   and option 7 answers the question without changing a rule.
6. **Raise the oracle capture thread's QoS so the receiver does not measure its own scheduling.**
   Not taken here: it changes the instrument, and the sender's receivers (a switcher, another
   machine's NDI stack) will not have it. Available if option 7 shows the gap is the oracle's own
   thread.
7. **Separate it with a second machine: the kit's `RUN-BENCH.command` interop row** (an NDI
   receiver on another host, where an arrival gap can only be the sender or the network). Not an
   ADR decision; recorded as the recommended next step. The second machine is also the receiver
   D-038 means.

## Decision

1. **`PUMP_GUARD` is on by default.** `NOPLAYOUT_CEF_PUMP_GUARD_US` unset → 10,500 µs; `0` → off;
   another number → that guard; junk → the default with a note (before: junk silently turned the
   guard off). The 1 Hz stats line keeps `pumps deferred` and gains `forced`.
2. **The guard yields to the external-pump contract: `PUMP_STARVED` = 66 ms** (twice
   `PUMP_FALLBACK`). A pump is never deferred past 66 ms since the last one, whatever the guard
   says. Found by the conformance lanes on the dev box the first time the default flipped:
   `recovery/static-scene` raised a false K2g (last paint 366 ms ago, probe unanswered 260 ms)
   while every lane's pacer ran 55–76 ms late under the four parallel lanes. With a chronically
   late begin-frame thread the announced deadline is already past, `until` reads 0 for the whole
   lateness, and the unbounded guard deferred every pump — and paint delivery with it. On a
   healthy row a deferral delays a pump by at most the guard + 0.5 ms (last pump ≤ 44 ms old), so
   the bound never fires; `pumps forced` in the stats line counts when it does, and a non-zero
   count on a measurement row is itself a finding (the host was starving the renderer).
3. **Kit tokens:** `+noguard` turns the guard off for an A/B; `+guard` stays as the explicit on
   (so earlier results' variant labels still read correctly, and every row's `cefPumpGuardUs`
   records what ran). `RUN-S1B-GUARD-AB.command` runs `tc-pacer+pin+noguard` then
   `tc-pacer+pin+guard`. New `RUN-D038-ROW.command`: the D-038 row alone under the defaults, ~13
   minutes, the cheapest evidence row after a build change.
4. **The receiver places every arrival gap** (option 4). No threshold, rule or row changes;
   `rejudge-d039.py` ignores the new column.
5. **Pass criteria for this ADR** (what the next mini run must show, under the defaults): the D-038
   row (10 minutes, 35,964 judged frames) with `repeats ≤ 3` (target 0), `skipsUnpaired 0`,
   `timecodeErrors 0`, `tears 0`, `keyMismatch 0`, `stepErrors 0`, `lagBandBetweenEventsMs ≤ 4.17`,
   `alphaRoundTripErrors 0`, and no held slot of the new kind (a hold with the begin-frame on time
   and `paints = issued`, ADR 0104 decision 5). If `arrivalGaps` is non-zero, its `arrivalGapAt`
   entries name the time and the attribution says what else happened in that second. The
   renderer's `pumps forced` stays 0 for the row (the starvation bound never fired).
6. **Not decided here:** whether same-host `arrivalGaps` counts against the first-air row. Caleb's
   options: (a) keep the row as ADR 0094 wrote it and use the second-machine bench to separate the
   receiver host from the sender (recommended; no rule changes); (b) same-host S1b rows report
   `arrivalGaps` as informational, as the fault tests do (a rule change for Caleb); (c) option 6.
   The row fails as written until then. Also not decided: the engine's default pacing variant
   (`qos` vs `tc-pacer+pin`), which is the formats ADR's question, not this one.

## Consequences

- First air runs with the guard: on the mini, the 15 s cadence of 4.5–8 ms late begin-frames is
  gone, and with it the D-038 row's step errors and band failure. The one-run risk (a paint
  finishing inside the last 10.5 ms of a slot is delivered a slot late) has not shown on the mini;
  the kit's `held` counter and `stepErrorsInEvents` will show it if it does.
- `report.json` gains `arrivalGapAt` / `keyArrivalGapAt`; `frames.csv` gains `arrivalUs`;
  `receiver.log` gains `arrival gap:` lines. Nothing else in the report changes.
- Rollback: `NOPLAYOUT_CEF_PUMP_GUARD_US=0` in the renderer's environment, or revert the default in
  `crates/noplayout-renderer/src/main.rs` (`pump_guard_from`).
- The guard-off row of run 5 remains the attributed reference for what the guard removes
  (`s1b-attribution-m2mini-20261204T110805Z.txt`: four late begin-frames, each `pump 0 ms ago
  took 10 00x us`, six sub-period step errors on them).

## Amendment (2026-12-04): D-043 ruled option (a); the second-machine row is its own kit pair

Caleb ruled decision 6 as **(a)**, recorded on main as D-043: same-host `arrivalGaps` stays as ADR
0094 wrote it, and the D-038 row's arrival-gap verdict is taken from a receiver on a second machine,
where a gap is the sender's or the network's and counts. `RUN-BENCH.command` is visual only, so the
measured row is a kit pair, both in `scripts/kit/` and described for Caleb in `BENCH.md` §C:

- `RUN-D043-SENDER.command` (the M2 mini): the plain reference sender (`send-ref`, D-036) as
  `NOPLAYOUT D043 Reference` for 60 s, then the engine + renderer + output playing
  `fixtures/frame-oracle` in mode A at 1080p59.94 as the one BGRA source `NOPLAYOUT D043`
  (Fill + Alpha, Unshaped, the S1b row's layout) under the kit's default variant `tc-pacer+pin` with
  the renderer's defaults (guard on), for 780 s. No local receiver, no `ndi-check`. `engine.log`
  (counters, blocked-send / late-lane-wake / late-begin-frame lines) and `sender.json` (UTC phase
  bounds) are the sender-side evidence for attributing anything the receiver places.
- `RUN-D043-RECEIVER.command` (the second Apple-silicon Mac, the same kit folder copied over; the
  kit's own arm64 `noplayout-oracle` runs there against its NDI runtime): receives the reference
  (300 judged frames; its report is the row's `--alpha-reference`, so the alpha round trip is judged
  differentially over the real network path), then the row: `receive --name "NOPLAYOUT D043"` (exact
  match on `<host> (NOPLAYOUT D043)`: OBS or Studio Monitor on that host and a bench engine's
  `NOPLAYOUT Main` are never picked), `NOPLAYOUT_ORACLE_FIRST_AIR=1`, 120 warm-up + 35,964 judged
  frames, `frames.csv` with `arrivalUs`. Receiver first, then sender; if the sender was started
  first the receiver skips the reference (the row source is already visible) and judges the alpha
  round trip absolutely, saying so, rather than missing the row.
- **The verdict D-043 takes from this row is `arrivalGaps` (0 passes; a gap is placed by
  `arrivalGapAt` and attributed against the sender's `engine.log` second).** The receiver judges the
  whole D-038 bar there as well (repeats ≤ 3, `skipsUnpaired 0`, tc, tears, key mismatch,
  `stepErrorsJudged` per D-044, between-events band); those checks are the same judgement as the
  same-host row, now over a real network hop, and are reported beside the same-host run 6 verdict,
  not in place of it. The base name is `NOPLAYOUT D043`, not `NOPLAYOUT Main`, so that nothing left
  running from `RUN-BENCH` can be mistaken for the sender under test.
- No threshold, rule or row changes. The same-host S1b rows keep reporting and failing on
  `arrivalGaps` as written.

## Amendment (2026-12-05): the guard's paint cliff (D-043 run 2); the begin-frame lead becomes a kit knob

**Finding.** D-043 run 2 (kit m1-176, M2 mini → second mini, S1b doc "D-043 run 2") had three events
in 10 minutes. Two were paints published **+2.48 and +2.56 ms** after the output's cut-off; the pacer's
per-second worst paint margin over the other 730 seconds was never below **8.46 ms**, so there is no
tail between "8.5 ms early" and "2.5 ms late" — a cliff. Its geometry is this ADR's guard: slot k's
begin-frame is issued at `T_k − lead` (lead = one period), slot k+1's at `T_k`; CEF asks for the pump that
delivers slot k's paint ~11.5–12 ms before that next begin-frame, about 1 ms outside `PUMP_GUARD` (10.5
ms). A paint 1–2 ms later than usual puts the request inside the guard; the pump is deferred to
`begin-frame + 0.5 ms` and delivers the paint at `T_k + 1.5…2 ms`, +2.5 ms after the cut-off, one slot
held. The risk this ADR's context named ("a deferred pump also defers paint delivery") did not show in
run 5 (0 events) or run 6 (one 2-slot Chromium late paint); run 2 shows it is real and bounded (a
deferral never exceeds guard + 0.5 ms, so it makes one-slot holds only). The two guard rows against the
guard-off row's 15 s cadence of late begin-frames still favour the guard on; the default is unchanged.

**Decisions.**

1. **The renderer prints the direct reading.** When a pump that the guard deferred then delivers a
   paint: `noplayout-renderer: deferred pump carried N paint(s): deferred X us by the guard, pump took
   Y us @<utc ms>` (one `write(2)`, with the stats on). A hold second with that line and a `late paint:`
   of ~+2.5 ms is the cliff; a hold second without it is Chromium's. `scripts/d043-attribute.py` and the
   S1b attribution read it as evidence for cause (a); no counter in the 1 Hz stats line changes (the
   scripts' regexes stand).
2. **The begin-frame lead is a kit knob, default unchanged.** `NOPLAYOUT_BEGIN_FRAME_LEAD_PERIODS`
   (engine, `noplayout_core::program`; PLAN §5.2 "one frame to start; S1 tunes it"): unset → 1.0 period;
   0.5–1.4 accepted; anything else → 1.0 with a warning. Kit token `+lead<NNN>` (`+lead125` = 1.25) in
   `m2-timing.command`, `RUN-TRACE`, `RUN-D043-SENDER`; the row JSON records `beginFrameLeadPeriods`;
   the renderer's `program page … (begin-frame lead N us)` line and the engine's `begin-frame lead`
   line say what ran. At 1.25 the paint's pump request moves ~4 ms further from the guard window
   (margin ~13.9 ms), which would have absorbed both +2.5 ms events of run 2 and changes nothing about
   the +22 ms one. Above ~1.4 a paint can land before the previous slot's cut-off and air a slot early,
   hence the bound.
3. **`RUN-LEAD-AB.command`:** the D-038 row twice, `tc-pacer+pin` then `tc-pacer+pin+lead125`, guard on
   both. The comparison is `late paint:` count and lateness, `deferred pump carried` lines, and the
   first-air verdict. The dev box cannot run this A/B as evidence (gateway shell, timer coalescing: the
   attempt had 75 % of slots held); it is a mini run.
4. **Not decided here:** the default lead (Caleb, on the A/B), and the alternative of a shorter guard
   (a 7 ms guard would let a 10 ms pump make a begin-frame ≤ 3 ms late — inside the ~9.7 ms paint
   margin — while moving the cliff to ~5 ms; not built: one lever at a time, and the lead keeps the
   guard's reason intact).
