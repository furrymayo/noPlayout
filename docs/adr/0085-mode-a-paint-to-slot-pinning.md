# 0085. Mode A paint-to-slot pinning: arrival windows at the output, the pin in the compositor

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-30
- **Deciders:** part D worker (Claude Fable 5.1) on Franky's direction (t_2d28b380, brief D1); Caleb and
  Rayleigh's rules (no threshold widened, the fix lands in M2)
- **Related:** PLAN.md §2.4, §5.2, §5.3, §5.5, §5.6; ADR 0006, 0049, 0053, 0061, 0071, 0086, 0087;
  `docs/spikes/S1a-paint-pacing.md` ("Lag-band diagnosis", "Fix (M2)");
  `docs/spikes/results/m1-timing-m2mini-20261128T191521Z.json`; CEF #4311

## Context

On the M2 Mac mini (Aqua, `REFERENCE=1`, 2026-11-28) every S1a row fails with a lag band of
205–240 ms against limits of 4.2–25 ms. The band is built from whole-period steps: a held slot
(Δn = 0) moves the paint-to-air lag up one period, a Δn = 2 skip moves it down one, and between
steps the lag is flat (1.5–9 ms). In mode A the holds and skips do not pair (A 59.94: 15 repeats,
8 skips, 10 step errors), so the lag sits one period higher for long stretches: the "ratchet".

The output process selects at `T_k` the newest READY paint with `painted_at ≤ T_k − 1 ms`
(PLAN §5.3). Franky's direction for M2: pin each paint to one output slot, so a late paint is one
repeat plus one matched catch-up and never a lasting offset, either (i) output-side by arrival
window or (ii) by a slot tag the renderer writes into the paint.

## What the output process can and cannot see

A paint carries `(inc, paint_seq, painted_at)`. The begin-frame that produced it is not in
`on_paint` (PLAN §5.3 withdrew tagging for that reason; CEF #4311). Begin-frame `k` is issued at
`T_k − lead` (lead = P) and its paint lands `L` later. With `L` normal (2–6 ms) it lands in slot
`k`'s window; late by more than `P − 1 ms − L`, it lands in slot `k + 1`'s window **at the same
time an on-time paint `k + 1` would**. No rule on arrival times can tell the two apart; that is
an identity question, and identity is not on the wire. Consequences, checked with the
deterministic harness (`crates/noplayout-output/src/select_tests.rs`):

- **(i) Arrival windows** `(T_{k−1} − GUARD, T_k − GUARD]` are already what "newest paint with
  `painted_at ≤ T_k − GUARD`, older ones freed" implements: in every single-fault scenario (one
  late paint, a late burst, a static scene, a pacer slot skip) the pre-fix rule and the window
  rule air the same sequence, and both already pair one late paint with one catch-up skip
  (the harness's `mode_a_one_late_paint…`: `… 499, 499, 501 …`, offsets back to 0 in the next
  slot). They differ only after the pacer itself skipped a slot and the next window is empty,
  where the window rule would hold instead of airing a one-slot-old paint. Airing the freshest
  paint is better on air and equal at the oracle, so the sequence is unchanged; the window
  rule is kept as the *statement* of selection plus a `stale` counter (a paint aired after its
  own window), which the kit reads from `engine.log`.
