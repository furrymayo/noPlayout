# 0086. Mode B: the selection boundary is phase-locked to the paints; the 900-slot hysteresis is removed

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-30
- **Deciders:** part D worker (Claude Fable 5.1) on Franky's direction (t_2d28b380, brief D2)
- **Related:** PLAN.md §5.2, §5.3 (the hysteresis sentence), §5.5; ADR 0006, 0053, 0061, 0085;
  `docs/spikes/S1a-paint-pacing.md` finding 4 and the M2 mini B rows

## Context

Mode B samples a free-running source (`windowless_frame_rate = ceil(fps)`): paints land at a
phase of their own relative to the slot grid, with jitter. The pre-fix rule took the newest
paint with `painted_at ≤ T_k − GUARD` and, after a crossing skip, allowed paints up to 1 ms late
for 900 slots. Whenever the arrival phase drifts through the fixed cut-off (every 1000 slots at
59.94 from 60 Hz, and permanently at 50 Hz if CEF's phase happens to sit there) jitter larger
than that 1 ms allowance flips the slot between a hold and a skip. The mini: B 59.94 214 repeats
/ 229 skips, B 50 425 / 417 in about five minutes. The deterministic harness reproduces it with
the pre-fix rule: 50/50 with the phase at the cut-off and ±1.5 ms jitter → 370 repeats / 371
skips; 60 → 59.94 with ±2 ms → 91 repeats; 30 → 29.97 with ±3 ms → 58 (commit 3fe65c1, RED).

## Decision

`noplayout-output/src/select.rs`, mode B:

1. **Phase estimate.** Every READY paint's arrival is read from the ring (`Reader::peek_ready`,
   no take, no free) and reduced to its phase `r = painted_at − T_{k'}` on the slot grid, exact
   against `T_k` from `k` (never a running modulus). The lock is a circular EWMA that moves 1/16
   of the way to the newest arrival **once per slot** (so the boundary moves at most P/32 a slot,
   and every window stays within P ± P/32 whatever the source does), and snaps to a new phase
   only on a *coherent* jump: the last four deviations lie within P/4 of each other and their
   median is more than P/4 away (a source that resumed or reloaded on a new phase; jitter and
   aperiodic sources do not qualify).
2. **Boundary.** The cut-off for slot `k` is `T_k − b_k` with `b` tracking the lock so that the
   cut-off sits exactly half a period from the paints: at lock, `b = GUARD + ((P/2 − GUARD − r)
   mod P)`; afterwards `b` moves by the lock's steps and wraps by one period only at the edges of
   `[GUARD, P + GUARD + P/8)`. The P/8 is hysteresis: a plain modulo flips by a whole period
   whenever the estimate crosses one point, and estimator noise around it flapped (10 repeats at
   59.94 in the harness before the hysteresis). The cut-off is never later than `T_k − GUARD` and
   never earlier than the previous slot's cut-off (clamped after a re-lock).
3. **Conversion.** At 59.94 from 60 Hz the phase drifts 16.7 µs a slot, `b` grows with it and
   wraps once per 1000 slots: that one slot's window holds two paints, the declared Δn = 2 skip,
   and no slot holds none. At matched rates `b` is constant: no skip, no repeat. A source
   slightly slower than the output wraps the other way: one legitimate hold per crossing.
4. **Bursts.** Three or more new arrivals in one slot (a catch-up burst after a stall, or a
   source painting faster than the output) use the guard rule for that slot and do not move the
   lock: the 4-slot ring keeps only the newest paints, and a locked window a period back may
   point at reclaimed ones.
5. **Hysteresis removed.** The 900-slot rule and the 1 ms late window are subsumed: there is no
   fixed boundary to flap across. `HYSTERESIS_SLOTS` is gone. PLAN §5.3's sentence "In mode B the
   pacer adds hysteresis at the phase crossing (…)" describes the removed mechanism and needs
   Franky's edit to point here.
6. **Mode A is untouched** by the lock (cut-off `T_k − GUARD`, ADR 0085).

## Evidence

Deterministic harness (`select_tests.rs`, real ring, virtual clock, judged by
`noplayout_oracle::analyze` with the §5.5 B rows): 60 → 59.94 without jitter: 0 repeats, skips
exactly 1000 slots apart, row passes; with ±2 ms jitter at the boundary: 0 repeats, 4–5 skips
950–1050 apart in 4080 judged slots, row passes; 50/50 with the phase at the old cut-off and
±1.5 ms: 0 / 0, passes; 30 → 29.97 with ±3 ms: 0 repeats, passes; a 100-slot static stretch
then a new phase at the old cut-off: held correctly, re-locked, no repeat or skip after 20
slots. Unit tests cover the exact phase against the slot grid, the boundary placement, the
slew/snap rule, the one-period wrap with hysteresis and the non-decreasing cut-off. The
real-pacer tests (`tests.rs`, a paint every millisecond at 50 Hz) pass through the burst rule.

## Consequences

- **Latency.** Mode B paint-to-air latency is `P/2 + GUARD … 3P/2 + GUARD` (plus up to P/8
  while `b` sits past `P + GUARD`), instead of `GUARD … P + GUARD`: half a period more on average.
  Mode B is the fallback mode; mode A's latency is unchanged.
- **Margins, stated.** Arrival jitter inside half a source period minus the guard minus the
  estimator's lag (7.3 ms at 59.94, 9 ms at 50, 15.7 ms at 29.97; the lag at the 1000:1001
  conversion is 0.3 ms) cannot flap. Jitter whose spread exceeds P/4 disables re-locks (the lock
  still slews) and a source whose paints arrive three or more to a slot gets the guard rule:
  both degrade to the pre-fix behaviour, never to a freeze.
- No threshold changed. The B rows' expectations (0 repeats; ≤ ⌈N/1000⌉ + 1 skips of exactly
  Δn = 2, ≥ 900 apart; band ≤ 1.25 · P̂_src) are what the harness asserts.
- The 1 Hz pacer line in `engine.log` shows the lock phase, the cut-off offset, re-locks,
  bursts and stale airs, so the next mini run attributes every B-row event.
- What only the Aqua run can prove: CEF's real 60 Hz jitter on the mini stays inside the
  margin (the harness used ±2 ms; the mini's flap width suggests a few ms), and the B 59.94 row
  shows 36 ± 1 skips in 10 minutes, 0 repeats.
