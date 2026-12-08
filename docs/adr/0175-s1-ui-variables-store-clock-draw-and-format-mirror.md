# 0175. Use one event-fed variable slice, shared clock drawing and Rust-checked client formats

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (S1-ui dispatch, card t_aad45744); Caleb (approval pending)
- **Backfilled:** no
- **Related:** ADR 0047, 0128, 0129, 0130, 0171, 0172, 0173; UI.md rev 5 §§2.11–2.13, 5.6

## Context

Playout and Data sources must show the same show variables without moving the cue. Running clocks emit state changes, not ticks. The frozen engine contract uses UTC microseconds for server time and clock anchors. Formatting must agree with the engine at rounding boundaries. Collapse, More fields and the first-link prompt are this-computer presentation state, not show data.

## Options considered

1. **Fetch/poll in each component:** simple local ownership, but duplicated sockets/requests and divergent values. Polling adds latency and cannot draw tenths accurately.
2. **Use server display strings only:** no format mirror, but running clocks would freeze between state changes or need a new wire contract.
3. **One rune slice on the existing event dispatcher, shared drawing, checked format mirror:** no extra network path; adds client presentation rules guarded by shared vectors.
4. **Persist presentation flags with the show:** portable preferences, but violates the this-computer scope and adds a contract change. A small defensive localStorage adapter avoids that change.

## Decision

Use option 3, with the local adapter from option 4's alternative.

D1: `lib/variables.svelte.ts` owns ordered VariableView arrays and derived id/remote-name indexes. `store.svelte.ts` forwards snapshot, variableChanged, variableDeleted and variables frames at its existing subscription point. Epoch reset clears the slice. Mutations use only the frozen API clients. Mutation responses have no event revision, so the UI chooses the permitted conservative policy: do not apply those responses to authoritative variable state at all. Events own pills and values; a late response can never overwrite a newer event. Create-from-field may use the returned identity for its subsequent link request.

D2: Every frame/response carrying serverNow samples server UTC minus `(performance.timeOrigin + performance.now()) * 1000`. Keep the maximum of the last 16 samples, exposing estimated server time without polling. One injectable requestAnimationFrame ticker is shared by mounted running clocks and linked running-clock fields. Each subscriber publishes only when its formatted display changes. Last unmount cancels the frame. Countdown arithmetic clamps at zero; only the engine stops it. The formatter uses countdown ceil and count-up floor, including ADR 0173's 59.9/60.0 boundary.

D3: `variable-format.ts` mirrors all S1 format ids, supported pairs, incompatibility reasons, scalar schema kinds and choice matching. A datasource integration test uses the real Rust functions to generate the checked-in JSON vectors, optionally rewritten with `NOPLAYOUT_WRITE_FORMAT_VECTORS=1`. Without that flag Rust requires byte equality; TypeScript consumes the same inputs and expected outputs. No Rust behavior changes.

D7: `local-prefs.ts` persists only namespaced `noplayout.s1.*` booleans for collapse, More fields per item, and first-link prompt per item. Missing/corrupt/unavailable storage yields defaults and never throws. Collapse defaults below 1440 window pixels, not below a data-panel width. No credentials or show values enter browser storage.

## Consequences

- One event source remains authoritative; no polling or second socket is introduced. Mutation acknowledgement and event delivery are deliberately distinct.
- The format rule now has a client mirror; the vectors test is the guard.
- JavaScript's frozen numeric wire types cannot represent all Rust i64 values exactly. Vectors cover S1 display/rounding and ordinary operator values, not a claim of lossless full-i64 parity. Supporting the entire i64 domain requires a separately approved contract/parser decision; the frozen contract is not changed here.
- Time samples include unknown network delay. The maximum-offset window minimizes that delay but is not a clock synchronization round trip.
- Local preferences are best effort and can be cleared by the browser. They never affect engine behavior, action API access or the show's persisted settings.
- Native engine link routes still return 501 on this base. Mount/browser fakes exercise their frozen contracts, not real linked-field integration. *Integration note (s1/variables, 2026-12-08): the routes are implemented by ADR 0174 in the merged branch; the UI now runs against them.*
