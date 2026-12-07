# 0109. The first-air timing profile (`tc-pacer`, compositor pin on) is the engine's default for its children on macOS arm64

- **Status:** accepted (Caleb "accept", 2026-12-06, D-052). Was: proposed (accepted when Caleb approves the PR; effective after the fresh D-027 S7a/S7b and the two-mini D-043 row at pin 1, with the real-graphic check, on this head pass). Supersedes **only the default clauses** of ADR 0087 decisions 1 and 4 ("default `qos`") and, on macOS arm64 first-air hosts only, ADR 0085's "default off" for the compositor pin; every other clause of both stands (D-048 turned the pin default off, D-049 turns it back on with ADR 0113, see the two amendments). ADR 0106 (pump guard on) and ADR 0107 (lead 1.25) are unchanged.
- **Date:** 2026-12-05
- **Deciders:** fix-up worker (Claude Fable 5.1) on Franky's direction (card t_03812d23), from the
  independent post-merge review's finding R1 (Codex, card t_dea3084b); Caleb approves or declines
- **Related:** ADR 0085 (the pin, gated), ADR 0087 (the policy variant, "the default moves in the engine
  for real hosts only, never for the CI lanes"), ADR 0071 (rejected: time-constraint on the 3-vCPU
  runners), ADR 0104 (D-038), ADR 0106, ADR 0107 (D-047); D-017 (macOS arm64 first), D-019
  (Windows/Linux timing pending), D-027 (the S7a gate for a renderer change), D-038, D-043;
  `docs/spikes/S1b-receiver-pacing.md` §"D-043 run 3"; PLAN §5.1, §8.1;
  `crates/noplayout-core/src/timing_profile.rs`, `crates/noplayout-core/src/children.rs`,
  `.github/workflows/ci.yml`

## Context

ADR 0087 made the timing-thread policy a measured variant (`NOPLAYOUT_RT_POLICY`, bare default `qos`)
and ADR 0085 gated the compositor pin (`NOPLAYOUT_CEF_PIN_FRAMES`, bare default off), both with the
same rule: the default moves once an Aqua run on the mini shows the variant passing rows that `qos`
fails, and it moves "in the engine for real hosts only (the engine sets the variable for its
children), never for the CI lanes" (ADR 0087 §4).

That evidence exists. S1a run 3 chose `tc-pacer+pin` (ADR 0104; `qos` rows lose one pacer wake a
minute to timecode errors, the unpinned compositor ratchets the lag band), the kit's S1b default has
been `tc-pacer+pin` since reference run 1, and **D-043 run 3** (2026-12-05, kit m1-180, M2 mini →
second mini on Ethernet, lead 1.25) passed the D-038 row as written: 35,964 judged frames, 0 repeats,
0 skips, 0 arrival gaps, maximum arrival interval 23.087167 ms, lag band 2.31675 ms, alpha 0 errors.
Its sender exported `NOPLAYOUT_RT_POLICY=tc-pacer` and `NOPLAYOUT_CEF_PIN_FRAMES=1`
(`scripts/kit/RUN-D043-SENDER.command`).

The default never moved. The post-merge review (R1, P1) found that an ordinary engine or app launch
sets neither knob: `RtPolicy::parse(None)` is `Qos`, `pin_frames_from_env()` is off unless explicitly
true, and `children::launch_inner` passed only the IPC variables to its children. So the profile the
evidence was collected under was not the profile first air would run; ADR 0106 (guard on) and ADR
0107 (lead 1.25) did move their defaults into the code, but they do not supply the policy or the
pin. The review asked for the promotion to be recorded in a new ADR, not by rewriting 0085/0087, with
child-environment propagation tested on the initial launch and on a respawn, and CI keeping
`qos` / pin off explicitly.

## Decision

1. **One pure decision point.** `noplayout_core::timing_profile::child_env(platform, inherited)`
   returns the `TimingProfile` for one child launch: per knob the effective value, its source
   (`default` / `explicit`) and whether the engine sets it on the child. `Platform { os, arch }` is
   `std::env::consts::{OS, ARCH}` in production and a literal in tests.
