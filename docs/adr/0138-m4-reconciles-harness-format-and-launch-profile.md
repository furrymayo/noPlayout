# 0138. M4 reconciles harness format and the central child launch profile

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-07
- **Deciders:** franky (M4-I2 merge brief, final integration decisions)
- **Related:** ADRs 0108–0113, 0119–0121, 0124; D-048–D-055; PLAN §2.10.1; `program`, `channels`, `children`, `timing_profile`

## Context

Main through `f3d7a81` includes PR #13's shared fallible format parser and first-air child
launch policy. M4 starts multiple channels through the settings store and ChannelManager,
retains typed settings-facing program-open errors, and hosts preview in the standby renderer.
The single-channel engine startup from main is superseded, not a second startup path.

## Decision

1. **Main's format parser wins.** Keep `Format::with_overrides`, `FormatEnvError`,
   `program::format_from_env() -> Result` and `format_from_vars(rate, size) -> Result`.
   Remove M4's infallible `format_with_env`. The harness spec builder passes RATE and SIZE
   from its injected environment closure directly to `format_from_vars`, without mutating
   process environment. A size error propagates through startup, prints main's plain
   `refusing to start: …` message and exits non-zero, before listeners or children start.
   Rate junk remains warn-and-ignore; main's whitespace trimming also survives.
2. **SIZE is a harness marker.** `program::ENV_SIZE` joins `HARNESS_ENV_NAMES`. Presence alone
   selects environment-owned channel specs, including a SIZE-only UHD launch. Settings
   channel/server edits keep their existing 409 refusal in harness mode. Invalid SIZE never
   falls back to a saved/default settings format.
3. **Launch-policy knobs are not harness markers.** `NOPLAYOUT_RT_POLICY` and
   `NOPLAYOUT_CEF_PIN_FRAMES` remain independent launch-policy overrides in either mode.
   CI's explicit `qos` / `0` does not turn an ordinary settings launch into a harness launch.
4. **One launch profile for every child.** Preserve main's `timing_profile` byte-for-byte and
   its application in `children::launch_inner`. Initial outputs, active and standby renderers
   (including the preview host), renderer replacements after promotion/cold recovery, immediate
   and back-off output respawns, and settings-driven add/restart all reach that function.
   Output-only reconfiguration starts no process; any recovery it triggers uses that same path.
   On macOS arm64 defaults remain `tc-pacer` / pin `1`, explicit overrides are honoured, and
   other platforms retain main's policy. No pacer, paint selection, ring ownership, NDI-send,
   active-renderer frame/paint rate, ADR 0106 guard or ADR 0107 lead change is authorized here.
5. **Channel specs own child formats.** `Launch::output_format` carries the output's resolved
   spec format, retained when its launch spec is cloned for respawn. The launch boundary removes
   inherited RATE and SIZE and sets both from that format; without an output format it removes
   both. Output keeps main's shared parser; geometry still arrives with each ring paint.
   Renderers receive the same spec in `RendererConfig`, not ambient format environment.
   Keep the existing settings format validation unchanged; D-055's persisted UHD support is a
   separate card. The per-channel `channel format` info log lives at ChannelManager launch.
6. Preserve C0's typed `program::open` errors and diagnostic-only paths alongside main's parser,
   and D2's standby-only `preview_url` in Configure. Neither requires a timing-path change.

## Consequences and verification

- `size_only_selects_harness_with_uhd_spec` and the complete parser-read/name-list test were
  RED before adding SIZE to the marker list, then GREEN. The bad-size spec test uses main's
  exact quoted error; `size_only_bad_size_refuses_startup_with_main_message` checks the real
  engine exits non-zero without any other harness marker or explicit port.
- `timing_policy_knobs_do_not_select_harness` was GREEN on arrival. The ordinary real-process
  settings test also runs explicitly under CI's `qos` / `0` profile.
- `settings_launch_and_respawn_share_timing_profile` was GREEN on arrival: a saved ordinary
  settings launch, all three initial fake children and an actual output kill/respawn carry
  the default profile, then explicit `qos` / `0`. Main's `launch_env` test is retained.
- `spec_format_reaches_children_despite_different_engine_environment` was RED with output
  inheriting engine `50` / `1920x1080` against a UHD25 spec; GREEN after carrying both spec
  variables. It uses the settings adapter's spec seam, verifies output initial/respawn env
  and both renderer Configure messages, without widening persisted settings validation.
- Channel 1's output argv now always carries `--rate` (C0 had kept M2's exact argv when the
  spec matched the ambient format). The value is the same rate the output's env parser would
  read, so a harness launch's clock is unchanged; only the argv text differs from M2 kits'
  logs. Self-test launches carry no spec format and so run the default 1080p59.94 output even
  if `NOPLAYOUT_RATE`/`NOPLAYOUT_SIZE` are set in the shell (franky review, 2026-12-07).
- M2 STATUS sections and both ADR indexes are retained; 0138 follows 0127 because 0128–0137
  are reserved for the UI round. serde_json stays pinned to main's `=1.0.157`.
- Local process checks are functional only: NDI runtime and reference-mini Aqua acceptance
  remain unverified by this merge. No new timing or first-air evidence is claimed.

## M4-I4 reconciliation — 2026-12-07

Main through `5f4c14d` (PRs #14, #16 and #15) is merged without rebasing.

- Keep main's final ADR 0114 lead implementation and log in `program::open`, alongside
  C0's typed `OpenError` and D2's standby-only `preview_url`. The default lead is now
  one period plus 4,170,833 ns, byte-identical to the previous lead at 59.94; this is
  main's change, not a new M4 timing policy.
- Keep ADR 0132's pump trigger instrumentation and default-OFF hint round-up knob exactly
  as main; combine its stats line with M4's preview counters. No guard or pump scheduling
  resolution is needed beyond the auto-merge.
- Consume ADR 0111's final `renderCharacteristics` fix per channel, not once from the
  engine environment. `HostBus::start_with_format` retains main's constructor contract;
  dynamic channels use the same `ChannelState::with_format`. Before every manager launch
  (ordinary settings, harness, add, restart and rollback), the retained actor acknowledges
  the spec's format for future loads. Existing instances retain their journalled load
  characteristics and snapshot identity; journals and per-channel mirrors are not replaced.
- Rechecked the parser reads against `HARNESS_ENV_NAMES`: CHANNELS, RATE, SIZE and the four
  NDI inputs remain the exact seven-name set. Lead, pump guard, pump hint round-up, RT policy
  and compositor pin are timing overrides, not channel-spec parser inputs or harness markers.
  The fallible parser refusal still happens before listeners/children; no settings-format
  validation change was made.
- All initial and respawned output/active/standby children still use
  `children::launch_inner` and main's unchanged central `timing_profile`.
- Main owns ADRs 0114 and 0132. M4's existing ADR rows remain unchanged; 0128–0131 and
  0133–0137 have no files on this integration branch and remain reserved for the UI branches.
  No dependency changes are introduced by this resolution.

## M4-I4b correction — 2026-12-07

[ADR 0141](0141-format-change-replays-with-current-characteristics.md) supersedes the
M4-I4 retain-characteristics rule above: restart replay uses the current page's format,
rollback rebinds every retained load to the old format, and playout dispatch checks the
running gate. Program stats remain byte-identical to main; preview counters move to their
own line in the same write. The other merge decisions and all timing policy remain unchanged.

## Rollback

Revert the integration on the feature branch with a normal follow-up revert, never rewrite
shared history. Do not revert main's first-air policy in isolation. Main merge/release and
reference-mini acceptance remain Caleb's approval boundaries.
