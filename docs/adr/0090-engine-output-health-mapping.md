# 0090. Engine-side output health: one module, configured senders shown before stats, stale stats read as 0 fps

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-30
- **Deciders:** M2 part B worker (t_2d28b380); Franky to confirm at integration
- **Related:** PLAN.md §2.10.1, §4.2 (Health 1 Hz), §7 M2 tasks 5–6; M2 design M2-D2, M2-D5
  (`~/OrgWork/engineering/t_2d28b380/m2-design.md`); UI.md rev 4 §6; D-001, D-010; ADR 0040

## Context

M2-D5 fixes the health JSON shape (`ndi.runtime`, `channels[].{format, frames, ndi, test_pattern}`)
and M2-D2 fixes how the engine builds `OutputConfig` from the environment. Neither says where
in the engine this lives, what a sender row shows before the output process has reported any
stats, how `rate_fps` is measured, or what the frame counters read when the output process is
gone. Card t_aa810f85 edits `supervisor.rs` (standby eligibility) on another branch at the same
time, so the supervisor must change as little as possible.

## Decision

1. **One module, `noplayout_core::outputs`**, owns the output configuration from the
   environment (`output_config_from_env`, M2-D2), the `ConfigureOutput` send (`configure`), and
   the health mapping (`ChannelOutputs`, `OutputsHealth`). `HealthState` holds an
   `OutputsHealth` and exposes `add_channel`, `ndi_runtime`, `output_stats`, `test_pattern`.
   The supervisor's whole M2 change is: an `output_config` field on `Env`, one
   `configure_output()` call in `start()` and one in `respawn_output()`, two match arms in
   `output_event()` that forward `OutputStats` and `NdiRuntime` to `HealthState`, and
   `send_output()` for `NdiCheckAgain`. `eligibility()`, K3 and every recovery path are untouched.
2. **Channel display name** (health `channels[].name`, the default NDI source name
   `NOPLAYOUT <name>`): channel id `1` or `main` → `Main` (UI.md §1.2: channel 1 is "Main" by
   default); any other id is shown with its first letter in upper case. M4's settings store
   replaces this with the configured name (`TODO(M4)`).
3. **Sender rows exist as soon as the channel is configured**, from `NdiConfig::senders()`,
   so the Health block never shows an NDI channel with no outputs:
   - no stats yet and no runtime verdict → state `off`, 0 receivers;
   - runtime `Missing` and the sender not in the stats → state `error`, detail
     `NDI Runtime not installed` (M2-D5's words, UI.md §6);
   - a sender present in the latest `OutputStats.ndi` → its state, receivers and detail verbatim;
   - a sender in the stats that is not in the config (a rename in flight) is appended.
4. **`rate_fps`** is the slot counter's difference over the time between the last two
   `OutputStats` arrivals, rounded to two decimals; one sample gives 0. A counter that fell
   back (a respawned output restarts at 0) gives 0 for that interval. Stats older than 3 s
   (`STATS_STALE`) read as `rate_fps: 0`; the cumulative counters keep their last values.
5. **`last_drop_utc_ms`** is stamped with the arrival time of the first stats message whose
   `slots_skipped` is higher than the previous one (UTC ms); it never moves without a new drop.
6. **`ndi.runtime`** is the latest `Event::NdiRuntime` from any output process (engine-wide: one
   runtime per machine); `unknown` until the first event.
7. Health additions are additive: `Health` gains `ndi` and `channels` with serde defaults, so an
   M1 document still parses and the M0/M1 fields and tests are unchanged. `Health` drops `Eq`
   (`rate_fps` is an `f64`); nothing relied on it.

## Consequences

- The Health block shows "off" rows for a channel whose output process is still starting; the
  rows go green or amber with the first stats. If the output process dies, the rows keep their
  last state and the frame rate reads 0 (the `output` child-health entry says why).
- The supervisor diff is small enough to rebase under card t_aa810f85 without conflicts in the
  eligibility code.
- Rejected: measuring `rate_fps` from the output's own `late_max_us`/pacer timing (not in the
  stats) and reporting `nominal_fps` as the measured rate (hides the pacer's misses).