2. **The rule, per knob and independent.** On **macOS arm64** a knob that is *absent* on the engine
   side — unset, or empty / whitespace-only — is set on the child to the first-air value:
   `NOPLAYOUT_RT_POLICY=tc-pacer`, `NOPLAYOUT_CEF_PIN_FRAMES=0` (pin off, D-048; set explicitly so the
   child's environment states the profile). A knob with **any explicit non-empty
   value** (`qos`, `tc-both`, `0`, `1`, junk alike) is inherited unchanged and parsed by the child
   exactly as before. Explicit policy with absent pin defaults only the pin, and vice versa. On
   **every other platform** (macOS x86_64, Windows, Linux) nothing is injected: the children keep
   today's `qos` / pin-off until D-019's native rows decide those platforms.
3. **Applied in exactly one place.** `children::launch_inner`, which every `Launch` goes through:
   the engine binary's initial output launch, the supervisor's renderer launches (active, standby,
   replacement) and its `respawn_output`, and the self-test's launches. A knob listed in the
   `Launch`'s `env_remove` counts as absent for that child. There is no other spawn of
   `noplayout-renderer` or `noplayout-output` in the product (the conformance harness and xtask start
   the engine binary; the oracle's end-to-end test starts the engine binary). No default is set by
   any caller.
4. **Logged once per launch at info:** `timing profile: rt=<value> (<default|explicit>) pin=<value>
   (<default|explicit>)` (no tokens, no paths). The output's `pacer thread policy variant …` line
   and the renderer's `compositor pin …` line keep saying what the child parsed.
5. **The bare parse defaults do not change.** `RtPolicy::parse(None)` stays `Qos`,
   `pin_frames_from_env()` stays off, `RtPolicy::from_env` is untouched: test binaries, the
   detector tests and other platforms keep their semantics. Their doc comments now say that the
   engine supplies the first-air default on macOS arm64 (this ADR).
6. **CI states its profile explicitly.** `.github/workflows/ci.yml` sets `NOPLAYOUT_RT_POLICY: "qos"`
   and `NOPLAYOUT_CEF_PIN_FRAMES: "0"` in its top-level `env:` (every lane and step inherits them), so
   the macOS arm64 lane's self-test and conformance runs are the qos / pin-off runs they were (ADR
   0071's result on the 3-vCPU runners stands). An xtask unit test
   (`ci_workflow_sets_the_timing_knobs_explicitly`) fails if either line is missing. The engine
   never reads a `CI` variable: the workflow states its profile, the engine does not guess it.
7. **Effective after the gate.** The code default flips with this PR; the ADR's status becomes
   accepted when Caleb approves it, and the default is *proven for first air* only when the fresh
   D-027 S7a (recovery on the Aqua mini) and S7b (receiver, same actual profile) on this head pass
   (review finding R2), and, because D-043 run 3 ran with the pin on, a two-mini D-043 row at pin 0
   passes with the kit's real-graphic check (amendment §3). Until then STATUS.md describes it as
   pending that evidence.

## Amendment (D-048, Caleb, 2026-12-05): the pin stays off

This ADR as first written (commit 08da337) defaulted the pin **on** (`1`), the D-043 run 3 profile.
The R2 recovery proof on that build (kit m1-200-g0d69a1a, M2 mini, Aqua, 2026-12-05) failed: S7a 17 of
21 cases and S7b K5 slow / K5 stuck / K6 kill-output, almost all at setup with `play` answering 504
"Graphic method timed out after 5000 ms". An A/B on the build Mac reproduced it as the pin alone:
the Basketball scorebug and sponsor bug answer `play` 504 under pin 1 with either `tc-pacer` or `qos`,
and 200 in about 1 s under pin 0 (the S7a K2 harness: 4 of 4 pin-1 attempts fail at `play`, 4 of 4
pin-0 attempts run). The fixtures' `playAction` awaits Web Animations `Animation.finished`; the
frame-oracle graphic behind S1a/S1b/D-043 draws on a canvas from `requestAnimationFrame` and has no
Web Animations, so no earlier pin-1 row ever played a real graphic. That `finished` never resolves
under the pin is inferred from the code path, not instrumented. Caleb chose option A (D-048):

1. **First-air pin default: off.** `FIRST_AIR_PIN_FRAMES = "0"`; `tc-pacer` stays the policy default;
   ADR 0106 and ADR 0107 are unchanged. An explicit `NOPLAYOUT_CEF_PIN_FRAMES=1` is still honoured
   (diagnostic `+pin` kit variants).
2. **D-043 run 3's pass stands** for the profile it ran (pin on, canvas oracle graphic); it is not
   evidence for the pin-off default, which must re-earn S7a, S7b and a two-mini D-043 row.
3. **Real-graphic check on the first-air row.** `scripts/kit/RUN-D043-SENDER.command` (default
   variant now `tc-pacer`, pin 0) plays the Basketball scorebug on the same engine after the
   receiver's window; `play` must answer 200 or the row is not first-air evidence (`realGraphic` in
   sender.json, exit 5). The canvas oracle can no longer hide this class of failure.
4. Making the pin work with Web Animations (option B) is a later item if pin-0 timing falls short.

## Amendment (D-049, Caleb, 2026-12-05): the pin comes back on, with ADR 0113

Pin-0 timing fell short. The two-mini D-043 row at pin 0 (kit m1-206, 2026-12-06 01:31) failed
`lagBand` at 17.37 ms (limit 4.17): one late paint moved the lag up a slot for good (the D-039 b
risk). S7a at pin 0 passed. Caleb chose option B (D-049): fix the Web Animations hang under the pin
and restore the pin as the first-air default; pin 0 stays the default until the fix is proven.

The hang is now instrumented (ADR 0113): under `run-all-compositor-stages-before-draw` alone, Blink got
no main frame once a compositor-thread animation was running, so `document.timeline` froze and
`finished` never resolved. The pin now also appends `disable-threaded-animation`; all six Basketball
graphics play 200 under it, and conformance runs them pinned in CI.

1. **First-air pin default: on.** `FIRST_AIR_PIN_FRAMES = "1"` (set explicitly on the child as
   before); `tc-pacer` stays the policy default; ADR 0106 and ADR 0107 unchanged. An explicit
   `NOPLAYOUT_CEF_PIN_FRAMES=0` is honoured (the D-048 profile, for diagnostics).
2. **The kit's timing rows default to `tc-pacer+pin`** (S1a, S1b, the D-038 row, the D-043 sender
   and its real-graphic check, the trace row); S7a/S7b run the engine default and record it
   (`rt=tc-pacer (default) pin=1 (default)`).
