# 0108. M4 identities and module layout: slot channel ids, the shared `ChannelSpec`, one module per concern

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-05
- **Deciders:** franky (card t_d0d66944, M4)
- **Related:** PLAN §2.6 (data model), §2.9 (APIs), §2.9.3 (RossTalk), §2.11 (settings), ADR 0020/0050/0054 (settings), ADR 0021 (Take IDs), ADR 0026 (OGraf Server API mapping), ADR 0090 (M2 health, channel display names), D-031, D-041

## Context

M4 builds the settings store, the show/rundown model, a multi-channel engine, the playout engine and three
control surfaces (OGraf Server API, `/api/v1`, RossTalk) in parallel work packages that merge into one PR.
Several of them name channels and describe what a channel runs, and two of them (settings store, channel
manager) would otherwise each define the same type. Up to M2 the engine runs one hard-coded channel with id
`"1"` (display name "Main", ADR 0090 §2), configured from `NOPLAYOUT_NDI*` environment variables.

PLAN §2.6 says "Ids are UUIDv7 strings" for every id. For channels that collides with how channels are
addressed from outside: the OGraf Server API's `rendererId` (PLAN §2.9.1: renderer = channel), Companion
HTTP buttons, `/ws/monitor/<channel>/…`, and RossTalk framebuffers, which are small integers on the wire
(PLAN §2.9.3: framebuffer 0 = channel 1).

## Decision

1. **Channel ids are slot strings `"1"`…`"4"`.** A new channel takes the lowest free slot; the id never
   changes while the channel exists; the display name is free text (unique, case-insensitive). RossTalk
   framebuffer `n` addresses channel `n + 1`; the OGraf `rendererId` is the id. A deleted slot can be
   reused by a later channel: a show item that targets a missing channel shows the item error of UI.md
   §2.5 ("graphic missing / invalid" row style) and TAKE is disabled for it. Shows, items, groups and graphic
   instances keep UUIDv7 ids as PLAN §2.6 says.
2. **`noplayout_core::channelspec::ChannelSpec`** (`id, name, format, layers, output: OutputConfig`) is the
   one engine-side description of a channel. The settings store maps its document onto it; the channel
   manager runs it. `ChannelSpec::change_to` is the single place that classifies a change as none,
   output reconfigure (NDI on/off, source name, fill type) or restart (format, layer count, NDI mode
   Fill + Alpha ↔ Separate Fill & Key), which drives both the settings plan step and the UI's restart
   confirmation (UI.md §4).
3. **The eight product formats** are the `channelspec::FORMATS` table (UI.md §1.1 order); validation refuses
   any other format. Layer counts are `1..=998`; layer 999 stays reserved for the test pattern (ADR 0092).
4. **One module per concern in `noplayout-core`:** `settings/` (document, validation, file layer, actor and
   apply transaction, migrations), `show/` (show document, rundown, Take IDs, undo), `channels` (channel
   manager), `playout/` (rundown operations over the host bus), `api/` (OGraf Server API, `/api/v1`, events),
   `rosstalk`. Validation stays at the edge of each module; rules live once (production rail 6).

## Consequences

- The M2 single-channel paths (`display_name`, `/ws/monitor/1/…`) keep working unchanged for channel `"1"`.
- A Companion button or RossTalk preset keeps working across renames, because it addresses the slot.
- Reusing a deleted slot can retarget a show item to a different channel with the same id. This is the
  XPression framebuffer behaviour operators know; the item's target readout always names the channel.
- Deviates from PLAN §2.6's "all ids UUIDv7" for channels only; PLAN is amended in the same PR.

## Alternatives considered

- **UUIDv7 channel ids** (PLAN §2.6 as written): unique forever, but every external control path needs a
  lookup table from something short, and RossTalk's integer framebuffers need one anyway.
- **Channel names as ids:** human-readable, but a rename would break every saved button and show target.
