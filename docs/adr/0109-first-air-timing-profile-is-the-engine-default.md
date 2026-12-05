# 0109. The proven first-air timing profile (`tc-pacer` + compositor pin) is the engine's default for its children on macOS arm64

- **Status:** proposed (accepted when Caleb approves the PR; effective after the fresh D-027 S7a/S7b on
  this head passes). Supersedes **only the default clauses** of ADR 0085 decision 4 ("default off" for
  the compositor pin) and ADR 0087 decisions 1 and 4 ("default `qos`"); every other clause of both ADRs
  stands, and ADR 0106 (pump guard on) and ADR 0107 (lead 1.25) are unchanged.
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
   side — unset, or empty / whitespace-only — is set on the child to the proven value:
   `NOPLAYOUT_RT_POLICY=tc-pacer`, `NOPLAYOUT_CEF_PIN_FRAMES=1`. A knob with **any explicit non-empty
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
   (review finding R2, separate card). Until then STATUS.md describes it as pending that evidence.

## Consequences

- An ordinary `cargo xtask run`, the Tauri app and the headless engine on a macOS arm64 host now run
  the configuration D-043 run 3 passed under; a kit row that exports the knobs runs exactly what it
  exports, as before. Rollback is `NOPLAYOUT_RT_POLICY=qos` / `NOPLAYOUT_CEF_PIN_FRAMES=0` in the
  engine's environment, or reverting `timing_profile::child_env`'s first-air arm.
- Tests: `timing_profile` unit tests (absent → defaults; empty → defaults; explicit `qos` / `0`
  kept; explicit `tc-both` and junk kept verbatim; per-knob mix; macOS x86_64 / Windows / Linux
  inject nothing) and the integration test `crates/noplayout-core/tests/launch_env.rs`, which
  launches a real child (the test executable itself) through `children::launch` twice — once as the
  initial launch, once as a respawn-shaped relaunch of a clone of the same `Launch` with extra
  arguments — and reads the environment the child saw: on macOS arm64 the proven values, elsewhere
  nothing injected, explicit values preserved everywhere. On the baseline (829162c) that test fails
  with the child seeing both knobs absent (the review's finding reproduced), the xtask test fails on
  the missing CI lines.
- Documentation that still says "default pacing variant `qos`" in the kit scripts
  (`scripts/m1-timing.command`, `scripts/m2-timing.command`, `scripts/kit/*`) and in the S1a/S1b spike
  docs describes the bare parse default; those files belong to the parallel fix-up part (B) and are
  listed for it in the card report.
- Not decided here: the Windows and Linux defaults (D-019), the S7b verdict and oracle row identity
  (ADR 0110), and anything about ADR 0106 / 0107.