3. **Effective only after proof on this head:** S7a, S7b and the two-mini D-043 row at pin 1 with the
   real-graphic check, in an Aqua session. D-043 run 3's pass (pin 1 without ADR 0113) is not that
   proof: with ADR 0113 animations tick on the main thread, so the band must be measured again.

## Consequences

- An ordinary `cargo xtask run`, the Tauri app and the headless engine on a macOS arm64 host now run
  `tc-pacer` with the pin on (D-049; it was off under D-048); a kit row that exports the knobs runs exactly what it exports, as
  before. Rollback is `NOPLAYOUT_RT_POLICY=qos` in the engine's environment, or reverting
  `timing_profile::child_env`'s first-air arm.
- Without the pin a late paint ratchets latency instead of hold-plus-catch-up (the D-039 trade-off),
  so the D-038 row came back worse at pin 0 (17.37 ms band, 2026-12-06), which is why D-049 returns
  the pin.
- Tests: `timing_profile` unit tests (absent → defaults; empty → defaults; explicit `qos` / `0`
  kept; explicit `tc-both` and junk kept verbatim; explicit pin `0` and `1` honoured; per-knob mix; macOS
  x86_64 / Windows / Linux inject nothing) and the integration test `crates/noplayout-core/tests/launch_env.rs`, which
  launches a real child (the test executable itself) through `children::launch` twice — once as the
  initial launch, once as a respawn-shaped relaunch of a clone of the same `Launch` with extra
  arguments — and reads the environment the child saw: on macOS arm64 `tc-pacer` / pin `1`
  (D-049), elsewhere nothing injected, explicit values (including pin `0`) preserved everywhere. On the baseline (829162c) that test fails
  with the child seeing both knobs absent (the review's finding reproduced), the xtask test fails on
  the missing CI lines.
- Documentation that still says "default pacing variant `qos`" in the kit scripts
  (`scripts/m1-timing.command`, `scripts/m2-timing.command`, `scripts/kit/*`) and in the S1a/S1b spike
  docs describes the bare parse default; those files belong to the parallel fix-up part (B) and are
  listed for it in the card report.
- Not decided here: the Windows and Linux defaults (D-019), the S7b verdict and oracle row identity
  (ADR 0110), and anything about ADR 0106 / 0107.

## Evidence for amendment D-049 §3 (2026-12-06, kit m1-212 = 5a39b17, M2 mini, Aqua)

The proof §3 asks for came back on this head with the engine default profile, read from the kept
engine logs (`timing profile: rt=tc-pacer (default) pin=1 (default)`, both ADR 0113 switches on every
renderer launch). Evidence in `docs/spikes/results/m2-fixup-20261205/` (README rows for 2026-12-06).

- **S7a** (`20261206T125153Z`): exit 0. All eight kinds ×20 (K1, K3a, K4, kill-mid-intro pass their
  lines; K2, K2g, K2g-static, cold recorded), all 21 recovery cases with no failures, 600 s static
  control with no window lacking a dumped slot and no recovery.
- **S7b** (`20261206T134731Z`): exit 0. K1, K2, K2g, K3a, K4 and cold each restored 20/20 on the
  expected path, no FILL or KEY arrival gap over 100 ms in any run (max FILL 53 ms, KEY 49 ms), outage
  max K1 42 / K2 65 / K2g 397 / K3a 591 / K4 818 / cold 364 ms; K2g-static none; K5 slow, K5 stuck
  and K6 no failures.
- **Two-mini D-043 row** (receiver `20261206T144517Z`, sender `20261206T144549Z`): **pass** under the
  D-038 first-air bar, which makes it a §6.1 *partial* (`partial: true`): 35,964 frames, one matched
  event (a 2-slot hold at frame 1614 with its catch-up, so 2 repeats against the cap of 3), 0
  unpaired skips, 0 timecode / step errors judged, 0 tears, key or alpha errors, between-events
  band 1.72 ms (limit 4.17), 0 arrival gaps (max 23.9 ms), 0 disconnects. The offline re-judge
  (`scripts/rejudge-d039.py` on `frames.csv`) agrees. Attribution
  (`d043-attribution-20261206T144517Z.txt`): the hold is one late paint (renderer on time, paint
  reached the ring after the cut-off), no late pacer wake, no selector cause. The sender's
  real-graphic check passed (scorebug `play` 200 in 1 s, no recovery). The row exported the profile
  explicitly (`tc-pacer+pin`), the same values as the default.
- D-043 run 3 (PR #7, 0 repeats, band 2.32 ms) remains the zero-repeat reference; this row is the
  proof for the shipped default with ADR 0113.
