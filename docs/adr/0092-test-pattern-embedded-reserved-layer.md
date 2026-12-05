# 0092. Test pattern: embedded package served at `/builtin/`, reserved layer 999, driven through the host bus

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-30
- **Deciders:** M2 part B worker (t_2d28b380); Franky to confirm at integration
- **Related:** PLAN.md §2.10.3 (test pattern), §2.10.2 (M3: the same graphic drives every web
  output), §7 M2 task 4; M2 design M2-D7; ADR 0060 (library), ADR 0024 (offline validation);
  UI.md rev 4 §1.4

## Context

M2-D7 and PLAN §2.10.3 fix what the test pattern is (a built-in OGraf graphic in
`fixtures/noplayout-test-pattern/`: bars, 16-step alpha ramp, moving box, channel name), that it
takes a reserved top layer, leaves the rundown untouched, and goes through the real CEF →
convert → NDI path. They do not say how the engine ships it, which layer is reserved, or how
on/off map to host-bus actions.

## Decision

1. **Shipped inside the engine binary.** The two package files are `include_str!`-embedded in
   `noplayout_core::testpattern` (as the vendored OGraf schemas are in `library.rs`) and served
   at `GET /builtin/test-pattern/<file>` with the usual MIME types and `no-cache`. The program
   page loads `/builtin/test-pattern/noplayout-test-pattern.ograf.json` like any library URL.
   A unit test proves the embedded bytes equal the fixture files and that the fixture passes
   the library's OGraf validation (`Library::import_folder`).
2. **Reserved top layer 999.** The host bus accepts layers 1..=999; 999 is the topmost and is
   reserved for the pattern. The rundown must refuse it as an item target (`TODO(M4)`, STATUS.md).
3. **On = `load` on layer 999 with `data.channelName` = the channel's display name, then
   `playAction`; off = `dispose` of layer 999.** Both go through `ChannelHandle::command`, so
   the pattern is journaled, replayed to a standby and restored after a cold restore like any
   graphic. `off` while the layer is already empty (a restore dropped it) is treated as done.
4. **State:** `channels[].test_pattern` in health is "the operator asked for it" and is set when
   the actions were dispatched, not when the page's result arrives. Asking for the current state
   again dispatches nothing (idempotent).
5. **Routes:** `POST /api/v1/outputs/test-pattern {"on": bool, "channel"?: id}` (default channel
   `1` until M4), loopback + UI token; also `noplayout-engine ctl test-pattern on|off` and
   `ctl ndi-check` for integration runs (same code path as the routes).
6. The graphic draws nothing at `load` (OGraf rule) and one rAF per frame while playing; the box
   moves 8 px per frame so a frozen output is visible at a glance.

## Consequences

- No install-layout dependency: the pattern works wherever the engine binary runs (CI, the kit,
  the app), and the renderer fetches it from the engine it already talks to.
- The pattern shows up in the on-air journal and in a standby's snapshot; that is intended (it
  proves the real path, including recovery).
- M3's web outputs get the pattern for free (every page follows the same host stream).
- Rejected: importing the fixture into the library at engine start (needs the folder next to the
  binary and a hash-named URL); a synthetic frame in the output process (PLAN §2.10.3 says the
  pattern must prove the real path).
