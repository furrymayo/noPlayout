# 0087. Timing-thread scheduling policy as a measured variant (`NOPLAYOUT_RT_POLICY`); supersedes 0071's last word

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-30
- **Deciders:** part D worker (Claude Fable 5.1) on Franky's direction (t_2d28b380, brief D3)
- **Related:** PLAN.md §5.1 (thread classes), §2.4, §2.4a, §8.1; ADR 0071 (rejected), 0073, 0085,
  0086; `docs/spikes/S1a-paint-pacing.md` finding 2; `scripts/m1-timing.command`

## Context

ADR 0071 put the output pacer and the renderer's begin-frame thread under macOS
`THREAD_TIME_CONSTRAINT_POLICY` unconditionally and was reverted: on the 3-vCPU macOS CI runners
the pacer was on time but CEF starved, paints stopped for 350–800 ms and conformance got worse
(6 → 18 → 23 failures of 55). The `TODO(M2)` in `noplayout-frames::clock` stayed. The M2 mini
still shows one late pacer wake a minute (5–9 timecode errors per row, S1a finding 2) under
the QoS class, and mode A's begin-frame issue needs to land within P/4 for the A row.

The two facts do not contradict each other: a 3-vCPU runner cannot carry CEF plus a real-time
pacer, the 8-core mini probably can. What was missing is a way to run both variants on the same
head in one session and know which one a row ran.

## Decision

1. `noplayout_frames::clock::RtPolicy` — `qos` (default: `QOS_CLASS_USER_INTERACTIVE` on both
   threads, the behaviour since M1), `tc-pacer` (time-constraint on the output pacer only),
   `tc-both` (also the renderer's begin-frame thread) — read from `NOPLAYOUT_RT_POLICY` by the
   output process and the renderer. Unknown or unset means `qos`; **CI is unchanged**.
2. `elevate_timing_thread(policy, thread, period)` applies the policy: time-constraint with
   period = one slot, computation = P/4 by default (`NOPLAYOUT_RT_COMPUTATION_US` overrides; it
   must cover the pacer's take + convert, 1.3–2 ms at 1080p per ADR 0081, or the kernel demotes
   the thread), constraint = P/2 (the slot is lost past P/2 anyway, §5.3), preemptible; a refused
   policy falls back to the class, never to nothing. Windows and Linux keep `elevate_current_thread`
   whatever the variant. The result (`Elevated`) is logged at thread start in both processes
   (`… thread policy variant tc-pacer -> time-constraint (computation 4170 us)`) and the pacer's
   1 Hz line repeats it, so `engine.log` attributes every row.
3. The kit: `S1A_VARIANTS` in `m1-timing.command` runs every S1a row once per token
   `<qos|tc-pacer|tc-both>[+pin]` (the `+pin` is ADR 0085's compositor switch), exports the two
   environment variables per row and records `variant`, `rtPolicy` and `cefPin` in the row JSON;
   each row's directory carries the variant. Default `qos`: the kit's time is unchanged unless
   asked. The M2 kit (part C) takes the same knob when it adds S1b rows.
4. The default stays `qos` until an Aqua run on the mini shows a time-constraint variant passing
   rows that `qos` fails without new `PaintStall`, K4 or recovery regressions on the same head.
   Even then the default moves in the engine for real hosts only (the engine sets the variable
   for its children), never for the CI lanes, where 0071's result stands.

## Consequences

- `TODO(M2)` in `clock.rs` is resolved (the comment is gone; this ADR is the record).
- Recommended first run on the mini (about 30 minutes with `FRAMES=3600`):
  `S1A_VARIANTS="qos qos+pin tc-pacer+pin" REFERENCE=1 SKIP_S7A=1 SKIP_MEMORY=1 FRAMES=3600
  m1-timing.command`, then the 10-minute rows for the variant that passes.
- What the rows must show, per variant: `late max` in the pacer's 1 Hz line under P/4 with no
  `slots_skipped` (the pacer side), the renderer's begin-frame `late max` under P/4 (the
  renderer side), and the §5.5 rows as before. If `tc-both` starves CEF on the mini as it did on
  the runners, the renderer's own stats line ("UI thread busy", "no paint for … ms") will say so.
- Unit tests: variant parsing, the budget's clamps, and that elevating under each variant never
  ends at normal priority silently (macOS grants the policy to any thread; CI runners that refuse
  fall back to the class).