- **(ii) A slot tag** needs the renderer to know which begin-frame a paint answers. "The k-th
  paint answers the k-th begin-frame" fails when a begin-frame produces no paint (no damage,
  static graphics) and when CEF drops a begin-frame that arrives while one is pending (#4311);
  a paint can also land after the next begin-frame was issued. Any time-based association in
  the renderer degenerates to the arrival window. **Rejected**; `PaintMeta` and the ring layout
  are unchanged.
- **A strict discard** ("paint `k` airs in slot `k` or never", the brief's wording taken
  literally) is unsafe: under a renderer that paints every frame a little later than
  `P − GUARD` it discards every paint and the output freezes while pictures flow. With a
  one-off miss it does nothing newest-wins does not already do. **Rejected.**

## Where the ratchet comes from

Blink's compositor runs in main-thread *high-latency mode* after a main frame misses its
deadline: each begin-frame then draws the previous begin-frame's commit, so paint `k` lands in
slot `k`'s window with begin-frame `k − 1`'s content (rAF counter and timestamp). The entry is
one held slot (no new content at that deadline); the exit, when cc skips one BeginMainFrame to
catch up, is a lag step of −P with Δn = 1 and Δs = 2P: a **step error, not a skip**. That is the
mini's signature (unpaired repeats, step errors, ±P steps, flat in between) and the harness
reproduces it exactly (`mode_a_compositor_latency_mode_is_the_ratchet_and_is_invisible_to_
arrival_times`: 1 repeat, 0 skips, 1 step error, band = P, every paint in its own window,
nothing stale). A second contributor with the same shape: paint `k` late → begin-frame `k + 1`
dropped by CEF (pending) → slot `k + 1` airs paint `k`, slot `k + 2` airs paint `k + 2` with
Δn = 1, Δs = 2P (one more step error, two slots at +P, not lasting). Neither is visible to the
output process.

## Decision

1. **Selection is stated as arrival windows** (`noplayout-output/src/select.rs`): slot `k` airs
   the newest paint in `(T_{k−1} − GUARD, T_k − GUARD]`; the windows tile the timeline; a paint
   aired after its own window is counted `stale`. The aired sequence in mode A is the pre-fix
   one; what is new is the pure, clock-free form and its tests.
2. **The ring stamp is taken after the copy.** `on_paint` stamps `painted_at` right before
   `publish`, not at entry (`cef_host.rs`). The guard then means what §5.3 says ("complete 1 ms
   before `T_k`"): a paint stamped at or before `T_k − GUARD` is READY when the pacer looks. Stamped
   at entry, a 1080p copy of 1–2 ms could leave a paint "in time" but unpublished, and the slot
   held for nothing. Side effect, stated: the K2g judge compares `painted_at` with the probe's
   request time, so a probe requested during a copy is now answered by that paint; the window is
   the copy's 1–2 ms against a 100 ms re-probe cadence and a 250 ms stall threshold (E-057).
3. **Begin-frames go first on the UI thread.** The begin-frame thread raises a flag and wakes
   the main loop; the loop issues the begin-frame at the top of its next iteration, before any
   other wake (events, pump requests). Deadlines that fall due inside one long pump collapse into
   one issue (CEF would drop the second anyway). The issue lateness against the deadline is what
   the page's rAF timestamp jitters by, i.e. the between-steps part of the mode-A band; its
   per-second maximum and the collapse count go to the `NOPLAYOUT_RENDERER_STATS` line.
4. **The compositor pin, gated.** `NOPLAYOUT_CEF_PIN_FRAMES=1` appends Chromium's
   `--run-all-compositor-stages-before-draw` (cc's `wait_for_all_pipeline_stages_before_draw`,
   the switch headless Chrome uses for deterministic frames): every begin-frame's draw waits for
   that begin-frame's own commit, so Blink never draws a stale tree and cannot enter
   high-latency mode. A slow main frame then costs a late paint (one hold, one catch-up) instead
   of a one-period offset for a stretch. **Default off** in this PR: the switch changes what a
   page too slow for its rate looks like (stutter at half rate instead of smooth with one
   frame of extra latency; CEF drops the begin-frame that arrives while the slow one is pending)
   and it touches the compositor every renderer recovery case runs through, so the M2 mini's
   Aqua run compares both before the default moves (the kit's `S1A_VARIANTS`, ADR 0087; the
   S7a run that PLAN §8.1 requires for a renderer change covers the recovery side).

## Consequences

- No threshold, tolerance or warm-up changed. The mode-A aired sequence is unchanged; what
  changes is the stamp (2), the begin-frame hand-off (3) and the optional pin (4).
- **What only the Aqua run can prove.** For `qos+pin` against `qos` at the same head, mode A:
  `lagSteps` with `dn: 1` and `|delta| ≈ P` (the latency-mode exit) must be absent, repeats and
  skips must pair, and the band must be set by the between-steps jitter alone (the renderer's
  "late max" line names the begin-frame issue jitter). If the band still fails with the pin
  on, the remaining component is begin-frame issue jitter on the UI thread (3 reduces, does not
  remove it) and D3's thread policy is the next lever; if `qos+pin` passes the A row and `qos`
  does not, the default flips in a follow-up PR with an S7a run on the same head.
- Decision rule for the default: the pin becomes the mode-A default only with an Aqua S1a row
  passing and an S7a run showing the K2g/K3 cases unchanged (the paint probe's
  `invalidate` is served by the frame-sink capturer, which does not wait on the main thread;
  this is the assumption the S7a run checks).
- `TODO(M2)` in `noplayout-frames::clock` (time-constraint policy) is resolved by ADR 0087.
- Tests: `select_tests.rs` (mode A: steady state, one late paint, late burst, static scene,
  compositor latency mode), `clock` and `ring` unit tests, `BeginFrameDue` unit test.
